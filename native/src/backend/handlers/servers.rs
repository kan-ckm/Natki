// the listener's own media servers

use super::super::*;

impl Ctx {
    pub(in crate::backend) async fn remote_list(self) -> Option<Reply> {
        let Ctx { remote_sources, .. } = self;
        Some(Reply::Remote(RemoteReply::List(remote_sources.list().await)))
    }

    pub(in crate::backend) async fn remote_save(self, account: natki_core::sources::RemoteAccount, secret: Option<natki_core::sources::RemoteSecretInput>) -> Option<Reply> {
        let Ctx { remote_sources, outgoing, .. } = self;
        let res = remote_sources.upsert(account, secret).await;
        if res.is_ok() {
            let _ = outgoing.send(Reply::Remote(RemoteReply::List(remote_sources.list().await)));
        }
        Some(Reply::Remote(RemoteReply::Saved(res)))
    }

    pub(in crate::backend) async fn remote_delete(self, account_id: String) -> Option<Reply> {
        let Ctx { remote_sources, outgoing, .. } = self;
        let res = remote_sources.remove(&account_id).await.map(|_| account_id);
        if res.is_ok() {
            let _ = outgoing.send(Reply::Remote(RemoteReply::List(remote_sources.list().await)));
        }
        Some(Reply::Remote(RemoteReply::Removed(res)))
    }

    pub(in crate::backend) async fn remote_test(self, account: natki_core::sources::RemoteAccount, secret: natki_core::sources::RemoteSecretInput) -> Option<Reply> {
        let Ctx { remote_sources, .. } = self;
        let res = remote_sources.test_connection(account, secret).await;
        Some(Reply::Remote(RemoteReply::Tested(res)))
    }

    pub(in crate::backend) async fn remote_browse(self, account_id: String, query: String) -> Option<Reply> {
        let Ctx { remote_sources, .. } = self;
        let q = query.trim();
        let result = remote_sources.browse(&account_id, (!q.is_empty()).then_some(q)).await;
        Some(Reply::Remote(RemoteReply::Browsed { account_id, query, result }))
    }

    pub(in crate::backend) async fn remote_plex_pin_cancel(self) -> Option<Reply> {
        self.plex_pin.cancel().await;
        None
    }

    pub(in crate::backend) async fn remote_plex_pin_start(self, account_id: Option<String>) -> Option<Reply> {
        self.plex_pin.cancel().await;
        let pin = match self.remote_sources.start_plex_pin(account_id.as_deref()).await {
            Ok(pin) => pin,
            Err(err) => return Some(Reply::Remote(RemoteReply::PlexPinStarted(Err(err)))),
        };
        let _ = natki_core::integrations::open_in_browser(&pin.auth_url);
        self.send(Reply::Remote(RemoteReply::PlexPinStarted(Ok(pin.clone()))));
        let ctx = self.clone();
        self.plex_pin
            .replace(async move {
                for _ in 0..60 {
                    tokio::time::sleep(Duration::from_millis(2500)).await;
                    match ctx.remote_sources.poll_plex_pin(pin.id, &pin.device_id).await {
                        Ok(poll) if poll.token.is_none() => {}
                        answer => return ctx.send(Reply::Remote(RemoteReply::PlexPinAuthorized(answer))),
                    }
                }
                ctx.send(Reply::Remote(RemoteReply::PlexPinAuthorized(Err("Plex sign-in timed out.".into()))));
            })
            .await;
        None
    }

    pub(in crate::backend) async fn remote_discover_dlna(self) -> Option<Reply> {
        let Ctx { remote_sources, .. } = self;
        let found = remote_sources.discover_dlna_lan().await;
        Some(Reply::Remote(RemoteReply::DlnaDiscovered(found)))
    }
}
