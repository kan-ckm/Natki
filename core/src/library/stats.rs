// what the listening adds up to, by week, month and all time

use super::*;

pub(super) fn build_period_stats(
    store: &StoreData,
    since_ms: Option<i64>,
    now_ms: i64,
) -> PeriodStats {
    let mut song_counts: HashMap<String, usize> = HashMap::new();
    let mut artist_counts: HashMap<String, (Option<String>, usize, Option<String>, usize)> = HashMap::new();
    let mut hourly = [0u32; 24];
    let mut plays = 0usize;
    let mut total_ms = 0i64;

    for ev in &store.events {
        if ev.played_at > now_ms {
            continue;
        }
        if let Some(min_ms) = since_ms {
            if ev.played_at < min_ms {
                continue;
            }
        }
        plays += 1;
        *song_counts.entry(ev.song_id.clone()).or_insert(0) += 1;
        total_ms += if ev.play_time > 0 {
            ev.play_time
        } else {
            store.songs.get(&ev.song_id).and_then(|s| s.item.duration).unwrap_or(200).max(0) * 1000
        };
        if let Some(dt) = Local.timestamp_millis_opt(ev.played_at).single() {
            hourly[dt.hour() as usize] += 1;
        }
    }

    let skips = store
        .skips
        .iter()
        .filter(|sk| sk.at <= now_ms && since_ms.is_none_or(|min_ms| sk.at >= min_ms))
        .count();

    let mut top_songs: Vec<TopSongEntry> = song_counts
        .iter()
        .filter_map(|(id, &count)| {
            store.songs.get(id).map(|s| {
                let thumb = (!s.item.thumbnail.is_empty()).then(|| s.item.thumbnail.clone());
                for artist in s.item.artists.iter().take(2) {
                    let entry = artist_counts
                        .entry(artist.name.clone())
                        .or_insert((artist.id.clone(), 0, None, 0));
                    if entry.0.is_none() && artist.id.is_some() {
                        entry.0 = artist.id.clone();
                    }
                    entry.1 += count;
                    if count >= entry.3 && thumb.is_some() {
                        entry.2 = thumb.clone();
                        entry.3 = count;
                    }
                }
                TopSongEntry { song: s.item.clone(), plays: count }
            })
        })
        .collect();
    top_songs.sort_by(|a, b| b.plays.cmp(&a.plays).then_with(|| a.song.title.cmp(&b.song.title)));
    let unique_songs = song_counts.len();
    let unique_artists = artist_counts.len();

    let mut top_artists: Vec<TopArtistEntry> = artist_counts
        .into_iter()
        .map(|(name, (id, count, cover, _))| TopArtistEntry { name, id, plays: count, cover })
        .collect();
    top_artists.sort_by(|a, b| b.plays.cmp(&a.plays).then_with(|| a.name.cmp(&b.name)));
    top_songs.truncate(20);
    top_artists.truncate(12);

    let peak_hour = hourly
        .iter()
        .enumerate()
        .filter(|(_, &c)| c > 0)
        .max_by_key(|(_, &c)| c)
        .map(|(h, _)| h as u8);

    PeriodStats {
        plays,
        minutes: (total_ms / 60_000) as usize,
        unique_songs,
        unique_artists,
        skips,
        hourly,
        peak_hour,
        top_songs,
        top_artists,
        top_genres: build_top_genres(&song_counts, store, plays),
        prev_period_minutes: prev_minutes(store, since_ms, now_ms),
    }
}

pub(super) fn prev_minutes(store: &StoreData, since_ms: Option<i64>, now_ms: i64) -> Option<usize> {
    let min_ms = since_ms?;
    let span = (now_ms - min_ms).max(1);
    let prev_start = min_ms - span;
    let mut ms = 0i64;
    for ev in &store.events {
        if ev.played_at >= prev_start && ev.played_at < min_ms {
            ms += if ev.play_time > 0 {
                ev.play_time
            } else {
                store.songs.get(&ev.song_id).and_then(|s| s.item.duration).unwrap_or(200).max(0) * 1000
            };
        }
    }
    (ms > 0).then_some((ms / 60_000) as usize)
}

