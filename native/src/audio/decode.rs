// one long-lived thread that turns the current song into samples at the speaker's rate, fades into the next one, and keeps the ring topped up

use super::stream::{Reader, StreamBuffer};
use super::Shared;
use rtrb::Producer;
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};
use std::f32::consts::FRAC_PI_2;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::common::Tier;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::Time;

// the resampler takes the song this many frames at a time
const CHUNK: usize = 1024;

// the next song only opens once this much of it has arrived, so opening it never stalls the one still playing
const NEXT_READY_BYTES: usize = 192 * 1024;

pub(crate) enum Command {
    Load { buffer: Arc<StreamBuffer>, gain: f32, duration: f64 },
    // the song to fade into (or follow with no gap) once this one nears its end
    Queue { buffer: Arc<StreamBuffer>, gain: f32, duration: f64 },
    // seamlessly swaps the currently playing song to an upgraded lossless stream aligned by lag_secs
    HotSwap { buffer: Arc<StreamBuffer>, gain: f32, lag_secs: f64, duration: f64 },
    Unqueue,
    Seek(f64),
    Stop,
}

// the song being decoded, its demuxer, its decoder and the resampler between its rate and the speaker's
struct Session {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track: u32,
    meta: super::DecodedMeta,
    resampler: Option<Fft<f32>>,
    // decoded stereo waiting to fill a resampler chunk
    pending: Vec<f32>,
    // frames to throw away after a seek, which lands a little before where it was asked to
    skip: u64,
    scratch: Vec<f32>,
    resample_in: Vec<f32>,
    resample_out: Vec<f32>,
}

// a song with what it needs around its session, its bytes, its loudness evening, its length and how far it has been decoded
struct Track {
    session: Session,
    buffer: Arc<StreamBuffer>,
    gain: f32,
    duration: f64,
    // output frames made from it so far, which says where in the song the decoder is
    frames: u64,
}

// a song waiting its turn, not opened yet
struct Queued {
    buffer: Arc<StreamBuffer>,
    gain: f32,
    duration: f64,
}

// two songs overlapping, the outgoing one fading down while the next one comes up
struct Fade {
    next: Track,
    done: u64,
    total: u64,
    out: Vec<f32>,
    inc: Vec<f32>,
    out_ended: bool,
    hot_swap: bool,
}

struct Decoder {
    shared: Arc<Shared>,
    rate: u32,
    channels: usize,
    current: Option<Track>,
    queued: Option<Queued>,
    fade: Option<Fade>,
    // true after the current track reached eof while still kept around for instant repeat/seek-from-end
    finished: bool,
    // samples ready for the ring, and the frames written into it so far
    ready: Vec<f32>,
    written: u64,
    silence: super::silence::SilenceSkipper,
    silence_out: Vec<f32>,
    tempo: super::tempo::TempoPitch,
    tempo_out: Vec<f32>,
    clock_tx: Producer<(u64, i64)>,
    pending_clock_delta: i64,
}

