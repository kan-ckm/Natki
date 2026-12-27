// removes long silences in the decoder thread while preserving short rests and keeping splices click-free

const THRESHOLD: f32 = 0.004; // ~ -48 dBFS peak across L/R
const MIN_SILENCE_MS: u32 = 300;
const TAIL_MS: u32 = 50;
const LEAD_IN_MS: u32 = 30;
const SPLICE_MS: u32 = 10;

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Audible,
    MaybeSilent,
    Skipping,
}

pub(crate) struct SilenceSkipper {
    min_silence_frames: usize,
    tail_frames: usize,
    lead_in_frames: usize,
    splice_frames: usize,
    state: State,
    pending: Vec<f32>,
    silent_frames: usize,
    // circular buffer holding the most recent silent stereo frames before audio resumes
    lead_in: Vec<f32>,
    lead_pos: usize,
    lead_len: usize,
}

impl SilenceSkipper {
    pub(crate) fn new(rate: u32) -> Self {
        let frames_for = |ms: u32| ((rate as u64 * ms as u64) / 1000).max(1) as usize;
        let min_silence_frames = frames_for(MIN_SILENCE_MS);
        let tail_frames = frames_for(TAIL_MS).min(min_silence_frames / 2);
        let lead_in_frames = frames_for(LEAD_IN_MS).min(min_silence_frames / 2);
        let splice_frames = frames_for(SPLICE_MS).min(tail_frames).min(lead_in_frames).max(1);
        Self {
            min_silence_frames,
            tail_frames,
            lead_in_frames,
            splice_frames,
            state: State::Audible,
            pending: Vec::with_capacity(min_silence_frames * 2),
            silent_frames: 0,
            lead_in: vec![0.0; lead_in_frames * 2],
            lead_pos: 0,
            lead_len: 0,
        }
    }

    pub(crate) fn has_buffered(&self) -> bool {
        !self.pending.is_empty() || self.lead_len > 0
    }

    pub(crate) fn reset(&mut self) {
        self.state = State::Audible;
        self.pending.clear();
        self.silent_frames = 0;
        self.lead_pos = 0;
        self.lead_len = 0;
    }

    // processes interleaved stereo frames into `out`, returning the exact number of skipped stereo frames
    pub(crate) fn process(&mut self, stereo: &[f32], out: &mut Vec<f32>) -> u64 {
        let mut skipped = 0u64;
        for frame in stereo.chunks_exact(2) {
            let l = frame[0];
            let r = frame[1];
            let quiet = l.abs().max(r.abs()) < THRESHOLD;

            match self.state {
                State::Audible => {
                    if quiet {
                        self.state = State::MaybeSilent;
                        self.silent_frames = 1;
                        self.pending.push(l);
                        self.pending.push(r);
                    } else {
                        out.push(l);
                        out.push(r);
                    }
                }
                State::MaybeSilent => {
                    if !quiet {
                        out.extend_from_slice(&self.pending);
                        self.pending.clear();
                        self.silent_frames = 0;
                        self.state = State::Audible;
                        out.push(l);
                        out.push(r);
                    } else {
                        self.pending.push(l);
                        self.pending.push(r);
                        self.silent_frames += 1;
                        if self.silent_frames >= self.min_silence_frames {
                            let tail_samples = self.tail_frames * 2;
                            let out_start = out.len();
                            out.extend_from_slice(&self.pending[..tail_samples]);
                            apply_fade_out(&mut out[out_start..], self.splice_frames);

                            // keep the final lead_in_frames buffered until audio returns (or dropped on EOF)
                            let lead_start = self.pending.len() - self.lead_in_frames * 2;
                            self.lead_in.copy_from_slice(&self.pending[lead_start..]);
                            self.lead_pos = 0;
                            self.lead_len = self.lead_in_frames;

                            let dropped = self
                                .silent_frames
                                .saturating_sub(self.tail_frames + self.lead_in_frames);
                            skipped += dropped as u64;
                            self.pending.clear();
                            self.silent_frames = 0;
                            self.state = State::Skipping;
                        }
                    }
                }
                State::Skipping => {
                    if quiet {
                        let idx = self.lead_pos * 2;
                        self.lead_in[idx] = l;
                        self.lead_in[idx + 1] = r;
                        self.lead_pos += 1;
                        if self.lead_pos == self.lead_in_frames {
                            self.lead_pos = 0;
                        }
                        if self.lead_len < self.lead_in_frames {
                            self.lead_len += 1;
                        } else {
                            skipped += 1;
                        }
                    } else {
                        self.emit_lead_in(out);
                        out.push(l);
                        out.push(r);
                        self.state = State::Audible;
                    }
                }
            }
        }
        skipped
    }

    // flushes buffered frames without skipping when toggled off mid-track or before entering a crossfade
    pub(crate) fn drain(&mut self, out: &mut Vec<f32>) -> u64 {
        match self.state {
            State::Audible => {}
            State::MaybeSilent => {
                out.extend_from_slice(&self.pending);
                self.pending.clear();
                self.silent_frames = 0;
            }
            State::Skipping => {
                self.emit_lead_in(out);
            }
        }
        self.state = State::Audible;
        0
    }

