// WSOLA time-stretcher + Catmull-Rom cubic pitch resampler running on the decoder thread (0% CPU bypass at 1.0x / 0 st)

use std::f32::consts::PI;

pub(crate) struct TempoPitch {
    win_frames: usize,
    half_win: usize,
    search_frames: usize,
    hann: Vec<f32>,
    in_buf: Vec<f32>,
    in_pos: f64,
    ola_tail: Vec<f32>,
    has_tail: bool,
    wsola_out: Vec<f32>,
    resample_buf: Vec<f32>,
    resample_pos: f64,
}

impl TempoPitch {
    pub(crate) fn new(rate: u32) -> Self {
        let mut win_frames = (rate.max(8_000) as usize / 25).max(256); // ~40 ms
        if win_frames % 2 != 0 {
            win_frames += 1;
        }
        let half_win = win_frames / 2;
        let search_frames = (rate.max(8_000) as usize / 100).max(32); // ~10 ms
        let hann: Vec<f32> = (0..win_frames)
            .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / win_frames as f32).cos()))
            .collect();
        Self {
            win_frames,
            half_win,
            search_frames,
            hann,
            in_buf: Vec::with_capacity((win_frames + search_frames * 4) * 2),
            in_pos: 0.0,
            ola_tail: vec![0.0; half_win * 2],
            has_tail: false,
            wsola_out: Vec::with_capacity(win_frames * 4),
            resample_buf: Vec::with_capacity(win_frames * 4),
            resample_pos: 0.0,
        }
    }

    pub(crate) fn has_buffered(&self) -> bool {
        !self.in_buf.is_empty() || self.has_tail || !self.resample_buf.is_empty()
    }

    pub(crate) fn reset(&mut self) {
        self.in_buf.clear();
        self.in_pos = 0.0;
        self.ola_tail.fill(0.0);
        self.has_tail = false;
        self.wsola_out.clear();
        self.resample_buf.clear();
        self.resample_pos = 0.0;
    }

    pub(crate) fn drain(&mut self, out: &mut Vec<f32>) {
        if self.has_tail {
            out.extend_from_slice(&self.ola_tail);
            self.ola_tail.fill(0.0);
            self.has_tail = false;
        }
        let in_start = (self.in_pos.floor() as usize * 2).min(self.in_buf.len());
        if in_start < self.in_buf.len() {
            out.extend_from_slice(&self.in_buf[in_start..]);
        }
        self.in_buf.clear();
        self.in_pos = 0.0;
        let rs_start = (self.resample_pos.floor() as usize * 2).min(self.resample_buf.len());
        if rs_start < self.resample_buf.len() {
            out.extend_from_slice(&self.resample_buf[rs_start..]);
        }
        self.resample_buf.clear();
        self.resample_pos = 0.0;
    }

    pub(crate) fn process(&mut self, stereo: &[f32], speed: f32, pitch_semitones: f32, out: &mut Vec<f32>) {
        let speed = speed.clamp(0.5, 2.0);
        let pitch_st = pitch_semitones.clamp(-12.0, 12.0);
        if (speed - 1.0).abs() < 1e-3 && pitch_st.abs() < 1e-2 && !self.has_buffered() {
            out.extend_from_slice(stereo);
            return;
        }

        let pitch_ratio = 2.0f32.powf(pitch_st / 12.0);
        let tempo_ratio = (speed / pitch_ratio).clamp(0.25, 4.0);

        // Stage 1: WSOLA time-stretch (bypassed in linked vinyl mode where tempo_ratio == 1.0)
        self.wsola_out.clear();
        if (tempo_ratio - 1.0).abs() < 1e-3 {
            if self.has_tail || !self.in_buf.is_empty() {
                if self.has_tail {
                    self.wsola_out.extend_from_slice(&self.ola_tail);
                    self.ola_tail.fill(0.0);
                    self.has_tail = false;
                }
                let start = (self.in_pos.floor() as usize * 2).min(self.in_buf.len());
                self.wsola_out.extend_from_slice(&self.in_buf[start..]);
                self.in_buf.clear();
                self.in_pos = 0.0;
            }
            self.wsola_out.extend_from_slice(stereo);
        } else {
            self.in_buf.extend_from_slice(stereo);
            let step = self.half_win as f64 * tempo_ratio as f64;
            let min_needed = self.win_frames + self.search_frames;

            loop {
                let avail_frames = self.in_buf.len() / 2;
                let nominal = self.in_pos.round() as isize;
                if nominal + (min_needed as isize) > avail_frames as isize {
                    break;
                }
                let best_start = if !self.has_tail {
                    nominal.max(0) as usize
                } else {
                    self.best_offset(nominal, avail_frames)
                };
                let start_idx = best_start * 2;
                let half = self.half_win;
                if !self.has_tail {
                    // emit first half directly windowed gently from 1.0 so attack is crisp
                    self.wsola_out.extend_from_slice(&self.in_buf[start_idx..start_idx + half * 2]);
                    self.has_tail = true;
                } else {
                    for i in 0..half {
                        let w_in = self.hann[i];
                        let w_out = 1.0 - w_in;
                        let l = self.ola_tail[i * 2] * w_out + self.in_buf[start_idx + i * 2] * w_in;
                        let r = self.ola_tail[i * 2 + 1] * w_out + self.in_buf[start_idx + i * 2 + 1] * w_in;
                        self.wsola_out.push(l);
                        self.wsola_out.push(r);
                    }
                }
                let tail_src = start_idx + half * 2;
                self.ola_tail.copy_from_slice(&self.in_buf[tail_src..tail_src + half * 2]);
                self.in_pos += step;
            }

            // drop frames strictly before (in_pos - search_frames) to bound memory
            let drop_frames = (self.in_pos.floor() as usize).saturating_sub(self.search_frames);
            if drop_frames > 0 && drop_frames * 2 <= self.in_buf.len() {
                self.in_buf.drain(..drop_frames * 2);
                self.in_pos -= drop_frames as f64;
            }
        }

        // Stage 2: Catmull-Rom 4-point cubic resampling for pitch shift
        if (pitch_ratio - 1.0).abs() < 1e-4 {
            if !self.resample_buf.is_empty() {
                let start = (self.resample_pos.floor() as usize * 2).min(self.resample_buf.len());
                out.extend_from_slice(&self.resample_buf[start..]);
                self.resample_buf.clear();
                self.resample_pos = 0.0;
            }
            out.extend_from_slice(&self.wsola_out);
            return;
        }

        self.resample_buf.extend_from_slice(&self.wsola_out);
        let avail = self.resample_buf.len() / 2;
        if avail < 4 {
            return;
        }
        let ratio = pitch_ratio as f64;
        while self.resample_pos + 2.0 < avail as f64 {
            let base = self.resample_pos.floor() as usize;
            let frac = (self.resample_pos - base as f64) as f32;
            let i0 = base.saturating_sub(1);
            let i1 = base;
            let i2 = (base + 1).min(avail - 1);
            let i3 = (base + 2).min(avail - 1);
            let l = catmull_rom(
                self.resample_buf[i0 * 2],
                self.resample_buf[i1 * 2],
                self.resample_buf[i2 * 2],
                self.resample_buf[i3 * 2],
                frac,
            );
            let r = catmull_rom(
                self.resample_buf[i0 * 2 + 1],
                self.resample_buf[i1 * 2 + 1],
                self.resample_buf[i2 * 2 + 1],
                self.resample_buf[i3 * 2 + 1],
                frac,
            );
            out.push(l);
            out.push(r);
            self.resample_pos += ratio;
        }
        let consumed = (self.resample_pos.floor() as usize).saturating_sub(1);
        if consumed > 0 && consumed * 2 <= self.resample_buf.len() {
            self.resample_buf.drain(..consumed * 2);
            self.resample_pos -= consumed as f64;
        }
    }

    // normalized cross-correlation (decimated 2x in mono for speed) between ola_tail and candidate input windows
    fn best_offset(&self, nominal: isize, avail_frames: usize) -> usize {
        let min_start = (nominal - self.search_frames as isize).max(0) as usize;
        let max_start = ((nominal + self.search_frames as isize).max(0) as usize)
            .min(avail_frames.saturating_sub(self.win_frames));
        if min_start >= max_start {
            return min_start;
        }
        let mut best_pos = (nominal.max(0) as usize).clamp(min_start, max_start);
        let mut best_score = f32::NEG_INFINITY;
        // step 2 frames in correlation search to keep CPU negligible
        let mut cand = min_start;
        while cand <= max_start {
            let mut dot = 0.0f32;
            let mut energy = 1e-6f32;
            let mut i = 0;
            while i < self.half_win {
                let tm = self.ola_tail[i * 2] + self.ola_tail[i * 2 + 1];
                let idx = (cand + i) * 2;
                let cm = self.in_buf[idx] + self.in_buf[idx + 1];
                dot += tm * cm;
                energy += cm * cm;
                i += 2;
            }
            let score = dot / energy.sqrt();
            if score > best_score {
                best_score = score;
                best_pos = cand;
            }
            cand += 2;
        }
        best_pos
    }
}