pub(crate) fn run(
    commands: Receiver<Command>,
    mut ring: Producer<f32>,
    clock_tx: Producer<(u64, i64)>,
    shared: Arc<Shared>,
    out_rate: u32,
    out_channels: usize,
) {
    let mut d = Decoder {
        shared,
        rate: out_rate,
        channels: out_channels,
        current: None,
        queued: None,
        fade: None,
        finished: false,
        ready: Vec::new(),
        written: 0,
        silence: super::silence::SilenceSkipper::new(out_rate),
        silence_out: Vec::new(),
        tempo: super::tempo::TempoPitch::new(out_rate),
        tempo_out: Vec::new(),
        clock_tx,
        pending_clock_delta: 0,
    };
    loop {
        // sleep at 0% cpu when idle or waiting at eof (for repeat/seek) instead of spinning
        let command = if (d.current.is_none() || d.finished) && d.ready.is_empty() {
            match commands.recv() {
                Ok(c) => Some(c),
                Err(_) => return,
            }
        } else {
            match commands.recv_timeout(Duration::ZERO) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        };
        if let Some(command) = command {
            d.obey(command);
            continue;
        }

        // samples go into the ring in whole frames, as many as fit, and the rest waits for the speaker to make room
        if !d.ready.is_empty() {
            let fits = (ring.slots() / d.channels) * d.channels;
            let n = fits.min(d.ready.len());
            if n == 0 {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            if let Ok(chunk) = ring.write_chunk_uninit(n) {
                chunk.fill_from_iter(d.ready.drain(..n));
                d.written += (n / d.channels) as u64;
            }
            continue;
        }
        d.produce();
    }
}

impl Decoder {
    fn obey(&mut self, command: Command) {
        match command {
            Command::Load { buffer, gain, duration } => {
                self.ready.clear();
                self.silence.reset();
                self.tempo.reset();
                self.pending_clock_delta = 0;
                self.fade = None;
                self.queued = None;
                self.finished = false;
                self.flush(0.0);
                self.shared.decoded_all.store(false, Ordering::Release);
                self.shared.ended.store(false, Ordering::Release);
                self.current = match open(buffer.clone(), self.rate) {
                    Ok(session) => {
                        if let Ok(mut slot) = self.shared.decoded.lock() {
                            *slot = session.meta.clone();
                        }
                        Some(Track { session, buffer, gain, duration, frames: 0 })
                    }
                    // a song skipped while it was still opening goes quietly, or its error would land on the next one
                    Err(e) => {
                        if !buffer.dropped() {
                            self.shared.fail(e);
                        }
                        None
                    }
                };
            }
            Command::Queue { buffer, gain, duration } => {
                if self.fade.is_none() {
                    self.queued = Some(Queued { buffer, gain, duration });
                }
            }
            Command::HotSwap { buffer, gain, lag_secs, duration } => {
                if let Some(cur) = &self.current {
                    if let Ok(mut session) = open(buffer.clone(), self.rate) {
                        let cur_secs = cur.frames as f64 / self.rate as f64;
                        let target_secs = (cur_secs - lag_secs).max(0.0);
                        if target_secs > 0.0 {
                            let _ = session.seek(target_secs);
                        }
                        if let Ok(mut slot) = self.shared.decoded.lock() {
                            *slot = session.meta.clone();
                        }
                        let cur_frames = cur.frames;
                        let next = Track { session, buffer, gain, duration, frames: cur_frames };
                        self.flush_dsp_buffers();
                        let total = (0.15 * self.rate as f64) as u64;
                        self.fade = Some(Fade {
                            next,
                            done: 0,
                            total: total.max(1),
                            out: Vec::new(),
                            inc: Vec::new(),
                            out_ended: false,
                            hot_swap: true,
                        });
                    }
                }
            }
            Command::Unqueue => {
                if self.fade.is_none() {
                    self.queued = None;
                }
            }
            Command::Seek(seconds) => {
                // a switch the speaker hasn't reached yet happens now, so the ui and the sound agree on which song this seek is in
                if self.shared.switch_at.swap(u64::MAX, Ordering::AcqRel) != u64::MAX {
                    self.shared.switched.store(true, Ordering::Release);
                }
                // a fade in progress is called off; hot-swap keeps the upgraded stream as current, crossfade re-queues next
                if let Some(fade) = self.fade.take() {
                    if fade.hot_swap {
                        self.current = Some(fade.next);
                    } else {
                        self.queued = Some(Queued { buffer: fade.next.buffer, gain: fade.next.gain, duration: fade.next.duration });
                    }
                }
                if let Some(track) = &mut self.current {
                    self.ready.clear();
                    self.silence.reset();
                    self.tempo.reset();
                    self.pending_clock_delta = 0;
                    if self.finished {
                        // fragmented mp4/webm containers can stall or return empty when seeking backward from eof,
                        // so reopen the demuxer/decoder from the in-memory StreamBuffer while reusing the resampler
                        if track.session.reopen(track.buffer.clone()) && seconds > 0.0 {
                            let _ = track.session.seek(seconds);
                        }
                    } else if !track.session.seek(seconds) && track.session.reopen(track.buffer.clone()) && seconds > 0.0 {
                        let _ = track.session.seek(seconds);
                    }
                    track.frames = (seconds * self.rate as f64) as u64;
                    self.finished = false;
                    // clear decoded_all before flush so the output callback cannot re-latch ended on the drained ring
                    self.shared.decoded_all.store(false, Ordering::Release);
                    self.shared.ended.store(false, Ordering::Release);
                    self.flush(seconds);
                    self.shared.ended.store(false, Ordering::Release);
                }
            }
            Command::Stop => {
                self.current = None;
                self.queued = None;
                self.fade = None;
                self.finished = false;
                self.ready.clear();
                self.silence.reset();
                self.tempo.reset();
                self.pending_clock_delta = 0;
                self.flush(0.0);
            }
        }
    }

    // empties what's queued for the speaker and starts counting the position again from seconds
    fn flush(&self, seconds: f64) {
        self.shared.switch_at.store(u64::MAX, Ordering::Release);
        // stage base_ms so the output callback swaps base_ms and played=0 together without spiking to target + old_played
        self.shared.pending_base_ms.store((seconds * 1000.0) as u64, Ordering::Release);
        self.shared.flush.store(true, Ordering::Release);
        // the speaker drops what's queued on its next pass, which is a few milliseconds away
        for _ in 0..100 {
            if !self.shared.flush.load(Ordering::Acquire) {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    // where in the output the next sample to be made will land
    fn produced(&self) -> u64 {
        self.written + (self.ready.len() / self.channels) as u64
    }

    fn fade_secs(&self) -> f64 {
        self.shared.crossfade_ms.load(Ordering::Acquire) as f64 / 1000.0
    }

    fn push_clock_delta(&mut self, delta: i64) {
        self.pending_clock_delta += delta;
        if self.pending_clock_delta != 0 && self.clock_tx.push((self.produced(), self.pending_clock_delta)).is_ok() {
            self.pending_clock_delta = 0;
        }
    }

    fn flush_dsp_buffers(&mut self) {
        let mut skipped = 0i64;
        let mut extra = 0i64;
        if self.silence.has_buffered() {
            self.silence_out.clear();
            skipped = self.silence.drain(&mut self.silence_out) as i64;
            extra += (self.silence_out.len() / 2) as i64;
            spread(&self.silence_out, self.channels, &mut self.ready);
        }
        if self.tempo.has_buffered() {
            self.tempo_out.clear();
            self.tempo.drain(&mut self.tempo_out);
            extra += (self.tempo_out.len() / 2) as i64;
            spread(&self.tempo_out, self.channels, &mut self.ready);
        }
        let delta = skipped - extra;
        if delta != 0 {
            self.push_clock_delta(delta);
        }
    }

    fn produce(&mut self) {
        if self.pending_clock_delta != 0 {
            self.push_clock_delta(0);
        }
        if self.fade.is_some() {
            self.produce_fade();
            return;
        }
        let Some(track) = &self.current else { return };
        // close enough to the end with the next song in hand, so start fading
        let fade = self.fade_secs();
        let at = track.frames as f64 / self.rate as f64;
        let due = fade > 0.05 && track.duration > fade * 2.0 && at >= track.duration - fade;
        if due && self.queued.as_ref().is_some_and(|q| q.buffer.has_enough(NEXT_READY_BYTES)) {
            if let Some(next) = self.open_queued() {
                self.flush_dsp_buffers();
                let total = (fade * self.rate as f64) as u64;
                self.mark_switch();
                self.fade = Some(Fade { next, done: 0, total: total.max(1), out: Vec::new(), inc: Vec::new(), out_ended: false, hot_swap: false });
                return;
            }
        }
        let Some(track) = &mut self.current else { return };
        match track.session.next_stereo() {
            Some(mut stereo) => {
                scale(&mut stereo, track.gain);
                let in_frames = (stereo.len() / 2) as i64;
                track.frames += in_frames as u64;
                let after_silence: &[f32] = if self.shared.skip_silence.load(Ordering::Acquire) {
                    self.silence_out.clear();
                    let _ = self.silence.process(&stereo, &mut self.silence_out);
                    &self.silence_out
                } else if self.silence.has_buffered() {
                    self.silence_out.clear();
                    self.silence.drain(&mut self.silence_out);
                    self.silence_out.extend_from_slice(&stereo);
                    &self.silence_out
                } else {
                    &stereo
                };
                let speed = f32::from_bits(self.shared.speed_bits.load(Ordering::Acquire));
                let pitch_st = f32::from_bits(self.shared.pitch_st_bits.load(Ordering::Acquire));
                let out_frames = if (speed - 1.0).abs() >= 1e-3 || pitch_st.abs() >= 1e-2 {
                    self.tempo_out.clear();
                    self.tempo.process(after_silence, speed, pitch_st, &mut self.tempo_out);
                    let n = (self.tempo_out.len() / 2) as i64;
                    spread(&self.tempo_out, self.channels, &mut self.ready);
                    n
                } else if self.tempo.has_buffered() {
                    self.tempo_out.clear();
                    self.tempo.drain(&mut self.tempo_out);
                    self.tempo_out.extend_from_slice(after_silence);
                    let n = (self.tempo_out.len() / 2) as i64;
                    spread(&self.tempo_out, self.channels, &mut self.ready);
                    n
                } else {
                    let n = (after_silence.len() / 2) as i64;
                    spread(after_silence, self.channels, &mut self.ready);
                    n
                };
                let delta = in_frames - out_frames;
                if delta != 0 {
                    self.push_clock_delta(delta);
                }
            }
            None => self.finish_current(),
        }
    }

    // the song ran out, a failed download says so unless the song was skipped, a queued song follows with no gap, otherwise the speaker plays out what's left
    fn finish_current(&mut self) {
        if self.silence.has_buffered() {
            self.silence_out.clear();
            let skipped = self.silence.flush_eof(&mut self.silence_out) as i64;
            let emitted = (self.silence_out.len() / 2) as i64;
            spread(&self.silence_out, self.channels, &mut self.ready);
            if skipped - emitted != 0 {
                self.push_clock_delta(skipped - emitted);
            }
        }
        if self.tempo.has_buffered() {
            self.tempo_out.clear();
            self.tempo.drain(&mut self.tempo_out);
            let emitted = (self.tempo_out.len() / 2) as i64;
            spread(&self.tempo_out, self.channels, &mut self.ready);
            if emitted != 0 {
                self.push_clock_delta(-emitted);
            }
        }
        if let Some(track) = self.current.as_ref().filter(|t| t.buffer.failed()) {
            let skipped = track.buffer.dropped();
            self.current = None;
            if !skipped {
                self.shared.fail("The connection dropped partway through this song.".into());
            }
            return;
        }
        if self.queued.is_some() {
            if let Some(next) = self.open_queued() {
                if let Ok(mut slot) = self.shared.decoded.lock() {
                    *slot = next.session.meta.clone();
                }
                self.mark_switch();
                self.current = Some(next);
                self.finished = false;
                return;
            }
        }
        // keep current track alive at eof so repeat-one and post-end seek restart from ram with zero network traffic
        self.finished = true;
        self.shared.decoded_all.store(true, Ordering::Release);
    }

    fn open_queued(&mut self) -> Option<Track> {
        let q = self.queued.take()?;
        match open(q.buffer.clone(), self.rate) {
            Ok(session) => Some(Track { session, buffer: q.buffer, gain: q.gain, duration: q.duration, frames: 0 }),
            Err(_) => None,
        }
    }

    // the speaker counts the next song from here on
    fn mark_switch(&self) {
        self.shared.switch_at.store(self.produced(), Ordering::Release);
    }

    // both songs, mixed on equal-power curves, one chunk at a time
    fn produce_fade(&mut self) {
        let Some(fade) = &mut self.fade else { return };
        let Some(cur) = &mut self.current else {
            // nothing to fade from any more, the next song simply carries on
            if let Some(f) = self.fade.take() {
                self.current = Some(f.next);
            }
            return;
        };
        let want = CHUNK * 2;
        while fade.out.len() < want && !fade.out_ended {
            match cur.session.next_stereo() {
                Some(mut s) => {
                    scale(&mut s, cur.gain);
                    fade.out.extend_from_slice(&s);
                }
                None => fade.out_ended = true,
            }
        }
        let mut next_ended = false;
        while fade.inc.len() < want {
            match fade.next.session.next_stereo() {
                Some(mut s) => {
                    scale(&mut s, fade.next.gain);
                    fade.inc.extend_from_slice(&s);
                }
                None => {
                    next_ended = true;
                    break;
                }
            }
        }
        let frames = if fade.out_ended { fade.inc.len() / 2 } else { (fade.out.len() / 2).min(fade.inc.len() / 2) };
        let mut mixed = Vec::with_capacity(frames * 2);
        for k in 0..frames {
            let t = ((fade.done + k as u64) as f32 / fade.total as f32).min(1.0);
            let (down, up) = ((t * FRAC_PI_2).cos(), (t * FRAC_PI_2).sin());
            let a = |i: usize| fade.out.get(i).copied().unwrap_or(0.0);
            mixed.push(a(k * 2) * down + fade.inc[k * 2] * up);
            mixed.push(a(k * 2 + 1) * down + fade.inc[k * 2 + 1] * up);
        }
        fade.out.drain(..(frames * 2).min(fade.out.len()));
        fade.inc.drain(..frames * 2);
        fade.done += frames as u64;
        fade.next.frames += frames as u64;
        cur.frames += frames as u64;
        spread(&mixed, self.channels, &mut self.ready);
        let over = fade.done >= fade.total || (fade.out_ended && fade.out.is_empty()) || next_ended;
        if over {
            if let Some(f) = self.fade.take() {
                let mut rest = f.inc;
                if !rest.is_empty() {
                    spread(&std::mem::take(&mut rest), self.channels, &mut self.ready);
                }
                if let Ok(mut slot) = self.shared.decoded.lock() {
                    *slot = f.next.session.meta.clone();
                }
                self.current = Some(f.next);
            }
        }
    }
}

fn scale(stereo: &mut [f32], gain: f32) {
    if (gain - 1.0).abs() > 1e-4 {
        stereo.iter_mut().for_each(|s| *s *= gain);
    }
}

// symphonia's own decoders plus opus, built once, so a phone's opus files and webm downloads play like any other song
fn codecs() -> &'static CodecRegistry {
    static CODECS: OnceLock<CodecRegistry> = OnceLock::new();
    CODECS.get_or_init(|| {
        let mut registry = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut registry);
        registry.register_audio_decoder_at_tier::<symphonia_opus::OpusDecoder>(Tier::Fallback);
        registry
    })
}

// verifies an audio file on disk can be demuxed and opened by symphonia before committing/renaming it
pub(crate) fn probe_file(path: &std::path::Path) -> Result<Option<f64>, String> {
    let buffer = StreamBuffer::from_file(path.to_path_buf())
        .ok_or_else(|| "Couldn't open downloaded file for verification.".to_string())?;
    let source = MediaSourceStream::new(Box::new(Reader::new(buffer)), MediaSourceStreamOptions::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let format = symphonia::default::get_probe()
        .probe(&hint, source, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| format!("Audio probe failed: {e}"))?;
    let track = format.default_track(TrackType::Audio).ok_or("No audio track found.")?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or("No audio codec parameters found.")?;
    let _decoder = codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|e| format!("Decoder unavailable: {e}"))?;
    let duration = track
        .num_frames
        .zip(params.sample_rate)
        .filter(|(frames, rate)| *frames > 0 && *rate > 0)
        .map(|(frames, rate)| frames as f64 / rate as f64);
    Ok(duration)
}

pub(super) fn open_demuxer_and_decoder(buffer: Arc<StreamBuffer>) -> Result<(Box<dyn FormatReader>, Box<dyn AudioDecoder>, u32, super::DecodedMeta, u32), String> {
    let failed = buffer.clone();
    let source = MediaSourceStream::new(Box::new(Reader::new(buffer)), MediaSourceStreamOptions::default());
    let mut hint = Hint::new();
    hint.with_extension("m4a");
    let format = symphonia::default::get_probe().probe(&hint, source, FormatOptions::default(), MetadataOptions::default()).map_err(|_| {
        if failed.failed() {
            "Couldn't download this song. Check your connection and try again.".to_string()
        } else {
            "This song's file looks damaged, so it can't play.".to_string()
        }
    })?;
    let track = format.default_track(TrackType::Audio).ok_or("This song has no sound in it.")?;
    let track_id = track.id;
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or("This song has no sound in it.")?.clone();
    let decoder = codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|_| "This song comes in a format the app can't play yet.".to_string())?;
    let in_rate = params.sample_rate.unwrap_or(44_100);
    let channels = params.channels.as_ref().map(|c| c.count()).filter(|&n| n > 0);
    let meta = super::DecodedMeta {
        codec: Some(decoder.codec_info().short_name.to_uppercase()),
        sample_rate: params.sample_rate,
        channels,
        bit_depth: params.bits_per_sample,
        resampled_from: None,
        resampled_to: None,
    };
    Ok((format, decoder, track_id, meta, in_rate))
}

fn open(buffer: Arc<StreamBuffer>, out_rate: u32) -> Result<Session, String> {
    let (format, decoder, track_id, mut meta, in_rate) = open_demuxer_and_decoder(buffer)?;
    let resampled = in_rate != out_rate;
    meta.resampled_from = resampled.then_some(in_rate);
    meta.resampled_to = resampled.then_some(out_rate);
    let resampler = if !resampled {
        None
    } else {
        Some(Fft::<f32>::new(in_rate as usize, out_rate as usize, CHUNK, 2, FixedSync::Input).map_err(|_| "Couldn't match the speaker's sample rate.".to_string())?)
    };
    Ok(Session { format, decoder, track: track_id, meta, resampler, pending: Vec::new(), skip: 0, scratch: Vec::new(), resample_in: Vec::new(), resample_out: Vec::new() })
}

impl Session {
    fn reopen(&mut self, buffer: Arc<StreamBuffer>) -> bool {
        let Ok((format, decoder, track_id, _, _)) = open_demuxer_and_decoder(buffer) else {
            return false;
        };
        self.format = format;
        self.decoder = decoder;
        self.track = track_id;
        self.skip = 0;
        self.pending.clear();
        if let Some(r) = &mut self.resampler {
            r.reset();
        }
        true
    }

    fn seek(&mut self, seconds: f64) -> bool {
        let Some(time) = Time::try_from_secs_f64(seconds.max(0.0)) else { return false };
        let ok = match self.format.seek(SeekMode::Accurate, SeekTo::Time { time, track_id: Some(self.track) }) {
            Ok(seeked) => {
                self.skip = seeked.required_ts.get().saturating_sub(seeked.actual_ts.get()) as u64;
                true
            }
            Err(_) => {
                self.skip = 0;
                false
            }
        };
        self.decoder.reset();
        self.pending.clear();
        if let Some(r) = &mut self.resampler {
            r.reset();
        }
        ok
    }

    // the next stretch of the song as interleaved stereo at the speaker's rate, or none at the end
    fn next_stereo(&mut self) -> Option<Vec<f32>> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) | Err(_) => return self.drain(),
            };
            if packet.track_id != self.track {
                continue;
            }
            // a damaged packet is skipped rather than ending the song
            let Ok(decoded) = self.decoder.decode(&packet) else { continue };
            let channels = decoded.spec().channels().count().max(1);
            self.scratch.clear();
            decoded.copy_to_vec_interleaved::<f32>(&mut self.scratch);
            let mut stereo = to_stereo(&self.scratch, channels);
            if self.skip > 0 {
                let drop = (self.skip as usize).min(stereo.len() / 2);
                stereo.drain(..drop * 2);
                self.skip -= drop as u64;
            }
            let out = self.resample(stereo, false);
            if !out.is_empty() {
                return Some(out);
            }
        }
    }

    // whatever the resampler is still holding once the song has run out
    fn drain(&mut self) -> Option<Vec<f32>> {
        if self.resampler.is_none() || self.pending.is_empty() {
            return None;
        }
        let out = self.resample(Vec::new(), true);
        (!out.is_empty()).then_some(out)
    }

    fn resample(&mut self, stereo: Vec<f32>, last: bool) -> Vec<f32> {
        let Some(resampler) = &mut self.resampler else { return stereo };
        self.pending.extend_from_slice(&stereo);
        let mut out = Vec::new();
        let out_frames = resampler.output_frames_max();
        self.resample_out.resize(out_frames * 2, 0.0);
        while self.pending.len() >= CHUNK * 2 || (last && !self.pending.is_empty()) {
            let frames = (self.pending.len() / 2).min(CHUNK);
            self.resample_in.clear();
            self.resample_in.extend_from_slice(&self.pending[..frames * 2]);
            // the final short chunk is padded with silence because the resampler only takes whole chunks
            self.resample_in.resize(CHUNK * 2, 0.0);
            let Ok(input_adapter) = InterleavedSlice::new(&self.resample_in, 2, CHUNK) else { break };
            let Ok(mut output_adapter) = InterleavedSlice::new_mut(&mut self.resample_out, 2, out_frames) else { break };
            let Ok((_, produced)) = resampler.process_into_buffer(&input_adapter, &mut output_adapter, None) else { break };
            out.extend_from_slice(&self.resample_out[..produced * 2]);
            self.pending.drain(..frames * 2);
        }
        out
    }
}