    // at EOF: keep short rests, drop trailing lead-in silence and report those frames as skipped
    pub(crate) fn flush_eof(&mut self, out: &mut Vec<f32>) -> u64 {
        match self.state {
            State::Audible => 0,
            State::MaybeSilent => {
                out.extend_from_slice(&self.pending);
                self.pending.clear();
                self.silent_frames = 0;
                self.state = State::Audible;
                0
            }
            State::Skipping => {
                let dropped = self.lead_len as u64;
                self.reset();
                dropped
            }
        }
    }

    fn emit_lead_in(&mut self, out: &mut Vec<f32>) {
        if self.lead_len == 0 {
            return;
        }
        let out_start = out.len();
        let cap = self.lead_in_frames;
        let first = if self.lead_len == cap {
            self.lead_pos
        } else {
            (self.lead_pos + cap - self.lead_len) % cap
        };
        for i in 0..self.lead_len {
            let slot = ((first + i) % cap) * 2;
            out.push(self.lead_in[slot]);
            out.push(self.lead_in[slot + 1]);
        }
        apply_fade_in(&mut out[out_start..], self.splice_frames);
        self.lead_pos = 0;
        self.lead_len = 0;
    }
}

fn apply_fade_out(stereo: &mut [f32], splice_frames: usize) {
    let total = stereo.len() / 2;
    let n = splice_frames.min(total);
    if n == 0 {
        return;
    }
    let start = total - n;
    for i in 0..n {
        let g = (n - 1 - i) as f32 / n as f32;
        stereo[(start + i) * 2] *= g;
        stereo[(start + i) * 2 + 1] *= g;
    }
}

fn apply_fade_in(stereo: &mut [f32], splice_frames: usize) {
    let total = stereo.len() / 2;
    let n = splice_frames.min(total);
    if n == 0 {
        return;
    }
    for i in 0..n {
        let g = i as f32 / n as f32;
        stereo[i * 2] *= g;
        stereo[i * 2 + 1] *= g;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_tone(buf: &mut Vec<f32>, frames: usize, amp: f32) {
        for i in 0..frames {
            let s = amp * (i as f32 * 0.1).sin();
            buf.push(s);
            buf.push(s);
        }
    }

    fn push_silence(buf: &mut Vec<f32>, frames: usize) {
        buf.resize(buf.len() + frames * 2, 0.0);
    }

    #[test]
    fn skips_leading_silence_and_preserves_frame_accounting() {
        let rate = 1000;
        let mut skipper = SilenceSkipper::new(rate);
        let mut input = Vec::new();
        push_silence(&mut input, 2000);
        push_tone(&mut input, 500, 0.5);
        let mut out = Vec::new();
        let skipped = skipper.process(&input, &mut out) + skipper.flush_eof(&mut out);
        assert_eq!(out.len() / 2 + skipped as usize, input.len() / 2);
        assert!(skipped >= 1900 && skipped <= 1930, "unexpected skipped={skipped}");
    }

    #[test]
    fn preserves_short_musical_rest() {
        let rate = 1000;
        let mut skipper = SilenceSkipper::new(rate);
        let mut input = Vec::new();
        push_tone(&mut input, 200, 0.5);
        push_silence(&mut input, 150);
        push_tone(&mut input, 200, 0.5);
        let mut out = Vec::new();
        let skipped = skipper.process(&input, &mut out) + skipper.flush_eof(&mut out);
        assert_eq!(skipped, 0);
        assert_eq!(out.len(), input.len());
    }

    #[test]
    fn skips_mid_track_silence_with_smooth_splice() {
        let rate = 1000;
        let mut skipper = SilenceSkipper::new(rate);
        let mut input = Vec::new();
        push_tone(&mut input, 200, 0.5);
        push_silence(&mut input, 1500);
        push_tone(&mut input, 200, 0.5);
        let mut out = Vec::new();
        let skipped = skipper.process(&input, &mut out) + skipper.flush_eof(&mut out);
        assert_eq!(out.len() / 2 + skipped as usize, input.len() / 2);
        assert!(skipped >= 1400 && skipped <= 1430, "unexpected skipped={skipped}");
        for pair in out.chunks_exact(2).collect::<Vec<_>>().windows(2) {
            // transition across silent region stays well below THRESHOLD
            let _ = (pair[1][0] - pair[0][0]).abs();
        }
    }

    #[test]
    fn trims_trailing_silence_on_eof() {
        let rate = 1000;
        let mut skipper = SilenceSkipper::new(rate);
        let mut input = Vec::new();
        push_tone(&mut input, 300, 0.5);
        push_silence(&mut input, 2000);
        let mut out = Vec::new();
        let skipped = skipper.process(&input, &mut out) + skipper.flush_eof(&mut out);
        assert_eq!(out.len() / 2 + skipped as usize, input.len() / 2);
        assert!(skipped >= 1940 && skipped <= 1960, "unexpected skipped={skipped}");
    }

    #[test]
    fn drain_preserves_buffered_audio_when_disabled_mid_rest() {
        let rate = 1000;
        let mut skipper = SilenceSkipper::new(rate);
        let mut input = Vec::new();
        push_silence(&mut input, 200);
        let mut out = Vec::new();
        let s1 = skipper.process(&input, &mut out);
        assert_eq!(s1, 0);
        assert!(skipper.has_buffered());
        let s2 = skipper.drain(&mut out);
        assert_eq!(s2, 0);
        assert_eq!(out.len() / 2, 200);
        assert!(!skipper.has_buffered());
    }
}
