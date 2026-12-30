// where a song's audio comes from and getting all of it here

use super::*;

// what a module is asked about, the song's name, its first artist, album and length
pub(super) fn track_of(song: &SongItem) -> modules::Track {
    modules::Track {
        title: song.title.clone(),
        artist: song.artists.first().map(|a| a.name.clone()).unwrap_or_default(),
        album: song.album.as_ref().map(|a| a.name.clone()),
        duration_secs: song.duration,
    }
}

// a song living on a paired phone, local disk, or a self-hosted media server; anything else goes to youtube
pub(super) async fn linked_or_local(
    link: &Arc<LinkHub>,
    local: &LocalMusic,
    remote_sources: &Arc<natki_core::sources::RemoteSources>,
    song: &SongItem,
) -> Option<Result<Playable, String>> {
    let source = song.source.as_deref()?;
    let duration = song.duration.map(|d| d as f64);
    if let Some(device_id) = source.strip_prefix("link:") {
        return Some(start_device_stream(link, device_id, song, duration).await);
    }
    if natki_core::sources::parse_source_tag(source).is_some() {
        return Some(start_remote_server_stream(remote_sources, song, duration).await);
    }
    if source != "local" {
        return None;
    }
    let Some(track) = local.get(&song.id).await else {
        return Some(Err("Couldn't find this song's file on this computer any more.".into()));
    };
    let ext = Path::new(&track.path).extension().and_then(|e| e.to_str()).unwrap_or("").to_uppercase();
    let Some(buffer) = StreamBuffer::from_file(PathBuf::from(&track.path)) else {
        return Some(Err("Couldn't find this song's file on this computer any more.".into()));
    };
    let file_size = Some(buffer.len());
    let replay_gain = match track.replay_gain {
        Some(rg) => Some(rg),
        None => {
            let p = PathBuf::from(&track.path);
            tokio::task::spawn_blocking(move || ReplayGainInfo::from_path(&p))
                .await
                .ok()
                .flatten()
        }
    };
    let meta = StreamMeta {
        provider: "Local file".into(),
        codec: if ext.is_empty() { "FILE".into() } else { track.quality() },
        mime: Some(track.mime.clone()),
        sample_rate: track.sample_rate.map(i64::from),
        bitrate: None,
        loudness_db: None,
        replay_gain,
        file_size,
        media_id: song.id.clone(),
        device: None,
    };
    Some(Ok(Playable { buffer, duration, loudness_db: None, replay_gain, meta }))
}

// a song living on a paired phone, found again first when it moved, then downloaded over the wi-fi and never asked of youtube
pub(super) async fn start_device_stream(link: &Arc<LinkHub>, device_id: &str, song: &SongItem, duration: Option<f64>) -> Result<Playable, String> {
    let path = format!("/file/{}", song.id);
    let away = "This song lives on a phone that isn't around right now. Open Natki there and try again.";
    let url = link.reach_file(device_id, &path, false).await.ok_or(away)?;
    let file = link.file_of(device_id, &song.id).await;
    let mime = file.as_ref().map(|f| f.mime.clone()).filter(|m| !m.is_empty());
    let meta = StreamMeta {
        provider: "Natki Link".into(),
        // left empty so the stream info names what the decoder really found, a phone's mime can't tell aac from alac
        codec: String::new(),
        mime,
        file_size: file.as_ref().map(|f| f.bytes).filter(|b| *b > 0),
        media_id: song.id.clone(),
        device: link.device_name(device_id).await,
        ..StreamMeta::default()
    };
    let buffer = StreamBuffer::new();
    tokio::spawn(download_from_device(link.clone(), device_id.to_string(), path, url, buffer.clone()));
    Ok(Playable { buffer, duration, loudness_db: None, replay_gain: None, meta })
}

