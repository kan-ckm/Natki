// Lazy-loaded offscreen 3D VRM renderer with 4x MSAA using Natki's shared wgpu::Device.
// Composites directly via an ImageId registered in Renderer (zero GPU-to-CPU readback).

pub mod anim;
pub mod vrm;

pub use anim::AnimInputs;
pub use vrm::{load_vrm_file, AlphaMode, VrmModelData, VrmVersion};

use anim::{PetAnimState, PetVertex};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use crate::gfx::{Color, Gpu, ImageId, Renderer, LAYER_FORMAT};
use wgpu::util::DeviceExt;

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;
const MSAA_SAMPLES: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CameraUniforms {
    view_proj: [[f32; 4]; 4],
    camera_pos: [f32; 4],
    light_dir: [f32; 4],
    accent_rim: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MaterialUniforms {
    base_color: [f32; 4],
    shade_color: [f32; 4],
    rim_color: [f32; 4],
    params: [f32; 4],
    flags: [f32; 4],
}

struct DrawBatch {
    index_start: u32,
    index_count: u32,
    mat_bind: wgpu::BindGroup,
    alpha_blend: bool,
    queue_offset: i32,
}

pub struct Pet3dRenderer {
    model: VrmModelData,
    anim: PetAnimState,
    verts_scratch: Vec<PetVertex>,
    cam_buf: wgpu::Buffer,
    cam_bind: wgpu::BindGroup,
    vert_buf: wgpu::Buffer,
    index_buf: wgpu::Buffer,
    opaque_pipe: wgpu::RenderPipeline,
    blend_pipe: wgpu::RenderPipeline,
    batches: Vec<DrawBatch>,
    _textures: Vec<wgpu::Texture>,
    _mat_bufs: Vec<wgpu::Buffer>,
    msaa_tex: wgpu::Texture,
    msaa_view: wgpu::TextureView,
    depth_tex: wgpu::Texture,
    depth_view: wgpu::TextureView,
    target_id: ImageId,
    width: u32,
    height: u32,
}

impl Pet3dRenderer {
    pub fn new(
        gpu: &Gpu,
        renderer: &mut Renderer,
        model: VrmModelData,
        width: u32,
        height: u32,
    ) -> Self {
        let w = width.max(64);
        let h = height.max(64);
        let shader = gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pet3d"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../gfx/shaders/pet3d.wgsl").into()),
        });

        let cam_layout = gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pet3d_cam_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let mat_layout = gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("pet3d_mat_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let pipe_layout = gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pet3d_pipe_layout"),
            bind_group_layouts: &[Some(&cam_layout), Some(&mat_layout)],
            immediate_size: 0,
        });

        let make_pipe = |blend: Option<wgpu::BlendState>, depth_write: bool| {
            gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(if blend.is_some() { "pet3d_blend" } else { "pet3d_opaque" }),
                layout: Some(&pipe_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<PetVertex>() as wgpu::BufferAddress,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &[
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x3,
                                offset: 0,
                                shader_location: 0,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x3,
                                offset: 12,
                                shader_location: 1,
                            },
                            wgpu::VertexAttribute {
                                format: wgpu::VertexFormat::Float32x2,
                                offset: 24,
                                shader_location: 2,
                            },
                        ],
                    })],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: LAYER_FORMAT,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: MSAA_SAMPLES,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview_mask: None,
                cache: None,
            })
        };

        let opaque_pipe = make_pipe(Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), true);
        let blend_pipe = make_pipe(Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), false);

        let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let white_tex = upload_gpu_texture(gpu, 1, 1, &[255, 255, 255, 255]);
        let white_view = white_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let mut gpu_textures = Vec::with_capacity(model.textures.len() + 1);
        let mut tex_views = Vec::with_capacity(model.textures.len());
        for t in &model.textures {
            let gt = upload_gpu_texture(gpu, t.width, t.height, &t.rgba);
            tex_views.push(gt.create_view(&wgpu::TextureViewDescriptor::default()));
            gpu_textures.push(gt);
        }
        gpu_textures.push(white_tex);

        let mut mat_bufs = Vec::with_capacity(model.materials.len());
        let mut mat_binds = Vec::with_capacity(model.materials.len());
        for mat in &model.materials {
            let alpha_mode = match mat.alpha_mode {
                AlphaMode::Opaque => 0.0,
                AlphaMode::Mask => 1.0,
                AlphaMode::Blend => 2.0,
            };
            let u = MaterialUniforms {
                base_color: mat.base_color.to_array(),
                shade_color: mat.shade_color.to_array(),
                rim_color: [mat.rim_color.x, mat.rim_color.y, mat.rim_color.z, 1.0],
                params: [mat.alpha_cutoff, mat.shade_shift, mat.shade_toony, mat.rim_power],
                flags: [alpha_mode, mat.unlit_mix, mat.rim_strength, 0.0],
            };
            let buf = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("pet3d_mat_buf"),
                contents: bytemuck::bytes_of(&u),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let base_view = mat.base_tex.and_then(|i| tex_views.get(i)).unwrap_or(&white_view);
            let shade_view = mat.shade_tex.and_then(|i| tex_views.get(i)).unwrap_or(base_view);
            let bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("pet3d_mat_bind"),
                layout: &mat_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(base_view) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(shade_view) },
                    wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&sampler) },
                ],
            });
            mat_bufs.push(buf);
            mat_binds.push(bind);
        }

        // Flatten indices and build sorted draw batches
        let mut combined_indices: Vec<u32> = Vec::new();
        let mut vert_offset = 0u32;
        let mut batches = Vec::with_capacity(model.primitives.len());
        for prim in &model.primitives {
            let start = combined_indices.len() as u32;
            for &idx in &prim.indices {
                combined_indices.push(idx.saturating_add(vert_offset));
            }
            let count = prim.indices.len() as u32;
            vert_offset = vert_offset.saturating_add(prim.positions.len() as u32);
            let mat = &model.materials[prim.material_index];
            batches.push(DrawBatch {
                index_start: start,
                index_count: count,
                mat_bind: mat_binds[prim.material_index].clone(),
                alpha_blend: mat.alpha_mode == AlphaMode::Blend,
                queue_offset: mat.render_queue_offset,
            });
        }
        batches.sort_by_key(|b| (b.alpha_blend, b.queue_offset));

        let mut anim = PetAnimState::new(&model);
        let mut verts_scratch = Vec::new();
        anim.step_and_skin(&model, 0.0, AnimInputs::default(), &mut verts_scratch);

        let vert_buf = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("pet3d_verts"),
            contents: bytemuck::cast_slice(&verts_scratch),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });
        let index_buf = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("pet3d_indices"),
            contents: bytemuck::cast_slice(&combined_indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        let cam_init = CameraUniforms {
            view_proj: Mat4::IDENTITY.to_cols_array_2d(),
            camera_pos: [0.0, 1.0, 3.0, 1.0],
            light_dir: [0.25, 0.55, 0.85, 0.0],
            accent_rim: [1.0, 1.0, 1.0, 0.14],
        };
        let cam_buf = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("pet3d_cam_buf"),
            contents: bytemuck::bytes_of(&cam_init),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let cam_bind = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pet3d_cam_bind"),
            layout: &cam_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: cam_buf.as_entire_binding(),
            }],
        });

        let (msaa_tex, msaa_view) = create_msaa_tex(gpu, w, h);
        let (depth_tex, depth_view) = create_depth_tex(gpu, w, h);
        let target_id = renderer.create_render_target_image(gpu, w, h);

        Self {
            model,
            anim,
            verts_scratch,
            cam_buf,
            cam_bind,
            vert_buf,
            index_buf,
            opaque_pipe,
            blend_pipe,
            batches,
            _textures: gpu_textures,
            _mat_bufs: mat_bufs,
            msaa_tex,
            msaa_view,
            depth_tex,
            depth_view,
            target_id,
            width: w,
            height: h,
        }
    }

    pub fn image_id(&self) -> ImageId {
        self.target_id
    }

    pub fn render_frame(
        &mut self,
        gpu: &Gpu,
        renderer: &mut Renderer,
        width: u32,
        height: u32,
        dt: f32,
        inputs: AnimInputs,
        accent: Color,
    ) -> ImageId {
        let w = width.max(64);
        let h = height.max(64);
        if w != self.width || h != self.height {
            renderer.remove_image(self.target_id);
            self.msaa_tex.destroy();
            self.depth_tex.destroy();
            let (mt, mv) = create_msaa_tex(gpu, w, h);
            let (dt_tex, dt_view) = create_depth_tex(gpu, w, h);
            self.msaa_tex = mt;
            self.msaa_view = mv;
            self.depth_tex = dt_tex;
            self.depth_view = dt_view;
            self.target_id = renderer.create_render_target_image(gpu, w, h);
            self.width = w;
            self.height = h;
        }

        // Update animation & CPU skinning in-place
        self.anim.step_and_skin(&self.model, dt, inputs, &mut self.verts_scratch);
        gpu.queue.write_buffer(&self.vert_buf, 0, bytemuck::cast_slice(&self.verts_scratch));

        // Tight, flattering framing (~84% canvas fill) with room for head accessories & seated legs
        let aspect = w as f32 / h as f32;
        let sit_offset = if matches!(
            inputs.pose,
            natki_core::companion::PetPose::Sitting | natki_core::companion::PetPose::Sleepy
        ) && !inputs.dragging
        {
            self.model.height * 0.14
        } else {
            0.0
        };
        let target_y = self.model.min_y + self.model.height * 0.49 - sit_offset * 0.55;
        let fov = 0.44f32;
        let dist = (self.model.height * 0.56) / (fov * 0.5).tan();
        let cam_pos = Vec3::new(0.0, target_y + self.model.height * 0.06, dist);
        let target = Vec3::new(0.0, target_y, 0.0);
        let view = Mat4::look_at_rh(cam_pos, target, Vec3::Y);
        let proj = Mat4::perspective_rh(fov, aspect, 0.05, 30.0);
        let cam_u = CameraUniforms {
            view_proj: (proj * view).to_cols_array_2d(),
            camera_pos: [cam_pos.x, cam_pos.y, cam_pos.z, 1.0],
            light_dir: [0.25, 0.55, 0.85, 0.0],
            accent_rim: [accent.r, accent.g, accent.b, 0.16],
        };
        gpu.queue.write_buffer(&self.cam_buf, 0, bytemuck::bytes_of(&cam_u));

        let Some(target_view) = renderer.image_view(self.target_id) else {
            return self.target_id;
        };

        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("pet3d_encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("pet3d_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.msaa_view,
                    resolve_target: Some(target_view),
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.cam_bind, &[]);
            pass.set_vertex_buffer(0, self.vert_buf.slice(..));
            pass.set_index_buffer(self.index_buf.slice(..), wgpu::IndexFormat::Uint32);
            let mut using_blend = None;
            for b in &self.batches {
                if using_blend != Some(b.alpha_blend) {
                    pass.set_pipeline(if b.alpha_blend { &self.blend_pipe } else { &self.opaque_pipe });
                    using_blend = Some(b.alpha_blend);
                }
                pass.set_bind_group(1, &b.mat_bind, &[]);
                pass.draw_indexed(b.index_start..b.index_start + b.index_count, 0, 0..1);
            }
        }
        gpu.queue.submit(std::iter::once(encoder.finish()));
        self.target_id
    }

    pub fn destroy(self, renderer: &mut Renderer) {
        renderer.remove_image(self.target_id);
        self.msaa_tex.destroy();
        self.depth_tex.destroy();
    }
}

fn create_msaa_tex(gpu: &Gpu, width: u32, height: u32) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("pet3d_msaa"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: MSAA_SAMPLES,
        dimension: wgpu::TextureDimension::D2,
        format: LAYER_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

fn create_depth_tex(gpu: &Gpu, width: u32, height: u32) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("pet3d_depth"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: MSAA_SAMPLES,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

fn upload_gpu_texture(gpu: &Gpu, width: u32, height: u32, rgba: &[u8]) -> wgpu::Texture {
    let w = width.max(1);
    let h = height.max(1);
    let tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("pet3d_tex"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    gpu.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * w),
            rows_per_image: Some(h),
        },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    tex
}
