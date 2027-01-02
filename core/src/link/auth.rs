// how paired devices prove a call is theirs: HMAC-SHA256 with timestamp and nonce so a copied call is rejected, and ECDH P-256 pairing never sends the key

use super::http::{equal_secret, percent_decode_path, Request};
use base64::Engine;
use ring::agreement::{self, EphemeralPrivateKey, UnparsedPublicKey, ECDH_P256};
use ring::rand::{SecureRandom, SystemRandom};
use ring::{digest, hmac};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

pub const HEADER: &str = "x-natki-auth";
// a turned away call says who turned it away, why, and the time there, so the caller only unpairs when its own partner says it doesn't know it
pub const REFUSED_BY: &str = "x-natki-id";
pub const REFUSED_FOR: &str = "x-natki-reason";
pub const REFUSED_AT: &str = "x-natki-time";
// legacy protocol-1 header that carried the key directly, checked so an outdated device is told to update instead of being unpaired
pub const OLD_KEY_HEADER: &str = "x-natki-key";
const SCHEME: &str = "v2";
// a phone's clock and this computer's can drift a little, and past this the call is turned away
const WINDOW_MS: i64 = 10 * 60_000;
// a song or cover link a player opens stays good this long, longer than any song takes
pub const LINK_GOOD_FOR_MS: i64 = 12 * 60 * 60_000;
const LINK_FIELDS: [&str; 3] = ["d", "e", "s"];
const SEEN_KEPT: usize = 2048;
// the der head java puts in front of a p-256 point when it writes a public key out
const SPKI_P256_HEAD: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

fn random_hex(len: usize) -> String {
    let mut bytes = vec![0u8; len];
    let _ = SystemRandom::new().fill(&mut bytes);
    hex(&bytes)
}

// the call written out the one way both sides agree on, so what's signed is what's checked
fn canonical(method: &str, path: &str, query: &HashMap<String, String>, time: i64, nonce: &str, body: &[u8]) -> String {
    let fields: BTreeMap<&str, &str> = query.iter().filter(|(k, _)| !LINK_FIELDS.contains(&k.as_str())).map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let fields = fields.iter().map(|(k, v)| format!("{}={}", k, v)).collect::<Vec<_>>().join("&");
    let body_hash = hex(digest::digest(&digest::SHA256, body).as_ref());
    [method.to_ascii_uppercase(), path.to_string(), fields, time.to_string(), nonce.to_string(), body_hash].join("\n")
}

fn sign(key: &str, text: &str) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, key.as_bytes());
    hex(hmac::sign(&key, text.as_bytes()).as_ref())
}

// the header for one call to a paired device, made fresh each time from the url and body it's about to send
// skew is how far the other side's clock runs ahead of this one's, learned when it turned a call away for the time
pub fn header(me: &str, key: &str, method: &str, url: &str, body: &[u8], skew_ms: i64) -> String {
    let parsed = url::Url::parse(url).ok();
    let path = parsed.as_ref().map(|u| percent_decode_path(u.path())).unwrap_or_default();
    let query: HashMap<String, String> = parsed.map(|u| u.query_pairs().into_owned().collect()).unwrap_or_default();
    let time = now_ms() + skew_ms;
    let nonce = random_hex(12);
    let mac = sign(key, &canonical(method, &path, &query, time, &nonce, body));
    format!("{} {} {} {} {}", SCHEME, me, time, nonce, mac)
}

// the query for a link a player opens with no header of ours, only the path is signed so a range or a head request is fine
pub fn signed_query(id: &str, key: &str, path: &str, expires_at: i64) -> String {
    let mac = sign(key, &canonical("GET", path, &HashMap::new(), expires_at, "", &[]));
    let id: String = url::form_urlencoded::byte_serialize(id.as_bytes()).collect();
    format!("d={}&e={}&s={}", id, expires_at, mac)
}

// why a call was turned away, and only unknown means the caller isn't paired here any more
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Unsigned,
    Clock,
    Unknown,
    Signature,
    Replay,
}

impl Refusal {
    pub fn word(self) -> &'static str {
        match self {
            Refusal::Unsigned => "unsigned",
            Refusal::Clock => "clock",
            Refusal::Unknown => "unknown",
            Refusal::Signature => "signature",
            Refusal::Replay => "replay",
        }
    }
}

