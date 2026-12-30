// updates from github releases, finds a newer version for this computer, downloads it and swaps it in when the app closes

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub const REPO: &str = "kan-ckm/Natki";

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub page: String,
    pub asset_url: Option<String>,
    pub asset_name: Option<String>,
    pub size: u64,
    // the sha-256 github worked out when the file was uploaded, in hex
    pub sha256: Option<String>,
}

// a downloaded update, unpacked and ready to put in place
#[derive(Clone, Debug)]
pub struct Prepared {
    pub version: String,
    // the new app, a .app bundle on the mac and the program file elsewhere
    pub path: PathBuf,
}

// the words a release asset for this computer carries in its name, best first, and a universal mac build runs on either chip
pub fn platform_words() -> &'static [&'static str] {
    if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") {
            &["macos-arm64", "macos-universal"]
        } else {
            &["macos-x86_64", "macos-universal"]
        }
    } else if cfg!(target_os = "windows") {
        // a 32-bit windows can't run the 64-bit program, so it only ever takes its own
        if cfg!(target_arch = "x86") {
            &["windows-x86"]
        } else {
            &["win64-setup.exe", "windows-x64"]
        }
    } else if cfg!(target_os = "ios") {
        // an iphone can't swap its own app, so an update there only points at the release page
        &[]
    } else if cfg!(target_arch = "aarch64") {
        &["linux-arm64"]
    } else {
        &["linux-x64"]
    }
}

// true when a is a later version than b, and 1.2.0.3 counts as a preview after 1.2.0
pub fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> {
        v.trim().trim_start_matches(['v', 'V']).split(['.', '-', '+']).map(|p| p.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0)).collect()
    };
    let (x, y) = (parts(a), parts(b));
    for i in 0..x.len().max(y.len()).max(4) {
        let (p, q) = (x.get(i).copied().unwrap_or(0), y.get(i).copied().unwrap_or(0));
        if p != q {
            return p > q;
        }
    }
    false
}

// the newest release later than the running one, or none when this is already the latest
pub async fn check(http: &reqwest::Client, current: &str, previews: bool) -> Result<Option<Release>, String> {
    let response = http
        .get(format!("https://api.github.com/repos/{REPO}/releases?per_page=100"))
        .header("User-Agent", "Natki")
        .header("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|_| "Couldn't reach GitHub. Check your connection.".to_string())?;
    if !response.status().is_success() {
        return Err("GitHub didn't answer just now. Try again in a bit.".into());
    }
    let list: Value = response.json().await.map_err(|_| "GitHub sent something unexpected.".to_string())?;
    Ok(newest(&list, current, previews))
}

fn newest(list: &Value, current: &str, previews: bool) -> Option<Release> {
    let words = platform_words();
    list
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r.get("draft").and_then(Value::as_bool) != Some(true))
        .filter(|r| previews || r.get("prerelease").and_then(Value::as_bool) != Some(true))
        .filter_map(|r| {
            let tag = r.get("tag_name").and_then(Value::as_str)?;
            // the android app publishes in the same repository, under tags like mobile-beta-0.9
            let version = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
            if !version.starts_with(|c: char| c.is_ascii_digit()) {
                return None;
            }
            let version = version.to_string();
            let assets: Vec<&Value> = r.get("assets").and_then(Value::as_array).into_iter().flatten().collect();
            let named = |word: &str| assets.iter().copied().find(|a| a.get("name").and_then(Value::as_str).is_some_and(|n| n.contains(word)));
            let asset = words.iter().find_map(|w| named(w));
            Some(Release {
                version,
                notes: r.get("body").and_then(Value::as_str).unwrap_or("").trim().to_string(),
                page: r.get("html_url").and_then(Value::as_str).unwrap_or("").to_string(),
                asset_url: asset.and_then(|a| a.get("browser_download_url")).and_then(Value::as_str).map(str::to_string),
                asset_name: asset.and_then(|a| a.get("name")).and_then(Value::as_str).map(str::to_string),
                size: asset.and_then(|a| a.get("size")).and_then(Value::as_u64).unwrap_or(0),
                sha256: asset.and_then(|a| a.get("digest")).and_then(Value::as_str).and_then(|d| d.strip_prefix("sha256:")).map(str::to_string),
            })
        })
        .filter(|r| newer(&r.version, current))
        .max_by(|a, b| if newer(&a.version, &b.version) { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Less })
}