#[inline]
fn catmull_rom(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * y1)
        + (-y0 + y2) * t
        + (2.0 * y0 - 5.0 * y1 + 4.0 * y2 - y3) * t2
        + (-y0 + 3.0 * y1 - 3.0 * y2 + y3) * t3)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_stereo(frames: usize, freq_hz: f32, rate: u32) -> Vec<f32> {
        (0..frames)
            .flat_map(|i| {
                let s = 0.4 * (2.0 * PI * freq_hz * i as f32 / rate as f32).sin();
                [s, s]
            })
            .collect()
    }

    #[test]
    fn neutral_passes_through_bit_identical() {
        let mut tp = TempoPitch::new(48_000);
        let input = sine_stereo(2048, 440.0, 48_000);
        let mut out = Vec::new();
        tp.process(&input, 1.0, 0.0, &mut out);
        assert_eq!(out, input);
    }

    #[test]
    fn speed_double_and_half_scale_output_duration() {
        let rate = 48_000;
        let input = sine_stereo(rate as usize, 440.0, rate); // 1 second

        let mut fast = TempoPitch::new(rate);
        let mut out_fast = Vec::new();
        for chunk in input.chunks(2048) {
            fast.process(chunk, 2.0, 0.0, &mut out_fast);
        }
        fast.drain(&mut out_fast);
        let fast_frames = out_fast.len() / 2;
        assert!((fast_frames as f32 - 24_000.0).abs() < 2_500.0, "fast_frames={fast_frames}");
        assert!(out_fast.iter().all(|s| s.is_finite()));

        let mut slow = TempoPitch::new(rate);
        let mut out_slow = Vec::new();
        for chunk in input.chunks(2048) {
            slow.process(chunk, 0.5, 0.0, &mut out_slow);
        }
        slow.drain(&mut out_slow);
        let slow_frames = out_slow.len() / 2;
        assert!((slow_frames as f32 - 96_000.0).abs() < 5_000.0, "slow_frames={slow_frames}");
    }

    #[test]
    fn pitch_shift_up_octave_keeps_duration_and_vinyl_mode_bypasses_wsola() {
        let rate = 48_000;
        let input = sine_stereo(rate as usize, 220.0, rate);

        let mut up = TempoPitch::new(rate);
        let mut out_up = Vec::new();
        for chunk in input.chunks(2048) {
            up.process(chunk, 1.0, 12.0, &mut out_up);
        }
        up.drain(&mut out_up);
        let up_frames = out_up.len() / 2;
        assert!((up_frames as f32 - 48_000.0).abs() < 4_000.0, "up_frames={up_frames}");

        let vinyl_pitch = 12.0 * 0.8f32.log2();
        let mut vinyl = TempoPitch::new(rate);
        let mut out_vinyl = Vec::new();
        for chunk in input.chunks(2048) {
            vinyl.process(chunk, 0.8, vinyl_pitch, &mut out_vinyl);
        }
        vinyl.drain(&mut out_vinyl);
        let vinyl_frames = out_vinyl.len() / 2;
        assert!((vinyl_frames as f32 - 60_000.0).abs() < 1_000.0, "vinyl_frames={vinyl_frames}");
        assert!(out_vinyl.iter().all(|s| s.is_finite()));
    }
}