// groups listening activity using real genre tags first, falling back to lightweight style buckets
pub(super) fn build_top_genres(song_counts: &HashMap<String, usize>, store: &StoreData, total_plays: usize) -> Vec<TopGenreEntry> {
    if total_plays == 0 {
        return Vec::new();
    }
    let mut buckets: HashMap<String, usize> = HashMap::new();
    for (id, &count) in song_counts {
        let Some(song) = store.songs.get(id) else { continue };
        let label = store
            .song_genres
            .get(id)
            .filter(|g| !g.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| infer_style_bucket(&song.item).to_string());
        *buckets.entry(label).or_insert(0) += count;
    }
    let mut out: Vec<TopGenreEntry> = buckets
        .into_iter()
        .map(|(name, plays)| TopGenreEntry {
            name,
            plays,
            fraction: plays as f32 / total_plays as f32,
        })
        .collect();
    out.sort_by(|a, b| b.plays.cmp(&a.plays).then_with(|| a.name.cmp(&b.name)));
    out.truncate(5);
    out
}

pub(super) fn infer_style_bucket(song: &SongItem) -> &'static str {
    let lower = format!(
        "{} {}",
        song.title,
        song.album.as_ref().map(|a| a.name.as_str()).unwrap_or("")
    )
    .to_lowercase();
    if song.id.starts_with("LOCAL_") {
        return "Local Library";
    }
    if lower.contains("lo-fi") || lower.contains("lofi") || lower.contains("chill") || lower.contains("ambient") {
        "Chill & Lo-Fi"
    } else if lower.contains("remix") || lower.contains("edm") || lower.contains("house") || lower.contains("synth") {
        "Electronic"
    } else if lower.contains("acoustic") || lower.contains("piano") || lower.contains("ballad") {
        "Acoustic & Ballad"
    } else if lower.contains("rap") || lower.contains("hip hop") || lower.contains("hip-hop") || lower.contains("trap") {
        "Hip-Hop"
    } else if lower.contains("rock") || lower.contains("metal") || lower.contains("punk") || lower.contains("indie") {
        "Rock & Indie"
    } else if lower.contains("jazz") || lower.contains("blues") || lower.contains("soul") || lower.contains("r&b") {
        "R&B & Jazz"
    } else if lower.contains("ost") || lower.contains("soundtrack") || lower.contains("theme") || lower.contains("score") {
        "Soundtracks"
    } else if lower.contains("live") || lower.contains("session") || lower.contains("cover") {
        "Live & Sessions"
    } else {
        "Pop & Vocal"
    }
}

pub(super) fn compute_insights(store: &StoreData, now_ms: i64) -> ListeningInsights {
    const DAY_MS: i64 = 86_400_000;
    let week = build_period_stats(store, Some(now_ms - 7 * DAY_MS), now_ms);
    let month = build_period_stats(store, Some(now_ms - 30 * DAY_MS), now_ms);
    let all_time = build_period_stats(store, None, now_ms);

    let mut today_ms = 0i64;
    let mut active_days: HashSet<chrono::NaiveDate> = HashSet::new();
    let today_date = Local
        .timestamp_millis_opt(now_ms)
        .single()
        .unwrap_or_else(Local::now)
        .date_naive();

    for ev in &store.events {
        if ev.played_at > now_ms {
            continue;
        }
        let Some(dt) = Local.timestamp_millis_opt(ev.played_at).single() else { continue };
        let date = dt.date_naive();
        if date == today_date {
            today_ms += if ev.play_time > 0 {
                ev.play_time
            } else {
                store.songs.get(&ev.song_id).and_then(|s| s.item.duration).unwrap_or(200).max(0) * 1000
            };
        }
        if ev.played_at >= now_ms - 30 * DAY_MS {
            active_days.insert(date);
        }
    }

    // count consecutive local days ending today (or yesterday if nothing played yet today)
    let mut streak_days = 0usize;
    let start_day = if active_days.contains(&today_date) {
        Some(today_date)
    } else {
        today_date.pred_opt().filter(|d| active_days.contains(d))
    };
    if let Some(mut day) = start_day {
        let mut all_dates: HashSet<chrono::NaiveDate> = active_days.clone();
        for ev in &store.events {
            if ev.played_at <= now_ms {
                if let Some(dt) = Local.timestamp_millis_opt(ev.played_at).single() {
                    all_dates.insert(dt.date_naive());
                }
            }
        }
        while all_dates.contains(&day) {
            streak_days += 1;
            let Some(prev) = day.pred_opt() else { break };
            day = prev;
        }
    }

    ListeningInsights {
        streak_days,
        active_days_30d: active_days.len(),
        today_minutes: (today_ms / 60_000) as usize,
        week,
        month,
        all_time,
    }
}
