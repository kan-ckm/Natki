// real-time transport fade & DJ transition DSP for Pause / Resume / Skip (0 allocs, 0 locks, 0% CPU when idle)

use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum TransportEffect {
    #[default]
    Off = 0,
    Echo = 1,
    Rewind = 2,
    TapeStop = 3,
    FarAway = 4,
    ReverbWash = 5,
    FilterSweep = 6,
}

impl TransportEffect {
    pub const ALL: [Self; 7] = [
        Self::Off,
        Self::Echo,
        Self::Rewind,
        Self::TapeStop,
        Self::FarAway,
        Self::ReverbWash,
        Self::FilterSweep,
    ];

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Echo,
            2 => Self::Rewind,
            3 => Self::TapeStop,
            4 => Self::FarAway,
            5 => Self::ReverbWash,
            6 => Self::FilterSweep,
            _ => Self::Off,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Echo => "echo",
            Self::Rewind => "rewind",
            Self::TapeStop => "tape_stop",
            Self::FarAway => "far_away",
            Self::ReverbWash => "reverb_wash",
            Self::FilterSweep => "filter_sweep",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s {
            "echo" => Self::Echo,
            "rewind" => Self::Rewind,
            "tape_stop" => Self::TapeStop,
            "far_away" => Self::FarAway,
            "reverb_wash" => Self::ReverbWash,
            "filter_sweep" => Self::FilterSweep,
            _ => Self::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Plain fade",
            Self::Echo => "Echo",
            Self::Rewind => "Rewind",
            Self::TapeStop => "Tape stop",
            Self::FarAway => "Fade to far",
            Self::ReverbWash => "Reverb wash",
            Self::FilterSweep => "Filter sweep",
        }
    }
}

const CMD_IDLE: u8 = 0;
const CMD_FADE_OUT: u8 = 1;
const CMD_FADE_IN: u8 = 2;
const CMD_CANCEL: u8 = 3;

pub struct TransportFxControl {
    cmd_seq: AtomicU32,
    cmd_kind: AtomicU8,
    effect: AtomicU8,
    duration_ms: AtomicU32,
    done_seq: AtomicU32,
}

impl Default for TransportFxControl {
    fn default() -> Self {
        Self {
            cmd_seq: AtomicU32::new(0),
            cmd_kind: AtomicU8::new(CMD_IDLE),
            effect: AtomicU8::new(TransportEffect::Off as u8),
            duration_ms: AtomicU32::new(900),
            done_seq: AtomicU32::new(0),
        }
    }
}

impl TransportFxControl {
    pub fn trigger_fade_out(&self, effect: TransportEffect, duration_ms: f32) -> u32 {
        self.effect.store(effect as u8, Ordering::Release);
        self.duration_ms.store(duration_ms.clamp(120.0, 3500.0).round() as u32, Ordering::Release);
        self.cmd_kind.store(CMD_FADE_OUT, Ordering::Release);
        self.cmd_seq.fetch_add(1, Ordering::AcqRel).wrapping_add(1)
    }

    pub fn trigger_fade_in(&self, effect: TransportEffect, duration_ms: f32) -> u32 {
        self.effect.store(effect as u8, Ordering::Release);
        self.duration_ms.store(duration_ms.clamp(120.0, 3000.0).round() as u32, Ordering::Release);
        self.cmd_kind.store(CMD_FADE_IN, Ordering::Release);
        self.cmd_seq.fetch_add(1, Ordering::AcqRel).wrapping_add(1)
    }

    pub fn cancel(&self) {
        self.cmd_kind.store(CMD_CANCEL, Ordering::Release);
        self.cmd_seq.fetch_add(1, Ordering::AcqRel);
    }

    pub fn done_seq(&self) -> u32 {
        self.done_seq.load(Ordering::Acquire)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Idle,
    FadeOut,
    HoldSilence,
    FadeIn,
}

#[derive(Clone, Copy, Default)]
struct Svf {
    ic1: f32,
    ic2: f32,
}

impl Svf {
    fn reset(&mut self) {
        self.ic1 = 0.0;
        self.ic2 = 0.0;
    }

