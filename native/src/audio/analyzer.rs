// offline EBU R128 loudness, ITU-R BS.1770 4x true peak, Blackman-Harris spectrogram, and fake-lossless fidelity analyzer

use super::stream::StreamBuffer;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub const SPEC_COLS: usize = 120;
pub const SPEC_ROWS: usize = 48;
pub const SPEC_FLOOR_DB: f32 = -96.0;
pub const SPEC_LOG_LOW_HZ: f32 = 25.0;

#[derive(Clone, Debug, PartialEq)]
pub enum FidelityVerdict {
    AuthenticLossless,
    Upsampled { cutoff_khz: f32 },
    LikelyTranscoded { cutoff_khz: f32 },
    Lossy { cutoff_khz: f32 },
}

impl FidelityVerdict {
    pub fn label(&self) -> &'static str {
        match self {
            Self::AuthenticLossless => "Authentic lossless",
            Self::Upsampled { .. } => "Upsampled source",
            Self::LikelyTranscoded { .. } => "Likely transcoded",
            Self::Lossy { .. } => "Lossy stream",
        }
    }

    pub fn is_warn(&self) -> bool {
        matches!(self, Self::Upsampled { .. } | Self::LikelyTranscoded { .. })
    }

    pub fn cutoff_khz(&self) -> Option<f32> {
        match self {
            Self::AuthenticLossless => None,
            Self::Upsampled { cutoff_khz }
            | Self::LikelyTranscoded { cutoff_khz }
            | Self::Lossy { cutoff_khz } => Some(*cutoff_khz),
        }
    }
}

#[derive(Clone, Debug)]
pub struct AudioAnalysisReport {
    pub sample_rate: u32,
    pub channels: usize,
    pub duration_secs: f32,
    pub integrated_lufs: f32,
    pub loudness_range_lu: f32,
    pub true_peak_dbtp: f32,
    pub overs: u64,
    pub crest_db: f32,
    pub dynamic_label: &'static str,
    pub verdict: FidelityVerdict,
    // [Bass, Low-mid, Mid, Presence, Air] normalized 0..1 relative to loudest band
    pub tone_bands: [f32; 5],
    // column-major SPEC_COLS * SPEC_ROWS quantized 0..255 log-frequency power
    pub spectrogram: Vec<u8>,
    pub cutoff_row_frac: Option<f32>,
}

// ITU-R BS.1770-4 K-weighting + EBU R128 gated loudness + Tech 3342 LRA
struct LoudnessMeter {
    rate: u32,
    channels: usize,
    shelf_b: [f64; 3],
    shelf_a: [f64; 3],
    high_a: [f64; 3],
    state: Vec<f64>,
    frames_seen: u64,
    sub_fill: usize,
    sub_energy: f64,
    sub_index: usize,
    next_boundary: u64,
    recent: [f64; 30],
    momentary: Vec<f64>,
    short_term: Vec<f64>,
}

impl LoudnessMeter {
    fn new(rate: u32, channels: usize) -> Self {
        let sr = rate.max(8_000) as f64;
        let pi = std::f64::consts::PI;

        let k1 = (pi * 1681.974450955533 / sr).tan();
        let vh = 10.0f64.powf(3.999843853973347 / 20.0);
        let vb = vh.powf(0.4996667741545416);
        let q1 = 0.7071752369554196;
        let a0_1 = 1.0 + k1 / q1 + k1 * k1;
        let shelf_b = [
            (vh + vb * k1 / q1 + k1 * k1) / a0_1,
            2.0 * (k1 * k1 - vh) / a0_1,
            (vh - vb * k1 / q1 + k1 * k1) / a0_1,
        ];
        let shelf_a = [1.0, 2.0 * (k1 * k1 - 1.0) / a0_1, (1.0 - k1 / q1 + k1 * k1) / a0_1];

        let k2 = (pi * 38.13547087602444 / sr).tan();
        let q2 = 0.5003270373238773;
        let a0_2 = 1.0 + k2 / q2 + k2 * k2;
        let high_a = [1.0, 2.0 * (k2 * k2 - 1.0) / a0_2, (1.0 - k2 / q2 + k2 * k2) / a0_2];

        Self {
            rate: rate.max(8_000),
            channels: channels.max(1),
            shelf_b,
            shelf_a,
            high_a,
            state: vec![0.0; channels.max(1) * 4],
            frames_seen: 0,
            sub_fill: 0,
            sub_energy: 0.0,
            sub_index: 0,
            next_boundary: (sr / 10.0).round() as u64,
            recent: [0.0; 30],
            momentary: Vec::with_capacity(2048),
            short_term: Vec::with_capacity(2048),
        }
    }

