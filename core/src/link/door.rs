// the side that is called: a device showing a code for another one to type, and the invitation a computer draws as a qr code

use super::caller::Partner;
use super::http::{self, Request, Response};
use super::{auth, LINK_PORT, PAIR_PORT, PROTOCOL};
use serde_json::json;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

const MAX_WRONG_TRIES: u32 = 5;
// a computer with more networks than this lists the likeliest ones first
const MAX_ADDRESSES: usize = 4;
const INVITE: &str = "natki://pair?";

// the code on the screen
pub struct Code {
    text: String,
    wrong: u32,
}

pub enum Try {
    Right(String),
    // guessing is cut short: after a few wrong codes the screen has to show a new one
    Wrong { renewed: bool },
}

impl Code {
    pub fn new() -> Self {
        let [a, b, c, d, ..] = *uuid::Uuid::new_v4().as_bytes();
        Self { text: (u32::from_be_bytes([a, b, c, d]) % 900_000 + 100_000).to_string(), wrong: 0 }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn check(&mut self, request: &Request) -> Try {
        let body = request.json();
        let given = body.get("code").and_then(|v| v.as_str()).unwrap_or_default().trim();
        if http::equal_secret(given, &self.text) {
            return Try::Right(self.text.clone());
        }
        self.wrong += 1;
        let renewed = self.wrong >= MAX_WRONG_TRIES;
        if renewed {
            *self = Self::new();
        }
        Try::Wrong { renewed }
    }
}

impl Default for Code {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(all(test, feature = "desktop"))]
impl From<&str> for Code {
    fn from(text: &str) -> Self {
        Self { text: text.into(), wrong: 0 }
    }
}

// who is being called
#[derive(Clone, Debug)]
pub struct Me {
    pub id: String,
    pub name: String,
    pub kind: &'static str,
}

impl Me {
    pub fn hello(&self) -> Response {
        Response::json(&json!({ "id": self.id, "name": self.name, "kind": self.kind, "protocol": PROTOCOL }))
    }

    // the answer that lets the other side work out the same key
    pub fn welcome(&self, port: u16, public: &str) -> Response {
        Response::json(&json!({ "tvId": self.id, "tvName": self.name, "kind": self.kind, "port": port, "pub": public }))
    }
}

// whoever had the right code, with the key that is shared from here on and our public half for it
pub fn accept(request: &Request, code: &str, my_id: &str) -> Result<(Partner, String), Response> {
    let body = request.json();
    let text = |key: &str| body.get(key).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
    let id = text("phoneId").ok_or_else(|| Response::status(400, ""))?;
    // a device on the old protocol sends the key itself instead of a public half, so it has to update first
    let theirs = text("pub").ok_or_else(|| Response::status(426, "update natki on the other device"))?;
    let (private, public) = auth::new_key_pair().ok_or_else(|| Response::status(500, ""))?;
    let key = auth::shared_key(private, &theirs, code, &[&id, my_id]).ok_or_else(|| Response::status(400, ""))?;
    let port = body.get("port").and_then(|v| v.as_u64()).and_then(|p| u16::try_from(p).ok()).filter(|p| *p > 0).unwrap_or(LINK_PORT);
    let partner = Partner {
        id,
        name: text("phoneName").unwrap_or_else(|| "Phone".into()),
        kind: text("kind").unwrap_or_else(|| "phone".into()),
        host: request.remote_host(),
        port,
        key,
    };
    Ok((partner, public))
}

// everything a phone needs to pair without typing, kept short so the squares stay big
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invite {
    pub id: String,
    pub code: String,
    pub addresses: Vec<String>,
}

impl Invite {
    pub fn text(&self) -> String {
        let mut query = url::form_urlencoded::Serializer::for_suffix(String::from(INVITE), INVITE.len());
        query.append_pair("id", &self.id).append_pair("c", &self.code);
        for address in self.addresses.iter().take(MAX_ADDRESSES) {
            query.append_pair("a", address);
        }
        // a colon needs no escaping here, and three characters for it make a denser picture
        query.finish().replace("%3A", ":")
    }

    // nothing for any other code someone points the camera at
    pub fn read(text: &str) -> Option<Self> {
        let query = text.trim().strip_prefix(INVITE)?;
        let mut invite = Self { id: String::new(), code: String::new(), addresses: Vec::new() };
        for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
            match &*key {
                "id" => invite.id = value.into_owned(),
                "c" => invite.code = value.into_owned(),
                "a" if invite.addresses.len() < MAX_ADDRESSES => invite.addresses.push(value.into_owned()),
                _ => {}
            }
        }
        let is_whole = !invite.id.is_empty() && !invite.addresses.is_empty() && invite.code.len() == 6 && invite.code.bytes().all(|b| b.is_ascii_digit());
        is_whole.then_some(invite)
    }
}

pub enum News {
    Code(String),
    Paired(Partner),
}

