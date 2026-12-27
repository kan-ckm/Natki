// spectrum onset-flux Pearson-r lag and level matcher for seamless Quality Auto-Upgrade hot-swap (ported from Mochy QualityAutoUpgrade.kt)

use super::stream::StreamBuffer;
use std::sync::Arc;

pub const BANDS_16: usize = 16;
const MAX_LAG_MS: i32 = 400;
const GRID_MS: i32 = 4;
const SAME_MS: i32 = 16;
const MAX_FRAME_GAP_MS: i64 = 60;
const MIN_ONSETS: usize = 20;
const MIN_PAIRS: usize = 60;
const MIN_SCORE: f32 = 0.50;
const CLEAR_MARGIN: f32 = 0.08;
const MIN_LEVEL_FRAMES: usize = 16;
const BAND_RANGE_DB: f32 = 60.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StreamAlignment {
    pub lag_ms: i32,
    pub sure: bool,
    pub level_db: f32,
}

// extracts compact 16-band log-energy frames starting at `start_secs` for up to `window_secs`
pub fn extract_frames(source: Arc<StreamBuffer>, start_secs: f64, window_secs: f64) -> Option<Vec<(i64, [f32; BANDS_16])>> {
    let (mut format, mut decoder, track_id, _, sample_rate) = super::decode::open_demuxer_and_decoder(source).ok()?;
    let sr = sample_rate.max(8_000) as f64;
    if start_secs > 0.2 {
        if let Some(t) = symphonia::core::units::Time::try_from_secs_f64(start_secs) {
            let _ = format.seek(
                symphonia::core::formats::SeekMode::Accurate,
                symphonia::core::formats::SeekTo::Time { time: t, track_id: Some(track_id) },
            );
            decoder.reset();
        }
    }
    let hop = ((sr * 0.020).round() as usize).max(256);
    let max_samples = (sr * window_secs.clamp(3.0, 20.0)) as usize;
    let mut mono_buf: Vec<f32> = Vec::with_capacity(hop * 2);
    let mut scratch: Vec<f32> = Vec::new();
    let mut total_frames = 0usize;
    let mut out = Vec::with_capacity((window_secs / 0.02) as usize + 8);
    let base_ms = (start_secs * 1000.0) as i64;

    loop {
        if total_frames >= max_samples {
            break;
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
        for frame in scratch.chunks_exact(ch) {
            let m = if ch >= 2 { (frame[0] + frame[1]) * 0.5 } else { frame[0] };
            mono_buf.push(m);
            total_frames += 1;
            if mono_buf.len() >= hop {
                let bands = fold_16_bands(&mono_buf, sr as f32);
                let time_ms = base_ms + ((total_frames as f64 / sr) * 1000.0) as i64;
                out.push((time_ms, bands));
                mono_buf.clear();
            }
            if total_frames >= max_samples {
                break;
            }
        }
    }
    (!out.is_empty()).then_some(out)
}

// lightweight 16-subband energy estimator using a bank of sub-window RMS & zero-crossing energy slices
fn fold_16_bands(chunk: &[f32], _rate: f32) -> [f32; BANDS_16] {
    let n = chunk.len().max(1);
    let mut bands = [0.0f32; BANDS_16];
    // use 16 staggered DFT probe tones spread logarithmically from 80 Hz to 10 kHz
    let freqs: [f32; BANDS_16] = [
        0.010, 0.014, 0.019, 0.026, 0.036, 0.049, 0.067, 0.091,
        0.124, 0.168, 0.228, 0.310, 0.420, 0.570, 0.770, 0.940,
    ];
    for (b, &omega) in freqs.iter().enumerate() {
        let mut re = 0.0f32;
        let mut im = 0.0f32;
        let w = std::f32::consts::PI * omega * 0.5;
        let (sw, cw) = w.sin_cos();
        let (mut cs, mut sn) = (1.0f32, 0.0f32);
        let step = (n / 128).max(1);
        let mut cnt = 0usize;
        for &s in chunk.iter().step_by(step) {
            re += s * cs;
            im -= s * sn;
            let ncs = cs * cw - sn * sw;
            let nsn = sn * cw + cs * sw;
            cs = ncs;
            sn = nsn;
            cnt += 1;
        }
        let mag = ((re * re + im * im).sqrt() / cnt.max(1) as f32).max(1e-6);
        let db = 20.0 * mag.log10();
        bands[b] = ((db + BAND_RANGE_DB) / BAND_RANGE_DB).clamp(0.0, 1.0);
    }
    bands
}

fn onsets(frames: &[(i64, [f32; BANDS_16])]) -> Vec<(i64, f32)> {
    let mut out = Vec::with_capacity(frames.len());
    for pair in frames.windows(2) {
        let (t0, a) = pair[0];
        let (t1, b) = pair[1];
        if t1 - t0 > MAX_FRAME_GAP_MS {
            continue;
        }
        let mut rise = 0.0f32;
        for k in 0..BANDS_16 {
            rise += (b[k] - a[k]).max(0.0);
        }
        out.push((t1, rise));
    }
    out
}

fn value_at(samples: &[(i64, f32)], t: i64) -> Option<f32> {
    let first = samples.first()?.0;
    let last = samples.last()?.0;
    if t < first || t > last {
        return None;
    }
    let mut lo = 0usize;
    let mut hi = samples.len() - 1;
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if samples[mid].0 <= t { lo = mid } else { hi = mid }
    }
    let (t0, v0) = samples[lo];
    let (t1, v1) = samples[hi];
    if t1 - t0 > MAX_FRAME_GAP_MS {
        return None;
    }
    if t1 == t0 {
        return Some(v0);
    }
    Some(v0 + (v1 - v0) * (t - t0) as f32 / (t1 - t0) as f32)
}

