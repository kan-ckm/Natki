// turns a recorded scene into gpu passes (layers, blurs, glass), then runs them all from one command buffer

use super::agsl::{BUILTIN_BYTES, MAX_INPUTS};
use super::arena::Arena;
use super::blur::{self, MAX_PAIRS};
use super::geom::Rect;
use super::glass;
use super::keep::{layer_key, Adopt, Keeper};
use super::pipelines::Pipelines;
use super::pool::{tex_bytes, texture_bind, Pool};
use super::progressive::BandPlan;
use super::runtime::{RuntimeShader, ShaderEffect};
use super::scene::{Backdrop, BackdropBlur, Cmd, Edge, Layer, Mask, QuadTex, Scene, ShaderFill};
use super::schedule::{schedule, PassInfo};
use super::text::TextSystem;
use super::{Gpu, LAYER_FORMAT};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

const NO_CLIP: Rect = Rect::new(-1.0e6, -1.0e6, 2.0e6, 2.0e6);


#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ImageId(u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Tex {
    Root,
    Pool(usize),
    Kept(usize),
    Image(ImageId),
    GlyphMask,
    GlyphColor,
    Blank,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fx {
    Down,
    Gauss,
    Variable,
    Composite,
    CompositeAdd,
}

enum Draw {
    Quads { view: u32, tex: Tex, range: Range<u32> },
    Fx { pipe: Fx, params: u32, src: Tex },
    Runtime { shader: Rc<RuntimeShader>, params: u32, inputs: [Tex; MAX_INPUTS], paint: bool },
}

struct Pass {
    target: Tex,
    clear: Option<wgpu::Color>,
    draws: Range<usize>,
}

// a picture inside a texture and the scene rect it stands for
#[derive(Clone, Copy, Debug)]
struct Img {
    tex: Tex,
    size: [f32; 2],
    area: [f32; 4],
    scene: Rect,
    owned: bool,
}

impl Img {
    fn width(&self) -> f32 {
        self.area[2] - self.area[0]
    }

    fn height(&self) -> f32 {
        self.area[3] - self.area[1]
    }

    // scene pixels per texture pixel
    fn k(&self) -> f32 {
        self.scene.w / self.width().max(1.0)
    }
}

// somewhere being drawn into, the frame itself or a layer's own texture
#[derive(Clone, Copy)]
struct Surface {
    tex: Tex,
    origin: [f32; 2],
    size: [f32; 2],
    area: Rect,
    view: u32,
}

// a layer still being drawn into, without a surface when nothing of it needs drawing
struct OpenLayer {
    surface: Option<Surface>,
    layer: usize,
    key: Option<u64>,
}