    fn add(&mut self, samples: &[f32]) {
        let ch = self.channels;
        let frames = samples.len() / ch;
        for f in 0..frames {
            let base = f * ch;
            let mut energy = 0.0;
            for c in 0..ch {
                let w = if ch >= 6 && c == 3 {
                    0.0
                } else if ch >= 6 && c >= 4 {
                    1.41
                } else {
                    1.0
                };
                if w == 0.0 {
                    continue;
                }
                let s = c * 4;
                let x = samples[base + c] as f64;
                let y1 = self.shelf_b[0] * x + self.state[s];
                self.state[s] = self.shelf_b[1] * x - self.shelf_a[1] * y1 + self.state[s + 1];
                self.state[s + 1] = self.shelf_b[2] * x - self.shelf_a[2] * y1;

                let y2 = y1 + self.state[s + 2];
                self.state[s + 2] = -2.0 * y1 - self.high_a[1] * y2 + self.state[s + 3];
                self.state[s + 3] = y1 - self.high_a[2] * y2;
                energy += w * y2 * y2;
            }
            self.sub_energy += energy;
            self.sub_fill += 1;
            self.frames_seen += 1;
            if self.frames_seen >= self.next_boundary {
                self.recent[self.sub_index % 30] = self.sub_energy / self.sub_fill.max(1) as f64;
                self.sub_index += 1;
                self.next_boundary = ((self.sub_index + 1) as f64 * self.rate as f64 / 10.0).round() as u64;
                self.sub_energy = 0.0;
                self.sub_fill = 0;
                if self.sub_index >= 4 {
                    self.momentary.push(self.mean_last(4));
                }
                if self.sub_index >= 30 {
                    self.short_term.push(self.mean_last(30));
                }
            }
        }
    }

    fn mean_last(&self, count: usize) -> f64 {
        let mut sum = 0.0;
        for i in 1..=count {
            sum += self.recent[(self.sub_index - i) % 30];
        }
        sum / count as f64
    }

    fn lufs(e: f64) -> f32 {
        if e <= 0.0 {
            -99.0
        } else {
            (-0.691 + 10.0 * e.log10()) as f32
        }
    }

    fn energy_of(lufs: f64) -> f64 {
        10.0f64.powf((lufs + 0.691) / 10.0)
    }

    fn finish(&self) -> (f32, f32) {
        let abs_gate = Self::energy_of(-70.0);
        // integrated loudness (-10 LU relative gate)
        let mut sum = 0.0;
        let mut cnt = 0usize;
        for &b in &self.momentary {
            if b > abs_gate {
                sum += b;
                cnt += 1;
            }
        }
        let integrated = if cnt == 0 {
            -99.0
        } else {
            let rel = Self::energy_of(Self::lufs(sum / cnt as f64) as f64 - 10.0);
            let (mut s2, mut c2) = (0.0, 0usize);
            for &b in &self.momentary {
                if b > abs_gate && b > rel {
                    s2 += b;
                    c2 += 1;
                }
            }
            if c2 == 0 { -99.0 } else { Self::lufs(s2 / c2 as f64) }
        };

        // LRA (Tech 3342: -20 LU relative gate, 95th - 10th percentile)
        let (mut ws, mut wc) = (0.0, 0usize);
        for &w in &self.short_term {
            if w > abs_gate {
                ws += w;
                wc += 1;
            }
        }
        let lra = if wc == 0 {
            0.0
        } else {
            let rel = Self::energy_of(Self::lufs(ws / wc as f64) as f64 - 20.0);
            let mut kept: Vec<f32> = self
                .short_term
                .iter()
                .copied()
                .filter(|&w| w > abs_gate && w > rel)
                .map(Self::lufs)
                .collect();
            if kept.len() < 2 {
                0.0
            } else {
                kept.sort_by(|a, b| a.total_cmp(b));
                let pct = |p: f32| -> f32 {
                    let pos = (kept.len() - 1) as f32 * p;
                    let lo = pos.floor() as usize;
                    let hi = (lo + 1).min(kept.len() - 1);
                    kept[lo] + (kept[hi] - kept[lo]) * (pos - lo as f32)
                };
                (pct(0.95) - pct(0.10)).max(0.0)
            }
        };
        (integrated, lra)
    }
}

