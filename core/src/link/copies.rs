// bringing files over from another device

use super::*;

impl LinkHub {
    // the song files the device can hand over, named from its library when there is one
    pub(super) async fn pull_files(&self, id: &str, base: &str, key: &str, songs: Option<&HashMap<String, SongItem>>) {
        let Ok(r) = self.signed(&self.client, format!("{}/files", base), (id, key), None).send().await else { return };
        let Ok(list) = r.json::<Vec<Value>>().await else { return };
        let known: HashMap<String, SongItem> = match songs {
            Some(s) => s.clone(),
            None => self.files(id).await.into_iter().map(|f| (f.song.id.clone(), f.song)).collect(),
        };
        let mut files = Vec::new();
        for f in list {
            let Some(fid) = f.get("id").and_then(|v| v.as_str()).map(str::to_string) else { continue };
            let mut song = known.get(&fid).cloned().unwrap_or_else(|| SongItem {
                id: fid.clone(),
                title: f.get("title").and_then(|v| v.as_str()).unwrap_or(&fid).to_string(),
                artists: f
                    .get("artist")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|a| vec![ArtistRef { name: a.to_string(), id: None }])
                    .unwrap_or_default(),
                album: f.get("album").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|a| AlbumRef { name: a.into(), id: String::new() }),
                duration: f.get("duration").and_then(|v| v.as_i64()).filter(|d| *d > 0),
                // a phone doesn't say whether a file has a cover, so its own song files are asked for one anyway
                thumbnail: if f.get("art").or_else(|| f.get("local")).and_then(|v| v.as_bool()).unwrap_or(false) { format!("link-art:{}:{}", id, fid) } else { String::new() },
                explicit: false,
                music_video_type: None,
                source: None,
            });
            song.source = Some(format!("link:{}", id));
            files.push(RemoteFile {
                song,
                bytes: f.get("bytes").and_then(|v| v.as_u64()).unwrap_or(0),
                mime: f.get("mime").and_then(|v| v.as_str()).unwrap_or("audio/mp4").to_string(),
                local: f.get("local").and_then(|v| v.as_bool()).unwrap_or(false),
            });
        }
        self.store.write().await.files.insert(id.to_string(), files);
        self.save().await;
        self.changed();
    }

    // where the local proxy fetches a device's file or cover from, signed in the query the way a player's link is
    pub async fn file_url(&self, device_id: &str, path: &str) -> Option<String> {
        let live = self.live_device(device_id).await?;
        let signed = auth::signed_query(&self.me, &live.key, &http::percent_decode_path(path), now_ms() + auth::LINK_GOOD_FOR_MS);
        Some(format!("{}{}?{}", live.base(), path, signed))
    }

    // a signed link to a file on a device, and with look_again the device is said hello to first, so a phone that changed address or dropped off the wi-fi for a moment is found again
    pub async fn reach_file(&self, device_id: &str, path: &str, look_again: bool) -> Option<String> {
        if look_again || self.live_device(device_id).await.is_none() {
            self.hello(device_id).await;
        }
        self.file_url(device_id, path).await
    }

    // what the device said about one of its files when it last listed them, its size and format
    pub async fn file_of(&self, device_id: &str, song_id: &str) -> Option<RemoteFile> {
        self.store.read().await.files.get(device_id)?.iter().find(|f| f.song.id == song_id).cloned()
    }

    pub async fn device_name(&self, device_id: &str) -> Option<String> {
        self.store.read().await.devices.iter().find(|d| d.id == device_id).map(|d| d.name.clone())
    }

    // copies a song living on a paired phone into this computer's music folder, so it plays here with the phone away, and says what happened
    pub async fn save_file(&self, device_id: &str, song: &SongItem) -> Result<String, String> {
        let path = format!("/file/{}", song.id);
        let mut url = self.reach_file(device_id, &path, false).await.ok_or("The phone isn't around right now. Open Natki there and try again.")?;
        let mut copy: Option<(tokio::fs::File, PathBuf, PathBuf)> = None;
        let mut at = 0u64;
        let mut total: Option<u64> = None;
        let mut misses = 0usize;
        loop {
            let asked = self.client.get(&url).header("Range", format!("bytes={}-{}", at, at + COPY_PIECE - 1)).timeout(Duration::from_secs(60)).send().await;
            let before = at;
            match asked {
                Ok(answer) if answer.status().is_success() => {
                    if copy.is_none() {
                        let mime = answer.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or_default().to_string();
                        copy = Some(self.start_copy(song, extension_for(&mime)).await?);
                    }
                    let Some((file, part, _)) = copy.as_mut() else { continue };
                    if let Err(e) = write_piece(answer, file, &mut at, &mut total).await {
                        let _ = tokio::fs::remove_file(&*part).await;
                        return Err(e);
                    }
                }
                // asked past the end of a file whose size never came, so it's all here
                Ok(answer) if answer.status().as_u16() == 416 && at > 0 => break,
                Ok(answer) if matches!(answer.status().as_u16(), 403 | 404) => {
                    if let Some((_, part, _)) = &copy {
                        let _ = tokio::fs::remove_file(part).await;
                    }
                    return Err("The phone wouldn't hand this song over. Check that sharing songs is on there.".into());
                }
                _ => {}
            }
            if total.is_some_and(|t| at >= t) {
                break;
            }
            misses = if at > before { 0 } else { misses + 1 };
            if misses > COPY_TRIES {
                if let Some((_, part, _)) = &copy {
                    let _ = tokio::fs::remove_file(part).await;
                }
                return Err("The copy kept dropping. Check both are on the same wi-fi and try again.".into());
            }
            if misses > 0 {
                tokio::time::sleep(Duration::from_millis(500 * misses as u64)).await;
                // the phone may have moved or slept for a moment, so it's found again and the copy carries on from the same byte
                if let Some(fresh) = self.reach_file(device_id, &path, misses >= 2).await {
                    url = fresh;
                }
            }
        }
        let Some((mut file, part, target)) = copy else { return Err("The phone sent an empty file.".into()) };
        file.flush().await.map_err(|_| "Couldn't save the song. Check there's space on this computer.")?;
        drop(file);
        tokio::fs::rename(&part, &target).await.map_err(|_| "Couldn't save the song. Check there's space on this computer.")?;
        let settings = self.library.get_settings().await;
        self.local.rescan(settings.shared_folders, settings.local_files).await;
        Ok(format!("Copied \u{201c}{}\u{201d} to this computer.", song.title))
    }

    // the music folder a copy goes into, made and shared the first time, and a free name in it with a part file beside it until the copy is whole
    pub(super) async fn start_copy(&self, song: &SongItem, ext: &str) -> Result<(tokio::fs::File, PathBuf, PathBuf), String> {
        let mut settings = self.library.get_settings().await;
        let folder = match settings.shared_folders.first() {
            Some(first) => PathBuf::from(first),
            None => {
                let made = dirs::audio_dir().or_else(|| dirs::home_dir().map(|h| h.join("Music"))).ok_or("Couldn't find a music folder on this computer.")?.join("Natki");
                settings.shared_folders.push(made.to_string_lossy().into_owned());
                self.library.update_settings(settings.clone()).await;
                made
            }
        };
        tokio::fs::create_dir_all(&folder).await.map_err(|_| "Couldn't make the music folder.")?;
        let stem: String = format!("{} - {}", song.artist_names(), song.title).chars().map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
        let mut target = folder.join(format!("{stem}.{ext}"));
        let mut n = 2;
        while target.exists() {
            target = folder.join(format!("{stem} ({n}).{ext}"));
            n += 1;
        }
        let part = target.with_extension(format!("{ext}.part"));
        let file = tokio::fs::File::create(&part).await.map_err(|_| "Couldn't save the song. Check there's space on this computer.")?;
        Ok((file, part, target))
    }

    pub fn stream_client(&self) -> &reqwest::Client {
        &self.client
    }
}