// a phone that shows a code: it can be called for as long as the server is kept, and only to pair
pub struct Doorway {
    pub news: mpsc::UnboundedReceiver<News>,
    pub server: http::Server,
}

impl Doorway {
    pub async fn open(me: Me) -> std::io::Result<Self> {
        Self::open_at(PAIR_PORT, me).await
    }

    pub(super) async fn open_at(port: u16, me: Me) -> std::io::Result<Self> {
        let (tell, news) = mpsc::unbounded_channel();
        let code = Code::new();
        let _ = tell.send(News::Code(code.text().into()));
        // nothing once it was used
        let code = Arc::new(Mutex::new(Some(code)));
        let handler: http::Handler = Arc::new(move |request| {
            let answer = knocked(&me, &code, &tell, &request);
            Box::pin(async move { answer })
        });
        let server = http::Server::start(port, handler).await?;
        Ok(Self { news, server })
    }
}

fn knocked(me: &Me, code: &Mutex<Option<Code>>, tell: &mpsc::UnboundedSender<News>, request: &Request) -> Response {
    match (request.method.as_str(), request.path.as_str()) {
        (_, "/pair/hello") => me.hello(),
        ("POST", "/pair") => {
            let mut shown = code.lock().unwrap_or_else(|e| e.into_inner());
            let Some(now) = shown.as_mut() else { return Response::status(409, "not pairing") };
            let right = match now.check(request) {
                Try::Right(right) => right,
                Try::Wrong { renewed } => {
                    if renewed {
                        let _ = tell.send(News::Code(now.text().into()));
                    }
                    return Response::status(403, "wrong code");
                }
            };
            let (partner, public) = match accept(request, &right, &me.id) {
                Ok(both) => both,
                Err(refusal) => return refusal,
            };
            // two phones have nobody to call
            if partner.kind == me.kind {
                return Response::status(400, "");
            }
            *shown = None;
            let _ = tell.send(News::Paired(partner));
            me.welcome(PAIR_PORT, &public)
        }
        _ => Response::status(404, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::super::caller::{self, Trouble};
    use super::*;

    #[test]
    fn an_invitation_reads_back_and_nothing_else_does() {
        let invite = Invite { id: "pc-1".into(), code: "012345".into(), addresses: vec!["192.168.1.5:47802".into(), "10.0.0.2:5000".into()] };
        assert_eq!(invite.text(), "natki://pair?id=pc-1&c=012345&a=192.168.1.5:47802&a=10.0.0.2:5000");
        assert_eq!(Invite::read(&invite.text()), Some(invite));
        for other in ["", "https://example.com/?id=a&c=123456&a=b", "natki://pair?id=a&c=12345&a=b", "natki://pair?id=a&c=123456", "natki://pair?c=123456&a=b"] {
            assert_eq!(Invite::read(other), None, "{other}");
        }
    }

    async fn phone() -> (Doorway, String, caller::Door) {
        let mut doorway = Doorway::open_at(0, Me { id: "phone".into(), name: "Pocket".into(), kind: "phone" }).await.unwrap();
        let Some(News::Code(code)) = doorway.news.recv().await else { panic!("no code") };
        let door = caller::knock(&caller::client(), &format!("127.0.0.1:{}", doorway.server.port)).await.unwrap();
        (doorway, code, door)
    }

    #[tokio::test]
    async fn a_phone_takes_one_computer_and_both_get_the_same_key() {
        let (mut doorway, code, door) = phone().await;
        assert_eq!((door.id.as_str(), door.name.as_str(), door.kind.as_str()), ("phone", "Pocket", "phone"));
        let client = caller::client();
        let about = json!({ "phoneName": "Desk", "kind": "desktop", "port": 5001 });
        let mine = caller::pair(&client, &door, &code, "pc", about.clone()).await.unwrap();
        let Some(News::Paired(theirs)) = doorway.news.recv().await else { panic!("not paired") };
        assert_eq!(mine.key, theirs.key);
        assert_eq!((theirs.id.as_str(), theirs.name.as_str(), theirs.host.as_str(), theirs.port), ("pc", "Desk", "127.0.0.1", 5001));
        assert_eq!(caller::pair(&client, &door, &code, "other", about).await, Err(Trouble::NotPairing));
    }

    #[tokio::test]
    async fn guessing_gets_a_new_code_and_another_phone_gets_nowhere() {
        let (mut doorway, code, door) = phone().await;
        let client = caller::client();
        assert_eq!(caller::pair(&client, &door, &code, "other", json!({ "kind": "phone" })).await, Err(Trouble::Refused));
        for _ in 0..MAX_WRONG_TRIES {
            assert_eq!(caller::pair(&client, &door, "000000", "pc", json!({ "kind": "desktop" })).await, Err(Trouble::WrongCode));
        }
        let Some(News::Code(fresh)) = doorway.news.recv().await else { panic!("no new code") };
        assert_ne!(fresh, code);
        caller::pair(&client, &door, &fresh, "pc", json!({ "kind": "desktop" })).await.unwrap();
    }
}
