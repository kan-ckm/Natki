// controlling a paired device, and being told what it plays

use super::*;

impl LinkHub {
    pub async fn remote_start(&self, id: &str) -> Result<RemoteView, String> {
        let device = self.store.read().await.devices.iter().find(|d| d.id == id).cloned().ok_or("Not paired")?;
        if device.kind == "tv" {
            return Err("A TV is steered from its phone".into());
        }
        let view = RemoteView {
            id: device.id.clone(),
            name: device.name.clone(),
            kind: device.kind.clone(),
            reachable: self.live_device(id).await.is_some(),
            song: None,
            playing: false,
            position: 0.0,
            duration: 0.0,
            liked: false,
            up_next: Vec::new(),
            read_at: now_ms(),
            shuffle: false,
            repeat: 0,
            volume: None,
            stream: None,
        };
        *self.remote.write().await = Some(view);
        *self.followed.lock().await = None;
        self.poll_remote().await;
        self.changed();
        self.remote.read().await.clone().ok_or_else(|| "stopped".into())
    }

    // moves what plays here onto a device from the same spot in the same song, and steers it from then on, one after the other so the queue never lands before the steering
    pub async fn hand_over(&self, id: &str, songs: Vec<SongItem>, index: usize, position: f64) -> Result<(), String> {
        self.remote_start(id).await?;
        if songs.is_empty() {
            return Ok(());
        }
        self.remote_play(songs, index, position, "play", None).await
    }

    pub async fn remote_stop(&self) {
        *self.followed.lock().await = None;
        *self.remote.write().await = None;
        self.emit("link://remote", Value::Null);
        self.changed();
    }

    pub fn remote_watch(&self, open: bool) {
        let v = self.watchers.fetch_add(if open { 1 } else { -1 }, Ordering::Relaxed) + if open { 1 } else { -1 };
        if v < 0 {
            self.watchers.store(0, Ordering::Relaxed);
        }
    }

    // one call to the steered device, a get without a body or a post with one, and the error says why it didn't go
    pub async fn remote_call(&self, path: &str, body: Option<Value>) -> Result<Value, String> {
        let target = self.remote.read().await.as_ref().map(|r| (r.id.clone(), r.name.clone())).ok_or("Not steering anything")?;
        let live = self.live_device(&target.0).await.ok_or_else(|| format!("{} isn't around", target.1))?;
        let url = format!("{}{}", live.base(), path);
        let r = self
            .signed(&self.client, url, (&live.id, &live.key), body.as_ref())
            .timeout(Duration::from_secs(8))
            .send()
            .await
            .map_err(|_| format!("Couldn't reach {}", target.1))?;
        let status = r.status().as_u16();
        let text = r.text().await.unwrap_or_default();
        match status {
            200 => Ok(serde_json::from_str(&text).unwrap_or(json!({}))),
            403 => Err(if text.is_empty() { format!("{} doesn't let this computer steer it", target.1) } else { text }),
            409 => Err(format!("Open Natki on {} first", target.1)),
            _ => Err(format!("{} said no ({})", target.1, status)),
        }
    }

    pub async fn poll_remote(&self) {
        let Some(target) = self.remote.read().await.clone() else { return };
        let answer = self.remote_call("/now", None).await;
        let mut slot = self.remote.write().await;
        let Some(view) = slot.as_mut().filter(|v| v.id == target.id) else { return };
        let was_reachable = view.reachable;
        match answer {
            Ok(now) => {
                view.reachable = true;
                view.shuffle = now.get("shuffle").and_then(|v| v.as_bool()).unwrap_or(false);
                view.repeat = now.get("repeat").and_then(|v| v.as_i64()).unwrap_or(0);
                view.volume = now.get("volume").and_then(|v| v.as_f64()).map(|v| (v as f32).clamp(0.0, 1.0));
                view.stream = now.get("stream").filter(|s| s.is_object()).cloned();
                view.song = now.get("song").and_then(song_from_wire);
                view.playing = now.get("playing").and_then(|v| v.as_bool()).unwrap_or(false);
                view.position = now.get("position").and_then(|v| v.as_f64()).unwrap_or(0.0) / 1000.0;
                view.duration = now.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0) / 1000.0;
                view.liked = now.get("liked").and_then(|v| v.as_bool()).unwrap_or(false);
                view.up_next = now
                    .get("upNext")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|i| Some((i.get("index")?.as_i64()?, song_from_wire(i.get("song")?)?)))
                            .collect()
                    })
                    .unwrap_or_default();
                view.read_at = now_ms();
            }
            Err(_) => view.reachable = false,
        }
        let snapshot = serde_json::to_value(&*view).unwrap_or(Value::Null);
        let came_back = view.reachable && (!was_reachable || self.followed.try_lock().map(|f| f.is_none()).unwrap_or(false));
        drop(slot);
        self.emit("link://remote", snapshot);
        // the first answer, or the device back after being away, takes the whole set of settings again
        if came_back {
            if !was_reachable {
                *self.followed.lock().await = None;
            }
            self.follow_settings().await;
        }
    }

    // a queue picked here plays on the steered device instead, and a long one goes over as a window around the picked song
    pub async fn remote_play(&self, songs: Vec<SongItem>, index: usize, position: f64, mode: &str, title: Option<String>) -> Result<(), String> {
        let playable: Vec<&SongItem> = songs.iter().collect();
        let (window, start) = if mode == "play" {
            let from = index.saturating_sub(50);
            let to = (from + 300).min(playable.len());
            (&playable[from..to], index.min(to.saturating_sub(1)).saturating_sub(from))
        } else {
            (&playable[..], 0)
        };
        let wire: Vec<Value> = window.iter().map(|s| song_to_wire(s, None)).collect();
        let path = match mode {
            "next" => "/next",
            "queue" => "/queue",
            _ => "/play",
        };
        let mut body = json!({ "songs": wire, "index": start, "position": (position * 1000.0) as i64 });
        if let Some(t) = title {
            body["title"] = Value::String(t);
        }
        self.remote_call(path, Some(body)).await?;
        self.poll_remote().await;
        Ok(())
    }
}
