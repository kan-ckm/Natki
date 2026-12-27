// lock-free headphone BS2B crossfeed + stereo/utility processor (0% CPU & 0 heap allocs in the cpal callback)

use std::f32::consts::{FRAC_PI_4, SQRT_2};
use std::f64::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const TOGGLE_SECS: f32 = 0.060;
const GAIN_SMOOTH_SECS: f32 = 0.020;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpatialParams {
    pub crossfeed_enabled: bool,
    pub crossfeed_cutoff_hz: f32,
    pub crossfeed_feed_db: f32,
    pub crossfeed_mix: f32,
    pub mono: bool,
    pub balance: f32,
    pub width: f32,
    pub mono_bass_hz: f32,
    pub swap_channels: bool,
    pub invert_left: bool,
    pub invert_right: bool,
}

impl Default for SpatialParams {
    fn default() -> Self {
        Self {
            crossfeed_enabled: false,
            crossfeed_cutoff_hz: 700.0,
            crossfeed_feed_db: 4.5,
            crossfeed_mix: 1.0,
            mono: false,
            balance: 0.0,
            width: 1.0,
            mono_bass_hz: 0.0,
            swap_channels: false,
            invert_left: false,
            invert_right: false,
        }
    }
}

impl SpatialParams {
    pub fn is_neutral(&self) -> bool {
        !self.crossfeed_enabled
            && !self.mono
            && self.balance.abs() < 1e-3
            && (self.width - 1.0).abs() < 1e-3
            && self.mono_bass_hz < 40.0
            && !self.swap_channels
            && !self.invert_left
            && !self.invert_right
    }
}

pub struct SpatialControl {
    cf_enabled: AtomicBool,
    cf_cutoff_bits: AtomicU32,
    cf_feed_bits: AtomicU32,
    cf_mix_bits: AtomicU32,
    mono: AtomicBool,
    balance_bits: AtomicU32,
    width_bits: AtomicU32,
    mono_bass_bits: AtomicU32,
    swap: AtomicBool,
    inv_l: AtomicBool,
    inv_r: AtomicBool,
}

impl Default for SpatialControl {
    fn default() -> Self {
        let d = SpatialParams::default();
        Self {
            cf_enabled: AtomicBool::new(d.crossfeed_enabled),
            cf_cutoff_bits: AtomicU32::new(d.crossfeed_cutoff_hz.to_bits()),
            cf_feed_bits: AtomicU32::new(d.crossfeed_feed_db.to_bits()),
            cf_mix_bits: AtomicU32::new(d.crossfeed_mix.to_bits()),
            mono: AtomicBool::new(d.mono),
            balance_bits: AtomicU32::new(d.balance.to_bits()),
            width_bits: AtomicU32::new(d.width.to_bits()),
            mono_bass_bits: AtomicU32::new(d.mono_bass_hz.to_bits()),
            swap: AtomicBool::new(d.swap_channels),
            inv_l: AtomicBool::new(d.invert_left),
            inv_r: AtomicBool::new(d.invert_right),
        }
    }
}

impl SpatialControl {
    pub fn set(&self, p: SpatialParams) {
        self.cf_cutoff_bits
            .store(p.crossfeed_cutoff_hz.clamp(300.0, 2000.0).to_bits(), Ordering::Release);
        self.cf_feed_bits
            .store(p.crossfeed_feed_db.clamp(1.0, 15.0).to_bits(), Ordering::Release);
        self.cf_mix_bits
            .store(p.crossfeed_mix.clamp(0.0, 1.0).to_bits(), Ordering::Release);
        self.cf_enabled.store(p.crossfeed_enabled, Ordering::Release);
        self.mono.store(p.mono, Ordering::Release);
        self.balance_bits
            .store(p.balance.clamp(-1.0, 1.0).to_bits(), Ordering::Release);
        self.width_bits
            .store(p.width.clamp(0.0, 2.0).to_bits(), Ordering::Release);
        self.mono_bass_bits
            .store(if p.mono_bass_hz >= 40.0 { p.mono_bass_hz.clamp(40.0, 300.0) } else { 0.0 }.to_bits(), Ordering::Release);
        self.swap.store(p.swap_channels, Ordering::Release);
        self.inv_l.store(p.invert_left, Ordering::Release);
        self.inv_r.store(p.invert_right, Ordering::Release);
    }

