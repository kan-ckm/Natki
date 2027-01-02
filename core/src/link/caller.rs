// the side that calls: pairing with the device that shows a code, and a phone keeping in step with its computer

use crate::integrations::shared::AccountsTold;
use super::auth;
use super::sync::{self, CoversAsk, CoversReply, SyncAsk, SyncReply};
use super::{base_url, PAIR_PORT, PROTOCOL};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};
use std::time::Duration;

pub use reqwest::Client;

// how long someone looks at a screen for an answer on their own wi-fi
const KNOCK: Duration = Duration::from_secs(4);
// a first sync packs up a whole library on a slow computer
const SYNC: Duration = Duration::from_secs(90);

// a device with its pairing screen open
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Door {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub host: String,
    pub port: u16,
}

// a device this one is paired with, as far as calling it goes
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Partner {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub host: String,
    pub port: u16,
    pub key: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    // nobody answered, or not as natki does
    Away,
    BadAddress,
    WrongCode,
    // its pairing screen was closed
    NotPairing,
    Full,
    TooOld,
    // it says it doesn't know this device, which anyone at its address could say, so nothing here is thrown away for it
    NotPaired,
    // syncing with this device is switched off there
    Off,
    Refused,
}

// for the wi-fi only: a proxy set for the internet doesn't lead to a computer in the same room
pub fn client() -> Client {
    Client::builder().no_proxy().connect_timeout(KNOCK).build().unwrap_or_default()
}

// 192.168.1.5, with the port when it isn't the usual one
pub fn split_address(address: &str) -> Result<(String, u16), Trouble> {
    let address = address.trim().trim_start_matches("http://").trim_end_matches('/');
    let (host, port) = match address.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => (host, port.parse().map_err(|_| Trouble::BadAddress)?),
        _ => (address, PAIR_PORT),
    };
    if host.is_empty() || host.contains(['/', ' ', '@']) {
        return Err(Trouble::BadAddress);
    }
    Ok((host.to_string(), port))
}

pub async fn knock(client: &Client, address: &str) -> Result<Door, Trouble> {
    let (host, port) = split_address(address)?;
    let answer = client.get(format!("{}/pair/hello", base_url(&host, port))).timeout(KNOCK).send().await.map_err(|_| Trouble::Away)?;
    let hello: Value = answer.json().await.map_err(|_| Trouble::Away)?;
    let text = |key: &str| hello.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
    Ok(Door {
        id: text("id").ok_or(Trouble::Away)?,
        name: text("name").unwrap_or_else(|| "Device".into()),
        kind: text("kind").unwrap_or_else(|| "phone".into()),
        host,
        port,
    })
}

// me is what the other device gets to know about this one, and the code and this side's public half go in with it
pub async fn pair(client: &Client, door: &Door, code: &str, my_id: &str, me: Value) -> Result<Partner, Trouble> {
    let (private, public) = auth::new_key_pair().ok_or(Trouble::Refused)?;
    let mut body = me;
    body["code"] = json!(code.trim());
    body["phoneId"] = json!(my_id);
    body["pub"] = json!(public);
    body["protocol"] = json!(PROTOCOL);
    let answer = client.post(format!("{}/pair", base_url(&door.host, door.port))).json(&body).send().await.map_err(|_| Trouble::Away)?;
    let status = answer.status().as_u16();
    let text = answer.text().await.unwrap_or_default();
    match status {
        200 => {}
        403 => return Err(Trouble::WrongCode),
        426 => return Err(Trouble::TooOld),
        409 if text == "full" => return Err(Trouble::Full),
        409 => return Err(Trouble::NotPairing),
        _ => return Err(Trouble::Refused),
    }
    let reply: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let text = |key: &str, other: &str| reply.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(other).to_string();
    let id = text("tvId", &door.id);
    // a device on the old protocol sends no public half back
    let theirs = reply.get("pub").and_then(Value::as_str).filter(|s| !s.is_empty()).ok_or(Trouble::TooOld)?;
    let key = auth::shared_key(private, theirs, code, &[my_id, &id]).ok_or(Trouble::Refused)?;
    let port = reply.get("port").and_then(Value::as_u64).and_then(|p| u16::try_from(p).ok()).filter(|p| *p > 0).unwrap_or(super::LINK_PORT);
    Ok(Partner { id, name: text("tvName", &door.name), kind: text("kind", &door.kind), host: door.host.clone(), port, key })
}

