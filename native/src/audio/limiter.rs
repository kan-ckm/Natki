// look-ahead peak limiter and optional stereo-linked loudness compressor for the audio callback (zero heap allocations after construction)

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

const LOOKAHEAD_SECS: f64 = 0.005;
// slightly longer than one cycle of a 40 Hz bass wave so the limiter doesn't buzz between crests
const HOLD_SECS: f64 = 0.025;
const RELEASE_SECS: f64 = 0.15;
const CEILING: f64 = 0.9885; // -0.1 dBFS
const SETTLED: f64 = 1e-6;

const COMP_ATTACK_SECS: f32 = 0.015;
const COMP_RELEASE_SECS: f32 = 0.180;
const COMP_TOGGLE_SECS: f32 = 0.060;
const COMP_BLOCK: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoudnessParams {
    pub enabled: bool,
    pub boost_db: f32,
    pub compression: f32,
}

impl Default for LoudnessParams {
    fn default() -> Self {
        Self {
            enabled: false,
            boost_db: 2.0,
            compression: 0.40,
        }
    }
}

pub struct LoudnessControl {
    enabled: AtomicBool,
    boost_bits: AtomicU32,
    compression_bits: AtomicU32,
}

impl Default for LoudnessControl {
    fn default() -> Self {
        let d = LoudnessParams::default();
        Self {
            enabled: AtomicBool::new(d.enabled),
            boost_bits: AtomicU32::new(d.boost_db.to_bits()),
            compression_bits: AtomicU32::new(d.compression.to_bits()),
        }
    }
}

impl LoudnessControl {
    pub fn set(&self, params: LoudnessParams) {
        self.boost_bits
            .store(params.boost_db.clamp(0.0, 6.0).to_bits(), Ordering::Release);
        self.compression_bits
            .store(params.compression.clamp(0.0, 1.0).to_bits(), Ordering::Release);
        self.enabled.store(params.enabled, Ordering::Release);
    }

    pub fn get(&self) -> LoudnessParams {
        LoudnessParams {
            enabled: self.enabled.load(Ordering::Acquire),
            boost_db: f32::from_bits(self.boost_bits.load(Ordering::Acquire)),
            compression: f32::from_bits(self.compression_bits.load(Ordering::Acquire)),
        }
    }
}

// stereo/multi-channel linked compressor that gently lifts quiet passages for late-night listening
pub struct LoudnessCompressor {
    channels: usize,
    attack: f32,
    release: f32,
    toggle_step: f32,
    envelope: f32,
    gain: f32,
    amount: f32,
}