// one per server, remembering the nonces it has seen so a copied call can't run twice
#[derive(Default)]
pub struct Verifier {
    seen: HashSet<String>,
    order: VecDeque<String>,
}

impl Verifier {
    // the sender's id when the call checks out against the key key_of gives for that id, and why not otherwise
    pub fn verify(&mut self, request: &Request, key_of: impl Fn(&str) -> Option<String>) -> Result<String, Refusal> {
        if request.query.contains_key("s") {
            return verify_link(request, key_of);
        }
        let header = request.header(HEADER).ok_or(Refusal::Unsigned)?;
        let parts: Vec<&str> = header.split(' ').collect();
        if parts.len() != 5 || parts[0] != SCHEME {
            return Err(Refusal::Unsigned);
        }
        let (id, nonce) = (parts[1], parts[3]);
        let key = known_key(key_of(id))?;
        let time: i64 = parts[2].parse().map_err(|_| Refusal::Unsigned)?;
        if (now_ms() - time).abs() > WINDOW_MS {
            return Err(Refusal::Clock);
        }
        let expected = sign(&key, &canonical(&request.method, &request.path, &request.query, time, nonce, &request.body));
        if !equal_secret(&expected, parts[4]) {
            return Err(Refusal::Signature);
        }
        // the same call twice is a copy, the first one already ran
        let seen = format!("{}:{}", id, nonce);
        if !self.seen.insert(seen.clone()) {
            return Err(Refusal::Replay);
        }
        self.order.push_back(seen);
        if self.order.len() > SEEN_KEPT {
            if let Some(old) = self.order.pop_front() {
                self.seen.remove(&old);
            }
        }
        Ok(id.to_string())
    }
}

// a key that couldn't be opened this time is empty, and anyone could sign with that. not unknown either, or the caller would unpair
fn known_key(key: Option<String>) -> Result<String, Refusal> {
    key.ok_or(Refusal::Unknown).and_then(|key| if key.is_empty() { Err(Refusal::Signature) } else { Ok(key) })
}

fn verify_link(request: &Request, key_of: impl Fn(&str) -> Option<String>) -> Result<String, Refusal> {
    let id = request.query.get("d").ok_or(Refusal::Unsigned)?;
    let expires_at: i64 = request.query.get("e").and_then(|e| e.parse().ok()).ok_or(Refusal::Unsigned)?;
    let key = known_key(key_of(id))?;
    if expires_at < now_ms() {
        return Err(Refusal::Clock);
    }
    let expected = sign(&key, &canonical("GET", &request.path, &HashMap::new(), expires_at, "", &[]));
    let given = request.query.get("s").ok_or(Refusal::Unsigned)?;
    if equal_secret(&expected, given) {
        Ok(id.clone())
    } else {
        Err(Refusal::Signature)
    }
}

// pairing, each side makes a key pair and sends only its public half, written the way java writes one
pub fn new_key_pair() -> Option<(EphemeralPrivateKey, String)> {
    let private = EphemeralPrivateKey::generate(&ECDH_P256, &SystemRandom::new()).ok()?;
    let point = private.compute_public_key().ok()?;
    let mut spki = SPKI_P256_HEAD.to_vec();
    spki.extend_from_slice(point.as_ref());
    Some((private, base64::engine::general_purpose::STANDARD.encode(spki)))
}