// a module's stream downloads the same way as youtube's, it just never asks youtube for a fresh link
pub(super) fn start_module_stream(innertube: &Arc<InnerTube>, song_id: &str, found: modules::Found) -> Playable {
    let provider = if found.module.is_empty() { "Module".into() } else { found.module.clone() };
    let codec = if found.format.is_empty() { "MODULE".into() } else { found.format.to_uppercase() };
    let info = StreamInfo {
        url: found.url,
        proxy_url: String::new(),
        headers: Default::default(),
        codec: codec.clone(),
        sample_rate: None,
        bitrate: None,
        loudness_db: None,
        expires_at_unix: 0,
        is_hls: false,
        approx_duration: None,
        format_label: String::new(),
        content_length: None,
        mime_type: None,
        patched_init: None,
        client_name: None,
    };
    let buffer = StreamBuffer::new();
    tokio::spawn(download(innertube.clone(), song_id.to_string(), false, info, buffer.clone()));
    let meta = StreamMeta { provider, codec, media_id: song_id.to_string(), ..StreamMeta::default() };
    Playable { buffer, duration: None, loudness_db: None, replay_gain: None, meta }
}

pub(super) fn is_unavailable_for_fallback(reason: &str) -> bool {
    let lower = reason.to_lowercase();
    if lower.contains("network error")
        || lower.contains("dns")
        || lower.contains("timed out")
        || InnerTube::is_bot_check_error(reason)
        || lower.contains("only served the start of this song recently")
        || lower.contains("login_required")
        || lower.contains("sign in")
        || lower.contains("age")
    {
        return false;
    }
    lower.contains("not available")
        || lower.contains("unplayable")
        || lower.contains("no playable stream")
        || lower.contains("only serves the start")
}

pub(super) fn strip_decorative_brackets(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut depth_paren = 0usize;
    let mut depth_bracket = 0usize;
    for ch in title.chars() {
        match ch {
            '(' => depth_paren += 1,
            ')' => depth_paren = depth_paren.saturating_sub(1),
            '[' => depth_bracket += 1,
            ']' => depth_bracket = depth_bracket.saturating_sub(1),
            _ if depth_paren == 0 && depth_bracket == 0 => out.push(ch),
            _ => {}
        }
    }
    let cleaned = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() {
        title.trim().to_string()
    } else {
        cleaned
    }
}

