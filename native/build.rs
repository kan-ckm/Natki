// gives the windows program its icon and name, the mac takes them from the app bundle and linux from the .desktop file
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/app-icons/icon.ico");
    load_build_env_keys();
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/app-icons/icon.ico");
        res.set("ProductName", "Natki");
        res.set("FileDescription", "Natki");
        if let Err(err) = res.compile_for("natki-native") {
            println!("cargo:warning=winresource compile_for failed ({err}); falling back to embedded icon.res");
            embed_icon_res("natki-native");
        }
    }
    #[cfg(not(windows))]
    cross_icon();
}

// built for windows from a mac or linux there's no rc.exe, so the icon goes in as a ready .res file the msvc linker reads itself
#[cfg(not(windows))]
fn cross_icon() {
    let for_windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if !for_windows || !msvc {
        return;
    }
    embed_icon_res("natki-native");
}

fn embed_icon_res(bin: &str) {
    let Some(res) = std::fs::read("assets/app-icons/icon.ico").ok().and_then(|ico| icon_res(&ico)) else {
        println!("cargo:warning=could not build icon.res from assets/app-icons/icon.ico");
        return;
    };
    let Ok(out) = std::env::var("OUT_DIR") else { return };
    let path = std::path::Path::new(&out).join("icon.res");
    if std::fs::write(&path, res).is_ok() {
        println!("cargo:rustc-link-arg-bin={bin}={}", path.display());
    }
}

// a .res file, an empty first entry, one icon entry per picture in the .ico, then the icon group that lists them
fn icon_res(ico: &[u8]) -> Option<Vec<u8>> {
    let word = |i: usize| Some(u16::from_le_bytes(ico.get(i..i + 2)?.try_into().ok()?));
    let dword = |i: usize| Some(u32::from_le_bytes(ico.get(i..i + 4)?.try_into().ok()?) as usize);
    let count = word(4)?;
    let mut res = Vec::new();
    push_resource(&mut res, 0, 0, 0, &[]);
    let mut group = vec![0, 0, 1, 0];
    group.extend_from_slice(&count.to_le_bytes());
    for i in 0..count as usize {
        let entry = 6 + i * 16;
        let (size, offset) = (dword(entry + 8)?, dword(entry + 12)?);
        let id = i as u16 + 1;
        push_resource(&mut res, 3, id, 0x1010, ico.get(offset..offset + size)?);
        // the group keeps each picture's size, colours and byte count, then the id it was stored under
        group.extend_from_slice(ico.get(entry..entry + 12)?);
        group.extend_from_slice(&id.to_le_bytes());
    }
    push_resource(&mut res, 14, 1, 0x1030, &group);
    Some(res)
}

// one entry, data size, a 32 byte header naming its type and id by number, memory flags and language, then the data padded to four bytes
fn push_resource(res: &mut Vec<u8>, kind: u16, id: u16, flags: u16, data: &[u8]) {
    let language: u16 = if kind == 0 { 0 } else { 0x0409 };
    res.extend_from_slice(&(data.len() as u32).to_le_bytes());
    res.extend_from_slice(&32u32.to_le_bytes());
    res.extend_from_slice(&[0xff, 0xff]);
    res.extend_from_slice(&kind.to_le_bytes());
    res.extend_from_slice(&[0xff, 0xff]);
    res.extend_from_slice(&id.to_le_bytes());
    res.extend_from_slice(&0u32.to_le_bytes());
    res.extend_from_slice(&flags.to_le_bytes());
    res.extend_from_slice(&language.to_le_bytes());
    res.extend_from_slice(&[0; 8]);
    res.extend_from_slice(data);
    while res.len() % 4 != 0 {
        res.push(0);
    }
}

// loads whitelisted build-time integration keys from repo .env or ~/.natki-keys.env when not already set in the process environment
fn load_build_env_keys() {
    const ALLOWED: [&str; 3] = ["DISCORD_CLIENT_ID", "LASTFM_API_KEY", "LASTFM_SECRET"];
    for key in ALLOWED {
        println!("cargo:rerun-if-env-changed={key}");
    }
    let mut emitted = std::collections::HashSet::new();
    for key in ALLOWED {
        if std::env::var(key).ok().is_some_and(|v| !v.trim().is_empty()) {
            emitted.insert(key.to_string());
        }
    }

    let mut candidates = Vec::new();
    if let Ok(manifest_dir) = std::env::var("CARGO_MANIFEST_DIR") {
        if let Some(parent) = std::path::Path::new(&manifest_dir).parent() {
            candidates.push(parent.join(".env"));
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        candidates.push(std::path::Path::new(&home).join(".natki-keys.env"));
    }

    for path in candidates {
        if !path.is_file() {
            continue;
        }
        println!("cargo:rerun-if-changed={}", path.display());
        let Ok(content) = std::fs::read_to_string(&path) else { continue };
        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let line = line.strip_prefix("export ").map(str::trim).unwrap_or(line);
            let Some((k, v)) = line.split_once('=') else { continue };
            let key = k.trim();
            if !ALLOWED.contains(&key) || emitted.contains(key) {
                continue;
            }
            let mut val = v.trim();
            if val.len() >= 2
                && ((val.starts_with('"') && val.ends_with('"'))
                    || (val.starts_with('\'') && val.ends_with('\'')))
            {
                val = &val[1..val.len() - 1];
            }
            let val = val.trim();
            if !val.is_empty() {
                println!("cargo:rustc-env={key}={val}");
                emitted.insert(key.to_string());
            }
        }
    }
}
