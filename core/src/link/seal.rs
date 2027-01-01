// what paired devices lock with the key they share, so nobody else on the wi-fi can read it or write one of their own

use ring::rand::{SecureRandom, SystemRandom};
use ring::{aead, hmac};

pub const NONCE: usize = 12;

// each use has its own label, so what was locked for one can't be passed off as another
fn lock(key: &str, label: &[u8]) -> Option<aead::LessSafeKey> {
    let lock = hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key.as_bytes()), label);
    Some(aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_256_GCM, lock.as_ref()).ok()?))
}

// about isn't secret, but it has to be the same on both sides for the lock to open
pub fn seal(key: &str, label: &[u8], about: &[u8], plain: &[u8]) -> Option<Vec<u8>> {
    let mut nonce = [0u8; NONCE];
    SystemRandom::new().fill(&mut nonce).ok()?;
    let mut body = plain.to_vec();
    lock(key, label)?.seal_in_place_append_tag(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::from(about), &mut body).ok()?;
    Some([nonce.as_slice(), &body].concat())
}

pub fn open(key: &str, label: &[u8], about: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
    let (nonce, body) = sealed.split_at_checked(NONCE)?;
    let mut body = body.to_vec();
    let plain = lock(key, label)?.open_in_place(aead::Nonce::try_assume_unique_for_key(nonce).ok()?, aead::Aad::from(about), &mut body).ok()?;
    Some(plain.to_vec())
}
