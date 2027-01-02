// what this computer answers when a paired device asks

use super::*;
use crate::integrations::shared::AccountsTold;

impl LinkHub {
    pub(super) async fn route(self: Arc<Self>, req: Request) -> Response {
        // a device still on the old protocol sends its key in a header, and it's told to update since unpairing made it forget this computer
        if req.header(auth::OLD_KEY_HEADER).is_some() {
            return Response::status(426, "update natki on that device");
        }
        let device = match self.device_for(&req).await {
            Ok(device) => device,
            Err(refusal) => {
                let mut answer = Response::status(401, "not paired");
                answer.headers.push((auth::REFUSED_BY.into(), self.me.clone()));
                answer.headers.push((auth::REFUSED_FOR.into(), refusal.word().into()));
                answer.headers.push((auth::REFUSED_AT.into(), now_ms().to_string()));
                return answer;
            }
        };
        self.seen(&device.id).await;
        // a phone is around for as long as it calls
        if device.kind == PHONE {
            self.mark_live(&device.id, &req.remote_host(), device.port, None).await;
        }
        let path = req.path.clone();
        match path.as_str() {
            "/hello" => self.on_hello(&req, &device).await,
            "/avatar" => self.serve_avatar().await,
            "/library" => Response::status(404, "not here"),
            "/library.json" => {
                if !device.mirror_library {
                    return Response::status(403, "library sharing is off");
                }
                Response::json(&self.library.export().await)
            }
            "/files" => {
                if !device.stream_local || !self.library.get_settings().await.share_local_files {
                    return Response::json(&json!([]));
                }
                let list: Vec<Value> = self.local.all().await.iter().map(|t| t.wire()).collect();
                Response::json(&Value::Array(list))
            }
            p if p.starts_with("/file/") => {
                if !device.stream_local || !self.library.get_settings().await.share_local_files {
                    return Response::status(403, "streaming is off");
                }
                let id = &p["/file/".len()..];
                match self.local.get(id).await {
                    Some(track) => Response::ranged_file(req.header("range"), PathBuf::from(&track.path), track.bytes, &track.mime),
                    None => Response::status(404, "no such file"),
                }
            }
            p if p.starts_with("/art/") => match self.local.art(&p["/art/".len()..]).await {
                Some((bytes, mime)) => Response::bytes(bytes, &mime).with_header("Cache-Control", "max-age=86400"),
                None => Response::status(404, ""),
            },
            p if p.starts_with("/playlist-cover/") => match self.library.playlist_cover_bytes(&p["/playlist-cover/".len()..]).await {
                Some((bytes, mime)) => Response::bytes(bytes, mime).with_header("Cache-Control", "max-age=86400"),
                None => Response::status(404, ""),
            },
            sync::PATH if req.method == "POST" => self.on_sync(&req, &device).await,
            sync::UNDO_PATH if req.method == "POST" => self.on_undo(&device).await,
            sync::COVERS_PATH if req.method == "POST" => self.on_covers(&req, &device).await,
            sync::ACCOUNTS_PATH if req.method == "POST" => self.on_accounts(&req, &device).await,
            "/changes" if req.method == "POST" => {
                if device.mirror_library {
                    self.apply_incoming(&req.json(), device.kind != KIND).await;
                }
                Response::ok()
            }
            "/lyrics" if req.method == "GET" => {
                if !device.mirror_library {
                    return Response::status(403, "library sharing is off");
                }
                let items: Vec<Value> = crate::offline::list_lyrics(&self.library.data_dir())
                    .into_iter()
                    .map(|(song_id, updated_at)| json!({ "songId": song_id, "updatedAt": updated_at }))
                    .collect();
                Response::json(&Value::Array(items))
            }
            "/lyrics" if req.method == "POST" => {
                if !device.mirror_library {
                    return Response::status(403, "library sharing is off");
                }
                let data_dir = self.library.data_dir();
                let mut saved = 0usize;
                if let Some(items) = req.json().get("items").and_then(|v| v.as_array()) {
                    for item in items.iter().take(200) {
                        let Some(song_id) = item.get("songId").and_then(|v| v.as_str()) else { continue };
                        let Some(raw) = item.get("raw").and_then(|v| v.as_str()) else { continue };
                        let updated_at = item.get("updatedAt").and_then(|v| v.as_i64()).unwrap_or(0);
                        if matches!(crate::offline::save_lyrics_if_newer(&data_dir, song_id, raw, updated_at), Ok(true)) {
                            saved += 1;
                        }
                    }
                }
                if saved > 0 {
                    self.emit("lyrics://changed", Value::Null);
                }
                Response::json(&json!({ "saved": saved }))
            }
            p if p.starts_with("/lyrics/") && req.method == "GET" => {
                if !device.mirror_library {
                    return Response::status(403, "library sharing is off");
                }
                let song_id = &p["/lyrics/".len()..];
                let data_dir = self.library.data_dir();
                match crate::offline::load_lyrics(&data_dir, song_id) {
                    Some(raw) => {
                        let mtime = crate::offline::lyrics_mtime_ms(&data_dir, song_id).unwrap_or(0);
                        Response::bytes(raw.into_bytes(), "text/plain; charset=utf-8")
                            .with_header("X-Natki-Updated-At", &mtime.to_string())
                    }
                    None => Response::status(404, "no lyrics"),
                }
            }
            "/unlink" if req.method == "POST" => {
                self.forget(&device.id).await;
                Response::ok()
            }
            _ => self.clone().controlled(&req, &device).await,
        }
    }

