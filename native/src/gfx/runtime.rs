// agsl shaders compiled once and shared like android's RuntimeShader, with uniforms set by name and used as paint or as a layer effect

use super::agsl::{self, BUILTIN_BYTES, MAX_INPUTS};
use super::pipelines::Pipelines;
use super::renderer::ImageId;
use super::Gpu;
use std::borrow::Cow;
use std::collections::HashMap;
use std::rc::Rc;
use wgpu::naga;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scalar {
    Float,
    Int,
    Uint,
}

// where one uniform lives in the block, element size in components, how many elements and how far apart
#[derive(Clone, Copy, Debug)]
struct Slot {
    offset: u32,
    scalar: Scalar,
    components: u32,
    count: u32,
    stride: u32,
}

pub struct RuntimeShader {
    pub(crate) id: usize,
    pub(crate) effect: wgpu::RenderPipeline,
    pub(crate) paint: wgpu::RenderPipeline,
    pub(crate) block_size: u32,
    pub(crate) inputs: Vec<String>,
    uniforms: HashMap<String, Slot>,
}

impl RuntimeShader {
    pub(crate) fn compile(gpu: &Gpu, pipes: &Pipelines, id: usize, source: &str) -> Result<Self, String> {
        let t = agsl::transpile(source)?;
        let module = naga::front::glsl::Frontend::default()
            .parse(&naga::front::glsl::Options::from(naga::ShaderStage::Fragment), &t.glsl)
            .map_err(|e| format!("This shader doesn't compile:\n{}", e.emit_to_string(&t.glsl)))?;
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .map_err(|e| format!("This shader doesn't compile:\n{}", e.emit_to_string(&t.glsl)))?;
        let (uniforms, block_size) = reflect(&module)?;

        let fragment = gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("agsl"),
            source: wgpu::ShaderSource::Naga(Cow::Owned(module)),
        });
        let effect = pipes.runtime_pipeline(gpu, &fragment, None);
        let paint = pipes.runtime_pipeline(gpu, &fragment, Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING));
        Ok(Self { id, effect, paint, block_size, inputs: t.inputs, uniforms })
    }

    // a fresh set of uniform values for one use of this shader
    pub fn effect(self: &Rc<Self>) -> ShaderEffect {
        ShaderEffect { shader: self.clone(), data: vec![0; self.block_size as usize], images: [None; MAX_INPUTS], stretched: [false; MAX_INPUTS] }
    }
}

// a shader plus the values it runs with, and names it doesn't declare are skipped the way module shaders expect
#[derive(Clone)]
pub struct ShaderEffect {
    pub(crate) shader: Rc<RuntimeShader>,
    pub(crate) data: Vec<u8>,
    pub(crate) images: [Option<ImageId>; MAX_INPUTS],
    // inputs spread over the whole shader instead of read in their own pixels
    pub(crate) stretched: [bool; MAX_INPUTS],
}

impl ShaderEffect {
    pub fn float(self, name: &str, v: f32) -> Self {
        self.floats(name, &[v])
    }

    pub fn float2(self, name: &str, x: f32, y: f32) -> Self {
        self.floats(name, &[x, y])
    }

    // fills a uniform or an array of them in order, a float4 list of 16 takes 64 numbers like setFloatUniform
    pub fn floats(mut self, name: &str, values: &[f32]) -> Self {
        let Some(slot) = self.shader.uniforms.get(name).copied() else { return self };
        let per = slot.components as usize;
        for (i, chunk) in values.chunks(per).take(slot.count as usize).enumerate() {
            let base = (slot.offset + i as u32 * slot.stride) as usize;
            for (j, v) in chunk.iter().enumerate() {
                let bytes = match slot.scalar {
                    Scalar::Float => v.to_le_bytes(),
                    Scalar::Int => (*v as i32).to_le_bytes(),
                    Scalar::Uint => (v.max(0.0) as u32).to_le_bytes(),
                };
                self.write(base + j * 4, &bytes);
            }
        }
        self
    }

