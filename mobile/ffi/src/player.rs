// spotify's tokens are only good for an hour, and only its own player gets new ones. the app lends a web view nobody sees for that

use natki_core::integrations::sign_in::{Renewal, Renewed, Service};
use natki_core::integrations::spotify::OpenPlayerFn;
use std::sync::Arc;

// all of these block, they are called on a thread of their own
#[uniffi::export(with_foreign)]
pub trait PlayerPage: Send + Sync {
    // opened as on a computer with that cookie, and the script runs before the page's own
    fn open(&self, url: String, cookie: String, script: String) -> bool;
    // what the page posts to window.ipc, none when it said nothing for half a second
    fn hear(&self) -> Option<String>;
    fn let_go(&self, no_cookie: String);
}

pub(crate) fn opener(page: Arc<dyn PlayerPage>) -> OpenPlayerFn {
    Arc::new(move |sp_dc| {
        let page = page.clone();
        Box::pin(async move { tokio::task::spawn_blocking(move || renew(&*page, &sp_dc)).await.map_err(|e| e.to_string())? })
    })
}

fn renew(page: &dyn PlayerPage, sp_dc: &str) -> Result<Renewed, String> {
    let mut renewal = Renewal::default();
    let is_open = page.open(Renewal::URL.to_string(), Renewal::cookie(sp_dc), Service::Spotify.script().to_string());
    let end = loop {
        if !is_open {
            break Err("no page to open it on".to_string());
        }
        if let Some(message) = page.hear() {
            renewal.heard(&message);
        }
        if let Some(end) = renewal.look() {
            break end;
        }
    };
    page.let_go(Renewal::no_cookie());
    end
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Page {
        says: Mutex<Vec<&'static str>>,
        done: Mutex<Vec<String>>,
    }

    impl PlayerPage for Page {
        fn open(&self, url: String, cookie: String, _script: String) -> bool {
            self.done.lock().unwrap().push(format!("{url} {}", cookie.split(';').next().unwrap()));
            true
        }
        fn hear(&self) -> Option<String> {
            self.says.lock().unwrap().pop().map(str::to_string)
        }
        fn let_go(&self, _no_cookie: String) {
            self.done.lock().unwrap().push("closed".into());
        }
    }

    #[test]
    fn the_page_is_closed_once_it_said_enough() {
        let page = Page::default();
        *page.says.lock().unwrap() = vec![
            "never heard",
            r#"{"kind":"header","name":"client-token","value":"second"}"#,
            r#"{"kind":"token","token":"a-token-of-the-listener","anonymous":false}"#,
            "not json",
        ];
        assert!(matches!(renew(&page, "abc"), Ok(Renewed::Session(s)) if s.access_token.as_deref() == Some("a-token-of-the-listener")));
        assert_eq!(*page.done.lock().unwrap(), ["https://open.spotify.com/ sp_dc=abc", "closed"]);
        assert_eq!(page.says.lock().unwrap().len(), 1);
    }
}