    // a phone keeping in step, both ways in this one call
    pub(super) async fn on_sync(&self, req: &Request, device: &PairedDevice) -> Response {
        if !device.mirror_library {
            return Response::status(403, "library sharing is off");
        }
        let Some(mut ask) = sync::open_ask::<sync::SyncAsk>(&device.key, &req.body) else { return Response::status(400, "") };
        let heard = if ask.epoch.is_empty() { 0 } else { ask.plays_since };
        let card = std::mem::take(&mut ask.card);
        let Some(PhoneSynced { mut reply, library, lists, lyrics }) = self.library.sync_with_phone(&self.me, &device.id, ask).await else {
            return Response::status(503, "the library can't be read");
        };
        let is_held = reply.held.is_some();
        if !is_held {
            reply.card = self.swap_cards(card).await;
        }
        let Some(sealed) = sync::lock_reply(&device.key, &req.body, &reply) else { return Response::status(500, "") };
        if is_held {
            return Response::bytes(sealed, "application/octet-stream");
        }
        // only what the phone says it has counts as heard, since this answer may not get there
        self.with_device(&device.id, |d| {
            d.pushed_seq = heard;
            d.last_sync_at = now_ms();
        })
        .await;
        self.prune_journal().await;
        self.set_status(&device.id, "synced", None).await;
        if library {
            self.bump();
            self.emit("library://changed", Value::Null);
        }
        if lyrics {
            self.emit("lyrics://changed", Value::Null);
        }
        if lists {
            self.emit("link://toast", json!({ "message": format!("Synced with {}.", device.name) }));
        }
        Response::bytes(sealed, "application/octet-stream")
    }

    async fn on_accounts(&self, req: &Request, device: &PairedDevice) -> Response {
        if !device.mirror_library {
            return Response::status(403, "library sharing is off");
        }
        let Some(accounts) = self.accounts.get() else { return Response::status(404, "") };
        let Some(theirs) = sync::open_ask::<AccountsTold>(&device.key, &req.body) else { return Response::status(400, "") };
        let here: HashSet<String> = self.library.own_playlists().await.into_iter().map(|(p, _)| p.id).collect();
        let wants_sign_ins = theirs.shares_sign_ins;
        let signed_in = accounts.take(theirs, &here, device.share_accounts);
        let mut reply = accounts.tell(&here, device.share_accounts && wants_sign_ins);
        // the phone shows that it waits for a yes over here
        reply.shares_sign_ins = device.share_accounts;
        if !signed_in.is_empty() {
            self.emit("link://accounts", json!({ "device": device.name, "services": signed_in.iter().map(|s| s.name()).collect::<Vec<_>>() }));
        }
        if wants_sign_ins && !device.share_accounts && self.accounts_asked.lock().unwrap_or_else(|e| e.into_inner()).insert(device.id.clone()) {
            self.emit("link://toast", json!({ "message": format!("{} wants to share music accounts. Allow it under Devices.", device.name) }));
        }
        match sync::lock_reply(&device.key, &req.body, &reply) {
            Some(sealed) => Response::bytes(sealed, "application/octet-stream"),
            None => Response::status(500, ""),
        }
    }

