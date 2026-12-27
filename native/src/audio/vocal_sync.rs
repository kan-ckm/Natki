// offline vocal-activity analyzer and lyrics auto-sync offset finder (ported from Mochy VocalActivity.kt + LyricsAligner.kt)

use super::stream::StreamBuffer;
use natki_core::lyrics::models::LyricLine;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const TARGET_RATE: usize = 16_000;
const FRAME_MS: usize = 10;
const FFT_SIZE: usize = 512;
const HOP_SIZE: usize = 160;
const BINS: usize = FFT_SIZE / 2 + 1;
const MIN_FRAMES: usize = 400; // 4 s minimum for synthetic tests / short clips
const MAX_OFFSET_MS: i32 = 10_000;

#[derive(Clone, Debug)]
pub struct VocalActivity {
    pub presence: Vec<f32>,
    pub onsets: Vec<f32>,
    pub origin_ms: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AutoSyncResult {
    pub offset_ms: i32,
    pub confidence: f32,
    pub sure: bool,
    pub drift_ms: Option<i32>,
    pub strong_lines: usize,
    pub total_lines: usize,
}

struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl Biquad {
    fn lowpass(rate: f32, cutoff_hz: f32, q: f32) -> Self {
        let k = (std::f32::consts::PI * cutoff_hz / rate.max(8_000.0)).tan();
        let norm = 1.0 / (1.0 + k / q + k * k);
        let b0 = k * k * norm;
        Self {
            b0,
            b1: 2.0 * b0,
            b2: b0,
            a1: 2.0 * (k * k - 1.0) * norm,
            a2: (1.0 - k / q + k * k) * norm,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

struct VocalAnalyzer {
    rate: u32,
    filtering: bool,
    step: f64,
    pos: f64,
    lp_l: [Biquad; 2],
    lp_r: [Biquad; 2],
    prev_l: f32,
    prev_r: f32,
    mid_ring: [f32; FFT_SIZE],
    side_ring: [f32; FFT_SIZE],
    write_idx: usize,
    total_samples: u64,
    window: [f32; FFT_SIZE],
    cos_t: [f32; FFT_SIZE / 2],
    sin_t: [f32; FFT_SIZE / 2],
    rev: [usize; FFT_SIZE],
    re: [f32; FFT_SIZE],
    im: [f32; FFT_SIZE],
    prev_log: [f32; BINS],
    energy_db: Vec<f32>,
    share: Vec<f32>,
    tonality: Vec<f32>,
    flux: Vec<f32>,
}

impl VocalAnalyzer {
    fn new(rate: u32) -> Self {
        let r = rate.max(8_000) as f32;
        let filtering = rate > TARGET_RATE as u32;
        let mut window = [0.0f32; FFT_SIZE];
        for (i, w) in window.iter_mut().enumerate() {
            *w = (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / (FFT_SIZE - 1) as f64).cos()) as f32;
        }
        let mut cos_t = [0.0f32; FFT_SIZE / 2];
        let mut sin_t = [0.0f32; FFT_SIZE / 2];
        for i in 0..FFT_SIZE / 2 {
            let a = std::f64::consts::TAU * i as f64 / FFT_SIZE as f64;
            cos_t[i] = a.cos() as f32;
            sin_t[i] = a.sin() as f32;
        }
        let mut rev = [0usize; FFT_SIZE];
        let bits = FFT_SIZE.trailing_zeros();
        for (i, slot) in rev.iter_mut().enumerate() {
            *slot = i.reverse_bits() >> (usize::BITS - bits);
        }
        Self {
            rate: rate.max(8_000),
            filtering,
            step: r as f64 / TARGET_RATE as f64,
            pos: 0.0,
            lp_l: [Biquad::lowpass(r, 6500.0, 0.5412), Biquad::lowpass(r, 6500.0, 1.3066)],
            lp_r: [Biquad::lowpass(r, 6500.0, 0.5412), Biquad::lowpass(r, 6500.0, 1.3066)],
            prev_l: 0.0,
            prev_r: 0.0,
            mid_ring: [0.0; FFT_SIZE],
            side_ring: [0.0; FFT_SIZE],
            write_idx: 0,
            total_samples: 0,
            window,
            cos_t,
            sin_t,
            rev,
            re: [0.0; FFT_SIZE],
            im: [0.0; FFT_SIZE],
            prev_log: [0.0; BINS],
            energy_db: Vec::with_capacity(8192),
            share: Vec::with_capacity(8192),
            tonality: Vec::with_capacity(8192),
            flux: Vec::with_capacity(8192),
        }
    }

    fn feed(&mut self, samples: &[f32], channels: usize) {
        let ch = channels.max(1);
        let frames = samples.len() / ch;
        for f in 0..frames {
            let base = f * ch;
            let mut l = samples[base];
            let mut r = if ch >= 2 { samples[base + 1] } else { l };
            if self.filtering {
                let l0 = self.lp_l[0].process(l);
                l = self.lp_l[1].process(l0);
                let r0 = self.lp_r[0].process(r);
                r = self.lp_r[1].process(r0);
            }
            while self.pos <= 1.0 {
                let t = self.pos as f32;
                let sl = self.prev_l + (l - self.prev_l) * t;
                let sr = self.prev_r + (r - self.prev_r) * t;
                self.push_16k((sl + sr) * 0.5, (sl - sr) * 0.5);
                self.pos += self.step;
            }
            self.pos -= 1.0;
            self.prev_l = l;
            self.prev_r = r;
        }
    }

    fn push_16k(&mut self, mid: f32, side: f32) {
        self.mid_ring[self.write_idx] = mid;
        self.side_ring[self.write_idx] = side;
        self.write_idx = (self.write_idx + 1) & (FFT_SIZE - 1);
        self.total_samples += 1;
        if self.total_samples >= FFT_SIZE as u64 && (self.total_samples - FFT_SIZE as u64) % HOP_SIZE as u64 == 0 {
            self.analyze_frame();
        }
    }

    fn analyze_frame(&mut self) {
        let _ = self.rate;
        for i in 0..FFT_SIZE {
            let at = (self.write_idx + i) & (FFT_SIZE - 1);
            let j = self.rev[i];
            self.re[j] = self.mid_ring[at] * self.window[i];
            self.im[j] = self.side_ring[at] * self.window[i];
        }
        let mut size = 2;
        while size <= FFT_SIZE {
            let hs = size / 2;
            let step = FFT_SIZE / size;
            let mut start = 0;
            while start < FFT_SIZE {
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

        let hz_per_bin = TARGET_RATE as f32 / FFT_SIZE as f32;
        let band_lo = (250.0 / hz_per_bin) as usize;
        let band_hi = (4000.0 / hz_per_bin) as usize;
        let tonal_lo = (300.0 / hz_per_bin) as usize;
        let tonal_hi = (3000.0 / hz_per_bin) as usize;

        let mut band_energy = 0.0f32;
        let mut all_energy = 0.0f32;
        let mut rise = 0.0f32;
        let mut log_sum = 0.0f32;
        let mut flat_energy = 0.0f32;
        let mut flat_bins = 0usize;

        for bin in 1..BINS {
            let mirror = FFT_SIZE - bin;
            let (a, b, c, d) = (self.re[bin], self.im[bin], self.re[mirror], self.im[mirror]);
            let mid_re = (a + c) * 0.5;
            let mid_im = (b - d) * 0.5;
            let side_re = (b + d) * 0.5;
            let side_im = (c - a) * 0.5;
            let mid_p = mid_re * mid_re + mid_im * mid_im;
            let side_p = side_re * side_re + side_im * side_im;
            all_energy += mid_p;
            let centered = (mid_p - 0.60 * side_p).max(0.18 * mid_p);

            if bin >= band_lo && bin <= band_hi {
                let hz = bin as f32 * hz_per_bin;
                let w = if (300.0..=3400.0).contains(&hz) { 1.0 } else { 0.5 };
                band_energy += centered * w;
                let comp = (1.0 + 1000.0 * centered.sqrt()).ln();
                let up = comp - self.prev_log[bin];
                if up > 0.0 {
                    rise += up;
                }
                self.prev_log[bin] = comp;
            }
            if bin >= tonal_lo && bin <= tonal_hi {
                log_sum += (centered + 1e-10).ln();
                flat_energy += centered;
                flat_bins += 1;
            }
        }
        self.energy_db.push(10.0 * (band_energy + 1e-10).log10());
        self.share.push(if all_energy > 0.0 { band_energy / all_energy } else { 0.0 });
        let flatness = if flat_bins > 0 && flat_energy > 0.0 {
            ((log_sum / flat_bins as f32).exp() / (flat_energy / flat_bins as f32)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.tonality.push(1.0 - flatness);
        self.flux.push(rise / (band_hi - band_lo + 1) as f32);
    }

    fn finish(self) -> Option<VocalActivity> {
        let frames = self.energy_db.len();
        if frames < MIN_FRAMES {
            return None;
        }
        let e = normalized(&self.energy_db);
        let s = normalized(&self.share);
        let t = normalized(&self.tonality);
        let raw: Vec<f32> = (0..frames).map(|i| 0.6 * e[i] + 0.2 * s[i] + 0.2 * t[i]).collect();
        let presence = moving_avg(&raw, 3);
        let onsets = onset_envelope(&self.flux);
        let origin_ms = FFT_SIZE as f32 * 0.5 * 1000.0 / TARGET_RATE as f32;
        Some(VocalActivity { presence, onsets, origin_ms })
    }
}

fn percentile(vals: &[f32], frac: f32) -> f32 {
    if vals.is_empty() {
        return 0.0;
    }
    let mut s = vals.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    let idx = ((s.len() as f32 * frac) as usize).min(s.len() - 1);
    s[idx]
}

fn normalized(vals: &[f32]) -> Vec<f32> {
    let lo = percentile(vals, 0.15);
    let hi = percentile(vals, 0.97);
    let span = hi - lo;
    if span <= 1e-6 {
        return vec![0.0; vals.len()];
    }
    vals.iter().map(|&v| ((v - lo) / span).clamp(0.0, 1.0)).collect()
}

fn moving_avg(vals: &[f32], radius: usize) -> Vec<f32> {
    let mut prefix = vec![0.0f64; vals.len() + 1];
    for (i, &v) in vals.iter().enumerate() {
        prefix[i + 1] = prefix[i] + v as f64;
    }
    (0..vals.len())
        .map(|i| {
            let a = i.saturating_sub(radius);
            let b = (i + radius + 1).min(vals.len());
            ((prefix[b] - prefix[a]) / (b - a) as f64) as f32
        })
        .collect()
}

fn onset_envelope(raw: &[f32]) -> Vec<f32> {
    let half = 25usize;
    let mut prefix = vec![0.0f64; raw.len() + 1];
    for (i, &v) in raw.iter().enumerate() {
        prefix[i + 1] = prefix[i] + v as f64;
    }
    let mut out: Vec<f32> = (0..raw.len())
        .map(|i| {
            let a = i.saturating_sub(half);
            let b = (i + half + 1).min(raw.len());
            let mean = ((prefix[b] - prefix[a]) / (b - a) as f64) as f32;
            (raw[i] - mean).max(0.0)
        })
        .collect();
    let top = percentile(&out, 0.98);
    if top > 1e-6 {
        for v in &mut out {
            *v = (*v / top).min(1.0);
        }
    }
    out
}

fn zscore(vals: &[f32]) -> Vec<f32> {
    if vals.is_empty() {
        return Vec::new();
    }
    let mean = vals.iter().sum::<f32>() / vals.len() as f32;
    let var = vals.iter().map(|&v| (v - mean) * (v - mean)).sum::<f32>() / vals.len() as f32;
    let dev = var.sqrt();
    if dev <= 1e-4 {
        return vec![0.0; vals.len()];
    }
    vals.iter().map(|&v| (v - mean) / dev).collect()
}

fn downsample(vals: &[f32], factor: usize) -> Vec<f32> {
    (0..vals.len() / factor)
        .map(|i| vals[i * factor..(i + 1) * factor].iter().sum::<f32>() / factor as f32)
        .collect()
}

fn correlate(heard: &[f32], wanted: &[f32], shift: isize) -> f32 {
    let start = 0isize.max(-shift);
    let end = (heard.len() as isize).min(wanted.len() as isize - shift);
    if end <= start {
        return 0.0;
    }
    let mut sum = 0.0f64;
    for f in start..end {
        sum += heard[f as usize] as f64 * wanted[(f + shift) as usize] as f64;
    }
    (sum / (end - start) as f64) as f32
}

fn correlate_window(heard: &[f32], wanted: &[f32], shift: isize, from: isize, to: isize) -> f32 {
    let start = from.max(0).max(shift);
    let end = to.min(wanted.len() as isize).min(heard.len() as isize + shift);
    if end <= start {
        return 0.0;
    }
    let mut sum = 0.0f64;
    for g in start..end {
        sum += heard[(g - shift) as usize] as f64 * wanted[g as usize] as f64;
    }
    (sum / (end - start) as f64) as f32
}

fn syllables(text: &str) -> usize {
    let mut count = 0usize;
    let mut in_v = false;
    for ch in text.chars() {
        let lower = ch.to_ascii_lowercase();
        let is_cjk = matches!(ch as u32, 0x3040..=0x30FF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF);
        let is_vowel = matches!(
            lower,
            'a' | 'e' | 'i' | 'o' | 'u' | 'y'
                | 'à'..='å' | 'æ' | 'è'..='ë' | 'ì'..='ï' | 'ò'..='ö' | 'ø'..='ü' | 'ý' | 'ÿ'
                | 'ă' | 'ơ' | 'ư' | 'ạ'..='ỹ'
                | 'À'..='Å' | 'È'..='Ë' | 'Ì'..='Ï' | 'Ò'..='Ö' | 'Ù'..='Ü' | 'Ý'
                | 'Ă' | 'Ơ' | 'Ư' | 'Ạ'..='Ỹ'
        );
        if is_cjk {
            count += 1;
            in_v = false;
        } else if is_vowel {
            if !in_v {
                count += 1;
            }
            in_v = true;
        } else {
            in_v = false;
        }
    }
    count.max(1)
}

const LEGATO_GAP_MS: i64 = 120;

fn expected_singing(lines: &[LyricLine]) -> Option<(Vec<f32>, Vec<f32>, Vec<(i64, i64)>, bool)> {
    let sung: Vec<&LyricLine> = lines.iter().filter(|l| !l.text.trim().is_empty()).collect();
    if sung.len() < 4 {
        return None;
    }
    let by_word = sung.iter().filter(|l| !l.words.is_empty()).count() * 2 >= sung.len();
    let mut spans = Vec::with_capacity(sung.len());
    let mut segs = Vec::new();
    let mut starts = Vec::new();
    for (i, line) in sung.iter().enumerate() {
        let timed_words: Vec<_> = line.words.iter().filter(|w| !w.text.trim().is_empty() && w.end > w.start).collect();
        if !timed_words.is_empty() {
            let first = (timed_words.first()?.start * 1000.0) as i64;
            let last = (timed_words.last()?.end * 1000.0) as i64;
            let mut prev_end = -1i64;
            for w in timed_words {
                let raw_a = (w.start * 1000.0) as i64;
                let b = (w.end * 1000.0).max(w.start * 1000.0 + 50.0) as i64;
                // a quick breath between adjacent words still reads as one continuous vocal phrase
                let a = if prev_end >= 0 && raw_a > prev_end && raw_a - prev_end <= LEGATO_GAP_MS {
                    prev_end
                } else {
                    raw_a
                };
                segs.push((a, b));
                starts.push(raw_a);
                prev_end = b;
            }
            spans.push((first, last.max(first + 300)));
        } else {
            let start = (line.time * 1000.0) as i64;
            let next = sung.get(i + 1).map(|l| (l.time * 1000.0) as i64).unwrap_or(start + 7000);
            let explicit_end = line.end.map(|e| (e * 1000.0) as i64).filter(|&e| e > start + 250);
            let end = match explicit_end {
                Some(e) => e.min(next.max(start + 300)),
                None => {
                    let guess = (syllables(&line.text) as i64 * 260).clamp(700, 7000);
                    (next - 50).min(start + guess).max(start + 300)
                }
            };
            segs.push((start, end));
            starts.push(start);
            spans.push((start, end));
        }
    }
    let end_ms = segs.iter().map(|s| s.1).max().unwrap_or(0) + 2000;
    let size = (end_ms / FRAME_MS as i64).max(1) as usize + 1;
    let mut presence = vec![0.0f32; size];
    let fade = if by_word { 0 } else { 20 };
    for (from, to) in segs {
        let a = (from / FRAME_MS as i64).clamp(0, size as i64) as usize;
        let b = (to / FRAME_MS as i64).clamp(0, size as i64) as usize;
        for g in a..b {
            let tail = if fade > 0 { ((b - g) as f32 / fade as f32).min(1.0) } else { 1.0 };
            presence[g] = presence[g].max(tail);
        }
    }
    let mut imp = vec![0.0f32; size];
    for st in starts {
        let g = (st / FRAME_MS as i64) as usize;
        if g < size {
            imp[g] = 1.0;
        }
    }
    let sigma = if by_word { 3.0f32 } else { 8.0 };
    let radius = (sigma * 3.0) as usize;
    let mut onsets = vec![0.0f32; size];
    for i in 0..size {
        if imp[i] == 0.0 {
            continue;
        }
        let lo = i.saturating_sub(radius);
        let hi = (i + radius).min(size - 1);
        for k in lo..=hi {
            let d = k as f32 - i as f32;
            let val = (-(d * d) / (2.0 * sigma * sigma)).exp();
            onsets[k] = onsets[k].max(val);
        }
    }
    Some((presence, onsets, spans, by_word))
}

// note: positive offset_ms means lyrics show earlier (same sign convention as Natki's lyrics_offsets)
pub fn align_lyrics(lines: &[LyricLine], vocals: &VocalActivity, max_offset_ms: i32) -> Option<AutoSyncResult> {
    let (exp_p, exp_o, spans, by_word) = expected_singing(lines)?;
    let hv = zscore(&vocals.presence);
    let ho = zscore(&vocals.onsets);
    let wv = zscore(&exp_p);
    let wo = zscore(&exp_o);
    let onset_w = if by_word { 0.6f32 } else { 0.35 };

    let coarse = 4usize;
    let max_shift = (max_offset_ms as usize) / FRAME_MS;
    let cv = downsample(&hv, coarse);
    let co = downsample(&ho, coarse);
    let cwv = downsample(&wv, coarse);
    let cwo = downsample(&wo, coarse);
    let cmax = (max_shift / coarse) as isize;
    if cmax < 4 || cv.len() < 10 || cwv.len() < 10 {
        return None;
    }

    let mut c_scores = Vec::with_capacity((cmax * 2 + 1) as usize);
    let mut best_idx = 0usize;
    let mut best_val = f32::NEG_INFINITY;
    for i in 0..=(cmax * 2) as usize {
        let sh = i as isize - cmax;
        let sc = correlate(&cv, &cwv, sh) + onset_w * correlate(&co, &cwo, sh);
        if sc > best_val {
            best_val = sc;
            best_idx = i;
        }
        c_scores.push(sc);
    }
    let best_sh = best_idx as isize - cmax;
    if best_val <= 0.02 || best_sh.abs() >= cmax {
        crate::diag::log(&format!(
            "[vocal-sync] rejected boundary frames={} best={:.3} shift={}ms",
            vocals.presence.len(),
            best_val,
            best_sh * coarse as isize * FRAME_MS as isize
        ));
        return None;
    }
    // wider hill (800 ms word-timed / 1.6 s line-timed) avoids mistaking rhythmic beat harmonics for rivals
    let hill = if by_word { 20isize } else { 40 };
    let rivals: Vec<f32> = c_scores
        .iter()
        .enumerate()
        .filter(|(i, _)| (*i as isize - best_idx as isize).abs() > hill)
        .map(|(_, &v)| v)
        .collect();
    let runner_up = rivals.iter().copied().fold(0.0f32, f32::max);
    let sharpness = ((best_val - runner_up) / (best_val.abs() + 1e-3)).clamp(0.0, 1.0);
    let peak_z = if rivals.len() >= 4 {
        let mean_c = rivals.iter().sum::<f32>() / rivals.len() as f32;
        let var_c = rivals.iter().map(|&v| (v - mean_c) * (v - mean_c)).sum::<f32>() / rivals.len() as f32;
        (best_val - mean_c) / var_c.sqrt().max(1e-4)
    } else {
        0.0
    };
    if sharpness < 0.10 && peak_z < 2.6 {
        crate::diag::log(&format!(
            "[vocal-sync] rejected low-prominence frames={} best={:.3} runner={:.3} sharp={:.2} z={:.2}",
            vocals.presence.len(),
            best_val,
            runner_up,
            sharpness,
            peak_z
        ));
        return None;
    }

    let center = best_sh * coarse as isize;
    let mut best_fine = center;
    let mut best_fine_score = f32::NEG_INFINITY;
    for sh in (center - coarse as isize - 2)..=(center + coarse as isize + 2) {
        let sc = correlate(&hv, &wv, sh) + onset_w * correlate(&ho, &wo, sh);
        if sc > best_fine_score {
            best_fine_score = sc;
            best_fine = sh;
        }
    }
    let voice_agrees = correlate(&hv, &wv, best_fine);
    // Natki computes (clock + offset_ms / 1000.0) == lyric_time; heard[f] aligns with wanted[f + shift] => offset = shift * FRAME_MS - origin_ms
    let global_off = (best_fine as f32) * FRAME_MS as f32 - vocals.origin_ms;

    let mut strong = 0usize;
    let line_onset_w = if by_word { onset_w } else { 1.0 };
    let strong_thresh = if by_word { 1.8 } else { 1.4 };
    let mut line_offs = Vec::new();
    for &(a_ms, b_ms) in &spans {
        let from = (a_ms / FRAME_MS as i64) as isize - 30;
        let to = (b_ms / FRAME_MS as i64) as isize + 30;
        let mut s_vals = Vec::with_capacity(41);
        for d in -20isize..=20 {
            s_vals.push(correlate_window(&hv, &wv, best_fine + d * 2, from, to) + line_onset_w * correlate_window(&ho, &wo, best_fine + d * 2, from, to));
        }
        let zs = zscore(&s_vals);
        if let Some((bi, &bv)) = zs.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)) {
            if bv >= strong_thresh {
                strong += 1;
                let off = ((best_fine + (bi as isize - 20) * 2) as f32) * FRAME_MS as f32 - vocals.origin_ms;
                line_offs.push((a_ms as f64 / 1000.0, off as f64, bv as f64));
            }
        }
    }

    let drift_ms = if line_offs.len() >= 3 {
        let tw: f64 = line_offs.iter().map(|x| x.2).sum();
        let mx = line_offs.iter().map(|x| x.2 * x.0).sum::<f64>() / tw;
        let my = line_offs.iter().map(|x| x.2 * x.1).sum::<f64>() / tw;
        let sx: f64 = line_offs.iter().map(|x| x.2 * (x.0 - mx).powi(2)).sum();
        if sx > 1e-6 {
            let slope = line_offs.iter().map(|x| x.2 * (x.0 - mx) * (x.1 - my)).sum::<f64>() / sx;
            let xmin = line_offs.iter().map(|x| x.0).fold(f64::INFINITY, f64::min);
            let xmax = line_offs.iter().map(|x| x.0).fold(f64::NEG_INFINITY, f64::max);
            let span = slope * (xmax - xmin);
            (span.abs() >= 250.0).then_some(span.round() as i32)
        } else {
            None
        }
    } else {
        None
    };

    let sharp_score = (sharpness / 0.40).clamp(0.0, 1.0);
    let z_score = ((peak_z - 1.8) / 3.2).clamp(0.0, 1.0);
    let conf = (0.35 * sharp_score
        + 0.25 * z_score
        + 0.25 * (voice_agrees.max(0.0) / 0.35).clamp(0.0, 1.0)
        + 0.15 * (strong as f32 / spans.len().max(1) as f32))
        .clamp(0.0, 1.0);
    let rounded = (((global_off / 10.0).round() * 10.0) as i32).clamp(-max_offset_ms, max_offset_ms);
    crate::diag::log(&format!(
        "[vocal-sync] frames={} best={:.3} runner={:.3} sharp={:.2} z={:.2} off={}ms conf={:.2}",
        vocals.presence.len(),
        best_val,
        runner_up,
        sharpness,
        peak_z,
        rounded,
        conf
    ));
    Some(AutoSyncResult {
        offset_ms: rounded,
        confidence: conf,
        sure: conf >= 0.50,
        drift_ms,
        strong_lines: strong,
        total_lines: spans.len(),
    })
}

pub fn auto_sync_buffer(
    source: Arc<StreamBuffer>,
    lines: &[LyricLine],
    cancel: &AtomicBool,
) -> Result<AutoSyncResult, String> {
    if lines.iter().filter(|l| !l.text.trim().is_empty()).count() < 4 {
        return Err("Not enough timed lyric lines to auto-sync.".into());
    }
    let (mut format, mut decoder, track_id, _, sample_rate) = super::decode::open_demuxer_and_decoder(source)?;
    let mut analyzer = VocalAnalyzer::new(sample_rate);
    let mut scratch: Vec<f32> = Vec::new();

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Auto-sync cancelled.".into());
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
        if scratch.is_empty() {
            continue;
        }
        analyzer.feed(&scratch, ch);
    }

    let vocals = analyzer
        .finish()
        .ok_or_else(|| "This song is too short to auto-sync.".to_string())?;
    align_lyrics(lines, &vocals, MAX_OFFSET_MS)
        .ok_or_else(|| "Could not match lyrics to vocals.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn align_lyrics_recovers_shifted_vocal_envelope() {
        let frames = 2500usize; // 25 seconds at 10ms/frame
        let mut presence = vec![0.0f32; frames];
        let mut onsets = vec![0.0f32; frames];
        // place 6 sung bursts starting at 2s, 5s, 9s, 13s, 16.5s, 20s shifted +650ms later
        let lyric_starts_s = [2.0, 5.0, 9.0, 13.0, 16.5, 20.0];
        let shift_frames = 65usize; // +650ms
        for &st in &lyric_starts_s {
            let a = (st * 100.0) as usize + shift_frames;
            let b = (a + 180).min(frames);
            for v in &mut presence[a..b] {
                *v = 1.0;
            }
            if a < frames {
                onsets[a] = 1.0;
            }
        }
        let lines: Vec<LyricLine> = lyric_starts_s
            .iter()
            .enumerate()
            .map(|(i, &st)| LyricLine::new(i, st, "la la la da ba".into(), vec![], None, None, None, None))
            .collect();
        let vocals = VocalActivity { presence, onsets, origin_ms: 0.0 };
        let res = align_lyrics(&lines, &vocals, 5000).expect("should align");
        assert!((res.offset_ms - (-650)).abs() <= 80, "offset={}", res.offset_ms);
        assert!(res.confidence >= 0.4, "conf={}", res.confidence);
    }

    #[test]
    fn align_lyrics_handles_rhythmic_chorus_rivals_and_vietnamese_syllables() {
        let frames = 4000usize; // 40 seconds
        let mut presence = vec![0.15f32; frames];
        let mut onsets = vec![0.05f32; frames];
        let lyric_starts_s = [2.0, 5.5, 9.0, 12.5, 16.0, 19.5, 23.0, 26.5];
        let shift_frames = 40usize; // +400ms
        for &st in &lyric_starts_s {
            let a = (st * 100.0) as usize + shift_frames;
            let b = (a + 160).min(frames);
            for v in &mut presence[a..b] {
                *v = 1.0;
            }
            if a < frames {
                onsets[a] = 1.0;
            }
        }
        // add a strong repeating beat rival every 3.5s so sharpness alone drops below old 0.22 wall
        for t in (0..frames).step_by(350) {
            if t + 30 < frames {
                for v in &mut onsets[t..t + 8] {
                    *v = v.max(0.75);
                }
            }
        }
        let lines: Vec<LyricLine> = lyric_starts_s
            .iter()
            .enumerate()
            .map(|(i, &st)| LyricLine::new(i, st, "Mỗi nhịp rơi kéo màn đêm gần hơn".into(), vec![], None, None, None, None))
            .collect();
        let vocals = VocalActivity { presence, onsets, origin_ms: 0.0 };
        let res = align_lyrics(&lines, &vocals, 5000).expect("should align despite rhythmic rival");
        assert!((res.offset_ms - (-400)).abs() <= 100, "offset={}", res.offset_ms);
        assert!(syllables("Đường đêm mưa rơi buồn") >= 5);

        // flat noise must still fail cleanly
        let flat = VocalActivity { presence: vec![0.2; 2000], onsets: vec![0.1; 2000], origin_ms: 0.0 };
        assert!(align_lyrics(&lines, &flat, 5000).is_none());
    }
}
