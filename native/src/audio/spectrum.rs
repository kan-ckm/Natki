// lock-free, zero-allocation FFT spectrum tap read by the GPU visualizer on demand

use std::f32::consts::PI;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub const BANDS: usize = 24;
const FFT_SIZE: usize = 512;
const HOP_FRAMES: usize = 256;
const MIN_HZ: f32 = 38.0;
const MAX_HZ: f32 = 10_500.0;

pub struct SpectrumTap {
    enabled: AtomicBool,
    bands: [AtomicU32; BANDS],
    bass: AtomicU32,
    vocal: AtomicU32,
}

impl Default for SpectrumTap {
    fn default() -> Self {
        Self::new()
    }
}

impl SpectrumTap {
    pub const fn new() -> Self {
        #[allow(clippy::declare_interior_mutable_const)]
        const ZERO: AtomicU32 = AtomicU32::new(0);
        Self {
            enabled: AtomicBool::new(false),
            bands: [ZERO; BANDS],
            bass: AtomicU32::new(0),
            vocal: AtomicU32::new(0),
        }
    }

    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Release);
        if !on {
            self.clear();
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    pub fn clear(&self) {
        for slot in &self.bands {
            slot.store(0, Ordering::Relaxed);
        }
        self.bass.store(0, Ordering::Relaxed);
        self.vocal.store(0, Ordering::Relaxed);
    }

    pub fn read(&self) -> ([f32; BANDS], f32, f32) {
        let mut out = [0.0f32; BANDS];
        for (dst, slot) in out.iter_mut().zip(self.bands.iter()) {
            *dst = f32::from_bits(slot.load(Ordering::Relaxed));
        }
        let bass = f32::from_bits(self.bass.load(Ordering::Relaxed));
        let vocal = f32::from_bits(self.vocal.load(Ordering::Relaxed));
        (out, bass, vocal)
    }

    fn write(&self, bands: &[f32; BANDS], bass: f32, vocal: f32) {
        for (slot, &v) in self.bands.iter().zip(bands.iter()) {
            slot.store(v.to_bits(), Ordering::Relaxed);
        }
        self.bass.store(bass.to_bits(), Ordering::Relaxed);
        self.vocal.store(vocal.to_bits(), Ordering::Relaxed);
    }
}

// fixed-size FFT analyzer owned exclusively by the cpal callback thread (no heap allocations after construction)
pub(crate) struct SpectrumAnalyzer {
    window: [f32; FFT_SIZE],
    edges: [usize; BANDS + 1],
    ring: [f32; FFT_SIZE],
    re: [f32; FFT_SIZE],
    im: [f32; FFT_SIZE],
    smoothed: [f32; BANDS],
    write_pos: usize,
    since_fft: usize,
    was_active: bool,
}

impl SpectrumAnalyzer {
    pub(crate) fn new(sample_rate: u32) -> Self {
        let mut window = [0.0f32; FFT_SIZE];
        let denom = (FFT_SIZE - 1) as f32;
        for (i, w) in window.iter_mut().enumerate() {
            *w = 0.5 * (1.0 - (2.0 * PI * i as f32 / denom).cos());
        }

        let sr = (sample_rate.max(8_000)) as f32;
        let nyquist = (sr * 0.5).max(MIN_HZ * 2.0);
        let max_hz = MAX_HZ.min(nyquist * 0.96);
        let ratio = max_hz / MIN_HZ;
        let max_bin = FFT_SIZE / 2 - 1;
        let mut edges = [1usize; BANDS + 1];
        for (i, edge) in edges.iter_mut().enumerate() {
            let hz = MIN_HZ * ratio.powf(i as f32 / BANDS as f32);
            let bin = ((hz * FFT_SIZE as f32) / sr).round() as usize;
            *edge = bin.clamp(1, max_bin);
        }
        for i in 1..=BANDS {
            if edges[i] <= edges[i - 1] {
                edges[i] = (edges[i - 1] + 1).min(max_bin);
            }
        }

        Self {
            window,
            edges,
            ring: [0.0; FFT_SIZE],
            re: [0.0; FFT_SIZE],
            im: [0.0; FFT_SIZE],
            smoothed: [0.0; BANDS],
            write_pos: 0,
            since_fft: 0,
            was_active: false,
        }
    }

    pub(crate) fn push_interleaved(&mut self, tap: &SpectrumTap, samples: &[f32], channels: usize) {
        if !tap.is_enabled() {
            if self.was_active {
                self.smoothed = [0.0; BANDS];
                self.ring = [0.0; FFT_SIZE];
                self.since_fft = 0;
                self.was_active = false;
                tap.clear();
            }
            return;
        }
        self.was_active = true;
        let ch = channels.max(1);
        let inv_ch = 1.0 / ch as f32;
        for frame in samples.chunks_exact(ch) {
            let mut mono = 0.0f32;
            for &s in frame {
                mono += s;
            }
            self.ring[self.write_pos] = mono * inv_ch;
            self.write_pos = (self.write_pos + 1) & (FFT_SIZE - 1);
            self.since_fft += 1;
            if self.since_fft >= HOP_FRAMES {
                self.since_fft = 0;
                self.compute(tap);
            }
        }
    }