// a file that isn't exactly what was published never gets as far as being unpacked or run
fn verify(bytes: &[u8], sha256: Option<&str>) -> Result<(), String> {
    let Some(want) = sha256 else {
        return Err("Couldn't verify this update, so it wasn't installed. You can get it from the releases page.".into());
    };
    let got = crate::link::auth::hex(ring::digest::digest(&ring::digest::SHA256, bytes).as_ref());
    if !got.eq_ignore_ascii_case(want) {
        return Err("The update arrived damaged, so it wasn't installed. Try again.".into());
    }
    Ok(())
}

// downloads the release's file for this computer and unpacks it, telling progress 0 to 1 as it goes
pub async fn download(http: &reqwest::Client, release: &Release, progress: impl Fn(f32)) -> Result<Prepared, String> {
    let url = release.asset_url.as_deref().ok_or("This update has no download for this computer yet.")?;
    let name = release.asset_name.clone().unwrap_or_else(|| "update.zip".into());
    let dir = std::env::temp_dir().join(format!("natki-update-{}", release.version));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|_| "Couldn't make room for the update.".to_string())?;
    let file = dir.join(&name);
    let mut response = http
        .get(url)
        .header("User-Agent", "Natki")
        .timeout(Duration::from_secs(600))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|_| "Couldn't download the update. Check your connection.".to_string())?;
    let total = response.content_length().unwrap_or(release.size).max(1);
    let mut bytes = Vec::with_capacity(total as usize);
    while let Some(chunk) = response.chunk().await.map_err(|_| "The download stopped partway. Try again.".to_string())? {
        bytes.extend_from_slice(&chunk);
        progress((bytes.len() as f32 / total as f32).min(1.0));
    }
    verify(&bytes, release.sha256.as_deref())?;
    std::fs::write(&file, &bytes).map_err(|_| "Couldn't save the update.".to_string())?;
    let unpacked = dir.join("unpacked");
    std::fs::create_dir_all(&unpacked).map_err(|_| "Couldn't unpack the update.".to_string())?;
    let version = release.version.clone();
    let path = tokio::task::spawn_blocking(move || unpack(&file, &unpacked)).await.map_err(|_| "Couldn't unpack the update.".to_string())??;
    Ok(Prepared { version, path })
}

#[cfg(any(target_os = "windows", test))]
fn is_windows_setup_installer(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    name.ends_with(".exe") && name.contains("setup")
}

fn unpack(file: &Path, into: &Path) -> Result<PathBuf, String> {
    let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
    if cfg!(target_os = "windows") && name.ends_with(".exe") {
        return Ok(file.to_path_buf());
    }
    let ok = if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        Command::new("tar").arg("-xzf").arg(file).arg("-C").arg(into).status().is_ok_and(|s| s.success())
    } else if cfg!(target_os = "macos") {
        Command::new("ditto").args(["-x", "-k"]).arg(file).arg(into).status().is_ok_and(|s| s.success())
    } else if cfg!(target_os = "windows") {
        let script = format!("Expand-Archive -Force -LiteralPath '{}' -DestinationPath '{}'", file.display(), into.display());
        let mut shell = hidden(Command::new("powershell"));
        shell.args(["-NoProfile", "-NonInteractive", "-Command", &script]).status().is_ok_and(|s| s.success())
    } else {
        Command::new("unzip").arg("-oq").arg(file).arg("-d").arg(into).status().is_ok_and(|s| s.success())
    };
    if !ok {
        return Err("Couldn't unpack the update.".into());
    }
    find_app(into).ok_or_else(|| "The update didn't have the app inside it.".into())
}

// the app inside what was unpacked, a .app bundle, an .exe or the natki program file
fn find_app(dir: &Path) -> Option<PathBuf> {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).ok()?.flatten() {
            let p = entry.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
            if cfg!(target_os = "macos") && name.ends_with(".app") && p.is_dir() {
                return Some(p);
            }
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            if cfg!(target_os = "windows") && name.ends_with(".exe") && name.contains("natki") {
                return Some(p);
            }
            if cfg!(all(unix, not(target_os = "macos"))) && name.starts_with("natki") && !name.contains('.') {
                return Some(p);
            }
        }
    }
    None
}

pub fn is_package_managed_path(exe: &Path) -> bool {
    cfg!(all(unix, not(target_os = "macos"))) && exe.starts_with("/usr/bin")
}

pub fn is_package_managed() -> bool {
    std::env::current_exe().ok().is_some_and(|p| is_package_managed_path(&p))
}

