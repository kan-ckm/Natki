// choosing the best lyrics out of files, modules and every service

use super::*;

pub(super) async fn finish_imported_lyrics(
    song: SongItem,
    res: Result<Lyrics, String>,
    lyrics: &LyricsService,
    link: &LinkHub,
    outgoing: &mpsc::Sender<Reply>,
) -> Option<Reply> {
    match res {
        Ok(mut found) => {
            let title = song.title.clone();
            lyrics.forget(&song.id).await;
            romanize_lyrics(&mut found).await;
            link.bump();
            let _ = outgoing.send(Reply::Toast(format!("Imported lyrics for {title}.")));
            Some(Reply::Lyrics { song_id: song.id, lyrics: Some(found), picked: None })
        }
        Err(message) => Some(Reply::Toast(message)),
    }
}

pub(super) async fn romanize_lyrics(found: &mut Lyrics) {
    let hangul = crate::shell::romanize::HANGUL.load(std::sync::atomic::Ordering::Relaxed);
    crate::shell::romanize::populate_romanisation(found, hangul, false).await;
}

pub(super) struct LyricsDeps<'a> {
    pub(super) innertube: &'a Arc<InnerTube>,
    pub(super) library: &'a Arc<Library>,
    pub(super) local: &'a Arc<LocalMusic>,
    pub(super) offline: &'a Arc<offline::OfflineStore>,
    pub(super) remote: &'a Arc<natki_core::sources::RemoteSources>,
    pub(super) lyrics: &'a Arc<LyricsService>,
    pub(super) mods: &'a Arc<tokio::sync::RwLock<Vec<Module>>>,
}

// resolves lyrics in priority order: imported .lrc -> local sidecar .lrc -> embedded tags -> enabled lyrics modules -> built-in providers
pub(super) async fn resolve_auto_lyrics(song: &SongItem, include_imported: bool, deps: &LyricsDeps<'_>) -> Option<Lyrics> {
    let song_id = &song.id;
    let mut from_override = if include_imported {
        offline::load_lyrics(&deps.library.data_dir(), song_id).and_then(|lrc| {
            let mut parsed = natki_core::lyrics::parser::LyricsParser::parse(&lrc, LyricsProvider::Module)?;
            parsed.provider_name = IMPORTED_LYRICS_NAME.into();
            Some(parsed)
        })
    } else {
        None
    };
    if from_override.is_none() && song.source.as_deref() == Some("local") {
        if let Some(lrc) = deps.local.sidecar_lyrics(song_id).await {
            if let Some(mut parsed) = natki_core::lyrics::parser::LyricsParser::parse(&lrc, LyricsProvider::Module) {
                parsed.provider_name = LOCAL_LYRICS_NAME.into();
                from_override = Some(parsed);
            }
        }
    }
    if from_override.is_none() && song.is_remote_server() {
        if let Some(raw) = deps.remote.fetch_lyrics(song).await {
            if let Some(mut parsed) = natki_core::lyrics::parser::LyricsParser::parse(&raw, LyricsProvider::Module) {
                parsed.provider_name = "Media server".into();
                from_override = Some(parsed);
            }
        }
    }
    if from_override.is_none() {
        let embedded_path = if song.source.as_deref() == Some("local") {
            deps.local.get(song_id).await.map(|t| PathBuf::from(t.path))
        } else if song.source.is_none() || song.is_remote_server() {
            match deps.offline.lookup_for_playback(song_id) {
                LookupResult::Ready { path, .. } => Some(path),
                _ => None,
            }
        } else {
            None
        };
        if let Some(path) = embedded_path {
            if let Some(raw) = tokio::task::spawn_blocking(move || natki_core::lyrics::embedded::extract_embedded_lyrics(&path))
                .await
                .ok()
                .flatten()
            {
                if let Some(mut parsed) = natki_core::lyrics::parser::LyricsParser::parse(&raw, LyricsProvider::Module) {
                    parsed.provider_name = EMBEDDED_LYRICS_NAME.into();
                    from_override = Some(parsed);
                }
            }
        }
    }
    if from_override.is_none() {
        let lyric_mods: Vec<Module> = deps
            .mods
            .read()
            .await
            .iter()
            .filter(|m| m.enabled && m.has_lyrics())
            .cloned()
            .collect();
        let track = track_of(song);
        for module in &lyric_mods {
            if let Some(found) = modules::lyrics(&deps.innertube.http, module, &track).await {
                from_override = Some(found);
                break;
            }
        }
    }
    match from_override {
        Some(found) => Some(found),
        None => {
            let settings = deps.library.get_settings().await;
            let providers = settings.ordered_enabled_providers();
            let order_first = settings.prefs.pointer("/nowPlaying/lyricsOrderOverride").and_then(Value::as_bool).unwrap_or(false);
            let query = LyricsQuery::from_song(song, None, None);
            deps.lyrics.lyrics(query, &providers, order_first).await.best
        }
    }
}
