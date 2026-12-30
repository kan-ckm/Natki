// natki link, the paired phones and playing on them

use super::super::*;

impl Ctx {
    pub(in crate::backend) async fn link_state(self) -> Option<Reply> {
        let Ctx { link, link_outgoing, wake, .. } = self;
        if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
            wake();
        }
        None
    }

    pub(in crate::backend) async fn link_open_pairing(self) -> Option<Reply> {
        let Ctx { link, link_outgoing, wake, .. } = self;
        let res = link.open_pairing().await;
        let _ = link_outgoing.send(LinkReply::PairingResult(res));
        let _ = link_outgoing.send(LinkReply::State(link.state().await));
        wake();
        None
    }

    pub(in crate::backend) async fn link_close_pairing(self) -> Option<Reply> {
        let Ctx { link, link_outgoing, wake, .. } = self;
        link.close_pairing().await;
        if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
            wake();
        }
        None
    }

    pub(in crate::backend) async fn link_pair(self, peer_id: Option<String>, address: Option<String>, code: String) -> Option<Reply> {
        let Ctx { link, link_outgoing, wake, .. } = self;
        let res = link.pair(peer_id, address, code).await;
        let _ = link_outgoing.send(LinkReply::PairResult(res));
        let _ = link_outgoing.send(LinkReply::State(link.state().await));
        wake();
        None
    }

    pub(in crate::backend) async fn link_update_device(self, id: String, patch: Value) -> Option<Reply> {
        let Ctx { link, link_outgoing, wake, .. } = self;
        link.update_device(&id, patch).await;
        if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
            wake();
        }
        None
    }

    pub(in crate::backend) async fn link_unlink(self, id: String) -> Option<Reply> {
        let Ctx { link, link_outgoing, wake, .. } = self;
        link.unlink(&id).await;
        if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
            wake();
        }
        None
    }

    pub(in crate::backend) async fn link_sync(self, id: String) -> Option<Reply> {
        let Ctx { library, link, lib_outgoing, link_outgoing, wake, .. } = self;
        let result = link.sync(&id).await;
        let _ = link_outgoing.send(LinkReply::SyncResult { id, result });
        let _ = link_outgoing.send(LinkReply::State(link.state().await));
        let _ = lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await));
        wake();
        None
    }

    pub(in crate::backend) async fn link_sync_profile(self, id: String) -> Option<Reply> {
        let Ctx { link, link_outgoing, wake, .. } = self;
        let _ = link.sync_profile_from_device(&id).await;
        let _ = link_outgoing.send(LinkReply::State(link.state().await));
        wake();
        None
    }

    pub(in crate::backend) async fn link_remote_start(self, id: String) -> Option<Reply> {
        let Ctx { link, link_outgoing, wake, .. } = self;
        if let Err(e) = link.remote_start(&id).await {
            let _ = link_outgoing.send(LinkReply::RemoteError(e));
        }
        let _ = link_outgoing.send(LinkReply::State(link.state().await));
        wake();
        None
    }

    pub(in crate::backend) async fn link_remote_stop(self) -> Option<Reply> {
        let Ctx { link, link_outgoing, wake, .. } = self;
        link.remote_stop().await;
        if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
            wake();
        }
        None
    }

    pub(in crate::backend) async fn link_remote_watch(self, open: bool) -> Option<Reply> {
        let Ctx { link, link_outgoing, wake, .. } = self;
        link.remote_watch(open);
        if open {
            link.poll_remote().await;
            if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                wake();
            }
        }
        None
    }

    pub(in crate::backend) async fn link_remote_command(self, action: String, position: Option<f64>, value: Option<Value>) -> Option<Reply> {
        let Ctx { link, link_outgoing, wake, .. } = self;
        let mut body = json!({ "action": action });
        if let Some(pos) = position {
            body["position"] = json!((pos * 1000.0).round() as i64);
        }
        if let Some(value) = value {
            body["value"] = value;
        }
        if let Err(e) = link.remote_call("/control", Some(body)).await {
            let _ = link_outgoing.send(LinkReply::RemoteError(e));
        }
        link.poll_remote().await;
        if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
            wake();
        }
        None
    }

    pub(in crate::backend) async fn link_remote_queue(self, action: String, index: i64) -> Option<Reply> {
        let Ctx { link, link_outgoing, wake, .. } = self;
        let path = if action == "remove" { "/remove" } else { "/jump" };
        if let Err(e) = link.remote_call(path, Some(json!({ "index": index }))).await {
            let _ = link_outgoing.send(LinkReply::RemoteError(e));
        }
        link.poll_remote().await;
        if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
            wake();
        }
        None
    }

    pub(in crate::backend) async fn link_hand_over(self, id: String, songs: Vec<SongItem>, index: usize, position: f64) -> Option<Reply> {
        let Ctx { link, link_outgoing, wake, .. } = self;
        if let Err(e) = link.hand_over(&id, songs, index, position).await {
            let _ = link_outgoing.send(LinkReply::RemoteError(e));
        }
        if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
            wake();
        }
        None
    }

    pub(in crate::backend) async fn link_remote_play(self, songs: Vec<SongItem>, index: usize, position: f64, mode: String, title: Option<String>) -> Option<Reply> {
        let Ctx { link, link_outgoing, wake, .. } = self;
        if let Err(e) = link.remote_play(songs, index, position, &mode, title).await {
            let _ = link_outgoing.send(LinkReply::RemoteError(e));
        }
        link.poll_remote().await;
        if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
            wake();
        }
        None
    }

    pub(in crate::backend) async fn link_update_player(self, mirror: PlayerMirror) -> Option<Reply> {
        let Ctx { link, .. } = self;
        link.update_player(mirror).await;
        None
    }
}
