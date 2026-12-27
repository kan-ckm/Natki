// real-time Freeverb room reverb and 8D circular auto-panner with 0 heap allocations in the audio callback

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReverbParams {
    pub enabled: bool,
    pub mix: f32,
    pub room_size: f32,
    pub damping: f32,
    pub wet: f32,
    pub dry: f32,
    pub width: f32,
    pub pre_delay_ms: f32,
    pub low_cut_hz: f32,
}

impl Default for ReverbParams {
    fn default() -> Self {
        Self {
            enabled: false,
            mix: 0.5,
            room_size: 0.55,
            damping: 0.45,
            wet: 0.6,
            dry: 1.0,
            width: 1.0,
            pre_delay_ms: 12.0,
            low_cut_hz: 180.0,
        }
    }
}

impl ReverbParams {
    pub fn clamped(mut self) -> Self {
        let clamp = |v: f32, lo: f32, hi: f32, def: f32| if v.is_finite() { v.clamp(lo, hi) } else { def };
        self.mix = clamp(self.mix, 0.0, 1.0, 0.5);
        self.room_size = clamp(self.room_size, 0.0, 1.0, 0.55);
        self.damping = clamp(self.damping, 0.0, 1.0, 0.45);
        self.wet = clamp(self.wet, 0.0, 1.0, 0.6);
        self.dry = clamp(self.dry, 0.0, 1.0, 1.0);
        self.width = clamp(self.width, 0.0, 1.0, 1.0);
        self.pre_delay_ms = clamp(self.pre_delay_ms, 0.0, 120.0, 12.0);
        self.low_cut_hz = clamp(self.low_cut_hz, 20.0, 1000.0, 180.0);
        self
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ReverbPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub mix: f32,
    pub room_size: f32,
    pub damping: f32,
    pub wet: f32,
    pub width: f32,
    pub pre_delay_ms: f32,
    pub low_cut_hz: f32,
}

pub const REVERB_PRESETS: &[ReverbPreset] = &[
    ReverbPreset { id: "room", name: "Room", mix: 0.50, room_size: 0.55, damping: 0.45, wet: 0.60, width: 1.0, pre_delay_ms: 12.0, low_cut_hz: 180.0 },
    ReverbPreset { id: "studio", name: "Studio", mix: 0.40, room_size: 0.30, damping: 0.65, wet: 0.45, width: 0.8, pre_delay_ms: 5.0, low_cut_hz: 250.0 },
    ReverbPreset { id: "bathroom", name: "Bathroom", mix: 0.50, room_size: 0.42, damping: 0.05, wet: 0.70, width: 0.6, pre_delay_ms: 2.0, low_cut_hz: 120.0 },
    ReverbPreset { id: "plate", name: "Plate", mix: 0.45, room_size: 0.65, damping: 0.10, wet: 0.55, width: 1.0, pre_delay_ms: 0.0, low_cut_hz: 300.0 },
    ReverbPreset { id: "hall", name: "Hall", mix: 0.50, room_size: 0.78, damping: 0.35, wet: 0.60, width: 1.0, pre_delay_ms: 25.0, low_cut_hz: 150.0 },
    ReverbPreset { id: "cathedral", name: "Cathedral", mix: 0.55, room_size: 0.95, damping: 0.20, wet: 0.70, width: 1.0, pre_delay_ms: 40.0, low_cut_hz: 120.0 },
    ReverbPreset { id: "stadium", name: "Stadium", mix: 0.60, room_size: 0.90, damping: 0.50, wet: 0.65, width: 1.0, pre_delay_ms: 60.0, low_cut_hz: 200.0 },
    ReverbPreset { id: "dream", name: "Dreamy", mix: 0.70, room_size: 0.93, damping: 0.60, wet: 0.85, width: 1.0, pre_delay_ms: 30.0, low_cut_hz: 300.0 },
];

pub struct ReverbControl {
    enabled: AtomicBool,
    mix: AtomicU32,
    room_size: AtomicU32,
    damping: AtomicU32,
    wet: AtomicU32,
    dry: AtomicU32,
    width: AtomicU32,
    pre_delay_ms: AtomicU32,
    low_cut_hz: AtomicU32,
}

impl Default for ReverbControl {
    fn default() -> Self {
        let d = ReverbParams::default();
        Self {
            enabled: AtomicBool::new(d.enabled),
            mix: AtomicU32::new(d.mix.to_bits()),
            room_size: AtomicU32::new(d.room_size.to_bits()),
            damping: AtomicU32::new(d.damping.to_bits()),
            wet: AtomicU32::new(d.wet.to_bits()),
            dry: AtomicU32::new(d.dry.to_bits()),
            width: AtomicU32::new(d.width.to_bits()),
            pre_delay_ms: AtomicU32::new(d.pre_delay_ms.to_bits()),
            low_cut_hz: AtomicU32::new(d.low_cut_hz.to_bits()),
        }
    }
}

impl ReverbControl {
    pub fn set(&self, p: ReverbParams) {
        let p = p.clamped();
        self.mix.store(p.mix.to_bits(), Ordering::Release);
        self.room_size.store(p.room_size.to_bits(), Ordering::Release);
        self.damping.store(p.damping.to_bits(), Ordering::Release);
        self.wet.store(p.wet.to_bits(), Ordering::Release);
        self.dry.store(p.dry.to_bits(), Ordering::Release);
        self.width.store(p.width.to_bits(), Ordering::Release);
        self.pre_delay_ms.store(p.pre_delay_ms.to_bits(), Ordering::Release);
        self.low_cut_hz.store(p.low_cut_hz.to_bits(), Ordering::Release);
        self.enabled.store(p.enabled, Ordering::Release);
    }