pub(super) fn pick_fallback_candidates(original: &SongItem, items: &[YTItem]) -> Vec<String> {
    use natki_core::youtube::search::{fold_phrase, has_whole_word, SYNC_VERSION_WORDS};

    let orig_title = fold_phrase(&strip_decorative_brackets(&original.title));
    if orig_title.is_empty() {
        return Vec::new();
    }
    let orig_title_full = fold_phrase(&original.title);
    let orig_artists: Vec<String> = original
        .artists
        .iter()
        .map(|a| fold_phrase(&a.name))
        .filter(|a| !a.is_empty())
        .collect();

    let mut scored: Vec<(i32, String)> = Vec::new();
    for item in items {
        let YTItem::Song(cand) = item else { continue };
        if cand.id.is_empty() || cand.id == original.id {
            continue;
        }
        let cand_title_raw = fold_phrase(&cand.title);
        let cand_title = fold_phrase(&strip_decorative_brackets(&cand.title));
        if cand_title.is_empty() {
            continue;
        }
        // reject altered versions unless the original title already asked for them
        if SYNC_VERSION_WORDS.iter().any(|w| has_whole_word(&cand_title_raw, w) && !has_whole_word(&orig_title_full, w)) {
            continue;
        }

        let mut score = if cand_title == orig_title {
            120
        } else if cand_title.contains(&orig_title) || orig_title.contains(&cand_title) {
            let short = cand_title.len().min(orig_title.len());
            let long = cand_title.len().max(orig_title.len()).max(1);
            if short * 100 / long < 60 {
                continue;
            }
            60
        } else {
            continue;
        };

        if !orig_artists.is_empty() {
            let cand_artists: Vec<String> = cand
                .artists
                .iter()
                .map(|a| fold_phrase(&a.name))
                .filter(|a| !a.is_empty())
                .collect();
            let artist_match = orig_artists.iter().any(|oa| {
                cand_artists.iter().any(|ca| ca == oa || ca.contains(oa.as_str()) || oa.contains(ca.as_str()))
                    || cand_title_raw.contains(oa.as_str())
            });
            if !artist_match {
                continue;
            }
            score += 90;
        }

        if let (Some(a), Some(b)) = (original.duration.filter(|&d| d > 0), cand.duration.filter(|&d| d > 0)) {
            let diff = (a - b).abs();
            if diff <= 5 {
                score += 60;
            } else if diff <= 15 {
                score += 30;
            } else if diff > 25 {
                continue;
            }
        }

        if !cand.is_video() {
            score += 40;
        }
        scored.push((score, cand.id.clone()));
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out = Vec::new();
    for (_, id) in scored {
        if !out.contains(&id) {
            out.push(id);
            if out.len() >= 2 {
                break;
            }
        }
    }
    out
}

pub(super) async fn resolve_youtube_stream(
    innertube: &Arc<InnerTube>,
    song: &SongItem,
    high_quality: bool,
    log_prefix: &str,
) -> Result<(String, StreamInfo), StreamFailure> {
    let asked = tokio::time::timeout(STREAM_TIMEOUT, innertube.stream(&song.id, high_quality)).await;
    if let Some(diag) = innertube.take_last_web_config_diag() {
        crate::diag::log(&format!("[cipher] {diag}"));
    }
    let reason = match asked {
        Ok(Ok(info)) => {
            let client = info.client_name.unwrap_or("unknown");
            let ip = InnerTube::url_bound_ip_family(&info.url)
                .map(|f| match f {
                    natki_core::youtube::innertube::IpFamily::Auto => "Auto",
                    natki_core::youtube::innertube::IpFamily::V4 => "V4",
                    natki_core::youtube::innertube::IpFamily::V6 => "V6",
                })
                .unwrap_or_else(|| innertube.current_ip_family_label());
            let has_pot = info.url.contains("pot=");
            crate::diag::log(&format!(
                "[stream] ok {} via {client} (codec={}, ip={ip}, pot={has_pot})",
                song.id, info.codec
            ));
            return Ok((song.id.clone(), info));
        }
        Ok(Err(reason)) => {
            crate::diag::log(&format!(
                "{log_prefix} for {} (ip={}): {reason}",
                song.id,
                innertube.current_ip_family_label()
            ));
            // the refused answers' status and sub reason say far more than the one line the user sees
            if let Some(detail) = innertube.take_last_playability() {
                crate::diag::log(&format!("{log_prefix} detail for {}: {detail}", song.id));
            }
            reason
        }
        Err(_) => {
            crate::diag::log(&format!(
                "{log_prefix} for {} (ip={}): youtube didn't answer within {} seconds",
                song.id,
                innertube.current_ip_family_label(),
                STREAM_TIMEOUT.as_secs()
            ));
            return Err(StreamFailure::from_kind(StreamErrorKind::Network));
        }
    };

    if is_unavailable_for_fallback(&reason) && !song.title.trim().is_empty() {
        let base_title = strip_decorative_brackets(&song.title);
        let artist = song.artist_names();
        let query = if artist.is_empty() {
            base_title
        } else {
            format!("{base_title} {artist}")
        };
        if let Ok(Ok(found)) = tokio::time::timeout(Duration::from_secs(10), innertube.search(&query, "songs")).await {
            for cand_id in pick_fallback_candidates(song, &found.items) {
                if let Ok(Ok(info)) = tokio::time::timeout(STREAM_TIMEOUT, innertube.stream(&cand_id, high_quality)).await {
                    innertube.cache_stream_alias(&song.id, info.clone()).await;
                    crate::diag::log(&format!("stream fallback for {} ({}) -> {}", song.id, song.title, cand_id));
                    return Ok((cand_id, info));
                }
            }
        }
    }

    let kind = match classify_stream_error_kind(&reason) {
        StreamErrorKind::BotCheck { cooldown_secs, .. } => StreamErrorKind::BotCheck {
            cooldown_secs,
            both_ip_blocked: innertube.both_ip_families_blocked(),
        },
        other => other,
    };
    Err(StreamFailure::from_kind(kind))
}

// asks youtube where the song lives and starts downloading it, answering as soon as the first bytes can
pub(super) async fn start_stream(innertube: &Arc<InnerTube>, song: &SongItem, high_quality: bool) -> Result<Playable, StreamFailure> {
    // youtube's player answer sometimes never comes, and past this saying so beats a song that silently never starts
    let (effective_id, info) = resolve_youtube_stream(innertube, song, high_quality, "no link").await?;
    if info.codec != "AAC" && info.codec != "Opus" {
        return Err(StreamFailure::other("This song comes in a format the app can't play yet."));
    }
    let buffer = StreamBuffer::new();
    let (duration, loudness_db) = (info.approx_duration, info.loudness_db);
    let meta = StreamMeta {
        provider: "YouTube Music".into(),
        codec: info.codec.clone(),
        mime: info.mime_type.clone(),
        sample_rate: info.sample_rate,
        bitrate: info.bitrate,
        loudness_db: info.loudness_db,
        replay_gain: None,
        file_size: info.content_length,
        media_id: effective_id.clone(),
        device: None,
    };
    tokio::spawn(download(innertube.clone(), effective_id, high_quality, info, buffer.clone()));
    Ok(Playable { buffer, duration, loudness_db, replay_gain: None, meta })
}

pub(super) fn content_range_total(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    headers
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.rsplit('/').next())
        .and_then(|t| t.trim().parse::<u64>().ok())
}

