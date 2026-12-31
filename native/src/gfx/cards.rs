// the card the app draws with, and whether this computer has both a built-in and a separate graphics card, looked up only when the settings page asks

use super::Gpu;
use std::sync::{Arc, OnceLock};

pub struct Cards {
    instance: wgpu::Instance,
    choice: Arc<OnceLock<bool>>,
    asked: bool,
    // what this run was started with, a change only counts from the next one
    pub low_power: bool,
    // the card in use and how it is spoken to, for a bug report
    pub drawn_by: String,
}

impl Cards {
    pub fn new(gpu: &Gpu) -> Self {
        let info = gpu.adapter.get_info();
        Self { instance: gpu.instance.clone(), choice: Arc::default(), asked: false, low_power: gpu.low_power, drawn_by: named(&info.name, info.backend) }
    }

    // none until the drivers have answered, which can take long enough to drop frames, so a thread waits for them
    pub fn has_choice(&mut self, wake: impl Fn() + Send + 'static) -> Option<bool> {
        if !self.asked {
            self.asked = true;
            let (instance, choice) = (self.instance.clone(), self.choice.clone());
            std::thread::spawn(move || {
                let found = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
                let kinds: Vec<wgpu::DeviceType> = found.iter().map(|a| a.get_info().device_type).collect();
                let _ = choice.set(can_choose(&kinds));
                wake();
            });
        }
        self.choice.get().copied()
    }
}

// opengl drivers put their versions and more in brackets after the name
fn named(card: &str, backend: wgpu::Backend) -> String {
    let card = if backend == wgpu::Backend::Gl { card.split(" (").next().unwrap_or(card) } else { card };
    let spoken = match backend {
        wgpu::Backend::Gl => "OpenGL",
        wgpu::Backend::Dx12 => "DirectX 12",
        wgpu::Backend::Metal => "Metal",
        _ => "Vulkan",
    };
    format!("{card} ({spoken})")
}

fn can_choose(kinds: &[wgpu::DeviceType]) -> bool {
    kinds.contains(&wgpu::DeviceType::IntegratedGpu) && kinds.contains(&wgpu::DeviceType::DiscreteGpu)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::DeviceType::{Cpu, DiscreteGpu, IntegratedGpu};

    #[test]
    fn the_card_is_named_without_its_driver_versions() {
        assert_eq!(named("AMD Radeon 660M (radeonsi, rembrandt, DRM 3.64)", wgpu::Backend::Gl), "AMD Radeon 660M (OpenGL)");
        assert_eq!(named("Intel(R) HD Graphics 530", wgpu::Backend::Dx12), "Intel(R) HD Graphics 530 (DirectX 12)");
    }

    #[test]
    fn only_a_built_in_and_a_separate_card_leave_a_choice() {
        assert!(can_choose(&[DiscreteGpu, IntegratedGpu, Cpu]));
        assert!(!can_choose(&[DiscreteGpu, Cpu]));
        assert!(!can_choose(&[IntegratedGpu]));
        assert!(!can_choose(&[DiscreteGpu, DiscreteGpu]));
        assert!(!can_choose(&[]));
    }
}