    pub fn get(&self) -> ReverbParams {
        ReverbParams {
            enabled: self.enabled.load(Ordering::Acquire),
            mix: f32::from_bits(self.mix.load(Ordering::Acquire)),
            room_size: f32::from_bits(self.room_size.load(Ordering::Acquire)),
            damping: f32::from_bits(self.damping.load(Ordering::Acquire)),
            wet: f32::from_bits(self.wet.load(Ordering::Acquire)),
            dry: f32::from_bits(self.dry.load(Ordering::Acquire)),
            width: f32::from_bits(self.width.load(Ordering::Acquire)),
            pre_delay_ms: f32::from_bits(self.pre_delay_ms.load(Ordering::Acquire)),
            low_cut_hz: f32::from_bits(self.low_cut_hz.load(Ordering::Acquire)),
        }
    }
}

const COMB_TUNINGS_44K: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASS_TUNINGS_44K: [usize; 4] = [556, 441, 341, 225];
const STEREO_SPREAD_44K: usize = 23;
const FIXED_GAIN: f32 = 0.015;
const SCALE_ROOM: f32 = 0.28;
const OFFSET_ROOM: f32 = 0.70;
const SCALE_DAMP: f32 = 0.40;
const ALLPASS_FEEDBACK: f32 = 0.50;
const MAX_PRE_DELAY_MS: f32 = 120.0;
const SMOOTH_SECS: f32 = 0.015;

struct Comb {
    buf: Vec<f32>,
    idx: usize,
    filter: f32,
}

impl Comb {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(1)], idx: 0, filter: 0.0 }
    }

    #[inline]
    fn process(&mut self, input: f32, feedback: f32, damp1: f32, damp2: f32) -> f32 {
        let out = self.buf[self.idx];
        self.filter = out * damp2 + self.filter * damp1;
        // kill subnormal tails so CPU stays flat when decaying to silence
        if self.filter.abs() < 1e-18 {
            self.filter = 0.0;
        }
        self.buf[self.idx] = input + self.filter * feedback;
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.idx = 0;
        self.filter = 0.0;
    }
}

struct Allpass {
    buf: Vec<f32>,
    idx: usize,
}

impl Allpass {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(1)], idx: 0 }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let buf_out = self.buf[self.idx];
        let out = -input + buf_out;
        self.buf[self.idx] = input + buf_out * ALLPASS_FEEDBACK;
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }

    fn reset(&mut self) {
        self.buf.fill(0.0);
        self.idx = 0;
    }
}

pub struct ReverbProcessor {
    rate: u32,
    channels: usize,
    combs_l: Vec<Comb>,
    combs_r: Vec<Comb>,
    allpass_l: Vec<Allpass>,
    allpass_r: Vec<Allpass>,
    pre_delay_l: Vec<f32>,
    pre_delay_r: Vec<f32>,
    pre_idx: usize,
    hp_prev_in: f32,
    hp_prev_out: f32,
    env: f32,
    env_step: f32,
}