// how a finished picture goes back onto its parent
struct Look {
    clip: Rect,
    radii: [f32; 4],
    opacity: f32,
    saturation: f32,
    brightness: f32,
    refract: f32,
    refract_scale: f32,
    mask: Option<Mask>,
    tint: Option<[f32; 4]>,
    gain: f32,
    add: bool,
    dither: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self { clip: NO_CLIP, radii: [0.0; 4], opacity: 1.0, saturation: 1.0, brightness: 1.0, refract: 0.0, refract_scale: 1.0, mask: None, tint: None, gain: 1.0, add: false, dither: false }
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ViewParams {
    origin: [f32; 2],
    size: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BlurParams {
    dst: [f32; 4],
    target_size: [f32; 4],
    src: [f32; 4],
    map: [f32; 4],
    tex: [f32; 4],
    misc: [f32; 4],
    kernel: [[f32; 4]; MAX_PAIRS / 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct VariableParams {
    dst: [f32; 4],
    target_size: [f32; 4],
    src: [f32; 4],
    tex: [f32; 4],
    band: [f32; 4],
    blur: [f32; 4],
    misc: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CompositeParams {
    dst: [f32; 4],
    view: [f32; 4],
    src: [f32; 4],
    tex: [f32; 4],
    clip: [f32; 4],
    radii: [f32; 4],
    tint: [f32; 4],
    mask: [f32; 4],
    mask_alpha: [f32; 4],
    // saturation, brightness, write linear light (srgb surfaces), dither
    adjust: [f32; 4],
    // optical bevel displacement, chromatic split factor, specular lip strength, pixel scale
    lens: [f32; 4],
}

struct OwnedTex {
    view: wgpu::TextureView,
    bind: wgpu::BindGroup,
    width: u32,
    height: u32,
    texture: wgpu::Texture,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RenderStats {
    pub passes: usize,
    pub render_passes: usize,
    pub draws: usize,
    pub quads: usize,
    pub layers: usize,
    pub backdrops: usize,
    pub fills: usize,
    pub pool_items: usize,
    pub kept: usize,
    pub plan_us: u64,
    pub encode_us: u64,
    pub submit_us: u64,
}

pub struct Renderer {
    pipes: Pipelines,
    pool: Pool,
    keeper: Keeper,
    arena: Arena,
    quad_buffer: Option<wgpu::Buffer>,
    images: Vec<Option<OwnedTex>>,
    shaders: HashMap<u64, Rc<RuntimeShader>>,
    runtime_binds: HashMap<usize, (u64, wgpu::BindGroup)>,
    input_binds: HashMap<[Tex; MAX_INPUTS], wgpu::BindGroup>,
    input_binds_gen: u64,
    root: Option<OwnedTex>,
    root_spare: Option<OwnedTex>,
    glyph_mask: OwnedTex,
    glyph_color: OwnedTex,
    blank: OwnedTex,
    present: Option<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
    passes: Vec<Pass>,
    draws: Vec<Draw>,
    split_passes: bool,
    pub last_stats: RenderStats,
    pub blur_quality: blur::BlurQuality,
}

// a blur that grows towards one edge
struct ProgressiveBlur {
    scale: f32,
    radius: f32,
    toward: Edge,
    ramp: f32,
}

impl Renderer {
    pub fn new(gpu: &Gpu, text: &TextSystem) -> Self {
        let pipes = Pipelines::new(gpu);
        let glyph_mask = owned_texture(gpu, &pipes, text.mask_size(), text.mask_size(), wgpu::TextureFormat::R8Unorm, wgpu::TextureUsages::COPY_DST);
        // color emoji atlas starts as a 1x1 placeholder and expands only if a color glyph is actually drawn
        let glyph_color = owned_texture(gpu, &pipes, 1, 1, LAYER_FORMAT, wgpu::TextureUsages::COPY_DST);
        let blank = owned_texture(gpu, &pipes, 1, 1, LAYER_FORMAT, wgpu::TextureUsages::COPY_DST);
        let info = gpu.adapter.get_info();
        // only amd metal drivers leak uncommitted passes, apple silicon shares ram and bloats when every pass submits alone
        let split_passes = info.backend == wgpu::Backend::Metal
            && (info.vendor == 0x1002 || info.name.contains("AMD") || info.name.contains("Radeon"));
        Self {
            arena: Arena::new(gpu),
            pipes,
            pool: Pool::default(),
            keeper: Keeper::default(),
            quad_buffer: None,
            images: Vec::new(),
            shaders: HashMap::new(),
            runtime_binds: HashMap::new(),
            input_binds: HashMap::new(),
            input_binds_gen: 0,
            root: None,
            root_spare: None,
            glyph_mask,
            glyph_color,
            blank,
            present: None,
            passes: Vec::new(),
            draws: Vec::new(),
            split_passes,
            last_stats: RenderStats::default(),
            blur_quality: blur::BlurQuality::default(),
        }
    }

    // premultiplied rgba8 pixels already prepared off-thread, uploaded straight with no main-thread copy
    pub fn upload_image_premul(&mut self, gpu: &Gpu, width: u32, height: u32, premul_rgba: &[u8]) -> ImageId {
        let tex = owned_texture(gpu, &self.pipes, width, height, LAYER_FORMAT, wgpu::TextureUsages::COPY_DST);
        write_pixels(gpu, &tex.texture, PixelRect { x: 0, y: 0, w: width, h: height }, 4, premul_rgba);
        let slot = self.images.iter().position(Option::is_none).unwrap_or_else(|| {
            self.images.push(None);
            self.images.len() - 1
        });
        self.images[slot] = Some(tex);
        ImageId(slot as u32)
    }

    pub fn remove_image(&mut self, id: ImageId) {
        if let Some(slot) = self.images.get_mut(id.0 as usize) {
            if let Some(old) = slot.take() {
                old.texture.destroy();
            }
            while self.images.last().is_some_and(Option::is_none) {
                self.images.pop();
            }
            self.input_binds.clear();
        }
    }

    pub fn has_idle_pool(&self) -> bool {
        self.pool.has_items() || !self.keeper.items.is_empty()
    }

    // polls non-blocking and on metal submits an empty encoder so wgpu-hal's fence maintenance drops finished MTLCommandBuffers
    pub fn retire_metal_idle(&self, gpu: &Gpu) {
        retire_metal_work(gpu, false);
    }

    // sweeps expired offscreen textures even while no frames are drawing so idle windows give back vram
    pub fn sweep_idle(&mut self, gpu: &Gpu) -> bool {
        if self.keeper.idle(std::time::Instant::now()) {
            self.keeper.release(&mut self.pool);
        }
        let freed = self.pool.sweep_idle();
        if freed {
            self.input_binds.clear();
            self.input_binds_gen = self.pool.generation;
            retire_metal_work(gpu, false);
        }
        freed
    }

    // releases transient blur and layer textures while unfocused without dropping the main window frame
    pub fn clear_pool(&mut self, gpu: &Gpu) {
        self.keeper.release(&mut self.pool);
        self.pool.clear();
        self.input_binds.clear();
        self.input_binds_gen = self.pool.generation;
        retire_metal_work(gpu, true);
    }

    // drops the cached spare root target when the second window closes so its VRAM is returned right away
    pub fn drop_spare_root(&mut self) {
        if let Some(old) = self.root_spare.take() {
            old.texture.destroy();
        }
        self.input_binds.retain(|k, _| !k.contains(&Tex::Root));
    }

    // frees offscreen targets, glyph atlases and staging buffers while hidden so metal, dx12 and vulkan return ram right away
    // call alongside text.trim_background() so the glyph cache resets to match the shrunk placeholder atlases
    pub fn trim_background(&mut self, gpu: &Gpu) {
        self.keeper.release(&mut self.pool);
        self.pool.clear();
        if let Some(old) = self.root.take() {
            old.texture.destroy();
        }
        if let Some(old) = self.root_spare.take() {
            old.texture.destroy();
        }
        if let Some(old) = self.quad_buffer.take() {
            old.destroy();
        }
        if self.glyph_mask.width > 1 {
            let tiny = owned_texture(gpu, &self.pipes, 1, 1, wgpu::TextureFormat::R8Unorm, wgpu::TextureUsages::COPY_DST);
            let old = std::mem::replace(&mut self.glyph_mask, tiny);
            old.texture.destroy();
        }
        if self.glyph_color.width > 1 {
            let tiny = owned_texture(gpu, &self.pipes, 1, 1, LAYER_FORMAT, wgpu::TextureUsages::COPY_DST);
            let old = std::mem::replace(&mut self.glyph_color, tiny);
            old.texture.destroy();
        }
        self.arena.trim_background();
        self.input_binds.clear();
        self.input_binds.shrink_to_fit();
        self.input_binds_gen = self.pool.generation;
        self.runtime_binds.clear();
        self.runtime_binds.shrink_to_fit();
        self.passes.clear();
        self.passes.shrink_to_fit();
        self.draws.clear();
        self.draws.shrink_to_fit();
        while self.images.last().is_some_and(Option::is_none) {
            self.images.pop();
        }
        self.images.shrink_to_fit();
        retire_metal_work(gpu, true);
    }

    // updates an existing premultiplied rgba image in place (used by animated cover frames so zero textures are reallocated)
    pub fn update_image_premul(&mut self, gpu: &Gpu, id: ImageId, width: u32, height: u32, pixels: &[u8]) -> bool {
        let Some(Some(tex)) = self.images.get(id.0 as usize) else { return false };
        if tex.width != width || tex.height != height {
            return false;
        }
        write_pixels(gpu, &tex.texture, PixelRect { x: 0, y: 0, w: width, h: height }, 4, pixels);
        true
    }

    // compiles an agsl shader once, and asking again with the same source hands back the same one
    pub fn shader(&mut self, gpu: &Gpu, source: &str) -> Result<Rc<RuntimeShader>, String> {
        let mut h = DefaultHasher::new();
        source.hash(&mut h);
        let key = h.finish();
        if let Some(s) = self.shaders.get(&key) {
            return Ok(s.clone());
        }
        let shader = Rc::new(RuntimeShader::compile(gpu, &self.pipes, self.shaders.len(), source)?);
        self.shaders.insert(key, shader.clone());
        Ok(shader)
    }

    // draws the scene into the frame picture, then into the window when one is given
    pub fn render(
        &mut self,
        gpu: &Gpu,
        scene: &mut Scene,
        text: &mut TextSystem,
        width: u32,
        height: u32,
        present: Option<(&wgpu::TextureView, wgpu::TextureFormat, wgpu::SurfaceColorSpace)>,
    ) {
        // drain metal autoreleased command encoders every frame on macos so driver resource managers never accumulate
        with_metal_pool(|| self.render_inner(gpu, scene, text, width, height, present));
    }

    fn render_inner(
        &mut self,
        gpu: &Gpu,
        scene: &mut Scene,
        text: &mut TextSystem,
        width: u32,
        height: u32,
        present: Option<(&wgpu::TextureView, wgpu::TextureFormat, wgpu::SurfaceColorSpace)>,
    ) {
        scene.finish();
        let t0 = std::time::Instant::now();
        self.ensure_root(gpu, width.max(1), height.max(1));
        self.flush_glyphs(gpu, text);
        self.upload_quads(gpu, scene);
        self.plan(gpu, scene);
        let transparent = scene.background.a < 0.999;
        let present_params = present.map(|(_, format, color_space)| self.push_present(format, color_space, transparent));
        self.arena.upload(gpu, &self.pipes.params_layout);
        self.prepare_runtime_binds(gpu);
        let t1 = std::time::Instant::now();

        let (render_passes, encode_us, submit_us) = if self.split_passes {
            let (count, enc_us, sub_us) = self.encode_and_submit_split(gpu);
            let mut sub_us = sub_us;
            let mut enc_us = enc_us;
            if let (Some((view, format, _)), Some(params)) = (present, present_params) {
                if self.present.as_ref().is_none_or(|(f, _)| *f != format) {
                    self.present = Some((format, self.pipes.present_pipeline(gpu, format)));
                }
                let te = std::time::Instant::now();
                let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("present") });
                self.encode_present(gpu, &mut encoder, view, format, params, transparent);
                let ts = std::time::Instant::now();
                gpu.queue.submit([encoder.finish()]);
                enc_us += (ts - te).as_micros() as u64;
                sub_us += ts.elapsed().as_micros() as u64;
            }
            (count, enc_us, sub_us)
        } else {
            let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
            let render_passes = self.encode(gpu, &mut encoder);
            if let (Some((view, format, _)), Some(params)) = (present, present_params) {
                self.encode_present(gpu, &mut encoder, view, format, params, transparent);
            }
            let t2 = std::time::Instant::now();
            gpu.queue.submit([encoder.finish()]);
            let t3 = std::time::Instant::now();
            (render_passes, (t2 - t1).as_micros() as u64, (t3 - t2).as_micros() as u64)
        };
        self.last_stats = RenderStats {
            passes: self.passes.len(),
            render_passes,
            draws: self.draws.len(),
            quads: scene.quads.len(),
            layers: scene.layers.len(),
            backdrops: scene.backdrops.len(),
            fills: scene.fills.len(),
            pool_items: self.pool.items.len(),
            kept: self.keeper.items.len(),
            plan_us: (t1 - t0).as_micros() as u64,
            encode_us,
            submit_us,
        };
        self.keeper.end_frame(&mut self.pool);
        self.pool.end_frame();
        if self.input_binds_gen != self.pool.generation {
            self.input_binds.clear();
            self.input_binds_gen = self.pool.generation;
        }
        text.end_frame();
    }

    // puts the last rendered frame on the window again for the cost of one copy, false when there is none of that size to show
    pub fn present_again(
        &mut self,
        gpu: &Gpu,
        scene: &Scene,
        (width, height): (u32, u32),
        (view, format, color_space): (&wgpu::TextureView, wgpu::TextureFormat, wgpu::SurfaceColorSpace),
    ) -> bool {
        if self.root.as_ref().is_none_or(|r| r.width != width || r.height != height) {
            return false;
        }
        with_metal_pool(|| {
            let transparent = scene.background.a < 0.999;
            self.arena.reset();
            let params = self.push_present(format, color_space, transparent);
            self.arena.upload(gpu, &self.pipes.params_layout);
            let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("present again") });
            self.encode_present(gpu, &mut encoder, view, format, params, transparent);
            gpu.queue.submit([encoder.finish()]);
        });
        true
    }

    // the last rendered frame as straight rgba8, for snapshots
    pub fn read_pixels(&self, gpu: &Gpu) -> Option<(u32, u32, Vec<u8>)> {
        let root = self.root.as_ref()?;
        let row = (root.width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (row * root.height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("readback") });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &root.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(root.height) },
            },
            wgpu::Extent3d { width: root.width, height: root.height, depth_or_array_layers: 1 },
        );
        gpu.queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        gpu.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let data = slice.get_mapped_range().ok()?;
        let mut out = Vec::with_capacity((root.width * root.height * 4) as usize);
        for y in 0..root.height {
            let start = (y * row) as usize;
            for p in data[start..start + (root.width * 4) as usize].chunks(4) {
                let a = p[3] as f32 / 255.0;
                let un = |c: u8| if a > 0.0 { ((c as f32 / a).round()).min(255.0) as u8 } else { 0 };
                out.extend_from_slice(&[un(p[0]), un(p[1]), un(p[2]), p[3]]);
            }
        }
        drop(data);
        buffer.unmap();
        buffer.destroy();
        Some((root.width, root.height, out))
    }

    fn ensure_root(&mut self, gpu: &Gpu, width: u32, height: u32) {
        if self.root.as_ref().is_some_and(|r| r.width == width && r.height == height) {
            return;
        }
        if self.root_spare.as_ref().is_some_and(|r| r.width == width && r.height == height) {
            std::mem::swap(&mut self.root, &mut self.root_spare);
            self.input_binds.retain(|k, _| !k.contains(&Tex::Root));
            return;
        }
        if let Some(old) = self.root_spare.take() {
            old.texture.destroy();
        }
        self.root_spare = self.root.take();
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        self.root = Some(owned_texture(gpu, &self.pipes, width, height, LAYER_FORMAT, usage));
        self.input_binds.clear();
    }

    fn flush_glyphs(&mut self, gpu: &Gpu, text: &mut TextSystem) {
        let need_mask_upload = text.uploads.iter().any(|u| !u.color);
        let need_color_upload = text.uploads.iter().any(|u| u.color);
        if std::mem::take(&mut text.clear_mask) {
            if need_mask_upload {
                let fresh = owned_texture(gpu, &self.pipes, text.mask_size(), text.mask_size(), wgpu::TextureFormat::R8Unorm, wgpu::TextureUsages::COPY_DST);
                let old = std::mem::replace(&mut self.glyph_mask, fresh);
                old.texture.destroy();
            } else if self.glyph_mask.width > 1 {
                let tiny = owned_texture(gpu, &self.pipes, 1, 1, wgpu::TextureFormat::R8Unorm, wgpu::TextureUsages::COPY_DST);
                let old = std::mem::replace(&mut self.glyph_mask, tiny);
                old.texture.destroy();
            }
        } else if need_mask_upload && self.glyph_mask.width != text.mask_size() {
            let fresh = owned_texture(gpu, &self.pipes, text.mask_size(), text.mask_size(), wgpu::TextureFormat::R8Unorm, wgpu::TextureUsages::COPY_DST);
            let old = std::mem::replace(&mut self.glyph_mask, fresh);
            old.texture.destroy();
        }
        if std::mem::take(&mut text.clear_color) {
            if need_color_upload {
                let fresh = owned_texture(gpu, &self.pipes, text.color_size(), text.color_size(), LAYER_FORMAT, wgpu::TextureUsages::COPY_DST);
                let old = std::mem::replace(&mut self.glyph_color, fresh);
                old.texture.destroy();
            } else if self.glyph_color.width > 1 {
                let tiny = owned_texture(gpu, &self.pipes, 1, 1, LAYER_FORMAT, wgpu::TextureUsages::COPY_DST);
                let old = std::mem::replace(&mut self.glyph_color, tiny);
                old.texture.destroy();
            }
        } else if need_color_upload && self.glyph_color.width != text.color_size() {
            let fresh = owned_texture(gpu, &self.pipes, text.color_size(), text.color_size(), LAYER_FORMAT, wgpu::TextureUsages::COPY_DST);
            let old = std::mem::replace(&mut self.glyph_color, fresh);
            old.texture.destroy();
        }
        for u in text.uploads.drain(..) {
            let (tex, bpp) = if u.color { (&self.glyph_color.texture, 4) } else { (&self.glyph_mask.texture, 1) };
            write_pixels(gpu, tex, PixelRect { x: u.x, y: u.y, w: u.w, h: u.h }, bpp, &u.data);
        }
    }

    fn upload_quads(&mut self, gpu: &Gpu, scene: &Scene) {
        let bytes: &[u8] = bytemuck::cast_slice(&scene.quads);
        if bytes.is_empty() {
            return;
        }
        if self.quad_buffer.as_ref().is_none_or(|b| b.size() < bytes.len() as u64) {
            if let Some(old) = self.quad_buffer.take() {
                old.destroy();
            }
            self.quad_buffer = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("quads"),
                size: (bytes.len() as u64).next_power_of_two().max(64 * 1024),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if let Some(b) = &self.quad_buffer {
            gpu.queue.write_buffer(b, 0, bytes);
        }
    }

    // planning

    fn plan(&mut self, gpu: &Gpu, scene: &Scene) {
        self.passes.clear();
        self.draws.clear();
        self.arena.reset();
        let (w, h) = self.root.as_ref().map(|r| (r.width as f32, r.height as f32)).unwrap_or((1.0, 1.0));
        let view = self.arena.push(&ViewParams { origin: [0.0, 0.0], size: [w, h] });
        let root = Surface { tex: Tex::Root, origin: [0.0, 0.0], size: [w, h], area: Rect::new(0.0, 0.0, w, h), view };
        let bg = scene.background.premul();
        let clear = wgpu::Color { r: bg[0] as f64, g: bg[1] as f64, b: bg[2] as f64, a: bg[3] as f64 };
        self.passes.push(Pass { target: Tex::Root, clear: Some(clear), draws: 0..0 });

        let scale = scene.scale;
        let mut stack: Vec<OpenLayer> = Vec::new();
        // blurs waiting for the rest of the glass that shares them
        let mut shared: Vec<(Img, Vec<usize>)> = Vec::new();
        for (at, cmd) in scene.cmds.iter().enumerate() {
            let active = match stack.last() {
                Some(open) => open.surface,
                None => Some(root),
            };
            match cmd {
                Cmd::Quads { start, end, tex } => {
                    if let Some(top) = active {
                        self.draw(top.tex, Draw::Quads { view: top.view, tex: quad_tex(*tex), range: *start..*end });
                    }
                }
                Cmd::PushLayer(i) => {
                    let layer = &scene.layers[*i];
                    let area = active.and_then(|top| layer_area(layer, &top, scale));
                    let key = area.and_then(|area| layer_key(scene, at, layer, area, self.blur_quality as u64));
                    if let (Some(top), Some(kept)) = (active, key.and_then(|k| self.keeper.find(k))) {
                        let k = &self.keeper.items[kept];
                        let img = Img { tex: Tex::Kept(kept), size: [k.tex.width as f32, k.tex.height as f32], area: k.area, scene: k.scene, owned: false };
                        self.lay_layer(layer, &img, &top, scale);
                        stack.push(OpenLayer { surface: None, layer: *i, key: None });
                        continue;
                    }
                    let surface = area.map(|area| self.open_layer(gpu, area));
                    stack.push(OpenLayer { surface, layer: *i, key });
                }
                Cmd::PopLayer => {
                    if let Some(OpenLayer { surface: Some(surface), layer, key }) = stack.pop() {
                        let parent = stack.last().and_then(|open| open.surface).unwrap_or(root);
                        let layer = &scene.layers[layer];
                        let img = self.close_layer(gpu, layer, surface, scale);
                        self.lay_layer(layer, &img, &parent, scale);
                        self.keep_or_release(key, &img);
                    }
                }
                Cmd::Backdrop(i) => {
                    if let Some(top) = active {
                        self.glass(gpu, scene, (at, *i), &top, &mut shared);
                    }
                }
                Cmd::ShaderFill(i) => {
                    if let Some(top) = active {
                        self.paint(gpu, &scene.fills[*i], scale, &top);
                    }
                }
            }
        }
    }

    fn draw(&mut self, target: Tex, draw: Draw) {
        let index = self.draws.len();
        self.draws.push(draw);
        if let Some(last) = self.passes.last_mut() {
            if last.target == target && last.draws.end == index {
                last.draws.end = index + 1;
                return;
            }
        }
        self.passes.push(Pass { target, clear: None, draws: index..index + 1 });
    }

    // a fresh pool texture, cleared, ready to draw into
    fn begin(&mut self, gpu: &Gpu, w: f32, h: f32) -> (Tex, [f32; 2]) {
        let i = self.pool.acquire(gpu, &self.pipes.texture_layout, &self.pipes.linear, w.ceil() as u32, h.ceil() as u32);
        let t = &self.pool.items[i];
        let size = [t.width as f32, t.height as f32];
        self.passes.push(Pass { target: Tex::Pool(i), clear: Some(wgpu::Color::TRANSPARENT), draws: self.draws.len()..self.draws.len() });
        (Tex::Pool(i), size)
    }

    fn release(&mut self, img: &Img) {
        if let (true, Tex::Pool(i)) = (img.owned, img.tex) {
            self.pool.release(i);
        }
    }

    // a blur seen on the frames before is held for the next ones, its texture stays busy so nothing else draws into it
    fn keep_or_release(&mut self, key: Option<u64>, img: &Img) {
        if let (Some(key), true, Tex::Pool(i)) = (key, img.owned, img.tex) {
            if self.keeper.worth_keeping(key, tex_bytes(&self.pool.items[i])) {
                self.keeper.adopting.push(Adopt { key, pool_index: i, area: img.area, scene: img.scene });
                return;
            }
        }
        self.release(img);
    }

    fn open_layer(&mut self, gpu: &Gpu, area: Rect) -> Surface {
        let (tex, size) = self.begin(gpu, area.w, area.h);
        let view = self.arena.push(&ViewParams { origin: [area.x, area.y], size });
        Surface { tex, origin: [area.x, area.y], size, area, view }
    }

    // the layer's effects run over what was drawn into it
    fn close_layer(&mut self, gpu: &Gpu, layer: &Layer, surface: Surface, scale: f32) -> Img {
        let mut img = Img { tex: surface.tex, size: surface.size, area: [0.0, 0.0, surface.area.w, surface.area.h], scene: surface.area, owned: true };
        let bounds = layer.bounds.scaled(scale);
        if let Some(effect) = &layer.shader {
            img = self.run_effect(gpu, img, effect, (bounds.x, bounds.y));
        }
        if layer.blur > 0.5 {
            img = self.blur(gpu, img, layer.blur * scale);
        }
        img
    }

    fn lay_layer(&mut self, layer: &Layer, img: &Img, parent: &Surface, scale: f32) {
        let bounds = layer.bounds.scaled(scale);
        let pivot = (bounds.x + bounds.w * 0.5, bounds.y + bounds.h * 0.5);
        let (s, t) = (layer.scale, (layer.translate.0 * scale, layer.translate.1 * scale));
        let place = |r: Rect| Rect::new((r.x - pivot.0) * s + pivot.0 + t.0, (r.y - pivot.1) * s + pivot.1 + t.1, r.w * s, r.h * s);
        let rounded = layer.radii.iter().any(|r| *r > 0.0);
        let clip = if rounded { place(bounds) } else { NO_CLIP };
        let radii = if rounded { layer.radii.map(|r| r * scale * s) } else { [0.0; 4] };
        let mask = layer.mask.map(|m| scale_mask(m, scale));

        let look = Look {
            clip,
            radii,
            opacity: layer.opacity,
            saturation: layer.saturation,
            brightness: layer.brightness,
            mask,
            ..Look::default()
        };
        self.composite(parent, img, place(img.scene), &look);
    }

    // glass, blurred once for a whole row of buttons when they sit close enough
    fn glass(&mut self, gpu: &Gpu, scene: &Scene, (at, index): (usize, usize), surface: &Surface, shared: &mut Vec<(Img, Vec<usize>)>) {
        let (b, scale) = (&scene.backdrops[index], scene.scale);
        if let Some(n) = shared.iter().position(|(_, users)| users.contains(&index)) {
            let img = shared[n].0;
            self.lay_glass(b, &img, surface, scale);
            shared[n].1.retain(|i| *i != index);
            if shared[n].1.is_empty() {
                self.release(&img);
                shared.swap_remove(n);
            }
            return;
        }
        match (b.blur, b.opacity > 0.001) {
            (BackdropBlur::Gaussian(radius), true) => {
                if let Some((patch, users)) = glass::sharing(scene, at, surface.area) {
                    let img = self.glass_blur(gpu, surface_img(surface, patch), radius * scale);
                    self.lay_glass(b, &img, surface, scale);
                    shared.push((img, users));
                    return;
                }
            }
            (_, false) => return,
            _ => {}
        }
        self.backdrop(gpu, b, surface, scale);
    }

    // even with no blur it's copied, so the surface is never read while it's being drawn into
    fn glass_blur(&mut self, gpu: &Gpu, src: Img, r: f32) -> Img {
        if r > 0.5 { self.blur(gpu, src, r) } else { self.downsample(gpu, src, 1) }
    }

    fn lay_glass(&mut self, b: &Backdrop, img: &Img, surface: &Surface, scale: f32) {
        let look = Look {
            clip: b.rect.scaled(scale).intersect(&edges_rect(b.clip)),
            radii: b.radii.map(|r| r * scale),
            opacity: b.opacity,
            saturation: b.saturation,
            brightness: b.brightness,
            refract: b.refract,
            refract_scale: scale,
            mask: b.mask.map(|m| scale_mask(m, scale)),
            dither: true,
            ..Look::default()
        };
        self.composite(surface, img, img.scene, &look);
    }

    fn backdrop(&mut self, gpu: &Gpu, b: &Backdrop, surface: &Surface, scale: f32) {
        match b.blur {
            BackdropBlur::Gaussian(radius) => {
                let Some(area) = glass::source_area(b, surface.area, scale) else { return };
                let shape = b.rect.scaled(scale);
                let mut img = self.glass_blur(gpu, surface_img(surface, area), radius * scale);
                if let Some(effect) = &b.shader {
                    img = self.run_effect(gpu, img, effect, (shape.x, shape.y));
                }
                self.lay_glass(b, &img, surface, scale);
                self.release(&img);
            }
            BackdropBlur::Progressive { radius, toward, ramp } => self.progressive(gpu, b, surface, ProgressiveBlur { scale, radius: radius * scale, toward, ramp }),
        }
    }

    fn progressive(&mut self, gpu: &Gpu, b: &Backdrop, surface: &Surface, blur: ProgressiveBlur) {
        let ProgressiveBlur { scale, radius, toward, ramp } = blur;
        let shape = b.rect.scaled(scale).snapped_out();
        let across = toward == Edge::Right;
        let length = if across { shape.w } else { shape.h };
        if length <= 0.0 || shape.is_empty() {
            return;
        }
        // rounded the way the blur cache rounds, at the coarsest resolution the blur reaches
        let coarsest = self.blur_quality.finer(blur::glass_downscale(radius, false)) as f32;
        let max_radius = if radius > 0.5 { blur::quantize(radius / coarsest) * coarsest } else { 0.0 };
        let plan = BandPlan::new(length, max_radius, ramp, false, self.blur_quality);
        let mask = b.mask.map(|m| scale_mask(m, scale));
        let along = |a: f32, z: f32| {
            if across {
                Rect::from_edges(shape.x + a, shape.y, shape.x + z, shape.bottom())
            } else {
                Rect::from_edges(shape.x, shape.y + a, shape.right(), shape.y + z)
            }
        };

        // every band reads the untouched picture first, and k=1 skips a needless copy by running its horizontal pass straight off the surface
        let mut captures: [Option<(Rect, Img, bool)>; super::progressive::MAX_BANDS] = [None; super::progressive::MAX_BANDS];
        for (band, slot) in plan.bands[..plan.count].iter().zip(captures.iter_mut()) {
            let from = band.capture_start.round();
            let to = band.capture_end;
            let capture = along(from, to).intersect(&surface.area).snapped_out();
            if capture.is_empty() {
                continue;
            }
            let src = surface_img(surface, capture);
            if band.k == 1 && band.pre_sigma <= 0.0 {
                let band_origin = [capture.x - shape.x, capture.y - shape.y];
                let shape_of = [max_radius, 1.0, across as u8 as f32, ramp.clamp(0.01, 1.0)];
                let img = self.variable_pass(gpu, src, [1.0, 0.0], [band_origin[0], band_origin[1], shape.w, shape.h], shape_of, 0.0);
                *slot = Some((capture, img, true));
            } else {
                *slot = Some((capture, self.downsample(gpu, src, band.k), false));
            }
        }

        for (band, slot) in plan.bands[..plan.count].iter().zip(captures) {
            let Some((capture, mut img, did_horiz)) = slot else { continue };
            let k = band.k as f32;
            let shown_from = band.start;
            let shown_to = band.end;
            if band.pre_sigma > 0.0 {
                let kernel = blur::gaussian(band.pre_sigma);
                img = self.gauss_pass(gpu, img, &kernel, [1.0, 0.0]);
                img = self.gauss_pass(gpu, img, &kernel, [0.0, 1.0]);
            }
            let band_origin = [(capture.x - shape.x) / k, (capture.y - shape.y) / k];
            let full = [shape.w / k, shape.h / k];
            let shape_of = [max_radius / k, 1.0, across as u8 as f32, ramp.clamp(0.01, 1.0)];
            if !did_horiz {
                img = self.variable_pass(gpu, img, [1.0, 0.0], [band_origin[0], band_origin[1], full[0], full[1]], shape_of, band.pre_sigma);
            }
            img = self.variable_pass(gpu, img, [0.0, 1.0], [band_origin[0], band_origin[1], full[0], full[1]], shape_of, band.pre_sigma);
            let look = Look {
                clip: along(shown_from, shown_to).intersect(&edges_rect(b.clip)),
                opacity: b.opacity,
                saturation: b.saturation,
                brightness: b.brightness,
                mask,
                dither: true,
                ..Look::default()
            };
            self.composite(surface, &img, img.scene, &look);
            self.release(&img);
        }
    }

    // a full gaussian, shrink to the right resolution then across and down
    fn blur(&mut self, gpu: &Gpu, src: Img, radius: f32) -> Img {
        let sigma = blur::sigma_for(radius);
        let extra = ((blur::downscale_for(radius, self.blur_quality) as f32 / src.k()).round().max(1.0) as u32).next_power_of_two();
        let mut img = src;
        let mut downsampled = false;
        let first = extra.min(8);
        if first > 1 {
            img = self.downsample(gpu, img, first);
            downsampled = true;
        }
        let mut left = extra / first;
        while left > 1 {
            let f = left.min(8);
            img = self.downsample(gpu, img, f);
            left /= f;
        }
        let ks = blur::kernel_sigma(sigma, img.k(), downsampled);
        if ks < 0.3 {
            return img;
        }
        let kernel = blur::gaussian(ks);
        img = self.gauss_pass(gpu, img, &kernel, [1.0, 0.0]);
        self.gauss_pass(gpu, img, &kernel, [0.0, 1.0])
    }

    fn downsample(&mut self, gpu: &Gpu, img: Img, factor: u32) -> Img {
        let f = factor.max(1) as f32;
        let (w, h) = ((img.width() / f).ceil().max(1.0), (img.height() / f).ceil().max(1.0));
        let (tex, size) = self.begin(gpu, w, h);
        let params = BlurParams {
            dst: [0.0, 0.0, w, h],
            target_size: [size[0], size[1], 0.0, 0.0],
            src: img.area,
            map: [f, f, img.area[0], img.area[1]],
            tex: [img.size[0], img.size[1], 0.0, 0.0],
            misc: [0.0; 4],
            kernel: [[0.0; 4]; MAX_PAIRS / 2],
        };
        let params = self.arena.push(&params);
        self.draw(tex, Draw::Fx { pipe: Fx::Down, params, src: img.tex });
        self.release(&img);
        let scene = Rect::new(img.scene.x, img.scene.y, img.scene.w * (w * f) / img.width().max(1.0), img.scene.h * (h * f) / img.height().max(1.0));
        Img { tex, size, area: [0.0, 0.0, w, h], scene, owned: true }
    }

    fn gauss_pass(&mut self, gpu: &Gpu, img: Img, kernel: &blur::Kernel, dir: [f32; 2]) -> Img {
        let (w, h) = (img.width(), img.height());
        let (tex, size) = self.begin(gpu, w, h);
        let mut packed = [[0.0f32; 4]; MAX_PAIRS / 2];
        for (i, pair) in kernel.pairs[..kernel.count].iter().enumerate() {
            packed[i / 2][(i % 2) * 2] = pair[0];
            packed[i / 2][(i % 2) * 2 + 1] = pair[1];
        }
        let params = BlurParams {
            dst: [0.0, 0.0, w, h],
            target_size: [size[0], size[1], 0.0, 0.0],
            src: img.area,
            map: [1.0, 1.0, img.area[0], img.area[1]],
            tex: [img.size[0], img.size[1], dir[0], dir[1]],
            misc: [kernel.count as f32, kernel.center, 0.0, 0.0],
            kernel: packed,
        };
        let params = self.arena.push(&params);
        self.draw(tex, Draw::Fx { pipe: Fx::Gauss, params, src: img.tex });
        self.release(&img);
        Img { tex, size, area: [0.0, 0.0, w, h], scene: img.scene, owned: true }
    }

    fn variable_pass(&mut self, gpu: &Gpu, img: Img, dir: [f32; 2], band: [f32; 4], shape: [f32; 4], pre_sigma: f32) -> Img {
        let (w, h) = (img.width(), img.height());
        let (tex, size) = self.begin(gpu, w, h);
        let params = VariableParams {
            dst: [0.0, 0.0, w, h],
            target_size: [size[0], size[1], 0.0, 0.0],
            src: img.area,
            tex: [img.size[0], img.size[1], dir[0], dir[1]],
            band,
            blur: shape,
            misc: [pre_sigma, 0.0, 0.0, 0.0],
        };
        let params = self.arena.push(&params);
        self.draw(tex, Draw::Fx { pipe: Fx::Variable, params, src: img.tex });
        self.release(&img);
        Img { tex, size, area: [0.0, 0.0, w, h], scene: img.scene, owned: true }
    }

    // runs an agsl effect over a picture, the shader's pixel (0, 0) is at origin in scene pixels like the layer's own top left
    fn run_effect(&mut self, gpu: &Gpu, img: Img, effect: &ShaderEffect, origin: (f32, f32)) -> Img {
        let (w, h) = (img.width(), img.height());
        let k = img.k();
        let (tex, size) = self.begin(gpu, w, h);
        let local = (img.scene.x - origin.0, img.scene.y - origin.1);
        let content = effect.shader.inputs.iter().position(|n| n == "content").unwrap_or(0);
        let mut inputs = [Tex::Blank; MAX_INPUTS];
        let mut builtins = Builtins::new([0.0, 0.0, w, h], size, [local.0, local.1, k, 0.0]);
        for i in 0..effect.shader.inputs.len() {
            if i == content {
                inputs[i] = img.tex;
                builtins.input(i, [1.0 / k, 1.0 / k, img.area[0] - local.0 / k, img.area[1] - local.1 / k], [img.size[0], img.size[1], img.area[2], img.area[3]], true);
            } else {
                inputs[i] = self.bind_image(effect, i, &mut builtins, (w * k, h * k));
            }
        }
        let params = self.push_runtime(effect, &builtins);
        self.draw(tex, Draw::Runtime { shader: effect.shader.clone(), params, inputs, paint: false });
        self.release(&img);
        Img { tex, size, area: [0.0, 0.0, w, h], scene: img.scene, owned: true }
    }

    // an agsl shader used as paint over rect (scene pixels), straight onto the surface or smaller and scaled up
    fn paint(&mut self, gpu: &Gpu, fill: &ShaderFill, scale: f32, surface: &Surface) {
        let (rect, effect, resolution) = (fill.rect.scaled(scale), &fill.effect, fill.resolution);
        let clip = edges_rect(fill.clip);
        // a fill straight onto the surface can't be clipped or faded, so one that needs either goes through a texture first
        let plain = fill.opacity >= 0.999 && (fill.clip_radius <= 0.0 && clip.intersect(&rect) == rect);
        if resolution >= 0.999 && plain {
            let dst = [rect.x - surface.origin[0], rect.y - surface.origin[1], rect.w, rect.h];
            let (params, inputs) = self.runtime_params(effect, Builtins::new(dst, surface.size, [0.0, 0.0, 1.0, 0.0]), (rect.w, rect.h));
            self.draw(surface.tex, Draw::Runtime { shader: effect.shader.clone(), params, inputs, paint: true });
            return;
        }
        let (w, h) = ((rect.w * resolution).ceil().max(1.0), (rect.h * resolution).ceil().max(1.0));
        let (tex, size) = self.begin(gpu, w, h);
        // the shader still sees full-size pixel coordinates, it just runs once per bigger pixel
        let (params, inputs) = self.runtime_params(effect, Builtins::new([0.0, 0.0, w, h], size, [0.0, 0.0, rect.w / w, 0.0]), (rect.w, rect.h));
        self.draw(tex, Draw::Runtime { shader: effect.shader.clone(), params, inputs, paint: false });
        let img = Img { tex, size, area: [0.0, 0.0, w, h], scene: rect, owned: true };
        let look = Look { clip, radii: [fill.clip_radius; 4], opacity: fill.opacity, ..Look::default() };
        self.composite(surface, &img, rect, &look);
        self.release(&img);
    }

    // extent is how far the shader's own pixels run, which a stretched image is spread over
    fn runtime_params(&mut self, effect: &ShaderEffect, mut builtins: Builtins, extent: (f32, f32)) -> (u32, [Tex; MAX_INPUTS]) {
        let mut inputs = [Tex::Blank; MAX_INPUTS];
        for (i, input) in inputs.iter_mut().enumerate().take(effect.shader.inputs.len()) {
            *input = self.bind_image(effect, i, &mut builtins, extent);
        }
        (self.push_runtime(effect, &builtins), inputs)
    }

    // an image input reads in its own pixels, or stretched over the whole shader when asked, held at its edges either way
    fn bind_image(&self, effect: &ShaderEffect, i: usize, builtins: &mut Builtins, extent: (f32, f32)) -> Tex {
        let Some(id) = effect.images[i] else { return Tex::Blank };
        let Some(image) = self.images.get(id.0 as usize).and_then(Option::as_ref) else { return Tex::Blank };
        let (w, h) = (image.width as f32, image.height as f32);
        let scale = if effect.stretched[i] { [w / extent.0.max(1.0), h / extent.1.max(1.0)] } else { [1.0, 1.0] };
        builtins.input(i, [scale[0], scale[1], 0.0, 0.0], [w, h, w, h], false);
        Tex::Image(id)
    }

    fn push_runtime(&mut self, effect: &ShaderEffect, builtins: &Builtins) -> u32 {
        let mut data = effect.data.clone();
        data[..BUILTIN_BYTES].copy_from_slice(bytemuck::cast_slice(&builtins.0));
        self.arena.push_bytes(&data)
    }

    fn composite(&mut self, target: &Surface, img: &Img, dst: Rect, look: &Look) {
        let (mask, mask_alpha) = match look.mask {
            Some(m) => ([m.from.0, m.from.1, m.to.0, m.to.1], [m.alpha_from, m.alpha_to, 1.0, m.eased as u8 as f32]),
            None => ([0.0; 4], [1.0, 1.0, 0.0, 0.0]),
        };
        let params = CompositeParams {
            dst: dst.xywh(),
            view: [target.origin[0], target.origin[1], target.size[0], target.size[1]],
            src: img.area,
            tex: [img.size[0], img.size[1], look.opacity, if look.tint.is_some() { look.gain.max(0.001) } else { 0.0 }],
            clip: look.clip.edges(),
            radii: look.radii,
            tint: look.tint.unwrap_or([0.0; 4]),
            mask,
            mask_alpha,
            adjust: [look.saturation, look.brightness, 0.0, look.dither as u8 as f32],
            lens: if look.refract > 0.0 {
                [4.5 * look.refract * look.refract_scale, 0.22 * look.refract, 0.32 * look.refract, look.refract_scale]
            } else {
                [0.0; 4]
            },
        };
        let params = self.arena.push(&params);
        let pipe = if look.add { Fx::CompositeAdd } else { Fx::Composite };
        self.draw(target.tex, Draw::Fx { pipe, params, src: img.tex });
    }

    fn push_present(&mut self, format: wgpu::TextureFormat, color_space: wgpu::SurfaceColorSpace, transparent: bool) -> u32 {
        let (w, h) = self.root.as_ref().map(|r| (r.width as f32, r.height as f32)).unwrap_or((1.0, 1.0));
        let params = CompositeParams {
            dst: [0.0, 0.0, w, h],
            view: [0.0, 0.0, w, h],
            src: [0.0, 0.0, w, h],
            tex: [w, h, 1.0, 0.0],
            clip: NO_CLIP.edges(),
            radii: [0.0; 4],
            tint: [0.0; 4],
            mask: [0.0; 4],
            mask_alpha: [1.0, 1.0, 0.0, 0.0],
            // convert to linear only when the surface applies srgb encoding or expects linear scrgb; preserve alpha for transparent windows
            adjust: [1.0, 1.0, present_needs_linear(format, color_space) as u8 as f32, transparent as u8 as f32],
            lens: [0.0; 4],
        };
        self.arena.push(&params)
    }

    // encoding

    fn prepare_runtime_binds(&mut self, gpu: &Gpu) {
        if self.input_binds_gen != self.pool.generation {
            self.input_binds.clear();
            self.input_binds_gen = self.pool.generation;
        }
        let Some(buffer) = &self.arena.buffer else { return };
        let mut missing_inputs: Vec<[Tex; MAX_INPUTS]> = Vec::new();
        for draw in &self.draws {
            if let Draw::Runtime { shader, inputs, .. } = draw {
                let fresh = self.runtime_binds.get(&shader.id).is_some_and(|(g, _)| *g == self.arena.generation);
                if !fresh {
                    let bind = self.arena.window(gpu, &self.pipes.params_layout, buffer, shader.block_size as u64);
                    self.runtime_binds.insert(shader.id, (self.arena.generation, bind));
                }
                if !self.input_binds.contains_key(inputs) {
                    missing_inputs.push(*inputs);
                }
            }
        }
        for inputs in missing_inputs {
            if !self.input_binds.contains_key(&inputs) {
                let bind = self.inputs_bind(gpu, &inputs);
                self.input_binds.insert(inputs, bind);
            }
        }
    }

    fn encode(&self, _gpu: &Gpu, encoder: &mut wgpu::CommandEncoder) -> usize {
        let Some(params_bind) = &self.arena.bind else { return 0 };
        let groups = self.order();
        let group_count = groups.len();
        for group in &groups {
            self.encode_group(encoder, params_bind, group);
        }
        group_count
    }

    // submits each metal render pass right after encoding so uncommitted command buffers never pile up in the driver
    fn encode_and_submit_split(&self, gpu: &Gpu) -> (usize, u64, u64) {
        let Some(params_bind) = &self.arena.bind else { return (0, 0, 0) };
        let groups = self.order();
        let group_count = groups.len();
        let (mut enc_us, mut sub_us) = (0u64, 0u64);
        for group in &groups {
            with_metal_pool(|| {
                let te = std::time::Instant::now();
                let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
                self.encode_group(&mut encoder, params_bind, group);
                let ts = std::time::Instant::now();
                gpu.queue.submit([encoder.finish()]);
                enc_us += (ts - te).as_micros() as u64;
                sub_us += ts.elapsed().as_micros() as u64;
            });
        }
        (group_count, enc_us, sub_us)
    }

    fn encode_group(&self, encoder: &mut wgpu::CommandEncoder, params_bind: &wgpu::BindGroup, group: &[usize]) {
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum ActivePipe {
            Quad,
            Fx(Fx),
            Runtime(usize, bool),
        }

        let pass = &self.passes[group[0]];
        let load = match pass.clear {
            Some(c) => wgpu::LoadOp::Clear(c),
            None => wgpu::LoadOp::Load,
        };
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: self.view_of(pass.target),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let mut active_pipe: Option<ActivePipe> = None;
        let mut vb_bound = false;
        for index in group.iter().flat_map(|&p| self.passes[p].draws.clone()) {
            match &self.draws[index] {
                Draw::Quads { view, tex, range } => {
                    let Some(quads) = &self.quad_buffer else { continue };
                    if active_pipe != Some(ActivePipe::Quad) {
                        rp.set_pipeline(&self.pipes.quad);
                        active_pipe = Some(ActivePipe::Quad);
                    }
                    if !vb_bound {
                        rp.set_vertex_buffer(0, quads.slice(..));
                        vb_bound = true;
                    }
                    rp.set_bind_group(0, params_bind, &[*view]);
                    rp.set_bind_group(1, self.bind_of(*tex), &[]);
                    rp.draw(0..4, range.clone());
                }
                Draw::Fx { pipe, params, src } => {
                    if active_pipe != Some(ActivePipe::Fx(*pipe)) {
                        let pipeline = match pipe {
                            Fx::Down => &self.pipes.down,
                            Fx::Gauss => &self.pipes.gauss,
                            Fx::Variable => &self.pipes.variable,
                            Fx::Composite => &self.pipes.composite,
                            Fx::CompositeAdd => &self.pipes.composite_add,
                        };
                        rp.set_pipeline(pipeline);
                        active_pipe = Some(ActivePipe::Fx(*pipe));
                    }
                    rp.set_bind_group(0, params_bind, &[*params]);
                    rp.set_bind_group(1, self.bind_of(*src), &[]);
                    rp.draw(0..4, 0..1);
                }
                Draw::Runtime { shader, params, inputs, paint } => {
                    let (Some((_, bind)), Some(inputs_bind)) = (self.runtime_binds.get(&shader.id), self.input_binds.get(inputs)) else { continue };
                    if active_pipe != Some(ActivePipe::Runtime(shader.id, *paint)) {
                        rp.set_pipeline(if *paint { &shader.paint } else { &shader.effect });
                        active_pipe = Some(ActivePipe::Runtime(shader.id, *paint));
                    }
                    rp.set_bind_group(0, bind, &[*params]);
                    rp.set_bind_group(1, inputs_bind, &[]);
                    rp.draw(0..4, 0..1);
                }
            }
        }
    }

    // what each pass draws into and reads, handed to the scheduler so independent work can move and frame passes can merge
    fn order(&self) -> Vec<Vec<usize>> {
        let info: Vec<PassInfo<Tex>> = self
            .passes
            .iter()
            .map(|p| {
                let mut reads = Vec::new();
                for d in &self.draws[p.draws.clone()] {
                    match d {
                        Draw::Quads { tex, .. } => reads.push(*tex),
                        Draw::Fx { src, .. } => reads.push(*src),
                        Draw::Runtime { inputs, .. } => reads.extend_from_slice(inputs),
                    }
                }
                reads.retain(|t| matches!(t, Tex::Root | Tex::Pool(_)));
                PassInfo { target: p.target, clears: p.clear.is_some(), reads }
            })
            .collect();
        schedule(&info, |t| t == Tex::Root)
    }

    fn encode_present(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        params: u32,
        transparent: bool,
    ) {
        if self.present.as_ref().is_none_or(|(f, _)| *f != format) {
            self.present = Some((format, self.pipes.present_pipeline(gpu, format)));
        }
        let (Some((_, pipeline)), Some(params_bind), Some(root)) = (&self.present, &self.arena.bind, &self.root) else { return };
        let clear = if transparent { wgpu::Color::TRANSPARENT } else { wgpu::Color::BLACK };
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("present"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        rp.set_pipeline(pipeline);
        rp.set_bind_group(0, params_bind, &[params]);
        rp.set_bind_group(1, &root.bind, &[]);
        rp.draw(0..4, 0..1);
    }

    fn inputs_bind(&self, gpu: &Gpu, inputs: &[Tex; MAX_INPUTS]) -> wgpu::BindGroup {
        let mut entries = vec![wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Sampler(&self.pipes.linear) }];
        for (i, t) in inputs.iter().enumerate() {
            entries.push(wgpu::BindGroupEntry { binding: i as u32 + 1, resource: wgpu::BindingResource::TextureView(self.view_of(*t)) });
        }
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("agsl inputs"), layout: &self.pipes.inputs_layout, entries: &entries })
    }

    fn owned_of(&self, t: Tex) -> &OwnedTex {
        match t {
            Tex::Root => self.root.as_ref().unwrap_or(&self.blank),
            Tex::Image(id) => self.images.get(id.0 as usize).and_then(Option::as_ref).unwrap_or(&self.blank),
            Tex::GlyphMask => &self.glyph_mask,
            Tex::GlyphColor => &self.glyph_color,
            Tex::Blank | Tex::Pool(_) | Tex::Kept(_) => &self.blank,
        }
    }

    fn view_of(&self, t: Tex) -> &wgpu::TextureView {
        match t {
            Tex::Pool(i) => &self.pool.items[i].view,
            Tex::Kept(i) => &self.keeper.items[i].tex.view,
            _ => &self.owned_of(t).view,
        }
    }

    fn bind_of(&self, t: Tex) -> &wgpu::BindGroup {
        match t {
            Tex::Pool(i) => &self.pool.items[i].bind,
            Tex::Kept(i) => &self.keeper.items[i].tex.bind,
            _ => &self.owned_of(t).bind,
        }
    }
}