// whether the partner is where it's thought to be, with its name as it is now
pub async fn hello(client: &Client, partner: &Partner, my_id: &str) -> Result<String, Trouble> {
    let answer = call(client, partner, my_id, "/hello?kind=phone", None, KNOCK).await?;
    let hello: Value = answer.json().await.map_err(|_| Trouble::Away)?;
    Ok(hello.get("name").and_then(Value::as_str).unwrap_or(&partner.name).to_string())
}

pub async fn sync(client: &Client, partner: &Partner, my_id: &str, ask: &SyncAsk) -> Result<SyncReply, Trouble> {
    sealed(client, partner, my_id, sync::PATH, ask).await
}

// pictures for the playlists the two share
pub async fn covers(client: &Client, partner: &Partner, my_id: &str, ask: &CoversAsk) -> Result<CoversReply, Trouble> {
    sealed(client, partner, my_id, sync::COVERS_PATH, ask).await
}

// what is known about accounts at other services, both ways
pub async fn accounts(client: &Client, partner: &Partner, my_id: &str, told: &AccountsTold) -> Result<AccountsTold, Trouble> {
    sealed(client, partner, my_id, sync::ACCOUNTS_PATH, told).await
}

async fn sealed<T: DeserializeOwned>(client: &Client, partner: &Partner, my_id: &str, path: &str, ask: &impl Serialize) -> Result<T, Trouble> {
    let body = sync::lock_ask(&partner.key, ask).ok_or(Trouble::Refused)?;
    let answer = call(client, partner, my_id, path, Some(body.clone()), SYNC).await?;
    let sealed = answer.bytes().await.map_err(|_| Trouble::Away)?;
    // someone else at the partner's address can't write an answer that opens
    sync::open_reply(&partner.key, &body, &sealed).ok_or(Trouble::Away)
}

// the computer takes back what the first sync brought it
pub async fn undo(client: &Client, partner: &Partner, my_id: &str) -> Result<(), Trouble> {
    call(client, partner, my_id, sync::UNDO_PATH, Some(Vec::new()), SYNC).await.map(|_| ())
}

pub async fn unlink(client: &Client, partner: &Partner, my_id: &str) -> Result<(), Trouble> {
    call(client, partner, my_id, "/unlink", Some(Vec::new()), KNOCK).await.map(|_| ())
}

// one signed call, and a clock that turns out to be off is put right and asked once more
async fn call(client: &Client, partner: &Partner, my_id: &str, path: &str, body: Option<Vec<u8>>, patience: Duration) -> Result<reqwest::Response, Trouble> {
    let url = format!("{}{}", base_url(&partner.host, partner.port), path);
    let mut skew = 0;
    for last in [false, true] {
        let method = if body.is_some() { "POST" } else { "GET" };
        let header = auth::header(my_id, &partner.key, method, &url, body.as_deref().unwrap_or_default(), skew);
        let request = match &body {
            Some(bytes) => client.post(&url).header("Content-Type", "application/octet-stream").body(bytes.clone()),
            None => client.get(&url),
        };
        let answer = request.header(auth::HEADER, header).timeout(patience).send().await.map_err(|_| Trouble::Away)?;
        let said = |name: &str| answer.headers().get(name).and_then(|v| v.to_str().ok());
        match answer.status().as_u16() {
            200..=299 => return Ok(answer),
            401 if said(auth::REFUSED_BY) != Some(partner.id.as_str()) => return Err(Trouble::Away),
            401 => match said(auth::REFUSED_FOR) {
                Some("unknown") => return Err(Trouble::NotPaired),
                Some("clock") if !last => {
                    let there: i64 = said(auth::REFUSED_AT).and_then(|t| t.parse().ok()).ok_or(Trouble::Refused)?;
                    skew = there - chrono::Utc::now().timestamp_millis();
                }
                _ => return Err(Trouble::Refused),
            },
            403 => return Err(Trouble::Off),
            404 | 426 => return Err(Trouble::TooOld),
            _ => return Err(Trouble::Refused),
        }
    }
    Err(Trouble::Refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_as_people_type_them() {
        assert_eq!(split_address(" 192.168.1.5 "), Ok(("192.168.1.5".into(), PAIR_PORT)));
        assert_eq!(split_address("http://192.168.1.5:5000/"), Ok(("192.168.1.5".into(), 5000)));
        for bad in ["", "192.168.1.5:port", "a/b", "me@host"] {
            assert_eq!(split_address(bad), Err(Trouble::BadAddress), "{bad}");
        }
    }
}