impl LoudnessCompressor {
    pub fn new(rate: u32, channels: usize) -> Self {
        let sr = rate.max(1) as f32;
        Self {
            channels: channels.max(1),
            attack: 1.0 - (-1.0 / (COMP_ATTACK_SECS * sr)).exp(),
            release: 1.0 - (-1.0 / (COMP_RELEASE_SECS * sr)).exp(),
            toggle_step: 1.0 / (COMP_TOGGLE_SECS * sr),
            envelope: 0.0,
            gain: 1.0,
            amount: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.envelope = 0.0;
        self.gain = 1.0;
    }

    pub fn process(&mut self, control: &LoudnessControl, buffer: &mut [f32]) {
        let params = control.get();
        // fast bypass: 0% extra work when disabled and fully faded out
        if !params.enabled && self.amount <= 1e-5 {
            self.amount = 0.0;
            return;
        }
        let ch = self.channels;
        let frames = buffer.len() / ch;
        if frames == 0 {
            return;
        }

        let target_amount = if params.enabled { 1.0f32 } else { 0.0f32 };
        let comp = params.compression.clamp(0.0, 1.0);
        let threshold = -10.0 - 24.0 * comp;
        let slope = 1.0 - 1.0 / (1.0 + 3.0 * comp);
        let makeup = if comp > 0.0 {
            -threshold * slope * 0.5
        } else {
            0.0
        };
        let boost = params.boost_db.clamp(0.0, 6.0);

        let mut f = 0;
        while f < frames {
            let block = COMP_BLOCK.min(frames - f);
            let level_db = 20.0 * self.envelope.max(1e-6).log10();
            let reduction = if comp > 0.0 && level_db > threshold {
                (threshold - level_db) * slope
            } else {
                0.0
            };
            let target_gain = 10f32.powf((boost + makeup + reduction) / 20.0);
            let gain_step = (target_gain - self.gain) / block as f32;

            for b in 0..block {
                let start = (f + b) * ch;
                let frame = &mut buffer[start..start + ch];
                let mut peak_in = 0.0f32;
                for &s in frame.iter() {
                    peak_in = peak_in.max(s.abs());
                }
                let coeff = if peak_in > self.envelope {
                    self.attack
                } else {
                    self.release
                };
                self.envelope += (peak_in - self.envelope) * coeff;
                self.gain += gain_step;
                self.amount = if target_amount > self.amount {
                    (self.amount + self.toggle_step).min(target_amount)
                } else {
                    (self.amount - self.toggle_step).max(target_amount)
                };
                let mix_gain = 1.0 + (self.gain - 1.0) * self.amount;
                for s in frame.iter_mut() {
                    *s *= mix_gain;
                }
            }
            f += block;
        }
    }
}

// catches peaks above -0.1 dBFS with 5 ms look-ahead, monotonic-deque minimum window, and smoothed gain ramp
pub struct PeakLimiter {
    channels: usize,
    window: usize,
    hold_frames: usize,
    release_step: f64,
    delay: Vec<f32>,
    delay_pos: usize,
    min_gain: Vec<f64>,
    min_frame: Vec<u64>,
    min_head: usize,
    min_size: usize,
    held: Vec<f64>,
    held_pos: usize,
    held_sum: f64,
    held_ones: usize,
    envelope: f64,
    hold_left: usize,
    frame: u64,
}

impl PeakLimiter {
    pub fn new(rate: u32, channels: usize) -> Self {
        let ch = channels.max(1);
        let sr = rate.max(1) as f64;
        let latency_frames = (sr * LOOKAHEAD_SECS).round().max(1.0) as usize;
        let window = latency_frames + 1;
        let hold_frames = (sr * HOLD_SECS).round() as usize;
        let release_step = 1.0 - (-1.0 / (RELEASE_SECS * sr)).exp();
        Self {
            channels: ch,
            window,
            hold_frames,
            release_step,
            delay: vec![0.0; latency_frames * ch],
            delay_pos: 0,
            min_gain: vec![1.0; window],
            min_frame: vec![0; window],
            min_head: 0,
            min_size: 0,
            held: vec![1.0; window],
            held_pos: 0,
            held_sum: window as f64,
            held_ones: window,
            envelope: 1.0,
            hold_left: 0,
            frame: 0,
        }
    }

    pub fn latency_frames(&self) -> usize {
        self.window - 1
    }

    pub fn reset(&mut self) {
        self.delay.fill(0.0);
        self.delay_pos = 0;
        self.min_head = 0;
        self.min_size = 0;
        self.held.fill(1.0);
        self.held_pos = 0;
        self.held_sum = self.window as f64;
        self.held_ones = self.window;
        self.envelope = 1.0;
        self.hold_left = 0;
        self.frame = 0;
    }

    pub fn process(&mut self, buffer: &mut [f32]) {
        let ch = self.channels;
        let frames = buffer.len() / ch;
        if frames == 0 {
            return;
        }
        // fast path when resting and nothing in this block exceeds the ceiling
        if self.envelope == 1.0
            && self.held_ones == self.window
            && buffer.iter().all(|s| s.is_finite() && s.abs() <= CEILING as f32)
        {
            self.delay_only(buffer, frames);
            return;
        }

        let delay_len = self.delay.len();
        for f in 0..frames {
            let start = f * ch;
            let mut peak = 0.0f64;
            for c in 0..ch {
                let s = buffer[start + c];
                let a = if s.is_finite() { s.abs() as f64 } else { 0.0 };
                if a > peak {
                    peak = a;
                }
            }
            let needed = if peak > CEILING { CEILING / peak } else { 1.0 };
            if needed < 1.0 {
                self.hold_left = self.hold_frames;
            } else if self.hold_left > 0 {
                self.hold_left -= 1;
            }
            let recovered = self.envelope + (1.0 - self.envelope) * self.release_step;
            let resting = if self.hold_left > 0 {
                self.envelope
            } else if recovered > 1.0 - SETTLED {
                1.0
            } else {
                recovered
            };
            self.envelope = needed.min(resting);

            let lowest = self.lowest_in_window(self.envelope);
            let gain = self.smooth(lowest) as f32;
            for c in 0..ch {
                let d = self.delay_pos + c;
                let late = self.delay[d];
                let cur = buffer[start + c];
                self.delay[d] = if cur.is_finite() { cur } else { 0.0 };
                buffer[start + c] = (late * gain).clamp(-1.0, 1.0);
            }
            self.delay_pos += ch;
            if self.delay_pos == delay_len {
                self.delay_pos = 0;
            }
            self.frame += 1;
        }
    }