    // binds a picture stretched over everything the shader covers, like a bitmap shader with a scaling local matrix on android
    pub fn image_stretched(mut self, name: &str, image: ImageId) -> Self {
        if let Some(i) = self.shader.inputs.iter().position(|n| n == name) {
            self.images[i] = Some(image);
            self.stretched[i] = true;
        }
        self
    }

    fn write(&mut self, at: usize, bytes: &[u8]) {
        if let Some(dst) = self.data.get_mut(at..at + bytes.len()) {
            dst.copy_from_slice(bytes);
        }
    }
}

// reads the uniform block naga laid out (std140), so names map to byte offsets without guessing at padding rules
fn reflect(module: &naga::Module) -> Result<(HashMap<String, Slot>, u32), String> {
    let block = module
        .global_variables
        .iter()
        .map(|(_, v)| v)
        .find(|v| v.space == naga::AddressSpace::Uniform && v.binding.as_ref().is_some_and(|b| b.group == 0 && b.binding == 0))
        .ok_or("The shader lost its uniform block on the way through.")?;
    let naga::TypeInner::Struct { members, span } = &module.types[block.ty].inner else {
        return Err("The shader's uniforms didn't come out as a block.".into());
    };
    let mut slots = HashMap::new();
    for m in members {
        let Some(name) = &m.name else { continue };
        if name.starts_with("_agsl_") {
            continue;
        }
        if let Some(slot) = slot_for(module, &module.types[m.ty].inner, m.offset) {
            slots.insert(name.clone(), slot);
        }
    }
    let size = (*span).max(BUILTIN_BYTES as u32).next_multiple_of(16);
    Ok((slots, size))
}

fn slot_for(module: &naga::Module, ty: &naga::TypeInner, offset: u32) -> Option<Slot> {
    let scalar_of = |s: &naga::Scalar| match s.kind {
        naga::ScalarKind::Float => Some(Scalar::Float),
        naga::ScalarKind::Sint => Some(Scalar::Int),
        naga::ScalarKind::Uint => Some(Scalar::Uint),
        _ => None,
    };
    match ty {
        naga::TypeInner::Scalar(s) => Some(Slot { offset, scalar: scalar_of(s)?, components: 1, count: 1, stride: 16 }),
        naga::TypeInner::Vector { size, scalar } => {
            Some(Slot { offset, scalar: scalar_of(scalar)?, components: *size as u32, count: 1, stride: 16 })
        }
        // std140 puts every matrix column on its own 16 bytes
        naga::TypeInner::Matrix { columns, rows, .. } => {
            Some(Slot { offset, scalar: Scalar::Float, components: *rows as u32, count: *columns as u32, stride: 16 })
        }
        naga::TypeInner::Array { base, size: naga::ArraySize::Constant(n), stride } => {
            let inner = slot_for(module, &module.types[*base].inner, offset)?;
            Some(Slot { count: n.get() * inner.count, stride: *stride / inner.count.max(1), ..inner })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // the phone's ambient backdrop, word for word, has to get through naga with its uniform block intact
    const AMBIENT: &str = include_str!("../shaders/ambient.agsl");

    #[test]
    fn android_ambient_shader_compiles_and_reflects() {
        let t = agsl::transpile(AMBIENT).unwrap();
        let module = naga::front::glsl::Frontend::default()
            .parse(&naga::front::glsl::Options::from(naga::ShaderStage::Fragment), &t.glsl)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&t.glsl)));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&t.glsl)));
        let (slots, size) = reflect(&module).unwrap();
        let grid = slots["grid"];
        assert_eq!((grid.components, grid.count, grid.stride), (4, 16, 16));
        assert_eq!(slots["resolution"].offset as usize, BUILTIN_BYTES);
        assert!(size as usize >= BUILTIN_BYTES + 16 + 16 * 16);
    }

    #[test]
    fn content_effects_compile() {
        let src = include_str!("../shaders/ripple.agsl");
        let t = agsl::transpile(src).unwrap();
        let module = naga::front::glsl::Frontend::default()
            .parse(&naga::front::glsl::Options::from(naga::ShaderStage::Fragment), &t.glsl)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&t.glsl)));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&t.glsl)));
    }
}