// ITU-R BS.1770-4 Annex 2 48-tap 4-phase 4x oversampling FIR true peak meter
const TP_TAPS: usize = 12;
const TP_PHASES: [[f32; TP_TAPS]; 4] = [
    [0.0017089843750, 0.0109863281250, -0.0196533203125, 0.0332031250000, -0.0594482421875, 0.1373291015625, 0.9721679687500, -0.1022949218750, 0.0476074218750, -0.0266113281250, 0.0148925781250, -0.0083007812500],
    [-0.0291748046875, 0.0292968750000, -0.0517578125000, 0.0891113281250, -0.1665039062500, 0.4650878906250, 0.7797851562500, -0.2003173828125, 0.1015625000000, -0.0582275390625, 0.0330810546875, -0.0189208984375],
    [-0.0189208984375, 0.0330810546875, -0.0582275390625, 0.1015625000000, -0.2003173828125, 0.7797851562500, 0.4650878906250, -0.1665039062500, 0.0891113281250, -0.0517578125000, 0.0292968750000, -0.0291748046875],
    [-0.0083007812500, 0.0148925781250, -0.0266113281250, 0.0476074218750, -0.1022949218750, 0.9721679687500, 0.1373291015625, -0.0594482421875, 0.0332031250000, -0.0196533203125, 0.0109863281250, 0.0017089843750],
];

struct TruePeakMeter {
    hist: Vec<[f32; TP_TAPS * 2]>,
    heads: Vec<usize>,
    peak: f32,
    overs: u64,
}

impl TruePeakMeter {
    fn new(channels: usize) -> Self {
        let ch = channels.max(1);
        Self {
            hist: vec![[0.0; TP_TAPS * 2]; ch],
            heads: vec![0; ch],
            peak: 0.0,
            overs: 0,
        }
    }

    fn add(&mut self, samples: &[f32], channels: usize) {
        let ch = channels.min(self.hist.len()).max(1);
        let frames = samples.len() / ch;
        for f in 0..frames {
            let base = f * ch;
            for c in 0..ch {
                let x = samples[base + c];
                let h = if self.heads[c] == 0 { TP_TAPS - 1 } else { self.heads[c] - 1 };
                self.heads[c] = h;
                self.hist[c][h] = x;
                self.hist[c][h + TP_TAPS] = x;
                let win = &self.hist[c][h..h + TP_TAPS];
                for phase in &TP_PHASES {
                    let mut y = 0.0f32;
                    for t in 0..TP_TAPS {
                        y += phase[t] * win[t];
                    }
                    let lv = y.abs();
                    if lv > 1.0 {
                        self.overs += 1;
                    }
                    if lv > self.peak {
                        self.peak = lv;
                    }
                }
            }
        }
    }

    fn db_tp(&self) -> f32 {
        if self.peak <= 1e-10 { -99.0 } else { 20.0 * self.peak.log10() }
    }
}

// compact Blackman-Harris FFT spectrum + 120x48 spectrogram accumulator
struct SpectrumMeter {
    fft_size: usize,
    half: usize,
    nyquist: f32,
    bin_hz: f32,
    hop: usize,
    window: Vec<f32>,
    calibration: f32,
    re: Vec<f32>,
    im: Vec<f32>,
    cos_t: Vec<f32>,
    sin_t: Vec<f32>,
    rev: Vec<usize>,
    ring: Vec<f32>,
    written: u64,
    next_start: u64,
    avg_power: Vec<f64>,
    spectra: usize,
    log_lo: [f32; SPEC_ROWS],
    log_hi: [f32; SPEC_ROWS],
    power_buf: Vec<f32>,
    col_frames: Vec<(usize, [f32; SPEC_ROWS])>,
}