    async fn on_covers(&self, req: &Request, device: &PairedDevice) -> Response {
        if !device.mirror_library {
            return Response::status(403, "library sharing is off");
        }
        let Some(ask) = sync::open_ask::<sync::CoversAsk>(&device.key, &req.body) else { return Response::status(400, "") };
        let reply = self.library.covers_for_phone(&ask.have).await;
        match sync::lock_reply(&device.key, &req.body, &reply) {
            Some(sealed) => Response::bytes(sealed, "application/octet-stream"),
            None => Response::status(500, ""),
        }
    }

    // someone didn't mean to put the two libraries together
    async fn on_undo(&self, device: &PairedDevice) -> Response {
        if self.library.undo_first_sync(&device.id).await.is_none() {
            return Response::status(503, "the library can't be read");
        }
        self.with_device(&device.id, |d| d.last_sync_at = 0).await;
        self.bump();
        self.emit("library://changed", Value::Null);
        self.emit("lyrics://changed", Value::Null);
        Response::ok()
    }

    pub(super) async fn serve_avatar(&self) -> Response {
        let settings = self.library.get_settings().await;
        let Some((path, _)) = avatar_file_info(&settings) else {
            return Response::status(404, "no avatar");
        };
        let Ok(bytes) = tokio::fs::read(&path).await else {
            return Response::status(404, "no avatar");
        };
        let (mime, _) = avatar_mime_from_bytes(&bytes);
        Response::bytes(bytes, mime).with_header("Cache-Control", "no-store")
    }

    // a phone says where its own link server is, and this computer answers with what it is and what it allows
    pub(super) async fn on_hello(&self, req: &Request, device: &PairedDevice) -> Response {
        let port = req.query.get("port").or_else(|| req.query.get("tvPort")).and_then(|p| p.parse::<u16>().ok()).filter(|p| *p > 0);
        if let Some(port) = port {
            self.mark_live(&device.id, &req.remote_host(), port, None).await;
        }
        let settings = self.library.get_settings().await;
        let avatar_stamp = avatar_file_info(&settings).map(|(_, stamp)| stamp).unwrap_or_default();
        Response::json(&json!({
            "id": self.me,
            "name": self.name().await,
            "kind": KIND,
            "user": effective_profile_name(&settings),
            "avatar": avatar_stamp,
            "protocol": PROTOCOL,
            "dbVersion": 0,
            "appVersion": self.app_version.get().copied().unwrap_or_default(),
            "rev": self.revision.load(Ordering::Relaxed),
            "mirror": device.mirror_library,
            "stream": device.stream_local && settings.share_local_files,
            "port": self.port().await,
        }))
    }

