// the speaker, the system calls this for every few milliseconds of sound and it hands over whatever's queued in the ring

use super::Shared;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rtrb::Consumer;
use std::sync::atomic::Ordering;
use std::sync::Arc;

// 20 ms S-curve fade applied AFTER the look-ahead peak limiter so pause, resume, start and seek never pop or buzz
const FADE_SECS: f32 = 0.020;
// wait for at least 25 ms of decoded audio before starting playback after a flush/underrun to prevent startup chatter
const PRIME_SECS: f32 = 0.025;
// rapid fade-down tail applied if the ring runs dry unexpectedly mid-playback
const UNDERRUN_TAIL_FRAMES: usize = 128;

#[inline]
fn smoothstep(x: f32) -> f32 {
    let t = x.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(crate) struct Output {
    // never read, only held, since the sound stops the moment the stream is dropped
    pub _stream: cpal::Stream,
    pub rate: u32,
    pub channels: usize,
    // which device this plays on, so a change of default output can be followed
    pub device: Option<cpal::DeviceId>,
    pub device_name: Option<String>,
}

// a speaker someone can pick, its id as text so it keeps in the settings, and its name
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputChoice {
    pub id: String,
    pub name: String,
}

// the system's current default output, to compare against the one in use
pub(crate) fn default_device() -> Option<cpal::DeviceId> {
    cpal::default_host().default_output_device().and_then(|d| d.id().ok())
}

// every speaker the system has right now, slow on some linux setups so it's never asked from a frame
pub fn devices() -> Vec<OutputChoice> {
    let Ok(found) = cpal::default_host().output_devices() else { return Vec::new() };
    found
        .filter_map(|d| {
            let id = d.id().ok()?.to_string();
            let name = d.description().ok().map(|n| n.name().to_string()).unwrap_or_else(|| id.clone());
            Some(OutputChoice { id, name })
        })
        .collect()
}

// the picked speaker when it's plugged in, otherwise the system's default one
fn pick(host: &cpal::Host, preferred: Option<&str>) -> Option<cpal::Device> {
    let chosen = preferred.and_then(|p| p.parse::<cpal::DeviceId>().ok()).and_then(|id| host.device_by_id(&id));
    chosen.or_else(|| host.default_output_device())
}

// true when the picked speaker is plugged in, so a player on the default one can move back to it
pub(crate) fn has_device(id: &str) -> bool {
    id.parse::<cpal::DeviceId>().ok().is_some_and(|id| cpal::default_host().device_by_id(&id).is_some())
}

// the picked or default output device at its own rate, so the system never switches the hardware's rate under other apps
pub(crate) fn open(
    shared: Arc<Shared>,
    preferred: Option<&str>,
    mut make_ring: impl FnMut(u32, usize) -> (Consumer<f32>, Consumer<(u64, i64)>),
) -> Result<Output, String> {
    let host = cpal::default_host();
    let device = pick(&host, preferred).ok_or("There's no sound output on this computer.")?;
    let first = match open_on(&device, shared.clone(), &mut make_ring) {
        Ok(output) => return Ok(output),
        Err(e) => e,
    };
    // windows' follow-the-default device can refuse while a bluetooth output is still settling, and the same endpoint opened directly often works
    match default_device().and_then(|id| host.device_by_id(&id)) {
        Some(direct) => open_on(&direct, shared, &mut make_ring).map_err(|_| first),
        None => Err(first),
    }
}

// what went wrong goes in the log with the device's name, the message people see stays plain
fn refused(device: &cpal::Device, step: &str, error: impl std::fmt::Display, message: &str) -> String {
    let name = device.description().ok().map(|d| d.name().to_string()).unwrap_or_else(|| "?".into());
    crate::diag::log(&format!("sound output {name}: {step} failed: {error}"));
    message.to_string()
}

// encapsulates all real-time DSP processors and anti-click gating state for deterministic unit testing
struct OutputStage {
    channels: usize,
    gain: f32,
    out_gate: f32,
    gate_hold: usize,
    fade_step: f32,
    prime_samples: usize,
    priming: bool,
    dsp_clean: bool,
    consumed: u64,
    played_signed: i64,
    equalizer: super::eq::Equalizer,
    spatial: super::spatial::SpatialProcessor,
    reverb: super::reverb::ReverbProcessor,
    eight_d: super::reverb::EightDProcessor,
    compressor: super::limiter::LoudnessCompressor,
    transport_fx: super::transport_fx::TransportFxProcessor,
    limiter: super::limiter::PeakLimiter,
    spectrum: super::spectrum::SpectrumAnalyzer,
}

impl OutputStage {
    fn new(rate: u32, channels: usize) -> Self {
        let ch = channels.max(1);
        let r = rate.max(8_000) as f32;
        let limiter = super::limiter::PeakLimiter::new(rate, ch);
        let gate_hold = limiter.latency_frames();
        Self {
            channels: ch,
            gain: 1.0,
            out_gate: 0.0,
            gate_hold,
            fade_step: 1.0 / (r * FADE_SECS).max(64.0),
            prime_samples: ((r * PRIME_SECS) as usize * ch).max(ch * 256),
            priming: true,
            dsp_clean: true,
            consumed: 0,
            played_signed: 0,
            equalizer: super::eq::Equalizer::new(rate, ch),
            spatial: super::spatial::SpatialProcessor::new(rate, ch),
            reverb: super::reverb::ReverbProcessor::new(rate, ch),
            eight_d: super::reverb::EightDProcessor::new(rate, ch),
            compressor: super::limiter::LoudnessCompressor::new(rate, ch),
            transport_fx: super::transport_fx::TransportFxProcessor::new(rate, ch),
            limiter,
            spectrum: super::spectrum::SpectrumAnalyzer::new(rate),
        }
    }

    fn reset_dsp(&mut self) {
        self.equalizer.reset();
        self.spatial.reset();
        self.reverb.reset();
        self.eight_d.reset();
        self.compressor.reset();
        self.transport_fx.reset();
        self.limiter.reset();
        self.gate_hold = self.limiter.latency_frames();
        self.dsp_clean = true;
    }

    fn process(
        &mut self,
        shared: &Shared,
        ring: &mut Consumer<f32>,
        clock_rx: &mut Consumer<(u64, i64)>,
        out: &mut [f32],
    ) {
        shared.beats.fetch_add(1, Ordering::Relaxed);
        let ch = self.channels;
        if shared.flush.load(Ordering::Acquire) {
            let queued = ring.slots();
            if let Ok(chunk) = ring.read_chunk(queued) {
                chunk.commit_all();
            }
            self.consumed += (queued / ch) as u64;
            while clock_rx.pop().is_ok() {}
            self.reset_dsp();
            self.out_gate = 0.0;
            self.gain = f32::from_bits(shared.gain.load(Ordering::Acquire));
            self.priming = true;
            self.played_signed = 0;
            shared.base_ms.store(shared.pending_base_ms.load(Ordering::Acquire), Ordering::Release);
            shared.played.store(0, Ordering::Release);
            shared.flush.store(false, Ordering::Release);
        }

        let paused = shared.paused.load(Ordering::Acquire);
        // once fully gated down on pause, flush all DSP delay lines (especially PeakLimiter look-ahead & reverb tails)
        // so zero stale energy leaks out as a pop/sẹc on resume
        if paused && self.out_gate <= 0.0 {
            if !self.dsp_clean {
                self.reset_dsp();
            }
            self.gain = f32::from_bits(shared.gain.load(Ordering::Acquire));
            if shared.spectrum.is_enabled() {
                shared.spectrum.clear();
            }
            out.fill(0.0);
            return;
        }

        // wait for a tiny cushion of decoded audio after flush/underrun before opening the gate
        if self.priming {
            self.gain = f32::from_bits(shared.gain.load(Ordering::Acquire));
            let ready = ring.slots();
            if !paused && (ready >= self.prime_samples || shared.decoded_all.load(Ordering::Acquire)) {
                self.priming = false;
            } else {
                out.fill(0.0);
                return;
            }
        }

        let frames = out.len() / ch;
        let target_gain = f32::from_bits(shared.gain.load(Ordering::Acquire));
        let available = (ring.slots() / ch) * ch;
        let n = available.min(out.len());
        let step_gain = (target_gain - self.gain) / frames.max(1) as f32;
        if n > 0 {
            if let Ok(chunk) = ring.read_chunk(n) {
                let (a, b) = chunk.as_slices();
                out[..a.len()].copy_from_slice(a);
                out[a.len()..n].copy_from_slice(b);
                chunk.commit_all();
            }
            self.dsp_clean = false;
            self.equalizer.process(&shared.eq, &mut out[..n]);
            self.spatial.process(&shared.spatial, &mut out[..n]);
            self.reverb.process(&shared.reverb, &shared.eight_d, &mut out[..n]);
            self.eight_d.process(&shared.eight_d, &mut out[..n]);
            self.compressor.process(&shared.loudness, &mut out[..n]);
            self.transport_fx.process(&shared.transport_fx, &mut out[..n]);
            self.limiter.process(&mut out[..n]);

            // apply anti-click S-curve gate AFTER the 5 ms look-ahead limiter so pause/resume never slices delayed audio;
            // after a reset, hold the gate at 0 until the limiter delay line flushes its initial silence
            let target_gate = if paused { 0.0 } else { 1.0 };
            let n_frames = n / ch;
            for f in 0..n_frames {
                let g = if !paused && self.gate_hold > 0 {
                    self.gate_hold -= 1;
                    self.out_gate = 0.0;
                    0.0
                } else {
                    if self.out_gate < target_gate {
                        self.out_gate = (self.out_gate + self.fade_step).min(target_gate);
                    } else if self.out_gate > target_gate {
                        self.out_gate = (self.out_gate - self.fade_step).max(target_gate);
                    }
                    smoothstep(self.out_gate)
                };
                let base = f * ch;
                for s in &mut out[base..base + ch] {
                    *s *= g;
                }
            }

            // if the ring ran dry mid-playback before EOF, taper down cleanly and re-prime so recovery doesn't buzz
            if n < out.len() && !shared.decoded_all.load(Ordering::Acquire) {
                let tail = n_frames.min(UNDERRUN_TAIL_FRAMES);
                if tail > 0 {
                    let start_f = n_frames - tail;
                    for i in 0..tail {
                        let g = 1.0 - (i as f32 + 1.0) / tail as f32;
                        let base = (start_f + i) * ch;
                        for s in &mut out[base..base + ch] {
                            *s *= g;
                        }
                    }
                }
                self.out_gate = 0.0;
                self.priming = true;
            }
            // the picture of the sound is the same however quietly it's played
            self.spectrum.push_interleaved(&shared.spectrum, &out[..n], ch);
            // the volume comes last. ahead of the compressor and the limiter they made up for it, and turning a loud
            // song down to half changed nothing
            for frame in out[..n].chunks_exact_mut(ch) {
                self.gain += step_gain;
                for s in frame {
                    *s *= self.gain;
                }
            }
        } else if !shared.decoded_all.load(Ordering::Acquire) {
            self.out_gate = 0.0;
            self.priming = true;
        } else if paused {
            self.out_gate = 0.0;
        }
        out[n..].fill(0.0);
        self.gain = target_gain;

        let taken = (n / ch) as u64;
        let new_consumed = self.consumed + taken;
        // the next song starts somewhere in these frames, and from there on the position counts it
        let switch_at = shared.switch_at.load(Ordering::Acquire);
        if switch_at != u64::MAX && new_consumed >= switch_at {
            while let Ok(&(at, _)) = clock_rx.peek() {
                if at < switch_at {
                    let _ = clock_rx.pop();
                } else {
                    break;
                }
            }
            shared.switch_at.store(u64::MAX, Ordering::Release);
            shared.base_ms.store(0, Ordering::Release);
            self.played_signed = (new_consumed - switch_at) as i64;
            shared.switched.store(true, Ordering::Release);
        } else {
            self.played_signed += taken as i64;
        }
        // adjust the playback clock by any signed silence-skip / tempo-stretch frame deltas up to this output position
        while let Ok(&(at, delta)) = clock_rx.peek() {
            if at <= new_consumed {
                let _ = clock_rx.pop();
                self.played_signed += delta;
            } else {
                break;
            }
        }
        shared.played.store(self.played_signed.max(0) as u64, Ordering::Release);
        self.consumed = new_consumed;
        if n < out.len() && shared.decoded_all.load(Ordering::Acquire) && ring.is_empty() {
            shared.ended.store(true, Ordering::Release);
        }
    }
}

fn open_on(
    device: &cpal::Device,
    shared: Arc<Shared>,
    make_ring: &mut impl FnMut(u32, usize) -> (Consumer<f32>, Consumer<(u64, i64)>),
) -> Result<Output, String> {
    let supported = device
        .default_output_config()
        .map_err(|e| refused(device, "config", e, "Couldn't use the sound output. Check your speakers or headphones."))?;
    let rate = supported.sample_rate();
    let channels = supported.channels() as usize;
    let (mut ring, mut clock_rx) = make_ring(rate, channels);
    let mut stage = OutputStage::new(rate, channels);

    let callback_shared = shared.clone();
    let callback = move |out: &mut [f32], _: &cpal::OutputCallbackInfo| {
        stage.process(&callback_shared, &mut ring, &mut clock_rx, out);
    };
    // a device unplugged or switched off ends the stream, and the player rebuilds it on the next frame
    let lost = shared.clone();
    let errors = move |e: cpal::Error| {
        crate::diag::log(&format!("sound output stream error: {e}"));
        lost.lost.store(true, Ordering::Release);
    };
    let stream = device
        .build_output_stream::<f32, _, _>(supported.config(), callback, errors, None)
        .map_err(|e| refused(device, "open", e, "Couldn't open the sound output. Check your speakers or headphones."))?;
    stream.play().map_err(|e| refused(device, "start", e, "Couldn't start the sound output. Check your speakers or headphones."))?;
    let device_name = device.description().ok().map(|d| d.name().to_string());
    Ok(Output { _stream: stream, rate, channels, device: device.id().ok(), device_name })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill_sine(tx: &mut rtrb::Producer<f32>, frames: usize, rate: f32, phase: &mut usize) {
        for _ in 0..frames {
            let s = (std::f32::consts::TAU * 440.0 * (*phase as f32) / rate).sin() * 0.7;
            *phase += 1;
            let _ = tx.push(s);
            let _ = tx.push(s);
        }
    }

    #[test]
    fn pause_and_resume_have_no_discontinuity_or_stale_limiter_burst() {
        let rate = 48_000u32;
        let shared = Arc::new(Shared::default());
        let (mut tx, mut rx) = rtrb::RingBuffer::<f32>::new(48_000 * 2);
        let (_ctx, mut crx) = rtrb::RingBuffer::<(u64, i64)>::new(16);
        let mut stage = OutputStage::new(rate, 2);
        let mut phase = 0usize;
        fill_sine(&mut tx, 8000, rate as f32, &mut phase);

        let mut buf = vec![0.0f32; 512 * 2];
        for _ in 0..4 {
            stage.process(&shared, &mut rx, &mut crx, &mut buf);
        }
        let mut prev = buf[buf.len() - 2];

        // pause and run until completely gated out
        shared.paused.store(true, Ordering::Release);
        for _ in 0..5 {
            stage.process(&shared, &mut rx, &mut crx, &mut buf);
            for frame in buf.chunks_exact(2) {
                assert!((frame[0] - prev).abs() < 0.06, "pause pop delta={}", (frame[0] - prev).abs());
                prev = frame[0];
            }
        }
        assert!(buf.iter().all(|&s| s == 0.0), "expected silence after pause fade");

        // resume: first output sample MUST start near zero with no stale limiter burst
        shared.paused.store(false, Ordering::Release);
        stage.process(&shared, &mut rx, &mut crx, &mut buf);
        assert!(buf[0].abs() < 0.005, "resume leaked stale audio: {}", buf[0]);
        for frame in buf.chunks_exact(2) {
            assert!((frame[0] - prev).abs() < 0.06, "resume pop delta={}", (frame[0] - prev).abs());
            prev = frame[0];
        }
    }

    #[test]
    fn flush_and_priming_start_cleanly_from_zero() {
        let rate = 48_000u32;
        let shared = Arc::new(Shared::default());
        let (mut tx, mut rx) = rtrb::RingBuffer::<f32>::new(48_000 * 2);
        let (_ctx, mut crx) = rtrb::RingBuffer::<(u64, i64)>::new(16);
        let mut stage = OutputStage::new(rate, 2);
        let mut buf = vec![0.0f32; 256 * 2];

        // push less than prime threshold (25 ms = 1200 frames) -> stays silent (no startup chatter)
        let mut phase = 0usize;
        fill_sine(&mut tx, 400, rate as f32, &mut phase);
        stage.process(&shared, &mut rx, &mut crx, &mut buf);
        assert!(buf.iter().all(|&s| s == 0.0), "should hold silence while priming");

        // push past prime threshold -> fades in smoothly starting at 0.0
        fill_sine(&mut tx, 2000, rate as f32, &mut phase);
        stage.process(&shared, &mut rx, &mut crx, &mut buf);
        assert!(buf[0].abs() < 0.005, "primed start jumped: {}", buf[0]);
    }

    // how loud the steady end of a tone leaves the speaker, in dB
    fn level_at(volume: f32, tone: f32, loudness: bool) -> f32 {
        let shared = Arc::new(Shared::default());
        shared.gain.store(volume.to_bits(), Ordering::Release);
        shared.loudness.set(crate::audio::limiter::LoudnessParams { enabled: loudness, ..Default::default() });
        let (mut tx, mut rx) = rtrb::RingBuffer::<f32>::new(96_000 * 2);
        let (_ctx, mut crx) = rtrb::RingBuffer::<(u64, i64)>::new(16);
        let mut stage = OutputStage::new(48_000, 2);
        for i in 0..90_000 {
            let s = (std::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin() * tone;
            let _ = tx.push(s);
            let _ = tx.push(s);
        }
        let mut buf = vec![0.0f32; 512 * 2];
        for _ in 0..160 {
            stage.process(&shared, &mut rx, &mut crx, &mut buf);
        }
        let mean = buf.iter().map(|s| s * s).sum::<f32>() / buf.len() as f32;
        10.0 * mean.max(1e-12).log10()
    }

    #[test]
    fn turning_the_volume_down_is_never_made_up_for() {
        for (what, tone, loudness) in [("plain", 0.7, false), ("evened out", 0.7, true), ("boosted past the ceiling", 2.0, false), ("both", 2.0, true)] {
            for volume in [0.5f32, 0.25, 0.1] {
                let fell = level_at(1.0, tone, loudness) - level_at(volume, tone, loudness);
                let meant = -20.0 * volume.log10();
                assert!((fell - meant).abs() < 0.3, "{what} at {volume}: meant {meant:.1} dB, fell {fell:.1} dB");
            }
        }
    }
}