    pub fn get(&self) -> SpatialParams {
        SpatialParams {
            crossfeed_enabled: self.cf_enabled.load(Ordering::Acquire),
            crossfeed_cutoff_hz: f32::from_bits(self.cf_cutoff_bits.load(Ordering::Acquire)),
            crossfeed_feed_db: f32::from_bits(self.cf_feed_bits.load(Ordering::Acquire)),
            crossfeed_mix: f32::from_bits(self.cf_mix_bits.load(Ordering::Acquire)),
            mono: self.mono.load(Ordering::Acquire),
            balance: f32::from_bits(self.balance_bits.load(Ordering::Acquire)),
            width: f32::from_bits(self.width_bits.load(Ordering::Acquire)),
            mono_bass_hz: f32::from_bits(self.mono_bass_bits.load(Ordering::Acquire)),
            swap_channels: self.swap.load(Ordering::Acquire),
            invert_left: self.inv_l.load(Ordering::Acquire),
            invert_right: self.inv_r.load(Ordering::Acquire),
        }
    }
}

#[derive(Default)]
struct Bs2bState {
    cutoff: f32,
    feed: f32,
    a0_lo: f32,
    b1_lo: f32,
    a0_hi: f32,
    a1_hi: f32,
    b1_hi: f32,
    gain: f32,
    lo_l: f32,
    lo_r: f32,
    hi_l: f32,
    hi_r: f32,
    asis_l: f32,
    asis_r: f32,
}

impl Bs2bState {
    fn update_coeffs(&mut self, rate: f64, cutoff_hz: f32, feed_db: f32) {
        if (self.cutoff - cutoff_hz).abs() < 0.5 && (self.feed - feed_db).abs() < 0.01 && self.gain > 0.0 {
            return;
        }
        self.cutoff = cutoff_hz;
        self.feed = feed_db;
        let fc = (cutoff_hz as f64).clamp(300.0, 2000.0);
        let fd = (feed_db as f64).clamp(1.0, 15.0);
        let gb_lo = fd * -5.0 / 6.0 - 3.0;
        let gb_hi = fd / 6.0 - 3.0;
        let g_lo = 10.0f64.powf(gb_lo / 20.0);
        let g_hi = 1.0 - 10.0f64.powf(gb_hi / 20.0);
        let fc_hi = fc * 2.0f64.powf((gb_lo - 20.0 * g_hi.log10()) / 12.0);
        let x_lo = (-2.0 * PI * fc / rate).exp();
        self.b1_lo = x_lo as f32;
        self.a0_lo = (g_lo * (1.0 - x_lo)) as f32;
        let x_hi = (-2.0 * PI * fc_hi / rate).exp();
        self.b1_hi = x_hi as f32;
        self.a0_hi = (1.0 - g_hi * (1.0 - x_hi)) as f32;
        self.a1_hi = (-x_hi) as f32;
        self.gain = (1.0 / (1.0 - g_hi + g_lo)) as f32;
    }

    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        self.lo_l = self.a0_lo * l + self.b1_lo * self.lo_l;
        self.lo_r = self.a0_lo * r + self.b1_lo * self.lo_r;
        self.hi_l = self.a0_hi * l + self.a1_hi * self.asis_l + self.b1_hi * self.hi_l;
        self.hi_r = self.a0_hi * r + self.a1_hi * self.asis_r + self.b1_hi * self.hi_r;
        self.asis_l = l;
        self.asis_r = r;
        (
            (self.hi_l + self.lo_r) * self.gain,
            (self.hi_r + self.lo_l) * self.gain,
        )
    }

    fn clear(&mut self) {
        self.lo_l = 0.0;
        self.lo_r = 0.0;
        self.hi_l = 0.0;
        self.hi_r = 0.0;
        self.asis_l = 0.0;
        self.asis_r = 0.0;
    }
}

pub struct SpatialProcessor {
    rate: f64,
    channels: usize,
    toggle_step: f32,
    gain_step: f32,
    cf: Bs2bState,
    cf_mix_now: f32,
    mono_now: f32,
    width_now: f32,
    gain_l_now: f32,
    gain_r_now: f32,
    bass_cutoff: f32,
    bass_alpha: f32,
    bass_l: f32,
    bass_r: f32,
}