    // what a paired device may ask of the player here, what's on, play this, line that up, skip, and the settings it may change
    pub(super) async fn controlled(self: Arc<Self>, req: &Request, device: &PairedDevice) -> Response {
        if device.kind == "tv" {
            return Response::status(404, "");
        }
        if !device.remote_control {
            return Response::status(403, "remote control is off on this computer");
        }
        if !self.window_open.load(Ordering::Relaxed) {
            return Response::status(409, "natki isn't open on this computer");
        }
        self.note_controller(&device.name).await;
        let body = req.json();
        let art = self.art_links(device).await;
        match req.path.as_str() {
            "/now" => Response::json(&self.now_json(art.as_ref()).await),
            "/play" => {
                let songs = self.songs_for(device, body.get("songs")).await;
                if songs.is_empty() {
                    return Response::status(400, "no songs");
                }
                let index = body.get("index").and_then(|v| v.as_u64()).unwrap_or(0).min(songs.len() as u64 - 1);
                self.emit(
                    "link://command",
                    json!({
                        "type": "play",
                        "songs": songs,
                        "index": index,
                        "position": body.get("position").and_then(|v| v.as_f64()).unwrap_or(0.0) / 1000.0,
                        "title": body.get("title"),
                        "from": device.name,
                    }),
                );
                Response::ok()
            }
            "/next" | "/queue" => {
                let songs = self.songs_for(device, body.get("songs")).await;
                self.emit("link://command", json!({ "type": &req.path[1..], "songs": songs, "from": device.name }));
                Response::ok()
            }
            "/jump" | "/remove" => {
                self.emit("link://command", json!({ "type": &req.path[1..], "index": body.get("index").and_then(|v| v.as_i64()).unwrap_or(-1) }));
                Response::ok()
            }
            "/control" => {
                let action = body.get("action").and_then(|v| v.as_str()).unwrap_or_default().to_string();
                if action == "sync" {
                    let hub = self.clone();
                    let id = device.id.clone();
                    tokio::spawn(async move {
                        let _ = hub.sync(&id).await;
                    });
                } else {
                    let position = body.get("position").and_then(|v| v.as_f64()).map(|ms| ms / 1000.0);
                    self.emit("link://command", json!({ "type": "control", "action": action, "position": position, "value": body.get("value") }));
                }
                Response::ok()
            }
            "/style" => Response::ok(),
            "/settings" => {
                // a controller's settings land here as a whole set, one key at a time from an older phone
                if req.method == "POST" {
                    match body.get("values").and_then(|v| v.as_object()) {
                        Some(values) => self.follow_controller(values).await,
                        None => {
                            let key = body.get("key").and_then(|v| v.as_str()).unwrap_or_default();
                            if !self.write_setting(key, body.get("value").cloned().unwrap_or(Value::Null)).await {
                                return Response::status(400, "unknown setting");
                            }
                        }
                    }
                }
                Response::json(&json!({ "settings": self.settings_json().await }))
            }
            _ => Response::status(404, ""),
        }
    }

    pub(super) async fn art_links(&self, device: &PairedDevice) -> Option<ArtLinks> {
        let address = local_address()?;
        let port = self.port().await;
        Some(ArtLinks { base: base_url(&address, port), device: device.id.clone(), key: device.key.clone() })
    }