// the first bytes of every agsl uniform block, the rect, the target, the coordinate mapping, then each input's mapping, size and edge mode
struct Builtins([[f32; 4]; 3 + 3 * MAX_INPUTS]);

impl Builtins {
    fn new(dst: [f32; 4], target: [f32; 2], local: [f32; 4]) -> Self {
        let mut b = [[0.0; 4]; 3 + 3 * MAX_INPUTS];
        b[0] = dst;
        b[1] = [target[0], target[1], 0.0, 0.0];
        b[2] = local;
        for i in 0..MAX_INPUTS {
            b[3 + i] = [1.0, 1.0, 0.0, 0.0];
            b[3 + MAX_INPUTS + i] = [1.0, 1.0, 1.0, 1.0];
        }
        Self(b)
    }

    // decal reads clear past the picture's edge like a layer's content, otherwise the edge pixels carry on
    fn input(&mut self, i: usize, map: [f32; 4], size: [f32; 4], decal: bool) {
        self.0[3 + i] = map;
        self.0[3 + MAX_INPUTS + i] = size;
        self.0[3 + 2 * MAX_INPUTS + i] = [decal as u8 as f32, 0.0, 0.0, 0.0];
    }
}

// a clip the way the scene keeps it, edges in physical pixels, back as a rect
fn edges_rect(e: [f32; 4]) -> Rect {
    Rect::from_edges(e[0], e[1], e[2], e[3])
}

