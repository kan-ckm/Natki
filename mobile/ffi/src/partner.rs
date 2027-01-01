// natki link from the phone's side. it knocks where a pairing code is shown, keeps the key it gets, and asks the computer
// whether it is still there. only while the phone shows a code itself can it be called, and only to pair

use crate::{cancellable, to_the_end, CoreError};
use natki_core::link::caller::{self, Door, Partner, Trouble};
use natki_core::link::door::{Doorway, Invite, Me, News};
use natki_core::link::http::Server;
use serde_json::json;
use std::sync::{Arc, Mutex as Lock};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::Mutex;

// a computer with its pairing page open
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LinkDoor {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub host: String,
    pub port: u16,
}

// has no Debug, the key must not end up in a log
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct LinkPartner {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub host: String,
    pub port: u16,
    pub key: String,
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum LinkError {
    #[error("nobody answered")]
    Away,
    #[error("not an address")]
    BadAddress,
    #[error("wrong code")]
    WrongCode,
    #[error("its pairing page is closed")]
    NotPairing,
    #[error("it has all the devices it takes")]
    Full,
    #[error("it runs an older natki")]
    TooOld,
    #[error("it doesn't know this phone")]
    NotPaired,
    #[error("sharing with this phone is off there")]
    Off,
    #[error("refused")]
    Refused,
}

impl From<Trouble> for LinkError {
    fn from(trouble: Trouble) -> Self {
        match trouble {
            Trouble::Away => Self::Away,
            Trouble::BadAddress => Self::BadAddress,
            Trouble::WrongCode => Self::WrongCode,
            Trouble::NotPairing => Self::NotPairing,
            Trouble::Full => Self::Full,
            Trouble::TooOld => Self::TooOld,
            Trouble::NotPaired => Self::NotPaired,
            Trouble::Off => Self::Off,
            Trouble::Refused => Self::Refused,
        }
    }
}

// the call itself broke down
impl From<CoreError> for LinkError {
    fn from(_: CoreError) -> Self {
        Self::Refused
    }
}

impl From<Door> for LinkDoor {
    fn from(d: Door) -> Self {
        Self { id: d.id, name: d.name, kind: d.kind, host: d.host, port: d.port }
    }
}

impl From<LinkDoor> for Door {
    fn from(d: LinkDoor) -> Self {
        Self { id: d.id, name: d.name, kind: d.kind, host: d.host, port: d.port }
    }
}

impl From<Partner> for LinkPartner {
    fn from(p: Partner) -> Self {
        Self { id: p.id, name: p.name, kind: p.kind, host: p.host, port: p.port, key: p.key }
    }
}

impl From<LinkPartner> for Partner {
    fn from(p: LinkPartner) -> Self {
        Self { id: p.id, name: p.name, kind: p.kind, host: p.host, port: p.port, key: p.key }
    }
}

// what a computer's qr code says. has no Debug, the code is in it
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct LinkInvite {
    pub id: String,
    pub code: String,
    pub addresses: Vec<String>,
}

// nothing for a qr code that is about something else
#[uniffi::export]
pub fn read_link_invite(text: String) -> Option<LinkInvite> {
    Invite::read(&text).map(|i| LinkInvite { id: i.id, code: i.code, addresses: i.addresses })
}

#[derive(Clone, PartialEq, Eq, uniffi::Enum)]
pub enum LinkNews {
    Code { code: String },
    Paired { partner: LinkPartner },
}

// takes a computer's call until it is shut
#[derive(uniffi::Object)]
pub struct LinkDoorway {
    port: u16,
    news: Mutex<UnboundedReceiver<News>>,
    server: Lock<Option<Server>>,
}

#[uniffi::export]
impl LinkDoorway {
    pub fn port(&self) -> u16 {
        self.port
    }

    // the code to show, each new one, and at last the computer. nothing more once it's closed
    pub async fn next(&self) -> Option<LinkNews> {
        self.news.lock().await.recv().await.map(|news| match news {
            News::Code(code) => LinkNews::Code { code },
            News::Paired(partner) => LinkNews::Paired { partner: partner.into() },
        })
    }

    // not close, which kotlin already has on every object from here
    pub fn shut(&self) {
        self.server.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

#[derive(uniffi::Object)]
pub struct LinkCaller {
    client: caller::Client,
    me: String,
}

impl LinkCaller {
    pub(crate) fn who(&self) -> (caller::Client, String) {
        (self.client.clone(), self.me.clone())
    }
}

#[uniffi::export]
impl LinkCaller {
    // me is this phone's id, which the key is tied to
    #[uniffi::constructor]
    pub fn new(me: String) -> Arc<Self> {
        Arc::new(Self { client: caller::client(), me })
    }

    pub async fn knock(&self, address: String) -> Result<LinkDoor, LinkError> {
        let client = self.client.clone();
        Ok(cancellable(async move { caller::knock(&client, &address).await }).await??.into())
    }

    // goes on when nobody waits any more, or the computer would keep a phone that never got its key
    pub async fn pair(&self, door: LinkDoor, code: String, phone_name: String) -> Result<LinkPartner, LinkError> {
        let (client, me) = self.who();
        let about = json!({ "phoneName": phone_name, "kind": "phone" });
        Ok(to_the_end(async move { caller::pair(&client, &door.into(), &code, &me, about).await }).await??.into())
    }

    // this phone shows a code instead, and the computer calls
    pub async fn open_door(&self, phone_name: String) -> Result<Arc<LinkDoorway>, LinkError> {
        let me = Me { id: self.me.clone(), name: phone_name, kind: "phone" };
        let Doorway { news, server } = cancellable(Doorway::open(me)).await?.map_err(|_| LinkError::Refused)?;
        Ok(Arc::new(LinkDoorway { port: server.port, news: Mutex::new(news), server: Lock::new(Some(server)) }))
    }

    // the computer's name as it is now
    pub async fn hello(&self, partner: LinkPartner) -> Result<String, LinkError> {
        let (client, me) = self.who();
        Ok(cancellable(async move { caller::hello(&client, &partner.into(), &me).await }).await??)
    }

    pub async fn unlink(&self, partner: LinkPartner) -> Result<(), LinkError> {
        let (client, me) = self.who();
        Ok(to_the_end(async move { caller::unlink(&client, &partner.into(), &me).await }).await??)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn trouble_reaches_the_app_as_what_it_is() {
        let caller = LinkCaller::new("phone".into());
        assert!(matches!(caller.knock("me@home".into()).await, Err(LinkError::BadAddress)));
        // nothing listens on port 1
        assert!(matches!(caller.knock("127.0.0.1:1".into()).await, Err(LinkError::Away)));
        let partner = LinkPartner { id: "pc".into(), name: "PC".into(), kind: "desktop".into(), host: "127.0.0.1".into(), port: 1, key: "00".into() };
        assert!(matches!(caller.hello(partner.clone()).await, Err(LinkError::Away)));
        assert!(matches!(caller.unlink(partner).await, Err(LinkError::Away)));
    }

    #[tokio::test]
    async fn a_door_shows_a_code_and_closes() {
        let caller = LinkCaller::new("phone".into());
        let door = caller.open_door("Pocket".into()).await.ok().unwrap();
        let Some(LinkNews::Code { code }) = door.next().await else { panic!("no code") };
        assert_eq!(code.len(), 6);
        let address = format!("127.0.0.1:{}", door.port());
        assert_eq!(caller.knock(address.clone()).await.unwrap().name, "Pocket");
        door.shut();
        assert!(door.next().await.is_none());
        assert!(matches!(caller.knock(address).await, Err(LinkError::Away)));
    }
}