impl SpectrumMeter {
    fn new(rate: u32) -> Self {
        let fft_size: usize = if rate <= 48_000 { 2048 } else { 4096 };
        let half = fft_size / 2;
        let nyquist = rate.max(8_000) as f32 * 0.5;
        let bin_hz = rate.max(8_000) as f32 / fft_size as f32;
        let window: Vec<f32> = (0..fft_size)
            .map(|i| {
                let x = std::f64::consts::TAU * i as f64 / (fft_size - 1) as f64;
                (0.35875 - 0.48829 * x.cos() + 0.14128 * (2.0 * x).cos() - 0.01168 * (3.0 * x).cos()) as f32
            })
            .collect();
        let wsum: f32 = window.iter().sum();
        let calibration = 1.0 / (wsum * 0.5).powi(2);
        let bits = fft_size.trailing_zeros();
        let rev = (0..fft_size).map(|i| i.reverse_bits() >> (usize::BITS - bits)).collect();
        let cos_t = (0..half).map(|i| (std::f64::consts::TAU * i as f64 / fft_size as f64).cos() as f32).collect();
        let sin_t = (0..half).map(|i| (std::f64::consts::TAU * i as f64 / fft_size as f64).sin() as f32).collect();

        let ratio = (nyquist / SPEC_LOG_LOW_HZ).max(1.1) as f64;
        let mut log_lo = [0.0f32; SPEC_ROWS];
        let mut log_hi = [0.0f32; SPEC_ROWS];
        for r in 0..SPEC_ROWS {
            log_lo[r] = (SPEC_LOG_LOW_HZ as f64 * ratio.powf(r as f64 / SPEC_ROWS as f64)) as f32 / bin_hz;
            log_hi[r] = (SPEC_LOG_LOW_HZ as f64 * ratio.powf((r + 1) as f64 / SPEC_ROWS as f64)) as f32 / bin_hz;
        }

        Self {
            fft_size,
            half,
            nyquist,
            bin_hz,
            hop: fft_size,
            window,
            calibration,
            re: vec![0.0; fft_size],
            im: vec![0.0; fft_size],
            cos_t,
            sin_t,
            rev,
            ring: vec![0.0; fft_size],
            written: 0,
            next_start: 0,
            avg_power: vec![0.0; half + 1],
            spectra: 0,
            log_lo,
            log_hi,
            power_buf: vec![0.0; half + 1],
            col_frames: Vec::with_capacity(512),
        }
    }

    fn add(&mut self, samples: &[f32], channels: usize) {
        let ch = channels.max(1);
        let mask = self.fft_size - 1;
        let frames = samples.len() / ch;
        for f in 0..frames {
            let base = f * ch;
            let mono = if ch >= 2 {
                (samples[base] + samples[base + 1]) * 0.5
            } else {
                samples[base]
            };
            self.ring[self.written as usize & mask] = mono;
            self.written += 1;
            if self.written - self.next_start == self.fft_size as u64 {
                self.analyse_frame();
                self.next_start += self.hop as u64;
            }
        }
    }

    fn analyse_frame(&mut self) {
        let mask = self.fft_size - 1;
        let oldest = self.written as usize & mask;
        for i in 0..self.fft_size {
            let j = self.rev[i];
            self.re[j] = self.ring[(oldest + i) & mask] * self.window[i];
            self.im[j] = 0.0;
        }
        // in-place radix-2 Cooley-Tukey FFT
        let mut size = 2;
        while size <= self.fft_size {
            let hs = size / 2;
            let step = self.fft_size / size;
            let mut start = 0;
            while start < self.fft_size {
                let mut k = 0;
                for j in start..start + hs {
                    let c = self.cos_t[k];
                    let s = -self.sin_t[k];
                    let l = j + hs;
                    let tr = self.re[l] * c - self.im[l] * s;
                    let ti = self.re[l] * s + self.im[l] * c;
                    self.re[l] = self.re[j] - tr;
                    self.im[l] = self.im[j] - ti;
                    self.re[j] += tr;
                    self.im[j] += ti;
                    k += step;
                }
                start += size;
            }
            size *= 2;
        }

        let mut row_vals = [0.0f32; SPEC_ROWS];
        for k in 0..=self.half {
            let p = (self.re[k] * self.re[k] + self.im[k] * self.im[k]) * self.calibration;
            self.power_buf[k] = p;
            self.avg_power[k] += p as f64;
        }
        self.spectra += 1;

        for r in 0..SPEC_ROWS {
            let a = self.log_lo[r];
            let b = self.log_hi[r];
            row_vals[r] = if b - a < 1.0 {
                let x = (a + b) * 0.5;
                let i0 = (x.floor() as usize).min(self.half - 1);
                let u = x - i0 as f32;
                self.power_buf[i0] * (1.0 - u) + self.power_buf[i0 + 1] * u
            } else {
                let i0 = (a.floor() as usize).min(self.half);
                let i1 = (b.floor() as usize).min(self.half);
                let mut mx = 0.0f32;
                for &v in &self.power_buf[i0..=i1] {
                    if v > mx {
                        mx = v;
                    }
                }
                mx
            };
        }
        self.col_frames.push((self.spectra - 1, row_vals));
    }

