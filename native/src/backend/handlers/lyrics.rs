// everything around a song's words, finding, importing and timing them

use super::super::*;

impl Ctx {
    pub(in crate::backend) async fn lyrics(self, song: SongItem, pick: LyricsPick) -> Option<Reply> {
        let Ctx { innertube, lyrics, library, local, mods, offline, remote_sources, .. } = self;
        let song_id = song.id.clone();
        let query = LyricsQuery::from_song(&song, None, None);
        let (mut best, picked) = match pick {
            LyricsPick::Provider(p) => {
                let found = lyrics.all_candidates(query, &[p]).await.into_iter().next().map(|c| c.lyrics);
                if let Some(l) = found.clone() {
                    lyrics.choose(l, &song_id).await;
                }
                (found, Some(LyricsSource::Provider(p)))
            }
            LyricsPick::Module(mid) => {
                let module = mods
                    .read()
                    .await
                    .iter()
                    .find(|m| m.id == mid && m.enabled && m.has_lyrics())
                    .cloned();
                let found = match module {
                    Some(m) => modules::lyrics(&innertube.http, &m, &track_of(&song)).await,
                    None => None,
                };
                if let Some(l) = found.clone() {
                    lyrics.choose(l, &song_id).await;
                }
                (found, Some(LyricsSource::Module(mid)))
            }
            LyricsPick::Auto | LyricsPick::Usual => {
                if matches!(pick, LyricsPick::Auto) {
                    lyrics.forget(&song_id).await;
                }
                let deps = LyricsDeps {
                    innertube: &innertube,
                    library: &library,
                    local: &local,
                    offline: &offline,
                    remote: &remote_sources,
                    lyrics: &lyrics,
                    mods: &mods,
                };
                (resolve_auto_lyrics(&song, true, &deps).await, None)
            }
        };
        if let Some(ref mut found) = best {
            romanize_lyrics(found).await;
        }
        Some(Reply::Lyrics { song_id, lyrics: best, picked })
    }

    pub(in crate::backend) async fn import_lyrics(self, song: SongItem) -> Option<Reply> {
        let Ctx { lyrics, library, link, outgoing, .. } = self;
        let picked = crate::system::pick_file("Import lyrics", "Lyrics files", &["lrc", "txt"]).await;
        if let Some(path) = picked {
            let song_id = song.id.clone();
            let data_dir = library.data_dir();
            let res = tokio::task::spawn_blocking(move || {
                let len = std::fs::metadata(&path).map_err(|_| "Couldn't read that lyrics file.".to_string())?.len();
                if len > offline::MAX_LYRICS_BYTES as u64 {
                    return Err("That lyrics file is too large.".to_string());
                }
                let raw = std::fs::read_to_string(&path).map_err(|_| "Couldn't read that lyrics file.".to_string())?;
                offline::import_lyrics_raw(&data_dir, &song_id, &raw)
            })
            .await
            .unwrap_or_else(|_| Err("Couldn't read that lyrics file.".to_string()));
            finish_imported_lyrics(song, res, &lyrics, &link, &outgoing).await
        } else {
            None
        }
    }

    pub(in crate::backend) async fn import_lyrics_text(self, song: SongItem, raw: String) -> Option<Reply> {
        let Ctx { lyrics, library, link, outgoing, .. } = self;
        let song_id = song.id.clone();
        let data_dir = library.data_dir();
        let res = tokio::task::spawn_blocking(move || offline::import_lyrics_raw(&data_dir, &song_id, &raw))
            .await
            .unwrap_or_else(|_| Err("Couldn't save those lyrics.".to_string()));
        finish_imported_lyrics(song, res, &lyrics, &link, &outgoing).await
    }

    pub(in crate::backend) async fn import_lyrics_url(self, song: SongItem, url: String) -> Option<Reply> {
        let Ctx { innertube, lyrics, library, link, outgoing, .. } = self;
        let song_id = song.id.clone();
        let fetched = offline::fetch_lyrics_url(&innertube.http, &url).await;
        let res = match fetched {
            Ok(raw) => {
                let data_dir = library.data_dir();
                let sid = song_id.clone();
                tokio::task::spawn_blocking(move || offline::import_lyrics_raw(&data_dir, &sid, &raw))
                    .await
                    .unwrap_or_else(|_| Err("Couldn't save those lyrics.".to_string()))
            }
            Err(e) => Err(e),
        };
        finish_imported_lyrics(song, res, &lyrics, &link, &outgoing).await
    }