// puts the new app where the running one is and starts it once this one has closed, then the caller closes the app
pub fn install(prepared: &Prepared) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|_| "Couldn't find where Natki is installed.".to_string())?;
    #[cfg(target_os = "macos")]
    {
        // inside Natki.app/Contents/MacOS, while a bare program run from the terminal gets the new app shown in the finder instead
        let bundle = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")).map(Path::to_path_buf);
        let Some(bundle) = bundle else {
            let _ = Command::new("open").arg("-R").arg(&prepared.path).spawn();
            return Err("This copy of Natki isn't an app bundle, so the new one is waiting in the Finder.".into());
        };
        let script = format!(
            "while kill -0 {pid} 2>/dev/null; do sleep 0.3; done; rm -rf \"{old}\" && mv \"{new}\" \"{old}\" && xattr -dr com.apple.quarantine \"{old}\" 2>/dev/null; open \"{old}\"",
            pid = std::process::id(),
            old = bundle.display(),
            new = prepared.path.display()
        );
        Command::new("/bin/sh").arg("-c").arg(script).spawn().map_err(|_| "Couldn't start the update.".to_string())?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        if is_windows_setup_installer(&prepared.path) {
            Command::new(&prepared.path)
                .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS", "/RESTARTAPPLICATIONS"])
                .spawn()
                .map_err(|_| "Couldn't launch the Natki installer.".to_string())?;
            return Ok(());
        }
        // a running program can be renamed but not overwritten, so the old one steps aside first
        let old = exe.with_extension("old.exe");
        let _ = std::fs::remove_file(&old);
        std::fs::rename(&exe, &old).map_err(|_| "Couldn't replace Natki. Try closing other copies first.".to_string())?;
        if std::fs::copy(&prepared.path, &exe).is_err() {
            let _ = std::fs::rename(&old, &exe);
            return Err("Couldn't put the new version in place.".into());
        }
        // ask explorer to refresh cached shortcut and taskbar icons after replacing the exe
        let _ = hidden(Command::new("ie4uinit.exe")).arg("-show").spawn();
        Command::new(&exe).arg("--wait-instance").spawn().map_err(|_| "The update is in place. Open Natki again to use it.".to_string())?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use std::os::unix::fs::PermissionsExt;
        // a deb, rpm or arch package puts natki in /usr/bin, which belongs to the package manager and isn't ours to overwrite
        if is_package_managed_path(&exe) {
            return Err("Natki was installed as a package, so grab the new one from the releases page and install it the same way.".into());
        }
        let next = exe.with_extension("new");
        std::fs::copy(&prepared.path, &next).map_err(|_| "Couldn't put the new version in place.".to_string())?;
        let _ = std::fs::set_permissions(&next, std::fs::Permissions::from_mode(0o755));
        std::fs::rename(&next, &exe).map_err(|_| "Couldn't replace Natki. Check you can write to where it's installed.".to_string())?;
        if let Some(icon_src) = prepared.path.parent().map(|d| d.join("natki.png")) {
            if let Ok(bytes) = std::fs::read(icon_src) {
                let _ = sync_linux_icon_bytes(&exe, &bytes, false);
            }
        }
        Command::new(&exe).arg("--wait-instance").spawn().map_err(|_| "The update is in place. Open Natki again to use it.".to_string())?;
        Ok(())
    }
}

// resolves the user-local hicolor icon directory for a non-system linux binary (e.g. ~/.local/bin/natki)
#[cfg(all(unix, not(target_os = "macos")))]
pub fn linux_icon_paths(exe: &Path) -> Option<(PathBuf, PathBuf, PathBuf)> {
    if is_package_managed_path(exe) {
        return None;
    }
    let bin_dir = exe.parent()?;
    if bin_dir.file_name().and_then(|n| n.to_str()) != Some("bin") {
        return None;
    }
    let prefix = bin_dir.parent()?;
    let hicolor = prefix.join("share/icons/hicolor");
    let icon = hicolor.join("512x512/apps/natki.png");
    let desktop = prefix.join("share/applications/natki.desktop");
    Some((hicolor, icon, desktop))
}

// keeps the linux app launcher icon in sync after updates; when only_if_installed is true, skips portable runs without a desktop entry
#[cfg(all(unix, not(target_os = "macos")))]
pub fn sync_linux_icon_bytes(exe: &Path, bytes: &[u8], only_if_installed: bool) -> bool {
    let Some((hicolor, icon, desktop)) = linux_icon_paths(exe) else {
        return false;
    };
    if only_if_installed && !icon.exists() && !desktop.exists() {
        return false;
    }
    if std::fs::read(&icon).ok().as_deref() == Some(bytes) {
        return false;
    }
    if let Some(parent) = icon.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    let tmp = icon.with_file_name(format!("natki.png.tmp.{}", std::process::id()));
    if std::fs::write(&tmp, bytes).is_err() {
        return false;
    }
    if std::fs::rename(&tmp, &icon).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    let _ = hidden(Command::new("gtk-update-icon-cache"))
        .args(["-f", "-t"])
        .arg(&hicolor)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    true
}