    fn spectrogram(&self) -> Vec<u8> {
        let mut out = vec![0u8; SPEC_COLS * SPEC_ROWS];
        let total = self.col_frames.len();
        if total == 0 {
            return out;
        }
        for c in 0..SPEC_COLS {
            let s0 = c * total / SPEC_COLS;
            let s1 = (((c + 1) * total) / SPEC_COLS).max(s0 + 1).min(total);
            let cnt = (s1 - s0) as f32;
            for r in 0..SPEC_ROWS {
                let sum: f32 = self.col_frames[s0..s1].iter().map(|(_, v)| v[r]).sum();
                let p = (sum / cnt).max(1e-12);
                let db = 10.0 * p.log10();
                let q = ((db - SPEC_FLOOR_DB) / -SPEC_FLOOR_DB).clamp(0.0, 1.0);
                out[c * SPEC_ROWS + r] = (q * 255.0).round() as u8;
            }
        }
        out
    }

    fn avg_db(&self) -> Vec<f32> {
        let n = self.spectra.max(1) as f64;
        self.avg_power
            .iter()
            .map(|&p| {
                let m = p / n;
                if m <= 1e-14 { -140.0 } else { (10.0 * m.log10()) as f32 }
            })
            .collect()
    }

    fn tone_bands(&self, avg_db: &[f32]) -> [f32; 5] {
        let ranges = [
            (25.0f32, 160.0),
            (160.0, 600.0),
            (600.0, 2_500.0),
            (2_500.0, 8_000.0),
            (8_000.0, self.nyquist.min(20_000.0)),
        ];
        let mut raw = [-120.0f32; 5];
        for (idx, (lo, hi)) in ranges.iter().enumerate() {
            let i0 = ((lo / self.bin_hz).floor() as usize).clamp(1, self.half);
            let i1 = ((hi / self.bin_hz).ceil() as usize).clamp(i0, self.half);
            let sum: f32 = avg_db[i0..=i1].iter().copied().sum();
            raw[idx] = sum / (i1 - i0 + 1) as f32;
        }
        let max_db = raw.iter().copied().fold(-120.0f32, f32::max);
        let mut out = [0.0f32; 5];
        for i in 0..5 {
            out[i] = ((raw[i] - (max_db - 42.0)) / 42.0).clamp(0.05, 1.0);
        }
        out
    }

    fn detect_cutoff_hz(&self, avg_db: &[f32]) -> Option<f32> {
        let mid_lo = ((300.0 / self.bin_hz) as usize).clamp(1, self.half);
        let mid_hi = ((4_000.0 / self.bin_hz) as usize).clamp(mid_lo, self.half);
        let mid_mean = avg_db[mid_lo..=mid_hi].iter().sum::<f32>() / (mid_hi - mid_lo + 1) as f32;
        let floor_thresh = mid_mean - 38.0;
        let scan_lo = ((10_000.0 / self.bin_hz) as usize).clamp(1, self.half);
        if scan_lo >= self.half {
            return None;
        }
        // find the highest bin that still carries meaningful program energy above the floor
        let mut last_active = 0usize;
        for k in (scan_lo..=self.half).rev() {
            if avg_db[k] > floor_thresh {
                last_active = k;
                break;
            }
        }
        if last_active == 0 {
            return Some(10_000.0);
        }
        let cutoff_hz = last_active as f32 * self.bin_hz;
        // if energy extends within ~1.2 kHz of Nyquist (or past 20 kHz), no brick-wall cutoff detected
        if cutoff_hz >= (self.nyquist - 1_200.0).min(20_000.0) {
            None
        } else {
            Some(cutoff_hz)
        }
    }

