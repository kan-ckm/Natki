// two devices getting to know each other with a code

use super::*;

impl LinkHub {
    // while the pairing sheet is open, this computer waits on the wi-fi for someone who types the code it shows
    pub async fn open_pairing(self: &Arc<Self>) -> Result<PairingView, String> {
        let link_port = self.ensure_server().await;
        let mut slot = self.pairing.lock().await;
        if slot.is_none() {
            let hub = self.clone();
            let handler: http::Handler = Arc::new(move |req| {
                let hub = hub.clone();
                Box::pin(async move { hub.door(req).await })
            });
            let server = http::Server::start(PAIR_PORT, handler).await.map_err(|e| e.to_string())?;
            let port = server.port;
            let name = self.name().await;
            let addrs = lan_ipv4_addrs();
            self.mdns.advertise(
                PAIR_SERVICE,
                &format!("Natki {}", name),
                &format!("{}-pair", host_label(&self.me)),
                port,
                &addrs,
                &[(mdns::ATTR_ID, &self.me), (mdns::ATTR_NAME, &name), (mdns::ATTR_KIND, KIND)],
            );
            *slot = Some(Pairing { code: new_code(), wrong: 0, port, _server: server });
            // on Android mobile hotspot, mDNS often stays quiet on the AP interface; probe the hotspot gateway automatically
            let hub = self.clone();
            tokio::spawn(async move {
                while hub.pairing.lock().await.is_some() {
                    let found = match gateway_address() {
                        Some(gw) => hub.peer_at(&format!("{gw}:{}", PAIR_PORT)).await.ok().filter(|p| !p.id.is_empty() && p.id != hub.me),
                        None => None,
                    };
                    let changed = {
                        let mut cur = hub.gateway_peer.write().await;
                        let diff = cur.as_ref().map(|p| (&p.id, &p.host, p.port)) != found.as_ref().map(|p| (&p.id, &p.host, p.port));
                        if diff {
                            *cur = found;
                        }
                        diff
                    };
                    if changed {
                        hub.changed();
                    }
                    tokio::time::sleep(Duration::from_millis(2200)).await;
                }
            });
        }
        let pairing = slot.as_ref().unwrap();
        let _ = link_port;
        let view = PairingView { code: pairing.code.clone(), name: self.name().await, address: local_address(), port: pairing.port };
        drop(slot);
        self.changed();
        Ok(view)
    }

    pub async fn close_pairing(&self) {
        let had = self.pairing.lock().await.take().is_some();
        *self.gateway_peer.write().await = None;
        self.mdns.withdraw(PAIR_SERVICE);
        if had {
            self.changed();
        }
    }

    pub(super) async fn door(self: Arc<Self>, req: Request) -> Response {
        match (req.method.as_str(), req.path.as_str()) {
            (_, "/pair/hello") => Response::json(&json!({
                "id": self.me, "name": self.name().await, "kind": KIND, "protocol": PROTOCOL,
            })),
            ("POST", "/pair") => self.on_pair(&req).await,
            _ => Response::status(404, ""),
        }
    }

