// the equalizer, rbj biquads (peak and shelves) plus a preamp, the same maths the audio lab's curve is drawn from

use std::f64::consts::PI;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

pub const MAX_BANDS: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BandKind {
    Peak,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
}

impl BandKind {
    // the audio lab's names for them, PK, LSC, HSC, LPQ, and HPQ
    pub fn parse(name: &str) -> Self {
        match name.trim().to_ascii_uppercase().as_str() {
            "LSC" | "LS" | "LSCQ" | "LOWSHELF" => Self::LowShelf,
            "HSC" | "HS" | "HSCQ" | "HIGHSHELF" => Self::HighShelf,
            "LPQ" | "LP" | "LOWPASS" => Self::LowPass,
            "HPQ" | "HP" | "HIGHPASS" => Self::HighPass,
            _ => Self::Peak,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Peak => "PK",
            Self::LowShelf => "LSC",
            Self::HighShelf => "HSC",
            Self::LowPass => "LPQ",
            Self::HighPass => "HPQ",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Peak => Self::LowShelf,
            Self::LowShelf => Self::HighShelf,
            Self::HighShelf => Self::LowPass,
            Self::LowPass => Self::HighPass,
            Self::HighPass => Self::Peak,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub kind: BandKind,
    pub freq: f32,
    pub gain_db: f32,
    pub q: f32,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default)]
pub struct EqSettings {
    pub enabled: bool,
    pub preamp_db: f32,
    pub bands: Vec<Band>,
}

// one filter's normalised coefficients (a0 = 1)
#[derive(Clone, Copy, Debug)]
pub struct Coeffs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Coeffs {
    pub fn design(band: &Band, rate: f32) -> Option<Self> {
        let gain = band.gain_db.clamp(-24.0, 24.0) as f64;
        let is_pass = matches!(band.kind, BandKind::LowPass | BandKind::HighPass);
        if !band.enabled || (!is_pass && gain.abs() < 0.01) {
            return None;
        }
        let freq = (band.freq as f64).clamp(10.0, rate as f64 * 0.49);
        let q = (band.q as f64).clamp(0.1, 20.0);
        let a = 10f64.powf(gain / 40.0);
        let w0 = 2.0 * PI * freq / rate as f64;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * q);
        let (b0, b1, b2, a0, a1, a2) = match band.kind {
            BandKind::Peak => (1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a),
            BandKind::LowShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) - (a - 1.0) * cos + s),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                    a * ((a + 1.0) - (a - 1.0) * cos - s),
                    (a + 1.0) + (a - 1.0) * cos + s,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                    (a + 1.0) + (a - 1.0) * cos - s,
                )
            }
            BandKind::HighShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) + (a - 1.0) * cos + s),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                    a * ((a + 1.0) + (a - 1.0) * cos - s),
                    (a + 1.0) - (a - 1.0) * cos + s,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos),
                    (a + 1.0) - (a - 1.0) * cos - s,
                )
            }
            BandKind::LowPass => (
                (1.0 - cos) * 0.5,
                1.0 - cos,
                (1.0 - cos) * 0.5,
                1.0 + alpha,
                -2.0 * cos,
                1.0 - alpha,
            ),
            BandKind::HighPass => (
                (1.0 + cos) * 0.5,
                -(1.0 + cos),
                (1.0 + cos) * 0.5,
                1.0 + alpha,
                -2.0 * cos,
                1.0 - alpha,
            ),
        };
        Some(Self { b0: (b0 / a0) as f32, b1: (b1 / a0) as f32, b2: (b2 / a0) as f32, a1: (a1 / a0) as f32, a2: (a2 / a0) as f32 })
    }

    // magnitude in dB at a frequency, for drawing the curve
    pub fn response_db(&self, freq: f32, rate: f32) -> f32 {
        let w = 2.0 * PI * freq as f64 / rate as f64;
        let (c1, s1) = (w.cos(), w.sin());
        let (c2, s2) = ((2.0 * w).cos(), (2.0 * w).sin());
        let num_re = self.b0 as f64 + self.b1 as f64 * c1 + self.b2 as f64 * c2;
        let num_im = -(self.b1 as f64 * s1 + self.b2 as f64 * s2);
        let den_re = 1.0 + self.a1 as f64 * c1 + self.a2 as f64 * c2;
        let den_im = -(self.a1 as f64 * s1 + self.a2 as f64 * s2);
        let mag = ((num_re * num_re + num_im * num_im) / (den_re * den_re + den_im * den_im)).sqrt();
        (20.0 * mag.max(1e-9).log10()) as f32
    }
}