fn to_stereo(samples: &[f32], channels: usize) -> Vec<f32> {
    match channels {
        2 => samples.to_vec(),
        1 => samples.iter().flat_map(|s| [*s, *s]).collect(),
        n => samples.chunks(n).flat_map(|f| [f[0], f[1]]).collect(),
    }
}

// stereo laid out for however many channels the speaker has, left and right first and any others silent
fn spread(stereo: &[f32], channels: usize, out: &mut Vec<f32>) {
    if channels == 2 {
        out.extend_from_slice(stereo);
        return;
    }
    for frame in stereo.chunks(2) {
        match channels {
            1 => out.push((frame[0] + frame[1]) * 0.5),
            _ => {
                out.push(frame[0]);
                out.push(frame[1]);
                out.extend(std::iter::repeat_n(0.0, channels - 2));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rtrb::RingBuffer;
    use std::sync::mpsc;

    fn tiny_wav(frames: u32, sample_rate: u32) -> Vec<u8> {
        let channels: u16 = 2;
        let bits: u16 = 16;
        let block_align = channels * (bits / 8);
        let data_bytes = frames * block_align as u32;
        let mut wav = Vec::with_capacity(44 + data_bytes as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&channels.to_le_bytes());
        wav.extend_from_slice(&sample_rate.to_le_bytes());
        wav.extend_from_slice(&(sample_rate * block_align as u32).to_le_bytes());
        wav.extend_from_slice(&block_align.to_le_bytes());
        wav.extend_from_slice(&bits.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_bytes.to_le_bytes());
        for i in 0..frames {
            let sample = ((i as f32 * 0.1).sin() * 12000.0) as i16;
            wav.extend_from_slice(&sample.to_le_bytes());
            wav.extend_from_slice(&sample.to_le_bytes());
        }
        wav
    }

    #[test]
    fn seek_after_eof_replays_from_memory_buffer() {
        let in_rate = 44_100;
        let out_rate = 48_000;
        let frames = 2048u32;
        let buf = StreamBuffer::new();
        let wav = tiny_wav(frames, in_rate);
        buf.set_total(wav.len() as u64);
        buf.push(&wav);
        buf.finish(true);

        let shared = Arc::new(Shared::default());
        let (tx, rx) = mpsc::channel();
        let (prod, mut cons) = RingBuffer::<f32>::new(16384);
        let (clock_tx, _clock_rx) = RingBuffer::<(u64, i64)>::new(16);
        let shared_thread = shared.clone();
        let handle = std::thread::spawn(move || run(rx, prod, clock_tx, shared_thread, out_rate, 2));

        tx.send(Command::Load { buffer: buf, gain: 1.0, duration: frames as f64 / in_rate as f64 }).unwrap();
        let wait_flag = |flag: &dyn Fn() -> bool| {
            let start = std::time::Instant::now();
            while !flag() {
                assert!(start.elapsed() < Duration::from_secs(3), "timed out waiting for decoder flag");
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        let drain_ring = |c: &mut rtrb::Consumer<f32>| -> usize {
            let mut count = 0;
            while c.pop().is_ok() {
                count += 1;
            }
            count
        };

        // First play runs to EOF and sets decoded_all.
        wait_flag(&|| shared.decoded_all.load(Ordering::Acquire));
        let first_samples = drain_ring(&mut cons);
        assert!(first_samples > 0, "expected samples on first play");

        // Simulate output callback marking flush complete and seeking back to 0 twice for repeat-one.
        let flusher_shared = shared.clone();
        let flusher_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_flag = flusher_stop.clone();
        let flusher = std::thread::spawn(move || {
            while !stop_flag.load(Ordering::Acquire) {
                if flusher_shared.flush.load(Ordering::Acquire) {
                    flusher_shared.flush.store(false, Ordering::Release);
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        });

        for loop_idx in 1..=2 {
            shared.ended.store(true, Ordering::Release);
            tx.send(Command::Seek(0.0)).unwrap();
            wait_flag(&|| !shared.ended.load(Ordering::Acquire));
            wait_flag(&|| shared.decoded_all.load(Ordering::Acquire));
            let replay_samples = drain_ring(&mut cons);
            assert!(replay_samples > 0, "expected samples on replay #{loop_idx} after eof");
        }

        flusher_stop.store(true, Ordering::Release);
        drop(tx);
        flusher.join().unwrap();
        handle.join().unwrap();
    }
}