fn pearson_score(main: &[(i64, f32)], copy: &[(i64, f32)], lag: i32) -> Option<f32> {
    let (mut n, mut sx, mut sy, mut sxx, mut syy, mut sxy) = (0usize, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut t = copy.first()?.0;
    let end = copy.last()?.0;
    while t <= end {
        if let (Some(x), Some(y)) = (value_at(copy, t), value_at(main, t + lag as i64)) {
            let (xd, yd) = (x as f64, y as f64);
            n += 1;
            sx += xd;
            sy += yd;
            sxx += xd * xd;
            syy += yd * yd;
            sxy += xd * yd;
        }
        t += GRID_MS as i64;
    }
    if n < MIN_PAIRS {
        return None;
    }
    let nf = n as f64;
    let cov = sxy - sx * sy / nf;
    let spread = ((sxx - sx * sx / nf) * (syy - sy * sy / nf)).sqrt();
    (spread > 1e-9).then_some((cov / spread) as f32)
}

fn level_diff_db(main: &[(i64, [f32; BANDS_16])], copy: &[(i64, [f32; BANDS_16])], lag: i32) -> f32 {
    let mut diffs = Vec::with_capacity(copy.len());
    for &(time, bands) in copy {
        let target = time + lag as i64;
        let Some(&(mt, other)) = main.iter().min_by_key(|&&(t, _)| (t - target).abs()) else { continue };
        if (mt - target).abs() > MAX_FRAME_GAP_MS / 2 {
            continue;
        }
        let (mut sum, mut count) = (0.0f32, 0usize);
        for k in 0..BANDS_16 {
            let (a, b) = (bands[k], other[k]);
            if (0.04..=0.96).contains(&a) && (0.04..=0.96).contains(&b) {
                sum += a - b;
                count += 1;
            }
        }
        if count >= BANDS_16 / 3 {
            diffs.push(sum / count as f32);
        }
    }
    if diffs.len() < MIN_LEVEL_FRAMES {
        return 0.0;
    }
    diffs.sort_by(|a, b| a.total_cmp(b));
    diffs[diffs.len() / 2] * BAND_RANGE_DB
}

// returns lag_ms where copy[t] matches main[t + lag_ms], plus median level difference in dB
pub fn compare_frames(main: &[(i64, [f32; BANDS_16])], copy: &[(i64, [f32; BANDS_16])]) -> Option<StreamAlignment> {
    let m_on = onsets(main);
    let c_on = onsets(copy);
    if m_on.len() < MIN_ONSETS || c_on.len() < MIN_ONSETS {
        return None;
    }
    let mut best_lag = 0i32;
    let mut best_score = -1.0f32;
    let mut near_score = -1.0f32;
    let mut lag = -MAX_LAG_MS;
    while lag <= MAX_LAG_MS {
        if let Some(sc) = pearson_score(&m_on, &c_on, lag) {
            if sc > best_score {
                best_score = sc;
                best_lag = lag;
            }
            if lag.abs() <= SAME_MS {
                near_score = near_score.max(sc);
            }
        }
        lag += GRID_MS;
    }
    if best_score < 0.0 {
        return None;
    }
    let sure = best_score >= MIN_SCORE && (best_lag.abs() <= SAME_MS || best_score - near_score >= CLEAR_MARGIN);
    let used_lag = if sure { best_lag } else { 0 };
    let level_db = level_diff_db(main, copy, used_lag);
    Some(StreamAlignment { lag_ms: used_lag, sure, level_db })
}

pub fn align_streams(main: Arc<StreamBuffer>, copy: Arc<StreamBuffer>, at_secs: f64) -> Option<StreamAlignment> {
    let start = at_secs.max(0.0);
    let m = extract_frames(main, start, 8.0)?;
    let c = extract_frames(copy, start, 8.0)?;
    compare_frames(&m, &c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_frames_recovers_lag_and_level_diff() {
        let count = 250usize; // 5 seconds at 20 ms/frame
        let db_shift = 3.0 / BAND_RANGE_DB;
        let pulse = |t_ms: i64| -> f32 {
            // deterministic sharp onset hits at irregular intervals so autocorrelation has one clear peak
            let hits = [400i64, 920, 1580, 2100, 2860, 3420, 4180, 4640];
            let mut v = 0.25f32;
            for &h in &hits {
                let d = t_ms - h;
                if (0..180).contains(&d) {
                    v = v.max(0.25 + 0.55 * (1.0 - d as f32 / 180.0));
                }
            }
            v
        };
        let main: Vec<(i64, [f32; BANDS_16])> = (0..count)
            .map(|i| {
                let t = i as i64 * 20;
                (t, [pulse(t); BANDS_16])
            })
            .collect();
        // copy is shifted so copy[t] matches main[t + 140ms], and +3 dB louder
        let copy: Vec<(i64, [f32; BANDS_16])> = (0..count)
            .map(|i| {
                let t = i as i64 * 20;
                (t, [(pulse(t + 140) + db_shift).clamp(0.0, 1.0); BANDS_16])
            })
            .collect();
        let res = compare_frames(&main, &copy).expect("alignment found");
        assert!(res.sure, "expected sure match, got {res:?}");
        assert!((res.lag_ms - 140).abs() <= 12, "lag_ms={}", res.lag_ms);
        assert!((res.level_db - 3.0).abs() <= 1.0, "level_db={}", res.level_db);
    }
}