// both sides end up with the same key from the two halves and the code on the screen, and someone who only listened in has neither private half
pub fn shared_key(private: EphemeralPrivateKey, other_public: &str, code: &str, ids: &[&str]) -> Option<String> {
    let der = base64::engine::general_purpose::STANDARD.decode(other_public.trim()).ok()?;
    // the point is the last 65 bytes of java's der, or the whole thing when it came bare
    let point = der.get(der.len().checked_sub(65)?..)?;
    if point[0] != 0x04 {
        return None;
    }
    let mut ids: Vec<&str> = ids.to_vec();
    ids.sort();
    let code = code.trim().to_string();
    agreement::agree_ephemeral(private, &UnparsedPublicKey::new(&ECDH_P256, point), |secret| {
        let mut ctx = digest::Context::new(&digest::SHA256);
        ctx.update(b"natki-link-v2");
        ctx.update(secret);
        ctx.update(code.as_bytes());
        for id in &ids {
            ctx.update(id.as_bytes());
        }
        hex(ctx.finish().as_ref())
    })
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(method: &str, path: &str, query: &[(&str, &str)], headers: &[(&str, &str)], body: &[u8]) -> Request {
        Request {
            method: method.into(),
            path: path.into(),
            query: query.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            headers: headers.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            body: body.to_vec(),
            remote: "127.0.0.1".parse().unwrap(),
        }
    }

    #[test]
    fn signed_calls_check_out_once() {
        let auth = header("phone", "secret", "POST", "http://10.0.0.2:47801/control?b=2&a=1", b"{}", 0);
        let req = request("POST", "/control", &[("a", "1"), ("b", "2")], &[(HEADER, &auth)], b"{}");
        let mut verifier = Verifier::default();
        assert_eq!(verifier.verify(&req, |id| (id == "phone").then(|| "secret".to_string())), Ok("phone".into()));
        assert_eq!(verifier.verify(&req, |_| Some("secret".into())), Err(Refusal::Replay));
        let tampered = request("POST", "/control", &[("a", "1"), ("b", "2")], &[(HEADER, &auth)], b"{\"x\":1}");
        assert_eq!(Verifier::default().verify(&tampered, |_| Some("secret".into())), Err(Refusal::Signature));
    }

    #[test]
    fn refusals_say_why() {
        let auth = header("phone", "secret", "GET", "http://10.0.0.2:47801/hello", b"", 0);
        let req = request("GET", "/hello", &[], &[(HEADER, &auth)], b"");
        assert_eq!(Verifier::default().verify(&req, |_| None), Err(Refusal::Unknown));
        let late = header("phone", "secret", "GET", "http://10.0.0.2:47801/hello", b"", -20 * 60_000);
        let req = request("GET", "/hello", &[], &[(HEADER, &late)], b"");
        assert_eq!(Verifier::default().verify(&req, |_| Some("secret".into())), Err(Refusal::Clock));
        let bare = request("GET", "/hello", &[], &[], b"");
        assert_eq!(Verifier::default().verify(&bare, |_| Some("secret".into())), Err(Refusal::Unsigned));
    }

    #[test]
    fn nobody_gets_in_with_an_empty_key() {
        let auth = header("phone", "", "GET", "http://10.0.0.2:47801/hello", b"", 0);
        let req = request("GET", "/hello", &[], &[(HEADER, &auth)], b"");
        assert_eq!(Verifier::default().verify(&req, |_| Some(String::new())), Err(Refusal::Signature));
        let query = signed_query("phone", "", "/art/pc1", now_ms() + 60_000);
        let pairs: Vec<(String, String)> = url::form_urlencoded::parse(query.as_bytes()).into_owned().collect();
        let pairs: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let req = request("GET", "/art/pc1", &pairs, &[], b"");
        assert_eq!(Verifier::default().verify(&req, |_| Some(String::new())), Err(Refusal::Signature));
    }

    #[test]
    fn signed_links_check_out() {
        let query = signed_query("phone", "secret", "/art/pc1", now_ms() + 60_000);
        let pairs: Vec<(String, String)> = url::form_urlencoded::parse(query.as_bytes()).into_owned().collect();
        let pairs: Vec<(&str, &str)> = pairs.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let req = request("GET", "/art/pc1", &pairs, &[], b"");
        assert_eq!(Verifier::default().verify(&req, |_| Some("secret".into())), Ok("phone".into()));
        let other = request("GET", "/art/pc2", &pairs, &[], b"");
        assert_eq!(Verifier::default().verify(&other, |_| Some("secret".into())), Err(Refusal::Signature));
    }

    #[test]
    fn both_sides_work_out_the_same_key() {
        let (a, a_pub) = new_key_pair().unwrap();
        let (b, b_pub) = new_key_pair().unwrap();
        let one = shared_key(a, &b_pub, "123456", &["x", "y"]).unwrap();
        let two = shared_key(b, &a_pub, " 123456 ", &["y", "x"]).unwrap();
        assert_eq!(one, two);
        assert_eq!(one.len(), 64);
    }
}