pub(super) fn is_refreshable_chunk_status(status: reqwest::StatusCode) -> bool {
    matches!(
        status,
        reqwest::StatusCode::FORBIDDEN
            | reqwest::StatusCode::NOT_FOUND
            | reqwest::StatusCode::GONE
    )
}

pub(super) enum ChunkFetch {
    Ready(reqwest::Response),
    AlreadyComplete,
    Failed(String),
}

pub(super) async fn fetch_stream_chunk(
    innertube: &InnerTube,
    info: &StreamInfo,
    at: u64,
    total: Option<u64>,
) -> ChunkFetch {
    // use the read-timeout-only client pinned to the URL's IP family so slow chunks aren't killed at 20s and concurrent prefetches can't break in-flight streams
    let http = innertube.stream_http_for_url(&info.url);
    let mut last_err = String::new();
    for attempt in 0..DOWNLOAD_TRIES {
        let mut request = http
            .get(&info.url)
            .header("Range", format!("bytes={}-{}", at, at + DOWNLOAD_CHUNK - 1));
        for (k, v) in &info.headers {
            request = request.header(k, v);
        }
        match request.send().await {
            Ok(resp) => {
                let status = resp.status();
                if status.is_success() {
                    return ChunkFetch::Ready(resp);
                }
                if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && at > 0 {
                    let remote_total = content_range_total(resp.headers()).or(total);
                    if remote_total.is_some_and(|t| at >= t) {
                        return ChunkFetch::AlreadyComplete;
                    }
                }
                last_err = format!("HTTP {}", status.as_u16());
                if is_refreshable_chunk_status(status) {
                    return ChunkFetch::Failed(last_err);
                }
            }
            Err(e) => {
                last_err = e.to_string();
            }
        }
        if attempt + 1 < DOWNLOAD_TRIES {
            tokio::time::sleep(Duration::from_millis(300 * (attempt as u64 + 1))).await;
        }
    }
    ChunkFetch::Failed(if last_err.is_empty() { "unknown error".into() } else { last_err })
}