    // songs sent over the wire, with the ones that only live on that device marked as streaming from it
    pub(super) async fn songs_for(&self, device: &PairedDevice, list: Option<&Value>) -> Vec<SongItem> {
        let files: HashSet<String> = self.files(&device.id).await.into_iter().map(|f| f.song.id).collect();
        list.and_then(|l| l.as_array())
            .map(|a| a.iter().filter_map(song_from_wire).collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .map(|mut s| {
                if s.id.starts_with("LOCAL_") || (files.contains(&s.id) && s.id.len() != 11) {
                    s.source = Some(format!("link:{}", device.id));
                } else if s.id.starts_with("pc") && s.id.len() == 18 {
                    s.source = Some("local".into());
                    s.thumbnail = format!("local-art:{}", s.id);
                }
                s
            })
            .collect()
    }

    pub(super) async fn note_controller(&self, name: &str) {
        let now = now_ms();
        let mut slot = self.controller.write().await;
        let fresh = slot.as_ref().map(|(n, at)| n != name || now - at > 5_000).unwrap_or(true);
        *slot = Some((name.to_string(), now));
        drop(slot);
        if fresh {
            self.emit("link://controller", json!({ "name": name }));
        }
    }

    pub(super) async fn settings_json(&self) -> Value {
        let s = self.library.get_settings().await;
        let eq_enabled = pref_get(&s.prefs, &["audioLab", "eq", "enabled"]).and_then(Value::as_bool).unwrap_or(false);
        let eq_preset = pref_get(&s.prefs, &["audioLab", "eq", "presetId"]).and_then(Value::as_str).unwrap_or("flat");
        let mut eq_options: Vec<Value> = LINK_EQ_PRESETS
            .iter()
            .map(|(id, label, _)| json!({ "value": id, "label": label }))
            .collect();
        if !LINK_EQ_PRESETS.iter().any(|(id, _, _)| *id == eq_preset) {
            eq_options.push(json!({ "value": eq_preset, "label": "Custom" }));
        }
        let transition = pref_get(&s.prefs, &["playback", "transition"]).and_then(Value::as_str).unwrap_or("gapless");
        let crossfade_secs = pref_get(&s.prefs, &["playback", "crossfadeSecs"])
            .and_then(Value::as_f64)
            .unwrap_or(6.0)
            .clamp(1.0, 12.0);
        json!([
            { "key": "eqEnabled", "section": "Audio Lab", "title": "Equalizer", "type": "switch", "value": eq_enabled },
            { "key": "eqPreset", "section": "Audio Lab", "title": "Equalizer preset", "type": "choice", "value": eq_preset, "options": eq_options },
            { "key": "transition", "section": "Playback", "title": "Song transition", "type": "choice", "value": transition,
              "options": [{ "value": "gapless", "label": "Gapless" }, { "value": "crossfade", "label": "Crossfade" }] },
            { "key": "crossfadeSeconds", "section": "Playback", "title": "Crossfade length", "type": "seconds",
              "value": crossfade_secs, "min": 1.0, "max": 12.0, "step": 1.0 },
            { "key": "normalize", "section": "Playback", "title": "Even out loudness", "type": "switch", "value": s.normalize_volume },
            { "key": "audioQuality", "section": "YouTube", "title": "Audio quality", "type": "choice",
              "value": if s.high_quality_audio { "HIGH" } else { "LOW" },
              "options": [{ "value": "HIGH", "label": "High" }, { "value": "LOW", "label": "Data saver" }] },
            { "key": "lyricsBlur", "section": "Lyrics", "title": "Blur the far lines", "type": "switch", "value": s.lyrics_blur },
            { "key": "lyricsGlow", "section": "Lyrics", "title": "Glow on held notes", "type": "switch", "value": s.lyrics_glow },
            { "key": "animatedBackgrounds", "section": "Player", "title": "Moving backgrounds", "type": "switch", "value": s.animated_backgrounds },
            { "key": "playerBarStyle", "section": "Player", "title": "Player bar", "type": "choice", "value": s.player_bar_style,
              "options": [
                { "value": "auto", "label": "Fit the window" },
                { "value": "classic", "label": "Classic" },
                { "value": "compact", "label": "Compact" },
                { "value": "classicWithNav", "label": "Classic with tabs" },
                { "value": "compactWithNav", "label": "Compact with tabs" }
              ] },
        ])
    }

    // the controlling device's settings win here, and the window hears about it
    pub(super) async fn follow_controller(&self, values: &serde_json::Map<String, Value>) {
        let mut s = self.library.get_settings().await;
        if !follow::apply(&mut s, values) {
            return;
        }
        let saved = self.library.update_settings(s).await;
        self.emit("settings://changed", serde_json::to_value(saved).unwrap_or(Value::Null));
    }

    pub(super) async fn write_setting(&self, key: &str, value: Value) -> bool {
        let mut s: AppSettings = self.library.get_settings().await;
        if follow::apply_one(&mut s, key, &value) {
            let saved = self.library.update_settings(s).await;
            self.emit("settings://changed", serde_json::to_value(saved).unwrap_or(Value::Null));
            return true;
        }
        let flag = value.as_bool();
        let num = value.as_f64();
        let text = value.as_str().map(str::to_string);
        match (key, flag, num, text) {
            ("normalize", Some(v), _, _) => s.normalize_volume = v,
            ("lyricsBlur", Some(v), _, _) => s.lyrics_blur = v,
            ("lyricsGlow", Some(v), _, _) => s.lyrics_glow = v,
            ("animatedBackgrounds", Some(v), _, _) => s.animated_backgrounds = v,
            ("eqEnabled", Some(v), _, _) => pref_set(&mut s, &["audioLab", "eq", "enabled"], json!(v)),
            ("eqPreset", _, _, Some(v)) => {
                let Some((_, _, gains)) = LINK_EQ_PRESETS.iter().find(|(id, _, _)| *id == v) else {
                    return false;
                };
                let nodes: Vec<Value> = (0..6)
                    .map(|i| {
                        json!({
                            "id": format!("b{i}"),
                            "type": LINK_EQ_TYPES[i],
                            "freq": LINK_EQ_FREQS[i],
                            "gain": (gains[i] * 10.0).round() / 10.0,
                            "q": if i == 0 || i == 5 { 0.71 } else { 1.41 },
                            "enabled": true,
                        })
                    })
                    .collect();
                pref_set(&mut s, &["audioLab", "eq", "nodes"], Value::Array(nodes));
                pref_set(&mut s, &["audioLab", "eq", "presetId"], Value::String(v.clone()));
                if v != "flat" {
                    pref_set(&mut s, &["audioLab", "eq", "enabled"], json!(true));
                }
            }
            ("transition", _, _, Some(v)) if v == "gapless" || v == "crossfade" => {
                pref_set(&mut s, &["playback", "transition"], Value::String(v));
            }
            ("crossfadeSeconds", _, Some(v), _) => {
                let secs = v.clamp(1.0, 12.0).round();
                pref_set(&mut s, &["playback", "crossfadeSecs"], json!(secs));
                pref_set(&mut s, &["playback", "transition"], json!("crossfade"));
            }
            ("audioQuality", _, _, Some(v)) if v == "HIGH" || v == "LOW" => {
                s.high_quality_audio = v == "HIGH";
                s.audio_quality = if v == "HIGH" { "high" } else { "low" }.into();
            }
            ("playerBarStyle", _, _, Some(v)) if ["auto", "classic", "compact", "classicWithNav", "compactWithNav"].contains(&v.as_str()) => {
                s.player_bar_style = v
            }
            _ => return false,
        }
        let saved = self.library.update_settings(s).await;
        self.emit("settings://changed", serde_json::to_value(saved).unwrap_or(Value::Null));
        true
    }

    // phone_clock for an android device, whose play times are its wall clock
    pub(super) async fn apply_incoming(&self, body: &Value, phone_clock: bool) {
        let rows = body.get("rows").and_then(|r| r.get("song")).and_then(|s| s.as_array()).cloned().unwrap_or_default();
        let mut artists: HashMap<String, String> = HashMap::new();
        for a in body.get("rows").and_then(|r| r.get("artist")).and_then(|s| s.as_array()).into_iter().flatten() {
            if let (Some(id), Some(name)) = (a.get("id").and_then(|v| v.as_str()), a.get("name").and_then(|v| v.as_str())) {
                artists.insert(id.into(), name.into());
            }
        }
        let mut song_artists: HashMap<String, Vec<ArtistRef>> = HashMap::new();
        for m in body.get("rows").and_then(|r| r.get("song_artist_map")).and_then(|s| s.as_array()).into_iter().flatten() {
            if let (Some(sid), Some(aid)) = (m.get("songId").and_then(|v| v.as_str()), m.get("artistId").and_then(|v| v.as_str())) {
                if let Some(name) = artists.get(aid) {
                    song_artists.entry(sid.into()).or_default().push(ArtistRef {
                        name: name.clone(),
                        id: (aid.starts_with("UC")).then(|| aid.to_string()),
                    });
                }
            }
        }
        let songs = rows
            .iter()
            .filter_map(|r| {
                let mut wire = json!({
                    "id": r.get("id"), "title": r.get("title"), "duration": r.get("duration"),
                    "thumbnailUrl": r.get("thumbnailUrl"), "explicit": r.get("explicit").and_then(|e| e.as_i64()).map(|e| e != 0),
                });
                if let (Some(aid), Some(name)) = (r.get("albumId").and_then(|v| v.as_str()), r.get("albumName").and_then(|v| v.as_str())) {
                    wire["album"] = json!({ "id": aid, "title": name });
                }
                let mut song = song_from_wire(&wire)?;
                song.artists = song_artists.remove(&song.id).unwrap_or_default();
                Some(song)
            })
            .collect();
        let ids = |key: &str| -> Vec<String> {
            body.get(key).and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
        };
        let plays = body
            .get("plays")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|p| {
                        let at = p.get("timestamp")?.as_i64()?;
                        let at = if phone_clock { snapshot::phone_to_utc(at) } else { at };
                        Some((p.get("songId")?.as_str()?.to_string(), at, p.get("playTime").and_then(|v| v.as_i64()).unwrap_or(0)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.library.apply_changes(IncomingChanges { songs, plays, liked: ids("liked"), unliked: ids("unliked") }).await;
        self.revision.fetch_add(1, Ordering::Relaxed);
        self.emit("library://changed", Value::Null);
    }
}