    fn freq_to_row_frac(&self, hz: f32) -> f32 {
        let ratio = (self.nyquist / SPEC_LOG_LOW_HZ).max(1.1);
        ((hz.max(SPEC_LOG_LOW_HZ) / SPEC_LOG_LOW_HZ).ln() / ratio.ln()).clamp(0.0, 1.0)
    }
}

fn classify_fidelity(codec: &str, sample_rate: u32, cutoff_hz: Option<f32>) -> FidelityVerdict {
    let upper = codec.to_ascii_uppercase();
    let is_lossless = matches!(upper.as_str(), "FLAC" | "ALAC" | "WAV" | "PCM" | "AIFF" | "WV");
    match (is_lossless, cutoff_hz) {
        (true, None) => FidelityVerdict::AuthenticLossless,
        (true, Some(hz)) => {
            let khz = hz / 1000.0;
            if sample_rate > 48_000 && khz >= 20.0 {
                FidelityVerdict::Upsampled { cutoff_khz: khz }
            } else if khz < 18.5 {
                FidelityVerdict::LikelyTranscoded { cutoff_khz: khz }
            } else {
                FidelityVerdict::AuthenticLossless
            }
        }
        (false, Some(hz)) => FidelityVerdict::Lossy { cutoff_khz: hz / 1000.0 },
        (false, None) => FidelityVerdict::Lossy { cutoff_khz: (sample_rate as f32 * 0.5) / 1000.0 },
    }
}

fn dynamic_label(lra: f32, crest_db: f32) -> &'static str {
    if lra >= 9.0 || crest_db >= 14.0 {
        "Dynamic"
    } else if lra >= 5.0 || crest_db >= 10.0 {
        "Balanced"
    } else {
        "Loud / Compressed"
    }
}

// analyzes raw interleaved float PCM directly (used by unit tests and offline helpers)
#[cfg(test)]
pub fn analyze_pcm(samples: &[f32], sample_rate: u32, channels: usize, codec: &str) -> AudioAnalysisReport {
    let ch = channels.max(1);
    let mut loud = LoudnessMeter::new(sample_rate, ch);
    let mut tp = TruePeakMeter::new(ch);
    let mut spec = SpectrumMeter::new(sample_rate);
    loud.add(samples);
    tp.add(samples, ch);
    spec.add(samples, ch);

    let mut sum_sq = 0.0f64;
    for &s in samples {
        sum_sq += (s as f64) * (s as f64);
    }
    let rms = (sum_sq / samples.len().max(1) as f64).sqrt() as f32;
    let rms_db = if rms <= 1e-10 { -99.0 } else { 20.0 * rms.log10() };
    let true_peak_dbtp = tp.db_tp();
    let crest_db = (true_peak_dbtp - rms_db).max(0.0);
    let (integrated_lufs, loudness_range_lu) = loud.finish();
    let avg_db = spec.avg_db();
    let tone_bands = spec.tone_bands(&avg_db);
    let cutoff_hz = spec.detect_cutoff_hz(&avg_db);
    let cutoff_row_frac = cutoff_hz.map(|hz| spec.freq_to_row_frac(hz));
    let verdict = classify_fidelity(codec, sample_rate, cutoff_hz);
    let duration_secs = (samples.len() / ch) as f32 / sample_rate.max(1) as f32;

    AudioAnalysisReport {
        sample_rate,
        channels: ch,
        duration_secs,
        integrated_lufs,
        loudness_range_lu,
        true_peak_dbtp,
        overs: tp.overs,
        crest_db,
        dynamic_label: dynamic_label(loudness_range_lu, crest_db),
        verdict,
        tone_bands,
        spectrogram: spec.spectrogram(),
        cutoff_row_frac,
    }
}