    pub(in crate::backend) async fn remove_imported_lyrics(self, song: SongItem) -> Option<Reply> {
        let Ctx { innertube, lyrics, library, local, link, mods, offline, remote_sources, outgoing, .. } = self;
        let song_id = song.id.clone();
        let removed = offline::remove_lyrics(&library.data_dir(), &song_id);
        if removed {
            link.bump();
            let _ = outgoing.send(Reply::Toast("Removed imported lyrics.".into()));
        }
        lyrics.forget(&song_id).await;
        let deps = LyricsDeps {
            innertube: &innertube,
            library: &library,
            local: &local,
            offline: &offline,
            remote: &remote_sources,
            lyrics: &lyrics,
            mods: &mods,
        };
        let mut best = resolve_auto_lyrics(&song, false, &deps).await;
        if let Some(ref mut found) = best {
            romanize_lyrics(found).await;
        }
        Some(Reply::Lyrics { song_id, lyrics: best, picked: None })
    }

    pub(in crate::backend) async fn lyrics_scan(self, song: SongItem) -> Option<Reply> {
        let Ctx { innertube, lyrics, library, mods, .. } = self;
        let song_id = song.id.clone();
        let settings = library.get_settings().await;
        let providers = settings.ordered_enabled_providers();
        let order_first = settings.prefs.pointer("/nowPlaying/lyricsOrderOverride").and_then(Value::as_bool).unwrap_or(false);
        let query = LyricsQuery::from_song(&song, None, None);
        let lyric_mods: Vec<Module> = mods
            .read()
            .await
            .iter()
            .filter(|m| m.enabled && m.has_lyrics())
            .cloned()
            .collect();
        let mod_task = async {
            let track = track_of(&song);
            let mut out = Vec::new();
            for m in lyric_mods {
                if let Some(l) = modules::lyrics(&innertube.http, &m, &track).await {
                    out.push((m.id, l));
                }
            }
            out
        };
        let (all, mod_hits) = tokio::join!(
            lyrics.all_candidates(query.clone(), &providers),
            mod_task,
        );
        let found = all.iter().map(|c| (c.provider, c.lyrics.sync_raw)).collect();
        let module_found = mod_hits.iter().map(|(id, l)| (id.clone(), l.sync_raw)).collect();
        let mut recovered = mod_hits
            .into_iter()
            .next()
            .map(|(_, l)| l)
            .or_else(|| LyricsService::pick_best(&all, &query, providers.len(), order_first).map(|c| c.lyrics));
        if let Some(ref mut l) = recovered {
            romanize_lyrics(l).await;
        }
        Some(Reply::LyricsScan { song_id, found, module_found, recovered })
    }

    pub(in crate::backend) async fn set_lyrics_offset(self, song_id: String, offset_ms: i32) -> Option<Reply> {
        let Ctx { library, lib_outgoing, wake, .. } = self;
        library.set_lyrics_offset(&song_id, offset_ms).await;
        if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
            wake();
        }
        None
    }

    pub(in crate::backend) async fn auto_sync_lyrics(self, song_id: String, source: Arc<crate::audio::stream::StreamBuffer>, lines: Vec<natki_core::lyrics::models::LyricLine>, manual: bool) -> Option<Reply> {
        // wait up to 6s for the stream buffer to fill so auto-sync doesn't analyze an empty 0:00 buffer
        for _ in 0..30 {
            if source.has_enough(768 * 1024) || source.failed() || source.dropped() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        if source.dropped() {
            None
        } else {
            let res = tokio::task::spawn_blocking(move || {
                let cancel = std::sync::atomic::AtomicBool::new(false);
                crate::audio::vocal_sync::auto_sync_buffer(source, &lines, &cancel)
            })
            .await
            .unwrap_or_else(|_| Err("Lyrics auto-sync stopped unexpectedly.".into()));
            Some(Reply::LyricsAutoSynced { song_id, manual, result: res })
        }
    }
}
