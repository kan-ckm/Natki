// every built-in gpu pipeline, made once when the renderer starts

use super::{Gpu, LAYER_FORMAT};

const QUAD_STRIDE: u64 = 128;

pub(crate) struct Pipelines {
    pub params_layout: wgpu::BindGroupLayout,
    pub texture_layout: wgpu::BindGroupLayout,
    pub inputs_layout: wgpu::BindGroupLayout,
    pub linear: wgpu::Sampler,
    pub quad: wgpu::RenderPipeline,
    pub down: wgpu::RenderPipeline,
    pub gauss: wgpu::RenderPipeline,
    pub variable: wgpu::RenderPipeline,
    pub composite: wgpu::RenderPipeline,
    pub composite_add: wgpu::RenderPipeline,
    runtime_layout: wgpu::PipelineLayout,
    runtime_vs: wgpu::ShaderModule,
    composite_module: wgpu::ShaderModule,
    standard_layout: wgpu::PipelineLayout,
}

impl Pipelines {
    pub fn new(gpu: &Gpu) -> Self {
        let device = &gpu.device;
        let params_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("params"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("texture"),
            entries: &[texture_entry(0), sampler_entry(1)],
        });
        let mut input_entries = vec![sampler_entry(0)];
        input_entries.extend((1..=super::agsl::MAX_INPUTS as u32).map(texture_entry));
        let inputs_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("agsl inputs"), entries: &input_entries });

        let linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let standard_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("standard"),
            bind_group_layouts: &[Some(&params_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let runtime_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("agsl"),
            bind_group_layouts: &[Some(&params_layout), Some(&inputs_layout)],
            immediate_size: 0,
        });

        let quad_module = wgsl(gpu, "quad", include_str!("shaders/quad.wgsl"));
        let blur_module = wgsl(gpu, "blur", include_str!("shaders/blur.wgsl"));
        let variable_module = wgsl(gpu, "progressive", include_str!("shaders/progressive.wgsl"));
        let composite_module = wgsl(gpu, "composite", include_str!("shaders/composite.wgsl"));
        let runtime_vs = wgsl(gpu, "agsl vertex", include_str!("shaders/runtime_vs.wgsl"));

        let quad_attrs = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4,
            4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4
        ];
        let quad_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: QUAD_STRIDE,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &quad_attrs,
        })];
        let over = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let add = Some(wgpu::BlendState {
            color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
            alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
        });

        let make = |module: &wgpu::ShaderModule, fs: &str, blend: Option<wgpu::BlendState>, buffers: &[Option<wgpu::VertexBufferLayout>]| {
            pipeline(gpu, &standard_layout, Stages { vs_module: module, vs: "vs", fs_module: module, fs }, LAYER_FORMAT, blend, buffers)
        };
        let quad = make(&quad_module, "fs", over, &quad_buffers);
        let down = make(&blur_module, "fs_down", None, &[]);
        let gauss = make(&blur_module, "fs_gauss", None, &[]);
        let variable = make(&variable_module, "fs", None, &[]);
        let composite = make(&composite_module, "fs", over, &[]);
        let composite_add = make(&composite_module, "fs", add, &[]);

        Self {
            params_layout,
            texture_layout,
            inputs_layout,
            linear,
            quad,
            down,
            gauss,
            variable,
            composite,
            composite_add,
            runtime_layout,
            runtime_vs,
            composite_module,
            standard_layout,
        }
    }

    // the last copy of a frame into the window, using the fast passthrough fragment entry
    pub fn present_pipeline(&self, gpu: &Gpu, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
        pipeline(gpu, &self.standard_layout, Stages { vs_module: &self.composite_module, vs: "vs", fs_module: &self.composite_module, fs: "fs_present" }, format, None, &[])
    }

    pub fn runtime_pipeline(&self, gpu: &Gpu, fragment: &wgpu::ShaderModule, blend: Option<wgpu::BlendState>) -> wgpu::RenderPipeline {
        pipeline(gpu, &self.runtime_layout, Stages { vs_module: &self.runtime_vs, vs: "vs", fs_module: fragment, fs: "main" }, LAYER_FORMAT, blend, &[])
    }
}

fn wgsl(gpu: &Gpu, label: &str, source: &str) -> wgpu::ShaderModule {
    gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(source.into()) })
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

// the two shaders of a pipeline and where each starts
struct Stages<'s> {
    vs_module: &'s wgpu::ShaderModule,
    vs: &'s str,
    fs_module: &'s wgpu::ShaderModule,
    fs: &'s str,
}

fn pipeline(gpu: &Gpu, layout: &wgpu::PipelineLayout, stages: Stages<'_>, format: wgpu::TextureFormat, blend: Option<wgpu::BlendState>, buffers: &[Option<wgpu::VertexBufferLayout>]) -> wgpu::RenderPipeline {
    let Stages { vs_module, vs, fs_module, fs } = stages;
    gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(fs),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: vs_module,
            entry_point: Some(vs),
            compilation_options: Default::default(),
            buffers,
        },
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: fs_module,
            entry_point: Some(fs),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    })
}