fn quad_tex(t: QuadTex) -> Tex {
    match t {
        QuadTex::None => Tex::Blank,
        QuadTex::Image(id) => Tex::Image(id),
        QuadTex::GlyphMask => Tex::GlyphMask,
        QuadTex::GlyphColor => Tex::GlyphColor,
    }
}

// a part of a surface (in scene pixels) as a picture that can be read, but never released, since the surface owns it
fn surface_img(surface: &Surface, area: Rect) -> Img {
    let (ox, oy) = (surface.origin[0], surface.origin[1]);
    Img { tex: surface.tex, size: surface.size, area: [area.x - ox, area.y - oy, area.right() - ox, area.bottom() - oy], scene: area, owned: false }
}

// how far a layer's effects reach past its bounds, so its texture has room for the blur to fade out
fn layer_reach(layer: &Layer, scale: f32) -> f32 {
    blur::reach(layer.blur * scale) + 1.0
}

// the part of a layer worth drawing, what its parent and clip let through plus the blur's reach
fn layer_area(layer: &Layer, parent: &Surface, scale: f32) -> Option<Rect> {
    let reach = layer_reach(layer, scale);
    let visible = parent.area.intersect(&edges_rect(layer.clip)).outset(reach);
    let area = layer.bounds.scaled(scale).outset(reach).intersect(&visible).snapped_out();
    (!area.is_empty()).then_some(area)
}

