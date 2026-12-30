// the one key that seals the sign-ins on disk (core's secrets.rs), kept by the system: the keyring on linux, credential manager on windows

use natki_core::secrets::{Key, KEY_LEN};
use std::time::Duration;

// a keyring that's open answers at once, and one that's locked has to wait for a password
const QUIET_WAIT: Duration = Duration::from_secs(4);
const ASKING_WAIT: Duration = Duration::from_secs(60);

// on a thread of its own, the backend that needs the key already runs inside tokio
pub(crate) fn key(may_ask: bool) -> Option<Key> {
    let (tx, rx) = std::sync::mpsc::channel();
    let started = std::thread::Builder::new().name("natki-keyring".into()).spawn(move || {
        let _ = tx.send(system::key(may_ask));
    });
    let answer = match started {
        Ok(_) => rx.recv_timeout(if may_ask { ASKING_WAIT } else { QUIET_WAIT }).unwrap_or_else(|_| Err("it didn't answer".into())),
        Err(e) => Err(e.to_string()),
    };
    match answer {
        Ok(key) => {
            crate::diag::log("sign-ins are sealed with the system keyring");
            Some(key)
        }
        Err(why) => {
            crate::diag::log(&format!("no system keyring, sign-ins stay in files only this user can read: {why}"));
            None
        }
    }
}

#[cfg(any(target_os = "linux", windows))]
fn new_key() -> Result<Key, String> {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut key = [0u8; KEY_LEN];
    SystemRandom::new().fill(&mut key).map_err(|_| "no random numbers".to_string())?;
    Ok(key)
}

#[cfg(target_os = "linux")]
mod system {
    use super::{new_key, Key};
    use base64::{engine::general_purpose::STANDARD, Engine};
    use futures_util::StreamExt;
    use std::collections::HashMap;
    use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};
    use zbus::{Connection, Proxy};

    const BUS: &str = "org.freedesktop.secrets";
    const ROOT: &str = "/org/freedesktop/secrets";
    const SERVICE: &str = "org.freedesktop.Secret.Service";
    const COLLECTION: &str = "org.freedesktop.Secret.Collection";
    const ITEM: &str = "org.freedesktop.Secret.Item";
    const PROMPT: &str = "org.freedesktop.Secret.Prompt";
    // the path the secret service gives where there's nothing to point at
    const NOTHING: &str = "/";

    // session, parameters, value, content type
    type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

    pub(super) fn key(may_ask: bool) -> Result<Key, String> {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
        runtime.block_on(find_or_make(may_ask)).map_err(|e| e.to_string())
    }

    fn lookup() -> HashMap<&'static str, &'static str> {
        HashMap::from([("app", "natki"), ("holds", "sign-in key")])
    }

    fn failed(why: &str) -> zbus::Error {
        zbus::Error::Failure(why.into())
    }

    async fn find_or_make(may_ask: bool) -> zbus::Result<Key> {
        let bus = Connection::session().await?;
        let service = Proxy::new(&bus, BUS, ROOT, SERVICE).await?;
        let (_, session): (OwnedValue, OwnedObjectPath) = service.call("OpenSession", &("plain", Value::from(""))).await?;

        if let Some(key) = find(&bus, &service, &session, may_ask).await? {
            return Ok(key);
        }
        let collection: OwnedObjectPath = service.call("ReadAlias", &("default",)).await?;
        if collection.as_str() == NOTHING {
            return Err(failed("it has no default collection"));
        }
        unlock(&bus, &service, &collection, may_ask).await?;
        let key = new_key().map_err(|e| failed(&e))?;
        let secret: Secret = (session.clone(), Vec::new(), STANDARD.encode(key).into_bytes(), "text/plain".into());
        let properties = HashMap::from([
            ("org.freedesktop.Secret.Item.Label", Value::from("Natki sign-in key")),
            ("org.freedesktop.Secret.Item.Attributes", Value::from(lookup())),
        ]);
        let collection = Proxy::new(&bus, BUS, collection, COLLECTION).await?;
        let (_, prompt): (OwnedObjectPath, OwnedObjectPath) = collection.call("CreateItem", &(properties, secret, true)).await?;
        answer(&bus, &prompt, may_ask).await?;
        // only a key that can be read back is worth sealing anything with
        find(&bus, &service, &session, may_ask).await?.filter(|kept| *kept == key).ok_or_else(|| failed("it didn't keep the key"))
    }

    async fn find(bus: &Connection, service: &Proxy<'_>, session: &OwnedObjectPath, may_ask: bool) -> zbus::Result<Option<Key>> {
        let (open, locked): (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) = service.call("SearchItems", &(lookup(),)).await?;
        let item = match (open.first(), locked.first()) {
            (Some(item), _) => item,
            (None, Some(item)) => {
                unlock(bus, service, item, may_ask).await?;
                item
            }
            (None, None) => return Ok(None),
        };
        let item = Proxy::new(bus, BUS, item.clone(), ITEM).await?;
        let (_, _, value, _): Secret = item.call("GetSecret", &(session,)).await?;
        let key = STANDARD.decode(value).ok().and_then(|raw| Key::try_from(raw).ok());
        key.map(Some).ok_or_else(|| failed("the key in it is damaged"))
    }

    async fn unlock(bus: &Connection, service: &Proxy<'_>, what: &OwnedObjectPath, may_ask: bool) -> zbus::Result<()> {
        let (_, prompt): (Vec<OwnedObjectPath>, OwnedObjectPath) = service.call("Unlock", &(vec![ObjectPath::from(what.clone())],)).await?;
        answer(bus, &prompt, may_ask).await
    }

    // shows the keyring's own window when it wants one, and waits for it to close
    async fn answer(bus: &Connection, prompt: &OwnedObjectPath, may_ask: bool) -> zbus::Result<()> {
        if prompt.as_str() == NOTHING {
            return Ok(());
        }
        if !may_ask {
            return Err(failed("it's locked"));
        }
        let prompt = Proxy::new(bus, BUS, prompt.clone(), PROMPT).await?;
        let mut completed = prompt.receive_signal("Completed").await?;
        prompt.call::<_, _, ()>("Prompt", &("",)).await?;
        let done = completed.next().await.ok_or_else(|| failed("it closed"))?;
        let (dismissed, _): (bool, OwnedValue) = done.body().deserialize()?;
        if dismissed { Err(failed("it wasn't unlocked")) } else { Ok(()) }
    }
}