pub(super) async fn refresh_chunk_stream(
    innertube: &InnerTube,
    song_id: &str,
    alias_id: Option<&str>,
    high_quality: bool,
    info: &StreamInfo,
    at: u64,
    total: Option<u64>,
) -> Result<StreamInfo, String> {
    if info.expires_at_unix <= 0 {
        return Err("static stream has no refreshable source".into());
    }
    if let Some(alias) = alias_id.filter(|&a| a != song_id) {
        innertube.invalidate_stream(alias).await;
    }
    match tokio::time::timeout(
        STREAM_TIMEOUT,
        innertube.refresh_stream_after_drop(
            song_id,
            high_quality,
            info.client_name,
            at,
            total,
            &info.codec,
        ),
    )
    .await
    {
        Ok(res) => res,
        Err(_) => Err(format!("refresh timed out after {}s", STREAM_TIMEOUT.as_secs())),
    }
}

// the whole song a chunk at a time into the buffer the decoder reads from, a link that stops working is swapped for a fresh one and the download carries on from the same byte
pub(super) async fn download(innertube: Arc<InnerTube>, song_id: String, high_quality: bool, mut info: StreamInfo, buffer: Arc<StreamBuffer>) {
    let mut at = 0u64;
    let mut total: Option<u64> = None;
    let mut refreshes = 0;
    let mut stalls = 0;
    loop {
        if unwanted(&buffer) {
            buffer.finish(false);
            return;
        }
        let response = match fetch_stream_chunk(&innertube, &info, at, total).await {
            ChunkFetch::Ready(r) => r,
            ChunkFetch::AlreadyComplete => return buffer.finish(true),
            ChunkFetch::Failed(reason) => {
                // the link probably ran out or started returning 403 mid-song; demote its client and pick up at the same byte
                if refreshes < MAX_REFRESHES && info.expires_at_unix > 0 {
                    refreshes += 1;
                    let from_client = info.client_name.unwrap_or("unknown");
                    crate::diag::log(&format!(
                        "[stream] refreshing {song_id} at {at}/{total:?} ({from_client}, {reason}, attempt {refreshes}/{MAX_REFRESHES})"
                    ));
                    match refresh_chunk_stream(&innertube, &song_id, None, high_quality, &info, at, total).await {
                        Ok(fresh) => {
                            crate::diag::log(&format!(
                                "[stream] refreshed {song_id} -> {} (codec={}, at={at})",
                                fresh.client_name.unwrap_or("unknown"),
                                fresh.codec
                            ));
                            info = fresh;
                            stalls = 0;
                            continue;
                        }
                        Err(e) => {
                            crate::diag::log(&format!(
                                "[stream] refresh failed for {song_id} at {at}/{total:?}: {e}"
                            ));
                        }
                    }
                }
                crate::diag::log(&format!(
                    "[stream] dropped {song_id} at {at}/{total:?} (client={}, codec={}, reason={reason}, stalls={stalls}, refreshes={refreshes})",
                    info.client_name.unwrap_or("unknown"),
                    info.codec
                ));
                buffer.finish(false);
                return;
            }
        };
        let before = at;
        match take_answer(response, &buffer, &mut at, &mut total).await {
            Taken::Finished => return buffer.finish(true),
            Taken::Unwanted => return buffer.finish(false),
            Taken::SizeMismatch { expected, got } => {
                crate::diag::log(&format!(
                    "[stream] size mismatch for {song_id} at {at}: expected={expected} got={got} (client={})",
                    info.client_name.unwrap_or("unknown")
                ));
                return buffer.finish(false);
            }
            Taken::More { cut_err } => {
                // a connection that keeps dropping without moving forward tries a fresh client before giving up
                stalls = if at > before { 0 } else { stalls + 1 };
                if stalls >= DOWNLOAD_TRIES {
                    if refreshes < MAX_REFRESHES && info.expires_at_unix > 0 {
                        refreshes += 1;
                        let why = cut_err.as_deref().unwrap_or("no forward progress");
                        crate::diag::log(&format!(
                            "[stream] stalled {song_id} at {at}/{total:?} ({why}, client={}, refresh {refreshes}/{MAX_REFRESHES})",
                            info.client_name.unwrap_or("unknown")
                        ));
                        match refresh_chunk_stream(&innertube, &song_id, None, high_quality, &info, at, total).await {
                            Ok(fresh) => {
                                crate::diag::log(&format!(
                                    "[stream] refreshed after stall {song_id} -> {} (at={at})",
                                    fresh.client_name.unwrap_or("unknown")
                                ));
                                info = fresh;
                                stalls = 0;
                                continue;
                            }
                            Err(e) => {
                                crate::diag::log(&format!(
                                    "[stream] stall refresh failed for {song_id} at {at}/{total:?}: {e}"
                                ));
                            }
                        }
                    }
                    crate::diag::log(&format!(
                        "[stream] giving up on {song_id} at {at}/{total:?} (client={}, codec={}, stalls={stalls}, refreshes={refreshes}, err={})",
                        info.client_name.unwrap_or("unknown"),
                        info.codec,
                        cut_err.as_deref().unwrap_or("stalled")
                    ));
                    buffer.finish(false);
                    return;
                }
            }
        }
    }
}