fn scale_mask(m: Mask, scale: f32) -> Mask {
    Mask { from: (m.from.0 * scale, m.from.1 * scale), to: (m.to.0 * scale, m.to.1 * scale), ..m }
}

fn owned_texture(gpu: &Gpu, pipes: &Pipelines, width: u32, height: u32, format: wgpu::TextureFormat, extra: wgpu::TextureUsages) -> OwnedTex {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | extra,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bind = texture_bind(gpu, &pipes.texture_layout, &pipes.linear, &view);
    OwnedTex { view, bind, width, height, texture }
}

#[cfg(target_os = "macos")]
fn with_metal_pool<R>(f: impl FnOnce() -> R) -> R {
    objc2::rc::autoreleasepool(|_| f())
}

#[cfg(not(target_os = "macos"))]
fn with_metal_pool<R>(f: impl FnOnce() -> R) -> R {
    f()
}

// wgpu-hal's metal backend retains every submitted MTLCommandBuffer (and every texture it touched) until queue.submit()
// runs signal_fence.maintain(); submitting an empty encoder after polling frees destroyed textures back to unified ram immediately
fn retire_metal_work(gpu: &Gpu, wait: bool) {
    with_metal_pool(|| {
        let mode = if wait { wgpu::PollType::wait_indefinitely() } else { wgpu::PollType::Poll };
        let _ = gpu.device.poll(mode.clone());
        #[cfg(target_os = "macos")]
        {
            let enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("retire") });
            gpu.queue.submit([enc.finish()]);
            let _ = gpu.device.poll(mode);
        }
    });
}