impl ReverbProcessor {
    pub fn new(rate: u32, channels: usize) -> Self {
        let r = rate.max(8_000) as f32;
        let scale = r / 44_100.0;
        let spread = (STEREO_SPREAD_44K as f32 * scale).round() as usize;
        let combs_l = COMB_TUNINGS_44K.iter().map(|&n| Comb::new((n as f32 * scale).round() as usize)).collect();
        let combs_r = COMB_TUNINGS_44K.iter().map(|&n| Comb::new((n as f32 * scale).round() as usize + spread)).collect();
        let allpass_l = ALLPASS_TUNINGS_44K.iter().map(|&n| Allpass::new((n as f32 * scale).round() as usize)).collect();
        let allpass_r = ALLPASS_TUNINGS_44K.iter().map(|&n| Allpass::new((n as f32 * scale).round() as usize + spread)).collect();
        let pre_len = ((MAX_PRE_DELAY_MS * 0.001 * r).ceil() as usize).max(1) + 1;
        Self {
            rate: rate.max(8_000),
            channels: channels.max(1),
            combs_l,
            combs_r,
            allpass_l,
            allpass_r,
            pre_delay_l: vec![0.0; pre_len],
            pre_delay_r: vec![0.0; pre_len],
            pre_idx: 0,
            hp_prev_in: 0.0,
            hp_prev_out: 0.0,
            env: 0.0,
            env_step: 1.0 / (r * SMOOTH_SECS).max(1.0),
        }
    }

    pub fn reset(&mut self) {
        for c in self.combs_l.iter_mut().chain(self.combs_r.iter_mut()) {
            c.reset();
        }
        for a in self.allpass_l.iter_mut().chain(self.allpass_r.iter_mut()) {
            a.reset();
        }
        self.pre_delay_l.fill(0.0);
        self.pre_delay_r.fill(0.0);
        self.pre_idx = 0;
        self.hp_prev_in = 0.0;
        self.hp_prev_out = 0.0;
        self.env = 0.0;
    }