// nothing will ever read this song, the player let go of it or skipped past it
pub(super) fn unwanted(buffer: &Arc<StreamBuffer>) -> bool {
    Arc::strong_count(buffer) == 1 || buffer.dropped()
}

// how one ranged answer went, the whole song is here, more is still to come, or the download has to stop
pub(super) enum Taken {
    Finished,
    More { cut_err: Option<String> },
    Unwanted,
    SizeMismatch { expected: u64, got: u64 },
}

// pours one ranged answer into the buffer from where the download got to
pub(super) async fn take_answer(mut response: reqwest::Response, buffer: &Arc<StreamBuffer>, at: &mut u64, total: &mut Option<u64>) -> Taken {
    // the content range header says the whole size, and a plain 200 means the server sent everything at once
    let from_range = content_range_total(response.headers());
    let size = from_range.or(if *at == 0 { response.content_length() } else { None });
    match (*total, size) {
        (None, Some(t)) => {
            *total = Some(t);
            buffer.set_total(t);
        }
        // a fresh link to a different file would splice two songs together, so it's better to stop
        (Some(known), Some(t)) if known != t => return Taken::SizeMismatch { expected: known, got: t },
        _ => {}
    }
    let mut cut_err = None;
    // a server that ignored the range sent the song from its start, so what's already here is skipped
    let mut skip = if response.status().as_u16() == 200 { *at as usize } else { 0 };
    loop {
        if unwanted(buffer) {
            return Taken::Unwanted;
        }
        match response.chunk().await {
            Ok(Some(bytes)) => {
                let fresh = &bytes[skip.min(bytes.len())..];
                skip -= skip.min(bytes.len());
                *at += fresh.len() as u64;
                buffer.push(fresh);
            }
            Ok(None) => break,
            Err(e) => {
                cut_err = Some(e.to_string());
                break;
            }
        }
    }
    if total.is_none_or(|t| *at >= t) && cut_err.is_none() {
        Taken::Finished
    } else {
        Taken::More { cut_err }
    }
}

// a phone's song a few megabytes at a time, and a dropped piece looks for the phone again and carries on from the same byte
pub(super) async fn download_from_device(link: Arc<LinkHub>, device_id: String, path: String, mut url: String, buffer: Arc<StreamBuffer>) {
    let client = link.stream_client().clone();
    let mut at = 0u64;
    let mut total: Option<u64> = None;
    let mut misses = 0usize;
    loop {
        if unwanted(&buffer) {
            return buffer.finish(false);
        }
        let asked = client.get(&url).header("Range", format!("bytes={}-{}", at, at + LINK_CHUNK - 1)).timeout(Duration::from_secs(30)).send().await;
        let response = match asked {
            Ok(r) if r.status().is_success() => Some(r),
            // sharing switched off or the file gone, so asking again won't help
            Ok(r) if matches!(r.status().as_u16(), 403 | 404 | 416) => return buffer.finish(false),
            _ => None,
        };
        let before = at;
        if let Some(response) = response {
            match take_answer(response, &buffer, &mut at, &mut total).await {
                Taken::Finished => return buffer.finish(true),
                Taken::Unwanted | Taken::SizeMismatch { .. } => return buffer.finish(false),
                Taken::More { .. } => {}
            }
        }
        misses = if at > before { 0 } else { misses + 1 };
        if misses > LINK_TRIES {
            return buffer.finish(false);
        }
        if misses > 0 {
            tokio::time::sleep(Duration::from_millis(500 * misses as u64)).await;
            // the phone may have moved to another address, or the wi-fi blinked, so it's said hello to again and the link signed fresh
            if let Some(fresh) = link.reach_file(&device_id, &path, misses >= 2).await {
                url = fresh;
            }
        }
    }
}