pub fn analyze_buffer(
    source: Arc<StreamBuffer>,
    codec: &str,
    _claimed_rate: Option<u32>,
    cancel: &AtomicBool,
) -> Result<AudioAnalysisReport, String> {
    let (mut format, mut decoder, track_id, meta, sample_rate) = super::decode::open_demuxer_and_decoder(source)?;
    let channels = meta.channels.unwrap_or(2).max(1);

    let mut loud = LoudnessMeter::new(sample_rate, channels);
    let mut tp = TruePeakMeter::new(channels);
    let mut spec = SpectrumMeter::new(sample_rate);
    let mut scratch: Vec<f32> = Vec::new();
    let mut total_frames = 0u64;
    let mut sum_sq = 0.0f64;
    let mut total_samples = 0u64;

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Analysis cancelled.".into());
        }
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) | Err(_) => break,
        };
        if packet.track_id != track_id {
            continue;
        }
        let Ok(decoded) = decoder.decode(&packet) else { continue };
        let ch = decoded.spec().channels().count().max(1);
        scratch.clear();
        decoded.copy_to_vec_interleaved::<f32>(&mut scratch);
        let frames = scratch.len() / ch;
        if frames == 0 {
            continue;
        }
        loud.add(&scratch);
        tp.add(&scratch, ch);
        spec.add(&scratch, ch);
        for &s in &scratch {
            sum_sq += (s as f64) * (s as f64);
        }
        total_samples += scratch.len() as u64;
        total_frames += frames as u64;
    }

    if total_frames == 0 {
        return Err("No audio samples decoded.".into());
    }

    let rms = (sum_sq / total_samples.max(1) as f64).sqrt() as f32;
    let rms_db = if rms <= 1e-10 { -99.0 } else { 20.0 * rms.log10() };
    let true_peak_dbtp = tp.db_tp();
    let crest_db = (true_peak_dbtp - rms_db).max(0.0);
    let (integrated_lufs, loudness_range_lu) = loud.finish();
    let avg_db = spec.avg_db();
    let tone_bands = spec.tone_bands(&avg_db);
    let cutoff_hz = spec.detect_cutoff_hz(&avg_db);
    let cutoff_row_frac = cutoff_hz.map(|hz| spec.freq_to_row_frac(hz));
    let verdict = classify_fidelity(codec, sample_rate, cutoff_hz);

    Ok(AudioAnalysisReport {
        sample_rate,
        channels,
        duration_secs: total_frames as f32 / sample_rate.max(1) as f32,
        integrated_lufs,
        loudness_range_lu,
        true_peak_dbtp,
        overs: tp.overs,
        crest_db,
        dynamic_label: dynamic_label(loudness_range_lu, crest_db),
        verdict,
        tone_bands,
        spectrogram: spec.spectrogram(),
        cutoff_row_frac,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_wave_measures_expected_lufs_and_true_peak() {
        let rate = 48_000u32;
        let amp = 10.0f32.powf(-14.0 / 20.0);
        let frames = rate as usize * 3;
        let mut samples = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let s = (std::f32::consts::TAU * 1000.0 * i as f32 / rate as f32).sin() * amp;
            samples.push(s);
            samples.push(s);
        }
        let rep = analyze_pcm(&samples, rate, 2, "FLAC");
        assert!((rep.true_peak_dbtp - (-14.0)).abs() < 0.3, "tp={}", rep.true_peak_dbtp);
        assert!(rep.integrated_lufs > -16.5 && rep.integrated_lufs < -12.0, "lufs={}", rep.integrated_lufs);
        assert_eq!(rep.overs, 0);
    }

    #[test]
    fn detects_transcoded_lowpass_flac_vs_fullband_noise() {
        let rate = 44_100u32;
        let frames = rate as usize * 2;
        // simple deterministic pseudo-random white noise
        let mut seed = 0x1234_5678u32;
        let mut noise = Vec::with_capacity(frames * 2);
        for _ in 0..frames {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let s = ((seed >> 8) as f32 / 8_388_608.0 - 1.0) * 0.25;
            noise.push(s);
            noise.push(s);
        }
        let full = analyze_pcm(&noise, rate, 2, "FLAC");
        assert_eq!(full.verdict, FidelityVerdict::AuthenticLossless);

        // harsh multi-stage low-pass cutting everything above ~12 kHz
        let mut low = noise.clone();
        for _ in 0..6 {
            let mut prev = 0.0f32;
            for f in 0..frames {
                let x = low[f * 2];
                let y = prev + 0.55 * (x - prev);
                prev = y;
                low[f * 2] = y;
                low[f * 2 + 1] = y;
            }
        }
        let fake = analyze_pcm(&low, rate, 2, "FLAC");
        assert!(matches!(fake.verdict, FidelityVerdict::LikelyTranscoded { .. }), "got {:?}", fake.verdict);
    }
}