// windows leaves the replaced program beside the new one, and it goes on the next start
pub fn tidy() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("old.exe"));
    }
}

#[cfg(target_os = "windows")]
fn hidden(mut command: Command) -> Command {
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x0800_0000);
    command
}

#[cfg(not(target_os = "windows"))]
fn hidden(command: Command) -> Command {
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(newer("1.0.1", "1.0.0"));
        assert!(newer("v1.10.0", "1.9.9"));
        assert!(newer("1.0.0.2", "1.0.0"));
        assert!(!newer("1.0.0", "1.0.0"));
        assert!(!newer("0.9", "1.0.0"));
    }

    #[test]
    fn android_releases_are_never_offered_to_the_desktop() {
        let list = serde_json::json!([
            { "tag_name": "mobile-9.0.0", "assets": [] },
            { "tag_name": "mobile-beta-0.9", "prerelease": true, "assets": [] },
            { "tag_name": "v2.10.1", "assets": [] },
            { "tag_name": "v2.10.0", "assets": [] }
        ]);
        assert_eq!(newest(&list, "2.10.0", true).unwrap().version, "2.10.1");
        assert!(newest(&list, "2.10.1", true).is_none());
    }

    #[test]
    fn a_release_carries_the_checksum_of_the_file_for_this_computer() {
        let word = platform_words()[0];
        let list = serde_json::json!([{ "tag_name": "v2.0.0", "assets": [
            { "name": "natki_2.0.0-1_amd64.deb", "digest": "sha256:aaaa" },
            { "name": format!("Natki-2.0.0-{word}"), "digest": "sha256:bbbb" }
        ] }]);
        assert_eq!(newest(&list, "1.0.0", false).unwrap().sha256.as_deref(), Some("bbbb"));
    }

    #[test]
    fn only_the_published_file_passes_the_checksum() {
        // sha-256 of "abc", from the standard's own example
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify(b"abc", Some(abc)).is_ok());
        assert!(verify(b"abc", Some(&abc.to_uppercase())).is_ok());
        assert!(verify(b"abd", Some(abc)).is_err());
        assert!(verify(b"ab", Some(abc)).is_err());
        assert!(verify(b"abc", None).is_err());
    }

    #[test]
    fn detects_package_managed_usr_bin_path() {
        let usr_bin = is_package_managed_path(Path::new("/usr/bin/natki"));
        assert_eq!(usr_bin, cfg!(all(unix, not(target_os = "macos"))));
        assert!(!is_package_managed_path(Path::new("/home/user/.local/bin/natki")));
    }

    #[test]
    fn detects_windows_setup_installer_filenames() {
        assert!(is_windows_setup_installer(Path::new("Natki-2.10.0-win64-setup.exe")));
        assert!(is_windows_setup_installer(Path::new("C:\\tmp\\natki-setup.EXE")));
        assert!(!is_windows_setup_installer(Path::new("Natki-2.10.0-win64.exe")));
        assert!(!is_windows_setup_installer(Path::new("Natki-2.10.0-windows-x64.zip")));
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn syncs_linux_launcher_icon_only_when_installed_and_changed() {
        let root = std::env::temp_dir().join(format!("natki-icon-sync-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let exe = root.join("bin/natki");
        let icon = root.join("share/icons/hicolor/512x512/apps/natki.png");
        let desktop = root.join("share/applications/natki.desktop");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        assert!(!sync_linux_icon_bytes(&exe, b"new-icon", true));
        assert!(!icon.exists());

        std::fs::create_dir_all(desktop.parent().unwrap()).unwrap();
        std::fs::write(&desktop, b"[Desktop Entry]\n").unwrap();
        assert!(sync_linux_icon_bytes(&exe, b"new-icon", true));
        assert_eq!(std::fs::read(&icon).unwrap(), b"new-icon");
        // second call with identical bytes is a no-op
        assert!(!sync_linux_icon_bytes(&exe, b"new-icon", true));
        // package-managed paths are never touched
        assert!(linux_icon_paths(Path::new("/usr/bin/natki")).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}