impl SpatialProcessor {
    pub fn new(rate: u32, channels: usize) -> Self {
        let sr = rate.max(1) as f64;
        Self {
            rate: sr,
            channels: channels.max(1),
            toggle_step: 1.0 / (TOGGLE_SECS * sr as f32),
            gain_step: 1.0 / (GAIN_SMOOTH_SECS * sr as f32),
            cf: Bs2bState::default(),
            cf_mix_now: 0.0,
            mono_now: 0.0,
            width_now: 1.0,
            gain_l_now: 1.0,
            gain_r_now: 1.0,
            bass_cutoff: 0.0,
            bass_alpha: 0.0,
            bass_l: 0.0,
            bass_r: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.cf.clear();
        self.bass_l = 0.0;
        self.bass_r = 0.0;
    }

    pub fn process(&mut self, control: &SpatialControl, buffer: &mut [f32]) {
        if self.channels < 2 {
            return;
        }
        let p = control.get();
        let settled = self.cf_mix_now <= 1e-5
            && self.mono_now <= 1e-5
            && (self.width_now - 1.0).abs() <= 1e-4
            && (self.gain_l_now - 1.0).abs() <= 1e-4
            && (self.gain_r_now - 1.0).abs() <= 1e-4;
        // fast bypass: zero work when all spatial/utility controls are neutral
        if p.is_neutral() && settled {
            self.cf_mix_now = 0.0;
            self.mono_now = 0.0;
            self.width_now = 1.0;
            self.gain_l_now = 1.0;
            self.gain_r_now = 1.0;
            return;
        }

        let cf_target = if p.crossfeed_enabled {
            p.crossfeed_mix.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if cf_target > 0.0 || self.cf_mix_now > 1e-5 {
            self.cf
                .update_coeffs(self.rate, p.crossfeed_cutoff_hz, p.crossfeed_feed_db);
        }

        let mono_bass_on = p.mono_bass_hz >= 40.0;
        if mono_bass_on && (self.bass_cutoff - p.mono_bass_hz).abs() >= 0.5 {
            self.bass_cutoff = p.mono_bass_hz;
            self.bass_alpha = (1.0 - (-2.0 * PI * (p.mono_bass_hz as f64) / self.rate).exp()) as f32;
        }

        let mono_target = if p.mono { 1.0 } else { 0.0 };
        let width_target = p.width.clamp(0.0, 2.0);
        // constant-power pan so center sits at 1.0 on both channels
        let angle = (p.balance.clamp(-1.0, 1.0) + 1.0) * FRAC_PI_4;
        let sign_l = if p.invert_left { -1.0 } else { 1.0 };
        let sign_r = if p.invert_right { -1.0 } else { 1.0 };
        let gain_l_target = angle.cos() * SQRT_2 * sign_l;
        let gain_r_target = angle.sin() * SQRT_2 * sign_r;

        let ch = self.channels;
        for frame in buffer.chunks_exact_mut(ch) {
            let (mut l, mut r) = if p.swap_channels {
                (frame[1], frame[0])
            } else {
                (frame[0], frame[1])
            };

            if mono_bass_on {
                self.bass_l += self.bass_alpha * (l - self.bass_l);
                self.bass_r += self.bass_alpha * (r - self.bass_r);
                let low_mid = (self.bass_l + self.bass_r) * 0.5;
                l = l - self.bass_l + low_mid;
                r = r - self.bass_r + low_mid;
            }

            self.width_now = glide(self.width_now, width_target, self.gain_step * 2.0);
            if (self.width_now - 1.0).abs() > 1e-4 {
                let mid = (l + r) * 0.5;
                let side = (l - r) * 0.5 * self.width_now;
                l = mid + side;
                r = mid - side;
            }

            self.mono_now = glide(self.mono_now, mono_target, self.toggle_step);
            if self.mono_now > 1e-5 {
                let m = (l + r) * 0.5;
                l += (m - l) * self.mono_now;
                r += (m - r) * self.mono_now;
            }

            self.cf_mix_now = glide(self.cf_mix_now, cf_target, self.toggle_step);
            if self.cf_mix_now > 1e-5 {
                let (cl, cr) = self.cf.process(l, r);
                l += (cl - l) * self.cf_mix_now;
                r += (cr - r) * self.cf_mix_now;
            }

            self.gain_l_now = glide(self.gain_l_now, gain_l_target, self.gain_step * 2.0);
            self.gain_r_now = glide(self.gain_r_now, gain_r_target, self.gain_step * 2.0);
            frame[0] = l * self.gain_l_now;
            frame[1] = r * self.gain_r_now;
        }
    }
}

fn glide(now: f32, target: f32, step: f32) -> f32 {
    if target > now {
        (now + step).min(target)
    } else {
        (now - step).max(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_spatial_leaves_signal_untouched() {
        let ctrl = SpatialControl::default();
        let mut proc = SpatialProcessor::new(48_000, 2);
        let mut buf = vec![0.4, -0.2, 0.1, 0.7];
        let orig = buf.clone();
        proc.process(&ctrl, &mut buf);
        assert_eq!(buf, orig);
    }

    #[test]
    fn mono_fold_down_balances_left_only_signal() {
        let ctrl = SpatialControl::default();
        ctrl.set(SpatialParams { mono: true, ..SpatialParams::default() });
        let mut proc = SpatialProcessor::new(48_000, 2);
        let mut buf = vec![0.0; 8192 * 2];
        for f in buf.chunks_exact_mut(2) {
            f[0] = 0.6;
            f[1] = 0.0;
        }
        proc.process(&ctrl, &mut buf);
        let last = &buf[buf.len() - 2..];
        assert!((last[0] - 0.3).abs() < 0.01 && (last[1] - 0.3).abs() < 0.01, "got {last:?}");
    }

    #[test]
    fn stereo_width_zero_collapses_and_swap_inverts_sides() {
        let ctrl = SpatialControl::default();
        ctrl.set(SpatialParams { width: 0.0, ..SpatialParams::default() });
        let mut proc = SpatialProcessor::new(48_000, 2);
        let mut buf = vec![0.0; 4096 * 2];
        for f in buf.chunks_exact_mut(2) {
            f[0] = 0.8;
            f[1] = 0.2;
        }
        proc.process(&ctrl, &mut buf);
        let last = &buf[buf.len() - 2..];
        assert!((last[0] - 0.5).abs() < 0.01 && (last[1] - 0.5).abs() < 0.01);

        let mut proc2 = SpatialProcessor::new(48_000, 2);
        ctrl.set(SpatialParams { swap_channels: true, ..SpatialParams::default() });
        let mut swap_buf = vec![0.7, -0.3];
        proc2.process(&ctrl, &mut swap_buf);
        assert!((swap_buf[0] + 0.3).abs() < 1e-4 && (swap_buf[1] - 0.7).abs() < 1e-4);
    }

    #[test]
    fn crossfeed_bleeds_left_into_right_and_balance_pans_hard_right() {
        let ctrl = SpatialControl::default();
        ctrl.set(SpatialParams {
            crossfeed_enabled: true,
            crossfeed_cutoff_hz: 700.0,
            crossfeed_feed_db: 4.5,
            crossfeed_mix: 1.0,
            ..SpatialParams::default()
        });
        let mut proc = SpatialProcessor::new(48_000, 2);
        let mut buf = vec![0.0; 8192 * 2];
        for (i, f) in buf.chunks_exact_mut(2).enumerate() {
            let t = i as f32 / 48_000.0;
            f[0] = 0.5 * (2.0 * std::f32::consts::PI * 200.0 * t).sin();
            f[1] = 0.0;
        }
        proc.process(&ctrl, &mut buf);
        let right_peak = buf[buf.len() / 2..].chunks_exact(2).fold(0.0f32, |m, f| m.max(f[1].abs()));
        assert!(right_peak > 0.05, "expected crossfeed bleed into right channel, got {right_peak}");

        ctrl.set(SpatialParams { balance: 1.0, invert_right: true, ..SpatialParams::default() });
        let mut proc2 = SpatialProcessor::new(48_000, 2);
        let mut pan = vec![0.5; 4096 * 2];
        proc2.process(&ctrl, &mut pan);
        let last = &pan[pan.len() - 2..];
        assert!(last[0].abs() < 0.01 && last[1] < -0.65, "got {last:?}");
    }

    #[test]
    fn mono_bass_centers_low_freq_and_keeps_high_freq_stereo() {
        let ctrl = SpatialControl::default();
        ctrl.set(SpatialParams { mono_bass_hz: 150.0, ..SpatialParams::default() });
        let mut proc = SpatialProcessor::new(48_000, 2);
        let mut low = vec![0.0; 8192 * 2];
        for (i, f) in low.chunks_exact_mut(2).enumerate() {
            let t = i as f32 / 48_000.0;
            f[0] = 0.5 * (2.0 * std::f32::consts::PI * 50.0 * t).sin();
            f[1] = 0.0;
        }
        proc.process(&ctrl, &mut low);
        let low_r = low[low.len() / 2..].chunks_exact(2).fold(0.0f32, |m, f| m.max(f[1].abs()));
        assert!(low_r > 0.15, "expected mono bass to center 50 Hz, got {low_r}");

        proc.reset();
        let mut high = vec![0.0; 8192 * 2];
        for (i, f) in high.chunks_exact_mut(2).enumerate() {
            let t = i as f32 / 48_000.0;
            f[0] = 0.5 * (2.0 * std::f32::consts::PI * 6000.0 * t).sin();
            f[1] = 0.0;
        }
        proc.process(&ctrl, &mut high);
        let high_r = high[high.len() / 2..].chunks_exact(2).fold(0.0f32, |m, f| m.max(f[1].abs()));
        assert!(high_r < 0.05, "expected 6 kHz to stay stereo, got {high_r}");
    }
}