    #[inline]
    fn lowpass(&mut self, x: f32, cutoff_hz: f32, q: f32, rate: f32) -> f32 {
        let fc = cutoff_hz.clamp(60.0, (rate * 0.45).max(120.0));
        let g = (std::f32::consts::PI * fc / rate).tan();
        let k = 1.0 / q.max(0.5);
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = x - self.ic2;
        let v1 = a1 * self.ic1 + a2 * v3;
        let v2 = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        if self.ic1.abs() < 1e-18 { self.ic1 = 0.0; }
        if self.ic2.abs() < 1e-18 { self.ic2 = 0.0; }
        v2
    }
}

const HISTORY_SECS: f32 = 1.5;
const WASH_DELAYS_44K: [usize; 4] = [1391, 1877, 2383, 2971];

pub struct TransportFxProcessor {
    rate: f32,
    channels: usize,
    seen_seq: u32,
    active_seq: u32,
    mode: Mode,
    effect: TransportEffect,
    pos_frames: f32,
    total_frames: f32,
    // pre-allocated stereo history ring for Echo / TapeStop / Rewind
    hist_l: Vec<f32>,
    hist_r: Vec<f32>,
    hist_idx: usize,
    tape_pos: f32,
    rewind_pos: f32,
    // short diffuse delays for FarAway & ReverbWash
    wash_l: [Vec<f32>; 4],
    wash_r: [Vec<f32>; 4],
    wash_idx: [usize; 4],
    // resonant SVF filters per side
    svf_l: Svf,
    svf_r: Svf,
    echo_lp_l: f32,
    echo_lp_r: f32,
    echo_delay_frames: usize,
}

impl TransportFxProcessor {
    pub fn new(rate: u32, channels: usize) -> Self {
        let r = rate.max(8_000) as f32;
        let hist_len = ((HISTORY_SECS * r).ceil() as usize).max(2048);
        let scale = r / 44_100.0;
        let w = |n: usize| vec![0.0f32; ((n as f32 * scale).round() as usize).max(16)];
        let echo_delay = ((0.25 * r).round() as usize).clamp(64, hist_len - 1);
        Self {
            rate: r,
            channels: channels.max(1),
            seen_seq: 0,
            active_seq: 0,
            mode: Mode::Idle,
            effect: TransportEffect::Off,
            pos_frames: 0.0,
            total_frames: r * 0.9,
            hist_l: vec![0.0; hist_len],
            hist_r: vec![0.0; hist_len],
            hist_idx: 0,
            tape_pos: 0.0,
            rewind_pos: 0.0,
            wash_l: [w(WASH_DELAYS_44K[0]), w(WASH_DELAYS_44K[1]), w(WASH_DELAYS_44K[2]), w(WASH_DELAYS_44K[3])],
            wash_r: [w(WASH_DELAYS_44K[0] + 19), w(WASH_DELAYS_44K[1] + 29), w(WASH_DELAYS_44K[2] + 37), w(WASH_DELAYS_44K[3] + 43)],
            wash_idx: [0; 4],
            svf_l: Svf::default(),
            svf_r: Svf::default(),
            echo_lp_l: 0.0,
            echo_lp_r: 0.0,
            echo_delay_frames: echo_delay,
        }
    }

    pub fn reset(&mut self) {
        self.mode = Mode::Idle;
        self.pos_frames = 0.0;
        self.hist_l.fill(0.0);
        self.hist_r.fill(0.0);
        self.hist_idx = 0;
        for w in self.wash_l.iter_mut().chain(self.wash_r.iter_mut()) {
            w.fill(0.0);
        }
        self.wash_idx = [0; 4];
        self.svf_l.reset();
        self.svf_r.reset();
        self.echo_lp_l = 0.0;
        self.echo_lp_r = 0.0;
    }