    pub(super) async fn on_pair(self: &Arc<Self>, req: &Request) -> Response {
        let body = req.json();
        let given = body.get("code").and_then(|v| v.as_str()).unwrap_or_default().trim().to_string();
        let code = {
            let mut slot = self.pairing.lock().await;
            let Some(pairing) = slot.as_mut() else { return Response::status(409, "not pairing") };
            if !http::equal_secret(&given, &pairing.code) {
                // guessing is cut short, a few wrong codes and the screen shows a new one
                pairing.wrong += 1;
                if pairing.wrong >= MAX_WRONG_TRIES {
                    pairing.code = new_code();
                    pairing.wrong = 0;
                    drop(slot);
                    self.changed();
                }
                return Response::status(403, "wrong code");
            }
            pairing.code.clone()
        };
        let Some(id) = body.get("phoneId").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string) else {
            return Response::status(400, "");
        };
        // a device on the old protocol sends the key itself instead of a public half, so it has to update first
        let Some(other_public) = body.get("pub").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) else {
            return Response::status(426, "update natki on the other device");
        };
        {
            let store = self.store.read().await;
            if store.devices.len() >= MAX_DEVICES && !store.devices.iter().any(|d| d.id == id) {
                return Response::status(409, "full");
            }
        }
        // the key is worked out from its public half, ours and the code, and ours goes back in the reply
        let Some((private, public)) = auth::new_key_pair() else { return Response::status(500, "") };
        let Some(key) = auth::shared_key(private, other_public, &code, &[&id, &self.me]) else {
            return Response::status(400, "");
        };
        let now = now_ms();
        let host = req.remote_host();
        let port = body.get("port").and_then(|v| v.as_u64()).map(|p| p as u16).filter(|p| *p > 0).unwrap_or(LINK_PORT);
        let kind = body.get("kind").and_then(|v| v.as_str()).filter(|k| !k.is_empty()).unwrap_or("phone").to_string();
        let name = body.get("phoneName").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or("Phone").to_string();
        let user_hint = body
            .get("userName")
            .or_else(|| body.get("user"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let avatar_hint = body
            .get("avatar")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                body.get("hasAvatar")
                    .and_then(|v| v.as_bool())
                    .filter(|b| *b)
                    .map(|_| format!("pair-{now}"))
            });
        self.save_paired(PairedDevice {
            id: id.clone(),
            name: name.clone(),
            key,
            kind,
            paired_at: now,
            last_seen_at: now,
            last_sync_at: 0,
            host: Some(host.clone()),
            port,
            remote_control: true,
            auto_control: false,
            stream_local: true,
            mirror_library: true,
            pushed_seq: 0,
            events_mark: 0,
        })
        .await;
        let pair_hello = json!({
            "user": user_hint,
            "avatar": avatar_hint,
        });
        self.mark_live(&id, &host, port, Some(&pair_hello)).await;
        // a used code is never good twice
        if let Some(p) = self.pairing.lock().await.as_mut() {
            p.code = new_code();
            p.wrong = 0;
        }
        self.emit("link://paired", json!({ "id": id, "name": name }));
        self.spawn_initial_sync(id, true);
        Response::json(&json!({
            "tvId": self.me,
            "tvName": self.name().await,
            "kind": KIND,
            "port": self.port().await,
            "pub": public,
        }))
    }

    pub(super) fn spawn_initial_sync(self: &Arc<Self>, id: String, wait_for_server: bool) {
        let hub = self.clone();
        tokio::spawn(async move {
            if wait_for_server {
                tokio::time::sleep(Duration::from_millis(400)).await;
                if hub.hello(&id).await.is_none() {
                    tokio::time::sleep(Duration::from_millis(800)).await;
                    let _ = hub.hello(&id).await;
                }
            } else {
                let _ = hub.hello(&id).await;
            }
            let res = hub.sync(&id).await;
            hub.emit(
                "link://synced",
                json!({
                    "id": id,
                    "ok": res.is_ok(),
                    "message": res.as_ref().ok(),
                    "error": res.as_ref().err(),
                }),
            );
        });
    }

    // pairing again keeps the switches set for it before
    pub(super) async fn save_paired(&self, fresh: PairedDevice) {
        {
            let mut store = self.store.write().await;
            let merged = match store.devices.iter().find(|d| d.id == fresh.id) {
                Some(old) => PairedDevice {
                    remote_control: old.remote_control,
                    auto_control: old.auto_control,
                    stream_local: old.stream_local,
                    mirror_library: old.mirror_library,
                    pushed_seq: 0,
                    events_mark: old.events_mark,
                    last_sync_at: 0,
                    ..fresh
                },
                None => fresh,
            };
            store.devices.retain(|d| d.id != merged.id);
            store.devices.push(merged);
        }
        self.save().await;
        self.refresh_advert().await;
        self.changed();
    }

    // asks a device in pairing mode to take this computer, with the code its screen shows
    pub async fn pair(self: &Arc<Self>, peer_id: Option<String>, address: Option<String>, code: String) -> Result<DeviceView, String> {
        let peer = match (peer_id, address) {
            (Some(id), _) => {
                let gw_match = self.gateway_peer.read().await.as_ref().filter(|p| p.id == id).cloned();
                self.mdns
                    .find(PAIR_SERVICE, &id)
                    .or(gw_match)
                    .ok_or("That device stopped pairing. Open its pairing screen again.")?
            }
            (None, Some(address)) => self.peer_at(&address).await?,
            _ => return Err("Pick a device or type its address".into()),
        };
        if peer.kind == "tv" {
            return Err("A TV pairs with a phone. Pair this computer with your phone instead.".into());
        }
        let link_port = self.ensure_server().await;
        {
            let store = self.store.read().await;
            if store.devices.len() >= MAX_DEVICES && !store.devices.iter().any(|d| d.id == peer.id) {
                return Err("This computer already has 10 devices".into());
            }
        }
        // only this computer's public half goes over, and the key both sides use is worked out from the two halves and the code
        let (private, public) = auth::new_key_pair().ok_or("Couldn't get ready to pair. Try again.")?;
        let name = self.name().await;
        let settings = self.library.get_settings().await;
        let user = effective_profile_name(&settings);
        let avatar_stamp = avatar_file_info(&settings).map(|(_, stamp)| stamp);
        let response = self
            .client
            .post(format!("{}/pair", base_url(&peer.host, peer.port)))
            .json(&json!({
                "code": code.trim(),
                "phoneId": self.me,
                "phoneName": name,
                "kind": KIND,
                "userName": user,
                "hasAvatar": avatar_stamp.is_some(),
                "avatar": avatar_stamp.unwrap_or_default(),
                "port": link_port,
                "pub": public,
                "protocol": PROTOCOL,
            }))
            .send()
            .await
            .map_err(|_| format!("Couldn't reach {}", peer.name))?;
        let status = response.status().as_u16();
        let text = response.text().await.unwrap_or_default();
        match status {
            200 => {}
            403 => return Err("That code didn't match. Check the other screen and try again.".into()),
            426 => return Err(format!("{} runs an older Natki. Update it, then try the code again.", peer.name)),
            409 if text == "full" => return Err(format!("{} already has all the devices it takes", peer.name)),
            _ => return Err(format!("Couldn't pair with {}", peer.name)),
        }
        let reply: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let now = now_ms();
        let id = reply.get("tvId").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or(&peer.id).to_string();
        let kind = reply.get("kind").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or(&peer.kind).to_string();
        let port = reply.get("port").and_then(|v| v.as_u64()).map(|p| p as u16).filter(|p| *p > 0).unwrap_or(LINK_PORT);
        // a device on the old protocol sends no public half back, so it has to update before it can pair
        let other_public = reply
            .get("pub")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("{} runs an older Natki. Update it, then try the code again.", peer.name))?;
        let key = auth::shared_key(private, other_public, &code, &[&self.me, &id]).ok_or_else(|| format!("Couldn't pair with {}", peer.name))?;
        let device = PairedDevice {
            id: id.clone(),
            name: reply.get("tvName").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or(&peer.name).to_string(),
            key,
            kind,
            paired_at: now,
            last_seen_at: now,
            last_sync_at: 0,
            host: Some(peer.host.clone()),
            port,
            remote_control: true,
            auto_control: false,
            stream_local: true,
            mirror_library: true,
            pushed_seq: 0,
            events_mark: 0,
        };
        self.save_paired(device).await;
        self.mark_live(&id, &peer.host, port, None).await;
        self.spawn_initial_sync(id.clone(), false);
        self.state().await.devices.into_iter().find(|d| d.id == id).ok_or_else(|| "Paired, but lost track of it".to_string())
    }
}