    // zero heap allocations, fast-bypass at 0% CPU when disabled and settled
    pub fn process(&mut self, ctrl: &ReverbControl, eight_d_ctrl: &EightDControl, samples: &mut [f32]) {
        let mut p = ctrl.get();
        // gently add room space when 8D audio is active even if standalone reverb is off
        let ed = eight_d_ctrl.get();
        if !p.enabled && ed.enabled && ed.reverb_level > 0.01 {
            p = ReverbParams {
                enabled: true,
                mix: (ed.reverb_level * 0.55).clamp(0.0, 0.7),
                room_size: (0.45 + ed.reverb_level * 0.42).clamp(0.0, 0.95),
                damping: 0.40,
                wet: 0.55,
                dry: 1.0,
                width: 1.0,
                pre_delay_ms: 14.0,
                low_cut_hz: 180.0,
            };
        }
        let target = if p.enabled { 1.0 } else { 0.0 };
        if target == 0.0 && self.env <= 1e-5 {
            self.env = 0.0;
            return;
        }
        let ch = self.channels;
        if ch < 2 {
            return;
        }

        let feedback = (p.room_size * SCALE_ROOM + OFFSET_ROOM).clamp(0.0, 0.975);
        let damp1 = (p.damping * SCALE_DAMP).clamp(0.0, 0.9);
        let damp2 = 1.0 - damp1;
        let wet1 = p.wet * (p.width * 0.5 + 0.5) * 3.0;
        let wet2 = p.wet * ((1.0 - p.width) * 0.5) * 3.0;
        let dry_gain = p.dry;
        let mix = p.mix;

        let pre_cap = self.pre_delay_l.len();
        let pre_samples = ((p.pre_delay_ms * 0.001 * self.rate as f32).round() as usize).min(pre_cap - 1);
        let rc = 1.0 / (std::f32::consts::TAU * p.low_cut_hz.max(20.0));
        let dt = 1.0 / self.rate as f32;
        let hp_alpha = rc / (rc + dt);

        let frames = samples.len() / ch;
        for f in 0..frames {
            if self.env < target {
                self.env = (self.env + self.env_step).min(target);
            } else if self.env > target {
                self.env = (self.env - self.env_step).max(target);
            }
            let base = f * ch;
            let in_l = samples[base];
            let in_r = samples[base + 1];

            // mono sum fed into 1-pole high-pass so sub-bass stays tight
            let mono = (in_l + in_r) * 0.5;
            let hp = hp_alpha * (self.hp_prev_out + mono - self.hp_prev_in);
            self.hp_prev_in = mono;
            self.hp_prev_out = hp;
            let send = hp * FIXED_GAIN;

            self.pre_delay_l[self.pre_idx] = send;
            self.pre_delay_r[self.pre_idx] = send;
            let read_idx = (self.pre_idx + pre_cap - pre_samples) % pre_cap;
            let delayed_l = self.pre_delay_l[read_idx];
            let delayed_r = self.pre_delay_r[read_idx];
            self.pre_idx = (self.pre_idx + 1) % pre_cap;

            let mut out_l = 0.0f32;
            let mut out_r = 0.0f32;
            for c in &mut self.combs_l {
                out_l += c.process(delayed_l, feedback, damp1, damp2);
            }
            for c in &mut self.combs_r {
                out_r += c.process(delayed_r, feedback, damp1, damp2);
            }
            for a in &mut self.allpass_l {
                out_l = a.process(out_l);
            }
            for a in &mut self.allpass_r {
                out_r = a.process(out_r);
            }

            let rev_l = out_l * wet1 + out_r * wet2;
            let rev_r = out_r * wet1 + out_l * wet2;
            let proc_l = in_l * dry_gain * (1.0 - mix * 0.35) + rev_l * mix;
            let proc_r = in_r * dry_gain * (1.0 - mix * 0.35) + rev_r * mix;

            samples[base] = in_l + (proc_l - in_l) * self.env;
            samples[base + 1] = in_r + (proc_r - in_r) * self.env;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EightDParams {
    pub enabled: bool,
    pub speed_hz: f32,
    pub depth: f32,
    pub reverb_level: f32,
}

impl Default for EightDParams {
    fn default() -> Self {
        Self {
            enabled: false,
            speed_hz: 0.15,
            depth: 0.85,
            reverb_level: 0.40,
        }
    }
}

impl EightDParams {
    pub fn clamped(mut self) -> Self {
        let clamp = |v: f32, lo: f32, hi: f32, def: f32| if v.is_finite() { v.clamp(lo, hi) } else { def };
        self.speed_hz = clamp(self.speed_hz, 0.05, 0.5, 0.15);
        self.depth = clamp(self.depth, 0.0, 1.0, 0.85);
        self.reverb_level = clamp(self.reverb_level, 0.0, 1.0, 0.40);
        self
    }
}

pub struct EightDControl {
    enabled: AtomicBool,
    speed_hz: AtomicU32,
    depth: AtomicU32,
    reverb_level: AtomicU32,
}

impl Default for EightDControl {
    fn default() -> Self {
        let d = EightDParams::default();
        Self {
            enabled: AtomicBool::new(d.enabled),
            speed_hz: AtomicU32::new(d.speed_hz.to_bits()),
            depth: AtomicU32::new(d.depth.to_bits()),
            reverb_level: AtomicU32::new(d.reverb_level.to_bits()),
        }
    }
}

impl EightDControl {
    pub fn set(&self, p: EightDParams) {
        let p = p.clamped();
        self.speed_hz.store(p.speed_hz.to_bits(), Ordering::Release);
        self.depth.store(p.depth.to_bits(), Ordering::Release);
        self.reverb_level.store(p.reverb_level.to_bits(), Ordering::Release);
        self.enabled.store(p.enabled, Ordering::Release);
    }

    pub fn get(&self) -> EightDParams {
        EightDParams {
            enabled: self.enabled.load(Ordering::Acquire),
            speed_hz: f32::from_bits(self.speed_hz.load(Ordering::Acquire)),
            depth: f32::from_bits(self.depth.load(Ordering::Acquire)),
            reverb_level: f32::from_bits(self.reverb_level.load(Ordering::Acquire)),
        }
    }
}

pub struct EightDProcessor {
    rate: f32,
    channels: usize,
    phase: f64,
    env: f32,
    smooth_depth: f32,
    step: f32,
}

impl EightDProcessor {
    pub fn new(rate: u32, channels: usize) -> Self {
        let r = rate.max(8_000) as f32;
        Self {
            rate: r,
            channels: channels.max(1),
            phase: 0.0,
            env: 0.0,
            smooth_depth: 0.0,
            step: 1.0 / (r * 0.012).max(1.0),
        }
    }

    pub fn reset(&mut self) {
        self.phase = 0.0;
        self.env = 0.0;
        self.smooth_depth = 0.0;
    }

    // constant-power circular pan, trig updated every 16 frames, 0% CPU when disabled
    pub fn process(&mut self, ctrl: &EightDControl, samples: &mut [f32]) {
        let p = ctrl.get();
        let target = if p.enabled { 1.0 } else { 0.0 };
        if target == 0.0 && self.env <= 1e-5 {
            self.env = 0.0;
            return;
        }
        let ch = self.channels;
        if ch < 2 {
            return;
        }
        let frames = samples.len() / ch;
        let phase_step = std::f64::consts::TAU * p.speed_hz as f64 / self.rate as f64;
        let mut idx = 0usize;
        while idx < frames {
            let block = (frames - idx).min(16);
            let pan = (self.phase.sin() as f32) * self.smooth_depth;
            let theta = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
            let gl = theta.cos() * std::f32::consts::SQRT_2;
            let gr = theta.sin() * std::f32::consts::SQRT_2;
            for b in 0..block {
                if self.env < target {
                    self.env = (self.env + self.step).min(target);
                } else if self.env > target {
                    self.env = (self.env - self.step).max(target);
                }
                if self.smooth_depth < p.depth {
                    self.smooth_depth = (self.smooth_depth + self.step).min(p.depth);
                } else if self.smooth_depth > p.depth {
                    self.smooth_depth = (self.smooth_depth - self.step).max(p.depth);
                }
                let base = (idx + b) * ch;
                let l = samples[base];
                let r = samples[base + 1];
                samples[base] = l + (l * gl - l) * self.env;
                samples[base + 1] = r + (r * gr - r) * self.env;
            }
            self.phase = (self.phase + phase_step * block as f64) % std::f64::consts::TAU;
            idx += block;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bypass_is_bit_identical_for_reverb_and_eight_d() {
        let mut rev = ReverbProcessor::new(48_000, 2);
        let mut ed = EightDProcessor::new(48_000, 2);
        let rc = ReverbControl::default();
        let ec = EightDControl::default();
        let orig: Vec<f32> = (0..256).map(|i| (i as f32 * 0.1).sin() * 0.5).collect();
        let mut buf = orig.clone();
        rev.process(&rc, &ec, &mut buf);
        ed.process(&ec, &mut buf);
        assert_eq!(buf, orig);
    }

    #[test]
    fn reverb_produces_finite_decaying_tail() {
        let mut rev = ReverbProcessor::new(48_000, 2);
        let rc = ReverbControl::default();
        let ec = EightDControl::default();
        rc.set(ReverbParams { enabled: true, room_size: 0.75, mix: 0.6, wet: 0.7, pre_delay_ms: 5.0, ..Default::default() });
        let mut buf = vec![0.0f32; 48_000 * 2];
        buf[0] = 0.8;
        buf[1] = 0.8;
        rev.process(&rc, &ec, &mut buf);
        assert!(buf.iter().all(|s| s.is_finite()));
        let tail_energy: f32 = buf[20_000..40_000].iter().map(|s| s * s).sum();
        assert!(tail_energy > 1e-4, "expected audible reverb tail, got {tail_energy}");
    }

    #[test]
    fn eight_d_pans_smoothly_across_channels() {
        let mut ed = EightDProcessor::new(48_000, 2);
        let ec = EightDControl::default();
        ec.set(EightDParams { enabled: true, speed_hz: 0.5, depth: 1.0, reverb_level: 0.0 });
        let mut buf = vec![0.3f32; 48_000 * 2];
        ed.process(&ec, &mut buf);
        assert!(buf.iter().all(|s| s.is_finite()));
        // at 0.5 Hz after 0.5s (frame 24000), pan crosses peak L/R imbalance
        let q1 = 12_000 * 2;
        assert!((buf[q1] - buf[q1 + 1]).abs() > 0.1, "expected clear L/R panning difference");
    }
}
