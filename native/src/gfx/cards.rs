// whether this computer has both a built-in and a separate graphics card, looked up only when the settings page asks

use super::Gpu;
use std::sync::{Arc, OnceLock};

pub struct Cards {
    instance: wgpu::Instance,
    choice: Arc<OnceLock<bool>>,
    asked: bool,
    // what this run was started with, a change only counts from the next one
    pub low_power: bool,
}

impl Cards {
    pub fn new(gpu: &Gpu) -> Self {
        Self { instance: gpu.instance.clone(), choice: Arc::default(), asked: false, low_power: gpu.low_power }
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

fn can_choose(kinds: &[wgpu::DeviceType]) -> bool {
    kinds.contains(&wgpu::DeviceType::IntegratedGpu) && kinds.contains(&wgpu::DeviceType::DiscreteGpu)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::DeviceType::{Cpu, DiscreteGpu, IntegratedGpu};

    #[test]
    fn only_a_built_in_and_a_separate_card_leave_a_choice() {
        assert!(can_choose(&[DiscreteGpu, IntegratedGpu, Cpu]));
        assert!(!can_choose(&[DiscreteGpu, Cpu]));
        assert!(!can_choose(&[IntegratedGpu]));
        assert!(!can_choose(&[DiscreteGpu, DiscreteGpu]));
        assert!(!can_choose(&[]));
    }
}