    fn delay_only(&mut self, buffer: &mut [f32], frames: usize) {
        let ch = self.channels;
        let delay_len = self.delay.len();
        for f in 0..frames {
            let start = f * ch;
            for c in 0..ch {
                let d = self.delay_pos + c;
                let late = self.delay[d];
                self.delay[d] = buffer[start + c];
                buffer[start + c] = late;
            }
            self.delay_pos += ch;
            if self.delay_pos == delay_len {
                self.delay_pos = 0;
            }
        }
        self.frame += frames as u64;
        self.min_size = 0;
    }

    fn lowest_in_window(&mut self, value: f64) -> f64 {
        let w = self.window;
        while self.min_size > 0 && self.min_frame[self.min_head] + (w as u64) <= self.frame {
            self.min_head += 1;
            if self.min_head == w {
                self.min_head = 0;
            }
            self.min_size -= 1;
        }
        while self.min_size > 0 {
            let mut back = self.min_head + self.min_size - 1;
            if back >= w {
                back -= w;
            }
            if self.min_gain[back] < value {
                break;
            }
            self.min_size -= 1;
        }
        let mut slot = self.min_head + self.min_size;
        if slot >= w {
            slot -= w;
        }
        self.min_gain[slot] = value;
        self.min_frame[slot] = self.frame;
        self.min_size += 1;
        self.min_gain[self.min_head]
    }

    fn smooth(&mut self, gain: f64) -> f64 {
        let oldest = self.held[self.held_pos];
        if oldest == 1.0 {
            self.held_ones -= 1;
        }
        if gain == 1.0 {
            self.held_ones += 1;
        }
        self.held_sum += gain - oldest;
        self.held[self.held_pos] = gain;
        self.held_pos += 1;
        if self.held_pos == self.window {
            self.held_pos = 0;
        }
        if self.held_ones == self.window {
            self.held_sum = self.window as f64;
            return 1.0;
        }
        self.held_sum / self.window as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peak_limiter_tames_boosted_signal_without_exceeding_ceiling() {
        let rate = 48_000;
        let mut limiter = PeakLimiter::new(rate, 2);
        let mut buf: Vec<f32> = (0..4096)
            .flat_map(|i| {
                let t = i as f32 / rate as f32;
                let s = 2.5 * (2.0 * std::f32::consts::PI * 200.0 * t).sin();
                [s, s]
            })
            .collect();
        limiter.process(&mut buf);
        let max_out = buf.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
        assert!(max_out <= CEILING as f32 + 1e-3, "max_out={max_out} exceeded ceiling");
        assert!(max_out > 0.85, "limiter over-attenuated signal: max_out={max_out}");
    }

    #[test]
    fn peak_limiter_passes_quiet_signal_through_delayed() {
        let rate = 48_000;
        let mut limiter = PeakLimiter::new(rate, 2);
        let lat = limiter.latency_frames();
        let frames = lat + 512;
        let mut buf = vec![0.25f32; frames * 2];
        limiter.process(&mut buf);
        assert!(buf[..lat * 2].iter().all(|&s| s == 0.0));
        assert!(buf[lat * 2..].iter().all(|&s| (s - 0.25).abs() < 1e-6));
    }

    #[test]
    fn peak_limiter_reset_clears_delay_tail() {
        let mut limiter = PeakLimiter::new(48_000, 2);
        let mut loud = vec![0.5f32; 512];
        limiter.process(&mut loud);
        limiter.reset();
        let mut silence = vec![0.0f32; limiter.latency_frames() * 2];
        limiter.process(&mut silence);
        assert!(silence.iter().all(|&s| s == 0.0));
    }

    #[test]
    fn loudness_compressor_bypasses_when_off_and_lifts_when_on() {
        let ctrl = LoudnessControl::default();
        let mut comp = LoudnessCompressor::new(48_000, 2);
        let mut buf = vec![0.05f32; 1024];
        comp.process(&ctrl, &mut buf);
        assert!(buf.iter().all(|&s| s == 0.05));

        ctrl.set(LoudnessParams {
            enabled: true,
            boost_db: 3.0,
            compression: 0.6,
        });
        let mut quiet = vec![0.05f32; 8192 * 2];
        comp.process(&ctrl, &mut quiet);
        assert!(quiet.iter().all(|s| s.is_finite()));
        let tail = quiet[quiet.len() - 1].abs();
        assert!(tail > 0.07, "expected quiet passage to be lifted, got {tail}");
    }
}