// the total response of a whole setting, preamp included
pub fn curve_db(settings: &EqSettings, freq: f32, rate: f32) -> f32 {
    let bands: f32 = settings.bands.iter().filter_map(|b| Coeffs::design(b, rate)).map(|c| c.response_db(freq, rate)).sum();
    bands + settings.preamp_db
}

// transposed direct form ii state for one channel of one filter
#[derive(Clone, Copy, Default)]
struct State {
    z1: f32,
    z2: f32,
}

// the ui writes settings, and the speaker's callback notices the new version and rebuilds its filters
#[derive(Default)]
pub struct EqControl {
    version: AtomicU32,
    settings: Mutex<EqSettings>,
}

impl EqControl {
    pub fn set(&self, settings: EqSettings) {
        if let Ok(mut s) = self.settings.lock() {
            *s = settings;
            self.version.fetch_add(1, Ordering::Release);
        }
    }
}

// lives inside the audio callback, so nothing is allocated after the first settings arrive for a given band count
pub struct Equalizer {
    rate: f32,
    channels: usize,
    seen: u32,
    active: bool,
    preamp: f32,
    // smoothed toward the target so toggling or moving the preamp never clicks
    preamp_now: f32,
    filters: Vec<Coeffs>,
    states: Vec<State>,
}

impl Equalizer {
    pub fn new(rate: u32, channels: usize) -> Self {
        Self {
            rate: rate as f32,
            channels: channels.max(1),
            seen: u32::MAX,
            active: false,
            preamp: 1.0,
            preamp_now: 1.0,
            filters: Vec::with_capacity(32),
            states: Vec::with_capacity(32 * 8),
        }
    }

    fn refresh(&mut self, control: &EqControl) {
        let version = control.version.load(Ordering::Acquire);
        if version == self.seen {
            return;
        }
        // never wait on the ui from the audio thread, just try again next callback
        let Ok(settings) = control.settings.try_lock() else { return };
        self.seen = version;
        self.active = settings.enabled;
        self.preamp = if settings.enabled { 10f32.powf(settings.preamp_db / 20.0) } else { 1.0 };
        self.filters.clear();
        if settings.enabled {
            self.filters.extend(settings.bands.iter().filter_map(|b| Coeffs::design(b, self.rate)));
        }
        // fresh filters start silent, and the ones that stay keep their state so edits don't thump
        self.states.resize(self.filters.len() * self.channels, State::default());
    }

    pub fn reset(&mut self) {
        for s in &mut self.states {
            *s = State::default();
        }
        self.preamp_now = self.preamp;
    }