#[cfg(windows)]
mod system {
    use super::{new_key, Key};
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND};
    use windows_sys::Win32::Security::Credentials::{CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC};

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    // credential manager opens with the windows account, so it never has anything to ask
    pub(super) fn key(_may_ask: bool) -> Result<Key, String> {
        if let Some(key) = find()? {
            return Ok(key);
        }
        let key = new_key()?;
        write(&key)?;
        find()?.filter(|kept| *kept == key).ok_or_else(|| "it didn't keep the key".into())
    }

    fn find() -> Result<Option<Key>, String> {
        let target = wide("Natki sign-in key");
        let mut found: *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: target ends in a zero and found is only read when the call says it filled it in
        if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) } == 0 {
            // SAFETY: only reads this thread's last error
            return match unsafe { GetLastError() } {
                ERROR_NOT_FOUND => Ok(None),
                code => Err(format!("reading failed with {code}")),
            };
        }
        // SAFETY: windows gave back one credential with a blob of the size it says, freed once after it's copied
        let raw = unsafe {
            let raw = std::slice::from_raw_parts((*found).CredentialBlob, (*found).CredentialBlobSize as usize).to_vec();
            CredFree(found.cast());
            raw
        };
        Key::try_from(raw).map(Some).map_err(|_| "the key in it is damaged".into())
    }

    fn write(key: &Key) -> Result<(), String> {
        let (mut target, mut user, mut blob) = (wide("Natki sign-in key"), wide("Natki"), *key);
        // SAFETY: every field of the struct may be zero
        let mut credential: CREDENTIALW = unsafe { std::mem::zeroed() };
        credential.Type = CRED_TYPE_GENERIC;
        credential.TargetName = target.as_mut_ptr();
        credential.UserName = user.as_mut_ptr();
        credential.CredentialBlobSize = blob.len() as u32;
        credential.CredentialBlob = blob.as_mut_ptr();
        credential.Persist = CRED_PERSIST_LOCAL_MACHINE;
        // SAFETY: the pointers in it outlive the call, which copies what they point at
        if unsafe { CredWriteW(&credential, 0) } == 0 {
            // SAFETY: only reads this thread's last error
            return Err(format!("writing failed with {}", unsafe { GetLastError() }));
        }
        Ok(())
    }
}

#[cfg(not(any(target_os = "linux", windows)))]
mod system {
    use super::Key;

    pub(super) fn key(_may_ask: bool) -> Result<Key, String> {
        Err("not on this system yet".into())
    }
}

#[cfg(test)]
mod tests {
    // writes to whichever keyring this session has, so it only runs when asked for
    #[test]
    #[ignore]
    fn the_system_keeps_one_key() {
        let first = super::key(false).expect("a keyring");
        assert_eq!(super::key(true), Some(first));
        assert_ne!(first, [0; 32]);
    }
}
