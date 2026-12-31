// the drawing engine, a gpu canvas with layers, backdrop glass, blur, progressive blur and agsl shaders


mod agsl;
mod arena;
mod blur;
mod cards;
mod geom;
mod glass;
mod keep;
mod pipelines;
mod pool;
mod progressive;
mod renderer;
mod runtime;
mod scene;
mod schedule;
mod text;

pub use blur::BlurQuality;
pub use cards::Cards;
pub use geom::{Color, Rect};
pub use renderer::{ImageId, Renderer};
#[cfg(test)]
pub(crate) use renderer::present_needs_linear;
pub use runtime::{RuntimeShader};
pub use scene::{Backdrop, Edge, Fill, GlyphAt, GlyphLook, Layer, Mask, Scene};
pub use text::{Align, TextStyle, TextSystem, Weight};
pub(crate) use text::Laid;

#[cfg(test)]
pub(crate) fn agsl_check(source: &str) -> Result<(), String> {
    let t = agsl::transpile(source)?;
    let module = wgpu::naga::front::glsl::Frontend::default()
        .parse(&wgpu::naga::front::glsl::Options::from(wgpu::naga::ShaderStage::Fragment), &t.glsl)
        .map_err(|e| e.emit_to_string(&t.glsl))?;
    wgpu::naga::valid::Validator::new(wgpu::naga::valid::ValidationFlags::all(), wgpu::naga::valid::Capabilities::all())
        .validate(&module)
        .map_err(|e| e.emit_to_string(&t.glsl))?;
    Ok(())
}

use std::sync::Arc;

// every offscreen picture is 8 bit premultiplied rgba, blended in srgb the way css and android do rather than in linear light
pub(crate) const LAYER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub low_power: bool,
}

// optional gpu overrides read from launch flags or environment variables
#[derive(Clone, Copy, Debug, Default)]
pub struct GpuPrefs {
    pub backends: Option<wgpu::Backends>,
    pub software: bool,
    // the setting that asks for the built-in card, WGPU_POWER_PREF still wins over it
    pub low_power: bool,
}

impl GpuPrefs {
    pub fn from_args(args: &[String]) -> Self {
        let backends = args
            .iter()
            .position(|a| a == "--backend")
            .and_then(|i| args.get(i + 1))
            .map(|s| wgpu::Backends::from_comma_list(s))
            .filter(|b| !b.is_empty());
        let env_sw = std::env::var("NATKI_SOFTWARE")
            .ok()
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        let software = env_sw || args.iter().any(|a| a == "--software");
        Self { backends, software, low_power: false }
    }