    fn compute(&mut self, tap: &SpectrumTap) {
        for i in 0..FFT_SIZE {
            let idx = (self.write_pos + i) & (FFT_SIZE - 1);
            self.re[i] = self.ring[idx] * self.window[i];
            self.im[i] = 0.0;
        }
        fft_in_place(&mut self.re, &mut self.im);

        let scale = 2.0 / (FFT_SIZE as f32 * 0.5);
        let mut raw_bands = [0.0f32; BANDS];
        for (b, slot) in raw_bands.iter_mut().enumerate() {
            let lo = self.edges[b];
            let hi = self.edges[b + 1].max(lo + 1).min(FFT_SIZE / 2);
            let mut sum_sq = 0.0f32;
            let count = (hi - lo).max(1) as f32;
            for k in lo..hi {
                let r = self.re[k];
                let im = self.im[k];
                sum_sq += r * r + im * im;
            }
            let rms = (sum_sq / count).sqrt() * scale;
            let db = 20.0 * rms.max(1e-6).log10();
            // pink-noise tilt compensation keeps mids and highs alive alongside bass
            let tilt_db = (b as f32 / (BANDS - 1) as f32) * 14.0;
            *slot = ((db + tilt_db + 56.0) / 48.0).clamp(0.0, 1.0).powf(0.85);
        }
        // gentle 3-tap spatial smoothing for organic wave motion across neighboring bars
        for b in 0..BANDS {
            let left = raw_bands[b.saturating_sub(1)];
            let cur = raw_bands[b];
            let right = raw_bands[(b + 1).min(BANDS - 1)];
            let norm = (0.18 * left + 0.64 * cur + 0.18 * right).clamp(0.0, 1.0);
            let prev = self.smoothed[b];
            let next = if norm > prev {
                prev + (norm - prev) * 0.65
            } else {
                prev + (norm - prev) * 0.25
            };
            self.smoothed[b] = if next < 0.002 { 0.0 } else { next };
        }

        let bass = (self.smoothed[0..5].iter().sum::<f32>() / 5.0).clamp(0.0, 1.0);
        let vocal = (self.smoothed[6..15].iter().sum::<f32>() / 9.0).clamp(0.0, 1.0);
        tap.write(&self.smoothed, bass, vocal);
    }
}

fn fft_in_place(re: &mut [f32; FFT_SIZE], im: &mut [f32; FFT_SIZE]) {
    let n = FFT_SIZE;
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    let mut len = 2usize;
    while len <= n {
        let ang = -2.0 * PI / len as f32;
        let wlen_r = ang.cos();
        let wlen_i = ang.sin();
        let half = len / 2;
        let mut i = 0usize;
        while i < n {
            let mut wr = 1.0f32;
            let mut wi = 0.0f32;
            for k in 0..half {
                let u_r = re[i + k];
                let u_i = im[i + k];
                let v_r = re[i + k + half] * wr - im[i + k + half] * wi;
                let v_i = re[i + k + half] * wi + im[i + k + half] * wr;
                re[i + k] = u_r + v_r;
                im[i + k] = u_i + v_i;
                re[i + k + half] = u_r - v_r;
                im[i + k + half] = u_i - v_i;
                let next_wr = wr * wlen_r - wi * wlen_i;
                wi = wr * wlen_i + wi * wlen_r;
                wr = next_wr;
            }
            i += len;
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_buffer(hz: f32, rate: u32, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|i| (2.0 * PI * hz * i as f32 / rate as f32).sin() * 0.8)
            .collect()
    }

    #[test]
    fn silence_and_disabled_tap_stay_zero() {
        let tap = SpectrumTap::new();
        let mut analyzer = SpectrumAnalyzer::new(48_000);
        let wave = sine_buffer(120.0, 48_000, 2048);
        analyzer.push_interleaved(&tap, &wave, 1);
        assert_eq!(tap.read(), ([0.0; BANDS], 0.0, 0.0));

        tap.set_enabled(true);
        let silence = vec![0.0f32; 2048];
        analyzer.push_interleaved(&tap, &silence, 1);
        let (bands, bass, vocal) = tap.read();
        assert!(bands.iter().all(|&b| b == 0.0));
        assert_eq!(bass, 0.0);
        assert_eq!(vocal, 0.0);
    }

    #[test]
    fn bass_and_vocal_sines_land_in_expected_ranges() {
        let tap = SpectrumTap::new();
        tap.set_enabled(true);
        let mut analyzer = SpectrumAnalyzer::new(48_000);

        let low = sine_buffer(110.0, 48_000, 2048);
        analyzer.push_interleaved(&tap, &low, 1);
        let (low_bands, low_bass, low_vocal) = tap.read();
        assert!(low_bass > low_vocal, "110 Hz should excite bass ({low_bass}) over vocal ({low_vocal})");
        assert!(low_bands[0..5].iter().copied().fold(0.0, f32::max) > 0.4);

        let mid = sine_buffer(1_200.0, 48_000, 4096);
        analyzer.push_interleaved(&tap, &mid, 1);
        let (_mid_bands, mid_bass, mid_vocal) = tap.read();
        assert!(mid_vocal > mid_bass, "1.2 kHz should excite vocal ({mid_vocal}) over bass ({mid_bass})");
        assert!(mid_vocal > 0.15);

        tap.set_enabled(false);
        analyzer.push_interleaved(&tap, &mid, 1);
        assert_eq!(tap.read(), ([0.0; BANDS], 0.0, 0.0));
    }
}
