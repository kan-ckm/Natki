// two devices getting to know each other with a code

use super::*;
use crate::link::caller::Partner;
use crate::link::door::{self, Code, Me, Try};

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
            *slot = Some(Pairing { code: Code::new(), port, _server: server, firewall: firewall::command(&addrs).await });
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
        let _ = link_port;
        let view = self.pairing_view(slot.as_ref().unwrap(), self.name().await);
        drop(slot);
        self.changed();
        Ok(view)
    }

    pub(super) fn pairing_view(&self, pairing: &Pairing, name: String) -> PairingView {
        let (code, port) = (pairing.code.text().to_string(), pairing.port);
        let addresses: Vec<String> = lan_ipv4_addrs().iter().map(|ip| format!("{ip}:{port}")).collect();
        // without a network there is nowhere to send a phone
        let invite = (!addresses.is_empty()).then(|| door::Invite { id: self.me.clone(), code: code.clone(), addresses }.text());
        PairingView { code, name, address: local_address(), port, invite, firewall: pairing.firewall.clone() }
    }

    async fn about_me(&self) -> Me {
        Me { id: self.me.clone(), name: self.name().await, kind: KIND }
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
            (_, "/pair/hello") => self.about_me().await.hello(),
            ("POST", "/pair") => self.on_pair(&req).await,
            _ => Response::status(404, ""),
        }
    }

    pub(super) async fn on_pair(self: &Arc<Self>, req: &Request) -> Response {
        let code = {
            let mut slot = self.pairing.lock().await;
            let Some(pairing) = slot.as_mut() else { return Response::status(409, "not pairing") };
            match pairing.code.check(req) {
                Try::Right(code) => code,
                Try::Wrong { renewed } => {
                    drop(slot);
                    if renewed {
                        self.changed();
                    }
                    return Response::status(403, "wrong code");
                }
            }
        };
        let (Partner { id, name, kind, host, port, key }, public) = match door::accept(req, &code, &self.me) {
            Ok(both) => both,
            Err(refusal) => return refusal,
        };
        {
            let store = self.store.read().await;
            if store.devices.len() >= MAX_DEVICES && !store.devices.iter().any(|d| d.id == id) {
                return Response::status(409, "full");
            }
        }
        let now = now_ms();
        let body = req.json();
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
            kind: kind.clone(),
            paired_at: now,
            last_seen_at: now,
            last_sync_at: 0,
            host: Some(host.clone()),
            port,
            remote_control: true,
            auto_control: false,
            stream_local: true,
            mirror_library: true,
            share_accounts: false,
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
            p.code = Code::new();
        }
        self.emit("link://paired", json!({ "id": id, "name": name }));
        // a phone starts its first sync itself
        if kind != PHONE {
            self.spawn_initial_sync(id, true);
        }
        self.about_me().await.welcome(self.port().await, &public)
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
        let paired = fresh.id.clone();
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
        self.sync_status.write().await.remove(&paired);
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
        let settings = self.library.get_settings().await;
        let avatar_stamp = avatar_file_info(&settings).map(|(_, stamp)| stamp);
        let me = json!({
            "phoneName": self.name().await,
            "kind": KIND,
            "userName": effective_profile_name(&settings),
            "hasAvatar": avatar_stamp.is_some(),
            "avatar": avatar_stamp.unwrap_or_default(),
            "port": link_port,
        });
        let door = caller::Door { id: peer.id, name: peer.name, kind: peer.kind, host: peer.host, port: peer.port };
        let partner = caller::pair(&self.client, &door, &code, &self.me, me).await.map_err(|trouble| match trouble {
            Trouble::Away => format!("Couldn't reach {}", door.name),
            Trouble::WrongCode => "That code didn't match. Check the other screen and try again.".into(),
            Trouble::TooOld => format!("{} runs an older Natki. Update it, then try the code again.", door.name),
            Trouble::Full => format!("{} already has all the devices it takes", door.name),
            _ => format!("Couldn't pair with {}", door.name),
        })?;
        let now = now_ms();
        let id = partner.id.clone();
        let device = PairedDevice {
            id: id.clone(),
            name: partner.name,
            key: partner.key,
            kind: partner.kind,
            paired_at: now,
            last_seen_at: now,
            last_sync_at: 0,
            host: Some(partner.host.clone()),
            port: partner.port,
            remote_control: true,
            auto_control: false,
            stream_local: true,
            mirror_library: true,
            share_accounts: false,
            pushed_seq: 0,
            events_mark: 0,
        };
        let calls_us = device.kind == PHONE;
        self.save_paired(device).await;
        // a phone closes its door behind it, and says hello itself
        if !calls_us {
            self.mark_live(&id, &partner.host, partner.port, None).await;
            self.spawn_initial_sync(id.clone(), false);
        }
        self.state().await.devices.into_iter().find(|d| d.id == id).ok_or_else(|| "Paired, but lost track of it".to_string())
    }
}