    #[inline]
    fn smoothstep(x: f32) -> f32 {
        let t = x.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    #[inline]
    fn tail_fade(p: f32) -> f32 {
        1.0 - Self::smoothstep(((p - 0.80) / 0.20).clamp(0.0, 1.0))
    }

    #[inline]
    fn sample_ring(buf: &[f32], pos: f32) -> f32 {
        let len = buf.len() as f32;
        let mut p = pos % len;
        if p < 0.0 {
            p += len;
        }
        let i0 = p.floor() as usize;
        let i1 = (i0 + 1) % buf.len();
        let frac = p - i0 as f32;
        buf[i0] * (1.0 - frac) + buf[i1] * frac
    }

    pub fn process(&mut self, ctrl: &TransportFxControl, samples: &mut [f32]) {
        let seq = ctrl.cmd_seq.load(Ordering::Acquire);
        if seq != self.seen_seq {
            self.seen_seq = seq;
            match ctrl.cmd_kind.load(Ordering::Acquire) {
                CMD_FADE_OUT => {
                    self.mode = Mode::FadeOut;
                    self.active_seq = seq;
                    self.effect = TransportEffect::from_u8(ctrl.effect.load(Ordering::Acquire));
                    self.total_frames = ((ctrl.duration_ms.load(Ordering::Acquire) as f32 * 0.001) * self.rate).max(64.0);
                    self.pos_frames = 0.0;
                    self.tape_pos = self.hist_idx as f32;
                    self.rewind_pos = self.hist_idx as f32;
                    for w in self.wash_l.iter_mut().chain(self.wash_r.iter_mut()) {
                        w.fill(0.0);
                    }
                    self.wash_idx = [0; 4];
                    self.echo_lp_l = 0.0;
                    self.echo_lp_r = 0.0;
                    self.svf_l.reset();
                    self.svf_r.reset();
                }
                CMD_FADE_IN => {
                    self.mode = Mode::FadeIn;
                    self.active_seq = seq;
                    self.effect = TransportEffect::from_u8(ctrl.effect.load(Ordering::Acquire));
                    self.total_frames = ((ctrl.duration_ms.load(Ordering::Acquire) as f32 * 0.001) * self.rate).max(64.0);
                    self.pos_frames = 0.0;
                    self.svf_l.reset();
                    self.svf_r.reset();
                }
                _ => {
                    self.mode = Mode::Idle;
                    self.pos_frames = 0.0;
                }
            }
        }

        let ch = self.channels;
        let frames = samples.len() / ch;
        let hlen = self.hist_l.len();

        // keep a rolling history buffer lightly updated only when idle with non-plain effects? No — keep 0% CPU when idle!
        if self.mode == Mode::Idle {
            return;
        }
        // stay silent after FadeOut finishes until main thread pauses/skips and cancels, preventing audio bursts
        if self.mode == Mode::HoldSilence {
            samples.fill(0.0);
            return;
        }

        for f in 0..frames {
            let base = f * ch;
            let in_l = samples[base];
            let in_r = if ch >= 2 { samples[base + 1] } else { in_l };
            let p = (self.pos_frames / self.total_frames).clamp(0.0, 1.0);

            let (out_l, out_r) = match self.mode {
                Mode::Idle => (in_l, in_r),
                Mode::HoldSilence => (0.0, 0.0),
                Mode::FadeIn => {
                    let env = Self::smoothstep(p);
                    let (mut l, mut r) = (in_l, in_r);
                    if matches!(self.effect, TransportEffect::FarAway | TransportEffect::FilterSweep) {
                        let cutoff = 220.0 * (18_000.0f32 / 220.0).powf(env);
                        let q = if self.effect == TransportEffect::FilterSweep { 1.4 } else { 0.71 };
                        l = self.svf_l.lowpass(l, cutoff, q, self.rate);
                        r = self.svf_r.lowpass(r, cutoff, q, self.rate);
                    }
                    (l * env, r * env)
                }
                Mode::FadeOut => match self.effect {
                    TransportEffect::Off => {
                        let g = 1.0 - Self::smoothstep(p);
                        (in_l * g, in_r * g)
                    }
                    TransportEffect::Echo => {
                        let dry_g = 1.0 - Self::smoothstep((p * 1.4).clamp(0.0, 1.0));
                        let r_idx = (self.hist_idx + hlen - self.echo_delay_frames) % hlen;
                        let dl = self.hist_l[r_idx];
                        let dr = self.hist_r[r_idx];
                        self.echo_lp_l += 0.35 * (dl - self.echo_lp_l);
                        self.echo_lp_r += 0.35 * (dr - self.echo_lp_r);
                        let feed_l = in_l * dry_g + self.echo_lp_l * 0.56;
                        let feed_r = in_r * dry_g + self.echo_lp_r * 0.56;
                        self.hist_l[self.hist_idx] = feed_l.clamp(-2.0, 2.0);
                        self.hist_r[self.hist_idx] = feed_r.clamp(-2.0, 2.0);
                        let tail = Self::tail_fade(p);
                        (feed_l * tail, feed_r * tail)
                    }
                    TransportEffect::Rewind => {
                        let speed = 0.6 + 1.8 * p;
                        // blend away from live audio during first 20%, then scrub backwards
                        self.hist_l[self.hist_idx] = in_l;
                        self.hist_r[self.hist_idx] = in_r;
                        self.rewind_pos -= speed;
                        let rl = Self::sample_ring(&self.hist_l, self.rewind_pos);
                        let rr = Self::sample_ring(&self.hist_r, self.rewind_pos);
                        let blend = Self::smoothstep((p * 4.0).clamp(0.0, 1.0));
                        let tail = Self::tail_fade(p);
                        ((in_l * (1.0 - blend) + rl * blend) * tail, (in_r * (1.0 - blend) + rr * blend) * tail)
                    }
                    TransportEffect::TapeStop => {
                        self.hist_l[self.hist_idx] = in_l;
                        self.hist_r[self.hist_idx] = in_r;
                        let rate_mult = (1.0 - p) * (1.0 - p);
                        self.tape_pos += rate_mult.max(0.03);
                        let tl = Self::sample_ring(&self.hist_l, self.tape_pos);
                        let tr = Self::sample_ring(&self.hist_r, self.tape_pos);
                        let cutoff = 18_000.0 * (1.0 - p * 0.85).max(0.08);
                        let fl = self.svf_l.lowpass(tl, cutoff, 0.71, self.rate);
                        let fr = self.svf_r.lowpass(tr, cutoff, 0.71, self.rate);
                        let tail = Self::tail_fade(p);
                        (fl * tail, fr * tail)
                    }
                    TransportEffect::FarAway => {
                        let cutoff = 18_000.0 * (420.0f32 / 18_000.0).powf(p);
                        let fl = self.svf_l.lowpass(in_l, cutoff, 0.71, self.rate);
                        let fr = self.svf_r.lowpass(in_r, cutoff, 0.71, self.rate);
                        let (wl, wr) = self.wash(fl, fr, 0.55 * p + 0.1);
                        let dist_g = 1.0 - Self::smoothstep((p * 0.92).clamp(0.0, 1.0));
                        ((fl * (1.0 - p * 0.65) + wl * p * 0.65) * dist_g, (fr * (1.0 - p * 0.65) + wr * p * 0.65) * dist_g)
                    }
                    TransportEffect::ReverbWash => {
                        let dry_g = 1.0 - Self::smoothstep((p * 1.35).clamp(0.0, 1.0));
                        let (wl, wr) = self.wash(in_l * dry_g, in_r * dry_g, 0.78);
                        let wet_mix = Self::smoothstep((p * 1.6).clamp(0.0, 1.0));
                        let tail = Self::tail_fade(p);
                        ((in_l * dry_g + wl * wet_mix * 0.9) * tail, (in_r * dry_g + wr * wet_mix * 0.9) * tail)
                    }
                    TransportEffect::FilterSweep => {
                        let cutoff = 16_000.0 * (180.0f32 / 16_000.0).powf(p);
                        let q = 0.8 + 3.2 * (p * std::f32::consts::PI).sin().max(0.0);
                        let fl = self.svf_l.lowpass(in_l, cutoff, q, self.rate);
                        let fr = self.svf_r.lowpass(in_r, cutoff, q, self.rate);
                        let tail = Self::tail_fade(p);
                        (fl * tail, fr * tail)
                    }
                },
            };

            self.hist_idx = (self.hist_idx + 1) % hlen;
            samples[base] = out_l.clamp(-2.0, 2.0);
            if ch >= 2 {
                samples[base + 1] = out_r.clamp(-2.0, 2.0);
            }

            self.pos_frames += 1.0;
            if self.pos_frames >= self.total_frames {
                if self.mode == Mode::FadeOut {
                    // hold silence cleanly after FadeOut completes across subsequent callbacks until pause/skip cancels
                    for rest in &mut samples[base + ch..] {
                        *rest = 0.0;
                    }
                    ctrl.done_seq.store(self.active_seq, Ordering::Release);
                    self.mode = Mode::HoldSilence;
                    break;
                } else {
                    self.mode = Mode::Idle;
                    break;
                }
            }
        }
    }

    #[inline]
    fn wash(&mut self, in_l: f32, in_r: f32, feedback: f32) -> (f32, f32) {
        let mut sum_l = 0.0f32;
        let mut sum_r = 0.0f32;
        for i in 0..4 {
            let idx = self.wash_idx[i];
            let dl = self.wash_l[i][idx];
            let dr = self.wash_r[i][idx];
            self.wash_l[i][idx] = (in_l * 0.35 + dl * feedback).clamp(-2.0, 2.0);
            self.wash_r[i][idx] = (in_r * 0.35 + dr * feedback).clamp(-2.0, 2.0);
            self.wash_idx[i] = (idx + 1) % self.wash_l[i].len();
            sum_l += dl;
            sum_r += dr;
        }
        (sum_l * 0.5, sum_r * 0.5)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_transport_fx_is_bit_identical() {
        let mut fx = TransportFxProcessor::new(48_000, 2);
        let ctrl = TransportFxControl::default();
        let orig = vec![0.4f32; 512];
        let mut buf = orig.clone();
        fx.process(&ctrl, &mut buf);
        assert_eq!(buf, orig);
    }

    #[test]
    fn every_effect_completes_fade_out_with_finite_samples() {
        for eff in TransportEffect::ALL {
            let mut fx = TransportFxProcessor::new(48_000, 2);
            let ctrl = TransportFxControl::default();
            let seq = ctrl.trigger_fade_out(eff, 150.0);
            let mut buf: Vec<f32> = (0..20_000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
            fx.process(&ctrl, &mut buf);
            assert_eq!(ctrl.done_seq(), seq, "effect {eff:?} should mark completion");
            assert!(buf.iter().all(|s| s.is_finite()), "effect {eff:?} emitted NaN/Inf");
            assert!(buf.last().copied().unwrap().abs() < 0.01, "effect {eff:?} should end near silence");
        }
    }

    #[test]
    fn fade_out_holds_silence_across_subsequent_callbacks_until_cancelled() {
        let mut fx = TransportFxProcessor::new(48_000, 2);
        let ctrl = TransportFxControl::default();
        let seq = ctrl.trigger_fade_out(TransportEffect::Off, 120.0);
        let mut buf: Vec<f32> = vec![0.5f32; 20_000];
        fx.process(&ctrl, &mut buf);
        assert_eq!(ctrl.done_seq(), seq);
        assert_eq!(buf.last().copied().unwrap(), 0.0);

        // subsequent callbacks before tick_playback polls done_seq must stay exact silence (zero burst)
        for _ in 0..4 {
            let mut next = vec![0.7f32; 1024];
            fx.process(&ctrl, &mut next);
            assert!(next.iter().all(|&s| s == 0.0), "expected HoldSilence across callbacks");
        }

        // cancel returns cleanly to passthrough
        ctrl.cancel();
        let orig = vec![0.3f32; 256];
        let mut after = orig.clone();
        fx.process(&ctrl, &mut after);
        assert_eq!(after, orig);
    }
}