pub(super) async fn start_remote_server_stream(
    remote_sources: &Arc<natki_core::sources::RemoteSources>,
    song: &SongItem,
    duration: Option<f64>,
) -> Result<Playable, String> {
    let stream = remote_sources.resolve_stream(song).await?;
    let client = remote_sources.stream_client(stream.allow_invalid_certs);
    let buffer = if stream.live { StreamBuffer::new_live() } else { StreamBuffer::new() };
    let mode_label = if stream.live {
        "Live stream"
    } else if stream.transcoded {
        "Transcoded"
    } else {
        "Direct play"
    };
    let meta = StreamMeta {
        provider: stream.provider_label,
        codec: stream.codec,
        mime: stream.mime,
        sample_rate: stream.sample_rate,
        bitrate: stream.bitrate_kbps,
        loudness_db: None,
        replay_gain: stream.replay_gain,
        file_size: stream.file_size,
        media_id: song.id.clone(),
        device: Some(mode_label.into()),
    };
    remote_sources.report_play(song, false);
    tokio::spawn(download_from_remote(client, stream.url, stream.headers, buffer.clone(), stream.live));
    Ok(Playable {
        buffer,
        duration: if stream.live { None } else { stream.duration_secs.or(duration) },
        loudness_db: None,
        replay_gain: stream.replay_gain,
        meta,
    })
}

// downloads audio from remote servers using auth headers; skips Range requests for live radio streams
pub(super) async fn download_from_remote(
    client: reqwest::Client,
    url: String,
    headers: Vec<(String, String)>,
    buffer: Arc<StreamBuffer>,
    live: bool,
) {
    let mut at = 0u64;
    let mut total: Option<u64> = None;
    let mut misses = 0usize;
    loop {
        if unwanted(&buffer) {
            return buffer.finish(false);
        }
        let mut req = client.get(&url);
        for (k, v) in &headers {
            req = req.header(k.as_str(), v.as_str());
        }
        if !live && (at > 0 || total.is_some()) {
            req = req.header("Range", format!("bytes={at}-{}", at + LINK_CHUNK - 1));
        }
        let response = match req.send().await {
            Ok(r) if r.status().is_success() => Some(r),
            Ok(r) if matches!(r.status().as_u16(), 401 | 403 | 404 | 416) => {
                crate::diag::log(&format!("[remote] stream HTTP {}", r.status().as_u16()));
                return buffer.finish(r.status().as_u16() == 416 && at > 0);
            }
            Ok(r) => {
                crate::diag::log(&format!("[remote] transient HTTP {}", r.status().as_u16()));
                None
            }
            Err(e) => {
                crate::diag::log(&format!("[remote] stream error: {e}"));
                None
            }
        };
        let before = at;
        if let Some(response) = response {
            let status = response.status().as_u16();
            match take_answer(response, &buffer, &mut at, &mut total).await {
                Taken::Finished => return buffer.finish(true),
                Taken::Unwanted | Taken::SizeMismatch { .. } => return buffer.finish(false),
                Taken::More { cut_err } => {
                    if status == 200 && total.is_none() && cut_err.is_none() {
                        return buffer.finish(true);
                    }
                }
            }
        }
        misses = if at > before { 0 } else { misses + 1 };
        if misses > LINK_TRIES {
            return buffer.finish(false);
        }
        if misses > 0 {
            tokio::time::sleep(Duration::from_millis(450 * misses as u64)).await;
        }
    }
}