    fn power(&self) -> Option<wgpu::PowerPreference> {
        wgpu::PowerPreference::from_env().or(self.low_power.then_some(wgpu::PowerPreference::LowPower))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GpuAttempt {
    backends: wgpu::Backends,
    power: wgpu::PowerPreference,
    fallback: bool,
}

// picks a safe backend order per platform, preferring dx12 on windows so buggy legacy intel vulkan drivers are never loaded
fn gpu_attempts(windows: bool, requested: Option<wgpu::Backends>, power: Option<wgpu::PowerPreference>, force_software: bool) -> Vec<GpuAttempt> {
    let pref = power.unwrap_or(wgpu::PowerPreference::HighPerformance);
    let alt = match pref {
        wgpu::PowerPreference::LowPower => wgpu::PowerPreference::HighPerformance,
        _ => wgpu::PowerPreference::LowPower,
    };
    if let Some(backends) = requested {
        if force_software {
            return vec![GpuAttempt { backends, power: wgpu::PowerPreference::None, fallback: true }];
        }
        return vec![
            GpuAttempt { backends, power: pref, fallback: false },
            GpuAttempt { backends, power: alt, fallback: false },
            GpuAttempt { backends, power: wgpu::PowerPreference::None, fallback: true },
        ];
    }
    if windows {
        if force_software {
            return vec![GpuAttempt { backends: wgpu::Backends::DX12, power: wgpu::PowerPreference::None, fallback: true }];
        }
        return vec![
            GpuAttempt { backends: wgpu::Backends::DX12, power: pref, fallback: false },
            GpuAttempt { backends: wgpu::Backends::DX12, power: alt, fallback: false },
            GpuAttempt { backends: wgpu::Backends::VULKAN, power: pref, fallback: false },
            GpuAttempt { backends: wgpu::Backends::DX12, power: wgpu::PowerPreference::None, fallback: true },
        ];
    }
    if force_software {
        return vec![
            GpuAttempt { backends: wgpu::Backends::PRIMARY, power: wgpu::PowerPreference::None, fallback: true },
            GpuAttempt { backends: wgpu::Backends::GL, power: wgpu::PowerPreference::None, fallback: true },
        ];
    }
    // opengl before software, so gpus without vulkan (intel hd 2000/3000 and similar) still draw instead of the cpu
    vec![
        GpuAttempt { backends: wgpu::Backends::PRIMARY, power: pref, fallback: false },
        GpuAttempt { backends: wgpu::Backends::PRIMARY, power: alt, fallback: false },
        GpuAttempt { backends: wgpu::Backends::GL, power: pref, fallback: false },
        GpuAttempt { backends: wgpu::Backends::PRIMARY, power: wgpu::PowerPreference::None, fallback: true },
        // no vulkan at all, not even one drawn by the cpu: opengl usually has its own
        GpuAttempt { backends: wgpu::Backends::GL, power: wgpu::PowerPreference::None, fallback: true },
    ]
}

// the gl backend needs the display connection up front or it refuses the surface. only the connection, never the window: the
// instance lives as long as the app, and a window it held on to would stay open after closing to the tray
fn instance_with_display(backends: wgpu::Backends, display: winit::event_loop::OwnedDisplayHandle) -> wgpu::Instance {
    configure_instance(wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(display)), backends)
}

fn instance_for(backends: wgpu::Backends) -> wgpu::Instance {
    configure_instance(wgpu::InstanceDescriptor::new_without_display_handle_from_env(), backends)
}

// builds one isolated backend instance and defaults dx12 to windows builtin fxc so stray dxcompiler dlls on path never break startup
fn configure_instance(mut desc: wgpu::InstanceDescriptor, backends: wgpu::Backends) -> wgpu::Instance {
    desc.backends = backends;
    desc.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::Fxc.with_env();
    wgpu::Instance::new(desc)
}

fn device_for(adapter: &wgpu::Adapter, on_error: Arc<dyn Fn(String) + Send + Sync>) -> Result<(wgpu::Device, wgpu::Queue), String> {
    // nothing here uses compute, so gl 3.3 and gles 3.0 cards without it get the webgl2 limits instead of failing
    let base_limits = if adapter.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::COMPUTE_SHADERS) {
        wgpu::Limits::downlevel_defaults()
    } else {
        wgpu::Limits::downlevel_webgl2_defaults()
    };
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("natki"),
        required_features: wgpu::Features::empty(),
        required_limits: base_limits.using_resolution(adapter.limits()),
        experimental_features: wgpu::ExperimentalFeatures::disabled(),
        memory_hints: wgpu::MemoryHints::MemoryUsage,
        trace: wgpu::Trace::Off,
    }))
    .map_err(|e| format!("Couldn't start the graphics card ({e})."))?;
    // a bad frame should log what went wrong, not take the whole app down
    device.on_uncaptured_error(Arc::new(move |e| on_error(format!("gpu error: {e}"))));
    Ok((device, queue))
}