    pub fn process(&mut self, control: &EqControl, buffer: &mut [f32]) {
        self.refresh(control);
        if !self.active && (self.preamp_now - 1.0).abs() < 1e-4 {
            return;
        }
        let channels = self.channels;
        let step = (self.preamp - self.preamp_now) / (buffer.len() / channels).max(1) as f32;
        for frame in buffer.chunks_exact_mut(channels) {
            self.preamp_now += step;
            for (ch, sample) in frame.iter_mut().enumerate() {
                let mut x = *sample;
                for (i, c) in self.filters.iter().enumerate() {
                    let s = &mut self.states[i * channels + ch];
                    let y = c.b0 * x + s.z1;
                    s.z1 = c.b1 * x - c.a1 * y + s.z2;
                    s.z2 = c.b2 * x - c.a2 * y;
                    x = y;
                }
                // pass full 32-bit float headroom to the downstream compressor and look-ahead peak limiter
                *sample = x * self.preamp_now;
            }
        }
        self.preamp_now = self.preamp;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn band(kind: BandKind, freq: f32, gain_db: f32, q: f32) -> Band {
        Band { kind, freq, gain_db, q, enabled: true }
    }

    #[test]
    fn peak_hits_its_gain_at_center() {
        let c = Coeffs::design(&band(BandKind::Peak, 1000.0, 6.0, 1.41), 48_000.0).unwrap();
        assert!((c.response_db(1000.0, 48_000.0) - 6.0).abs() < 0.05);
        assert!(c.response_db(30.0, 48_000.0).abs() < 0.3);
    }

    #[test]
    fn shelves_reach_their_plateau() {
        let low = Coeffs::design(&band(BandKind::LowShelf, 100.0, 5.0, 0.7), 48_000.0).unwrap();
        assert!((low.response_db(20.0, 48_000.0) - 5.0).abs() < 0.2);
        assert!(low.response_db(10_000.0, 48_000.0).abs() < 0.2);
        let high = Coeffs::design(&band(BandKind::HighShelf, 8000.0, -4.0, 0.7), 48_000.0).unwrap();
        assert!((high.response_db(20_000.0, 48_000.0) + 4.0).abs() < 0.3);
        assert!(high.response_db(200.0, 48_000.0).abs() < 0.2);
    }

    #[test]
    fn zero_gain_or_disabled_is_skipped() {
        assert!(Coeffs::design(&band(BandKind::Peak, 1000.0, 0.0, 1.0), 48_000.0).is_none());
        let mut b = band(BandKind::Peak, 1000.0, 6.0, 1.0);
        b.enabled = false;
        assert!(Coeffs::design(&b, 48_000.0).is_none());
    }

    #[test]
    fn processing_matches_the_designed_gain() {
        let control = EqControl::default();
        control.set(EqSettings { enabled: true, preamp_db: 0.0, bands: vec![band(BandKind::Peak, 1000.0, 6.0, 1.41)] });
        let mut eq = Equalizer::new(48_000, 2);
        let mut peak = 0.0f32;
        for block in 0..40 {
            let mut buf: Vec<f32> = (0..512)
                .flat_map(|i| {
                    let t = (block * 512 + i) as f32 / 48_000.0;
                    let v = 0.1 * (2.0 * std::f32::consts::PI * 1000.0 * t).sin();
                    [v, v]
                })
                .collect();
            eq.process(&control, &mut buf);
            if block > 30 {
                peak = buf.iter().fold(peak, |m, v| m.max(v.abs()));
            }
        }
        let db = 20.0 * (peak / 0.1).log10();
        assert!((db - 6.0).abs() < 0.3, "got {db}");
    }

    #[test]
    fn disabled_equalizer_leaves_sound_alone() {
        let control = EqControl::default();
        let mut eq = Equalizer::new(48_000, 2);
        let mut buf = vec![0.25f32; 256];
        eq.process(&control, &mut buf);
        assert!(buf.iter().all(|v| *v == 0.25));
    }

    #[test]
    fn low_pass_and_high_pass_attenuate_stop_bands() {
        let lp = Coeffs::design(&band(BandKind::LowPass, 1000.0, 0.0, 0.707), 48_000.0).unwrap();
        assert!(lp.response_db(100.0, 48_000.0).abs() < 0.2);
        assert!(lp.response_db(10_000.0, 48_000.0) < -30.0);

        let hp = Coeffs::design(&band(BandKind::HighPass, 1000.0, 0.0, 0.707), 48_000.0).unwrap();
        assert!(hp.response_db(10_000.0, 48_000.0).abs() < 0.2);
        assert!(hp.response_db(100.0, 48_000.0) < -30.0);
    }

    #[test]
    fn twenty_band_parametric_eq_runs_cleanly() {
        let bands: Vec<Band> = (0..MAX_BANDS)
            .map(|i| band(BandKind::Peak, 40.0 * 1.32f32.powi(i as i32), if i % 2 == 0 { 1.0 } else { -1.0 }, 2.0))
            .collect();
        let control = EqControl::default();
        control.set(EqSettings { enabled: true, preamp_db: -2.0, bands });
        let mut eq = Equalizer::new(48_000, 2);
        let mut buf = vec![0.2f32; 1024];
        eq.process(&control, &mut buf);
        assert!(buf.iter().all(|v| v.is_finite()));
    }
}