// the part of a texture to write
struct PixelRect {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

fn write_pixels(gpu: &Gpu, texture: &wgpu::Texture, at: PixelRect, bpp: u32, data: &[u8]) {
    let PixelRect { x, y, w, h } = at;
    gpu.queue.write_texture(
        wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d { x, y, z: 0 }, aspect: wgpu::TextureAspect::All },
        data,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * bpp), rows_per_image: Some(h) },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
}

// srgb views and linear scrgb surfaces both expect linear light from our already srgb root texture
pub(crate) fn present_needs_linear(format: wgpu::TextureFormat, color_space: wgpu::SurfaceColorSpace) -> bool {
    format.is_srgb()
        || color_space == wgpu::SurfaceColorSpace::ExtendedSrgbLinear
        || (color_space == wgpu::SurfaceColorSpace::Auto && format == wgpu::TextureFormat::Rgba16Float)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::{Color, GlyphLook, GpuPrefs, TextStyle, Weight};

    #[test]
    fn atlas_reset_does_not_bleed_into_scaled_glyphs() {
        let Ok(gpu) = Gpu::open_headless(&GpuPrefs::default()) else {
            return;
        };
        let render_lyrics = |renderer: &mut Renderer, text: &mut TextSystem, scene: &mut Scene| -> Vec<u8> {
            let shader = renderer.shader(&gpu, include_str!("../shaders/lyrics_bloom.agsl")).unwrap();
            let (w, h, scale) = (640.0, 220.0, 2.0);
            let style = TextStyle::new(48.0, Weight::Bold, Color::WHITE).line_height(1.24).wrap(540.0);
            let rect = Rect::new(40.0, 30.0, 540.0, 140.0);
            let row_scale = 1.06;
            scene.begin(w, h, scale);
            scene.background = Color::rgba(13.0 / 255.0, 13.0 / 255.0, 13.0 / 255.0, 1.0);
            scene.push_transform(row_scale, (rect.x, rect.y + rect.h * 0.5), (0.0, 0.0));
            let pad = (style.size * 0.28).ceil();
            let bounds = rect.outset(pad);
            let eff_scale = scale * row_scale;
            let effect = shader
                .effect()
                .float2("layerSize", bounds.w * eff_scale, bounds.h * eff_scale)
                .float("rest", 0.45)
                .float("bloomR", 2.6 * (style.size / 32.0).clamp(0.85, 1.35))
                .float("highQuality", 1.0)
                .float("flowDir", 1.0)
                .float("allLit", 1.0);
            scene.push_layer(Layer::new(bounds).shader(effect));
            scene.text_glyphs(text, "Maybe we're better off alone", rect.x, rect.y, &style, |_| GlyphLook::plain(Color::WHITE));
            scene.pop_layer();
            scene.pop_transform();
            renderer.render(&gpu, scene, text, (w * scale) as u32, (h * scale) as u32, None);
            renderer.read_pixels(&gpu).unwrap().2
        };

        let mut fresh_text = TextSystem::new();
        let mut fresh_renderer = Renderer::new(&gpu, &fresh_text);
        let mut fresh_scene = Scene::new();
        let fresh_px = render_lyrics(&mut fresh_renderer, &mut fresh_text, &mut fresh_scene);

        let mut reused_text = TextSystem::new();
        let mut reused_renderer = Renderer::new(&gpu, &reused_text);
        let mut reused_scene = Scene::new();
        reused_scene.begin(640.0, 220.0, 2.0);
        let st1 = TextStyle::new(48.0, Weight::Bold, Color::WHITE).wrap(540.0);
        reused_scene.text(&mut reused_text, "MMMMMMMMMMMMM HHHHHHHHHHH BBBBBBBBBBB IIIIIIIIII WWWWWWWWW", 10.0, 10.0, &st1);
        let st2 = TextStyle::new(24.0, Weight::Bold, Color::WHITE).wrap(540.0);
        reused_scene.text(&mut reused_text, "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789abcdefghijklmnopqrstuvwxyz", 10.0, 80.0, &st2);
        reused_renderer.render(&gpu, &mut reused_scene, &mut reused_text, 1280, 440, None);
        reused_renderer.trim_background(&gpu);
        reused_text.trim_background();
        assert_eq!((reused_renderer.glyph_mask.width, reused_renderer.glyph_color.width), (1, 1));

        let reused_px = render_lyrics(&mut reused_renderer, &mut reused_text, &mut reused_scene);
        assert_eq!(reused_renderer.glyph_mask.width, reused_text.mask_size());
        assert_eq!(reused_renderer.glyph_color.width, 1);
        assert_eq!(fresh_px, reused_px, "stale glyph atlas pixels leaked after reset");
    }

    fn far_lyrics(renderer: &mut Renderer, text: &mut TextSystem, gpu: &Gpu, words: &str, opacity: f32) -> Vec<u8> {
        let mut scene = Scene::new();
        scene.begin(480.0, 200.0, 1.0);
        scene.background = Color::rgba(0.1, 0.1, 0.2, 1.0);
        scene.push_layer(Layer::new(Rect::new(20.0, 20.0, 440.0, 80.0)).blur(4.0).opacity(opacity));
        scene.text(text, words, 30.0, 30.0, &TextStyle::new(32.0, Weight::Bold, Color::WHITE));
        scene.pop_layer();
        renderer.render(gpu, &mut scene, text, 480, 200, None);
        renderer.read_pixels(gpu).unwrap().2
    }

    #[test]
    fn a_blur_that_did_not_change_is_not_drawn_again() {
        let Ok(gpu) = Gpu::open_headless(&GpuPrefs::default()) else {
            return;
        };
        let mut text = TextSystem::new();
        let mut r = Renderer::new(&gpu, &text);
        let first = far_lyrics(&mut r, &mut text, &gpu, "the same line", 0.6);
        let full = r.last_stats.passes;
        assert_eq!(far_lyrics(&mut r, &mut text, &gpu, "the same line", 0.6), first);
        assert_eq!(far_lyrics(&mut r, &mut text, &gpu, "the same line", 0.6), first);
        assert!(r.last_stats.passes < full, "{} passes, {full} without the kept blur", r.last_stats.passes);
        assert_eq!(r.keeper.items.len(), 1);

        // fading reuses the blur, other words never do
        let mut fresh = Renderer::new(&gpu, &text);
        let mut fresh_text = TextSystem::new();
        assert_eq!(far_lyrics(&mut r, &mut text, &gpu, "the same line", 0.3), far_lyrics(&mut fresh, &mut fresh_text, &gpu, "the same line", 0.3));
        assert!(r.last_stats.passes < full);
        assert_eq!(far_lyrics(&mut r, &mut text, &gpu, "another line", 0.6), far_lyrics(&mut fresh, &mut fresh_text, &gpu, "another line", 0.6));
        assert_eq!(r.last_stats.passes, full);

        // nothing is held once the window goes quiet or its line is gone
        for _ in 0..4 {
            far_lyrics(&mut r, &mut text, &gpu, "another line", 0.6);
        }
        assert_eq!(r.keeper.items.len(), 1);
        r.trim_background(&gpu);
        assert!(r.keeper.items.is_empty() && !r.has_idle_pool());
    }

    #[test]
    fn glass_that_shares_a_blur_looks_like_it_does_alone() {
        let Ok(gpu) = Gpu::open_headless(&GpuPrefs::default()) else {
            return;
        };
        let mut text = TextSystem::new();
        let mut r = Renderer::new(&gpu, &text);
        let faces = [24.0, 70.0, 116.0].map(|x| Rect::new(x, 24.0, 36.0, 36.0));
        let mut draw = |shown: &[Rect]| {
            let mut scene = Scene::new();
            scene.begin(256.0, 128.0, 1.0);
            scene.background = Color::BLACK;
            // loud stripes and blocks, far harsher than any cover behind the real buttons
            for i in 0..16 {
                let c = [Color::rgba(0.95, 0.2, 0.1, 1.0), Color::rgba(0.1, 0.8, 0.9, 1.0), Color::rgba(0.95, 0.9, 0.2, 1.0)][i % 3];
                scene.fill(Rect::new(i as f32 * 17.0, (i % 4) as f32 * 9.0, 17.0, 90.0), 0.0, c);
            }
            for face in shown {
                scene.backdrop(Backdrop::blur(*face, 28.0));
                scene.fill(*face, 18.0, Color::WHITE.with_alpha(0.08));
            }
            r.render(&gpu, &mut scene, &mut text, 256, 128, None);
            (r.read_pixels(&gpu).unwrap().2, r.last_stats.passes)
        };
        let (row, passes) = draw(&faces);
        let mut apart = 0;
        for face in faces {
            let (alone, n) = draw(&[face]);
            apart += n;
            for y in face.y as usize..face.bottom() as usize {
                for x in face.x as usize..face.right() as usize {
                    let at = (y * 256 + x) * 4;
                    for c in 0..3 {
                        let off = row[at + c].abs_diff(alone[at + c]);
                        assert!(off <= 4, "off by {off} at {x},{y}");
                    }
                }
            }
        }
        assert!(passes * 2 < apart, "{passes} passes together, {apart} apart");
    }
}