impl Gpu {
    // opens a window surface and gpu together, falling through backends cleanly when a driver or virtual display adapter refuses
    pub fn open_window<W>(window: W, display: winit::event_loop::OwnedDisplayHandle, prefs: &GpuPrefs, log: Arc<dyn Fn(&str) + Send + Sync>) -> Result<(Self, wgpu::Surface<'static>), String>
    where
        W: Into<wgpu::SurfaceTarget<'static>> + Clone,
    {
        let requested = prefs.backends.or_else(|| wgpu::Backends::from_env().filter(|b| !b.is_empty()));
        let attempts = gpu_attempts(cfg!(target_os = "windows"), requested, prefs.power(), prefs.software);
        let mut last_err = String::from("No compatible graphics adapter found.");
        for attempt in attempts {
            let instance = instance_with_display(attempt.backends, display.clone());
            let surface = match instance.create_surface(window.clone()) {
                Ok(s) => s,
                Err(e) => {
                    last_err = format!("Couldn't draw into the window ({e}).");
                    log(&format!("gpu try {:?} (fallback={}) surface failed: {e}", attempt.backends, attempt.fallback));
                    continue;
                }
            };
            let adapter = match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: attempt.power,
                force_fallback_adapter: attempt.fallback,
                compatible_surface: Some(&surface),
                apply_limit_buckets: false,
            })) {
                Ok(a) => a,
                Err(e) => {
                    last_err = format!("Couldn't find a graphics card to draw with ({e}).");
                    log(&format!("gpu try {:?} (fallback={}) adapter failed: {e}", attempt.backends, attempt.fallback));
                    continue;
                }
            };
            if !attempt.fallback && adapter.get_info().device_type == wgpu::DeviceType::Cpu {
                last_err = String::from("Only a software renderer was found.");
                log(&format!("gpu try {:?} skipped software adapter {}", attempt.backends, adapter.get_info().name));
                continue;
            }
            if surface.get_capabilities(&adapter).formats.is_empty() {
                last_err = String::from("This graphics adapter has no supported window formats.");
                log(&format!("gpu try {:?} (fallback={}) had no surface formats", attempt.backends, attempt.fallback));
                continue;
            }
            let err_log = log.clone();
            match device_for(&adapter, Arc::new(move |msg| {
                eprintln!("{msg}");
                err_log(&msg);
            })) {
                Ok((device, queue)) => {
                    let info = adapter.get_info();
                    log(&format!("gpu ready: {} ({:?}, {:?}, fallback={})", info.name, info.device_type, info.backend, attempt.fallback));
                    return Ok((Self { instance, adapter, device, queue, low_power: prefs.low_power }, surface));
                }
                Err(e) => {
                    last_err = e.clone();
                    log(&format!("gpu try {:?} (fallback={}) device failed: {e}", attempt.backends, attempt.fallback));
                }
            }
        }
        Err(last_err)
    }

    // opens a gpu without a window for headless snapshots, benchmarks and audio checks
    pub fn open_headless(prefs: &GpuPrefs) -> Result<Self, String> {
        let requested = prefs.backends.or_else(|| wgpu::Backends::from_env().filter(|b| !b.is_empty()));
        let attempts = gpu_attempts(cfg!(target_os = "windows"), requested, prefs.power(), prefs.software);
        let mut last_err = String::from("No compatible graphics adapter found.");
        for attempt in attempts {
            let instance = instance_for(attempt.backends);
            let adapter = match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: attempt.power,
                force_fallback_adapter: attempt.fallback,
                compatible_surface: None,
                apply_limit_buckets: false,
            })) {
                Ok(a) => a,
                Err(e) => {
                    last_err = format!("Couldn't find a graphics card to draw with ({e}).");
                    continue;
                }
            };
            if !attempt.fallback && adapter.get_info().device_type == wgpu::DeviceType::Cpu {
                last_err = String::from("Only a software renderer was found.");
                continue;
            }
            match device_for(&adapter, Arc::new(|msg| eprintln!("{msg}"))) {
                Ok((device, queue)) => return Ok(Self { instance, adapter, device, queue, low_power: prefs.low_power }),
                Err(e) => last_err = e,
            }
        }
        Err(last_err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_defaults_to_dx12_before_vulkan_and_warp_fallback() {
        let plan = gpu_attempts(true, None, None, false);
        assert_eq!(plan.len(), 4);
        assert_eq!(plan[0].backends, wgpu::Backends::DX12);
        assert!(!plan[0].fallback);
        assert!(!plan[0].backends.contains(wgpu::Backends::VULKAN));
        assert_eq!(plan[1].backends, wgpu::Backends::DX12);
        assert_eq!(plan[2].backends, wgpu::Backends::VULKAN);
        assert!(!plan[2].fallback);
        assert_eq!(plan[3].backends, wgpu::Backends::DX12);
        assert!(plan[3].fallback);
    }

    #[test]
    fn explicit_backend_and_software_overrides_are_honored() {
        let vk = gpu_attempts(true, Some(wgpu::Backends::VULKAN), None, false);
        assert!(vk.iter().all(|a| a.backends == wgpu::Backends::VULKAN));
        assert!(!vk[0].fallback);
        assert!(vk.last().unwrap().fallback);

        let sw = gpu_attempts(true, None, None, true);
        assert_eq!(sw.len(), 1);
        assert_eq!(sw[0].backends, wgpu::Backends::DX12);
        assert!(sw[0].fallback);
    }

    #[test]
    fn saving_power_tries_the_built_in_card_first_and_still_falls_back() {
        for windows in [true, false] {
            let plan = gpu_attempts(windows, None, Some(wgpu::PowerPreference::LowPower), false);
            assert_eq!(plan[0].power, wgpu::PowerPreference::LowPower);
            assert_eq!(plan[1].power, wgpu::PowerPreference::HighPerformance);
            assert!(plan.last().unwrap().fallback);
        }
    }

    #[test]
    fn non_windows_keeps_primary_backends_with_fallback() {
        let plan = gpu_attempts(false, None, None, false);
        assert_eq!(plan.len(), 5);
        assert!([0, 1, 3].iter().all(|&i| plan[i].backends == wgpu::Backends::PRIMARY));
        assert!([2, 4].iter().all(|&i| plan[i].backends == wgpu::Backends::GL));
        assert_eq!(plan.iter().map(|a| a.fallback).collect::<Vec<_>>(), [false, false, false, true, true]);
        assert!(gpu_attempts(false, None, None, true).iter().all(|a| a.fallback));
    }

    #[test]
    fn all_builtin_wgsl_and_agsl_shaders_validate_with_downlevel_capabilities() {
        let wgsl_sources = [
            ("quad", include_str!("shaders/quad.wgsl")),
            ("blur", include_str!("shaders/blur.wgsl")),
            ("progressive", include_str!("shaders/progressive.wgsl")),
            ("composite", include_str!("shaders/composite.wgsl")),
            ("runtime_vs", include_str!("shaders/runtime_vs.wgsl")),
        ];
        for (name, src) in wgsl_sources {
            let module = wgpu::naga::front::wgsl::parse_str(src).unwrap_or_else(|e| panic!("{name} parse: {}", e.emit_to_string(src)));
            let info = wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::empty(),
            )
            .validate(&module)
            .unwrap_or_else(|e| panic!("{name} validate: {e}"));
            #[cfg(target_os = "windows")]
            {
                let mut out = String::new();
                let mut opts = wgpu::naga::back::hlsl::Options::default();
                opts.shader_model = wgpu::naga::back::hlsl::ShaderModel::V5_1;
                let pipeline_opts = Default::default();
                let mut w = wgpu::naga::back::hlsl::Writer::new(&mut out, &opts, &pipeline_opts);
                w.write(&module, &info, None).unwrap_or_else(|e| panic!("{name} hlsl 5.1: {e}"));
            }
            let _ = info;
        }
        let agsl_sources = [
            ("ambient", include_str!("../shaders/ambient.agsl")),
            ("lyrics_bloom", include_str!("../shaders/lyrics_bloom.agsl")),
            ("ripple", include_str!("../shaders/ripple.agsl")),
            ("warp", include_str!("../shaders/warp.agsl")),
        ];
        for (name, src) in agsl_sources {
            let t = agsl::transpile(src).unwrap_or_else(|e| panic!("{name} transpile: {e}"));
            let module = wgpu::naga::front::glsl::Frontend::default()
                .parse(&wgpu::naga::front::glsl::Options::from(wgpu::naga::ShaderStage::Fragment), &t.glsl)
                .unwrap_or_else(|e| panic!("{name} glsl: {}", e.emit_to_string(&t.glsl)));
            let info = wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::empty(),
            )
            .validate(&module)
            .unwrap_or_else(|e| panic!("{name} validate: {e}"));
            #[cfg(target_os = "windows")]
            {
                let mut out = String::new();
                let mut opts = wgpu::naga::back::hlsl::Options::default();
                opts.shader_model = wgpu::naga::back::hlsl::ShaderModel::V5_1;
                let pipeline_opts = Default::default();
                let mut w = wgpu::naga::back::hlsl::Writer::new(&mut out, &opts, &pipeline_opts);
                w.write(&module, &info, None).unwrap_or_else(|e| panic!("{name} hlsl 5.1: {e}"));
            }
            let _ = info;
        }
    }
}
