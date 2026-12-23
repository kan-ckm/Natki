// installs and switches the optional gnome top bar extension, which shows natki's buttons in the panel, only when someone turns it on

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{mpsc, Arc};

pub const EXTENSION_UUID: &str = "natki-controls@natki.app";

const METADATA_JSON: &str = include_str!("../assets/gnome-shell/natki-controls@natki.app/metadata.json");
const EXTENSION_JS: &str = include_str!("../assets/gnome-shell/natki-controls@natki.app/extension.js");
const STYLESHEET_CSS: &str = include_str!("../assets/gnome-shell/natki-controls@natki.app/stylesheet.css");
const NATKI_SYMBOLIC_SVG: &str =
    include_str!("../assets/gnome-shell/natki-controls@natki.app/icons/natki-symbolic.svg");
const PREV_SYMBOLIC_SVG: &str =
    include_str!("../assets/gnome-shell/natki-controls@natki.app/icons/prev-symbolic.svg");
const PLAY_SYMBOLIC_SVG: &str =
    include_str!("../assets/gnome-shell/natki-controls@natki.app/icons/play-symbolic.svg");
const PAUSE_SYMBOLIC_SVG: &str =
    include_str!("../assets/gnome-shell/natki-controls@natki.app/icons/pause-symbolic.svg");
const NEXT_SYMBOLIC_SVG: &str =
    include_str!("../assets/gnome-shell/natki-controls@natki.app/icons/next-symbolic.svg");

const EXTENSION_FILES: &[(&str, &str)] = &[
    ("metadata.json", METADATA_JSON),
    ("extension.js", EXTENSION_JS),
    ("stylesheet.css", STYLESHEET_CSS),
    ("icons/natki-symbolic.svg", NATKI_SYMBOLIC_SVG),
    ("icons/prev-symbolic.svg", PREV_SYMBOLIC_SVG),
    ("icons/play-symbolic.svg", PLAY_SYMBOLIC_SVG),
    ("icons/pause-symbolic.svg", PAUSE_SYMBOLIC_SVG),
    ("icons/next-symbolic.svg", NEXT_SYMBOLIC_SVG),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PanelUpdate {
    pub active: bool,
    pub toast: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncMode {
    ProbeOnly,
    StartupEnable,
    SetEnabled(bool),
}

pub struct GnomePanel {
    tx: mpsc::Sender<PanelUpdate>,
    rx: mpsc::Receiver<PanelUpdate>,
}

impl GnomePanel {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self { tx, rx }
    }

    pub fn poll_updates(&self) -> impl Iterator<Item = PanelUpdate> + '_ {
        std::iter::from_fn(move || self.rx.try_recv().ok())
    }

    pub fn sync(&self, mode: SyncMode, wake: Arc<dyn Fn() + Send + Sync>) {
        let tx = self.tx.clone();
        let _ = std::thread::Builder::new()
            .name("natki-gnome-panel".into())
            .spawn(move || {
                let update = run_sync(mode);
                if tx.send(update).is_ok() {
                    (wake)();
                }
            });
    }
}

pub fn is_gnome_session() -> bool {
    desktop_env_is_gnome()
}

fn desktop_env_is_gnome() -> bool {
    for key in ["XDG_CURRENT_DESKTOP", "DESKTOP_SESSION"] {
        if let Some(val) = std::env::var_os(key) {
            let s = val.to_string_lossy().to_ascii_lowercase();
            if s.contains("gnome") || s.contains("ubuntu") {
                return true;
            }
        }
    }
    false
}

fn run_sync(mode: SyncMode) -> PanelUpdate {
    if !is_gnome_session() {
        return PanelUpdate {
            active: false,
            toast: matches!(mode, SyncMode::SetEnabled(true))
                .then(|| "Top-bar controls require a GNOME desktop session.".into()),
        };
    }

    match mode {
        SyncMode::ProbeOnly => PanelUpdate {
            active: query_extension_active(),
            toast: None,
        },
        SyncMode::StartupEnable => {
            let _ = ensure_extension_installed();
            let _ = enable_extension();
            PanelUpdate {
                active: query_extension_active(),
                toast: None,
            }
        }
        SyncMode::SetEnabled(true) => {
            if let Err(err) = ensure_extension_installed() {
                return PanelUpdate {
                    active: query_extension_active(),
                    toast: Some(format!("Couldn't install top-bar extension ({err}).")),
                };
            }
            enable_extension_with_gsettings_fallback();
            PanelUpdate {
                active: query_extension_active(),
                toast: None,
            }
        }
        SyncMode::SetEnabled(false) => {
            disable_extension_with_gsettings_fallback();
            PanelUpdate {
                active: false,
                toast: None,
            }
        }
    }
}

fn extension_dir() -> Result<PathBuf, String> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(|home| PathBuf::from(home).join(".local/share"))
        })
        .ok_or("HOME is not set")?;
    Ok(base.join("gnome-shell/extensions").join(EXTENSION_UUID))
}

fn write_if_changed(path: &Path, content: &str) -> Result<(), String> {
    if std::fs::read_to_string(path).ok().as_deref() == Some(content) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, content).map_err(|e| e.to_string())
}

fn ensure_extension_installed() -> Result<PathBuf, String> {
    let dir = extension_dir()?;
    install_extension_at(&dir)?;
    Ok(dir)
}

fn install_extension_at(dir: &Path) -> Result<(), String> {
    for &(rel, content) in EXTENSION_FILES {
        write_if_changed(&dir.join(rel), content)?;
    }
    Ok(())
}

fn query_extension_active() -> bool {
    let Ok(out) = Command::new("gnome-extensions")
        .args(["info", EXTENSION_UUID])
        .output()
    else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines().any(|line| {
        let trimmed = line.trim();
        trimmed.starts_with("State:") && (trimmed.contains("ACTIVE") || trimmed.contains("ENABLED"))
    })
}

fn enable_extension() -> bool {
    Command::new("gnome-extensions")
        .args(["enable", EXTENSION_UUID])
        .status()
        .is_ok_and(|s| s.success())
}

fn disable_extension() -> bool {
    Command::new("gnome-extensions")
        .args(["disable", EXTENSION_UUID])
        .status()
        .is_ok_and(|s| s.success())
}

fn enable_extension_with_gsettings_fallback() {
    if !enable_extension() {
        update_gsettings_extension_list("enabled-extensions", EXTENSION_UUID, true);
    }
    // clear the disabled list too, since gnome shell may not have reloaded its extension list yet
    update_gsettings_extension_list("disabled-extensions", EXTENSION_UUID, false);
}

fn disable_extension_with_gsettings_fallback() {
    if !disable_extension() {
        update_gsettings_extension_list("enabled-extensions", EXTENSION_UUID, false);
    }
}

fn update_gsettings_extension_list(key: &str, uuid: &str, present: bool) {
    let Ok(out) = Command::new("gsettings")
        .args(["get", "org.gnome.shell", key])
        .output()
    else {
        return;
    };
    if !out.status.success() {
        return;
    }
    let mut items = parse_gsettings_strv(&String::from_utf8_lossy(&out.stdout));
    let changed = if present {
        if items.iter().any(|x| x == uuid) {
            false
        } else {
            items.push(uuid.to_string());
            true
        }
    } else {
        let before = items.len();
        items.retain(|x| x != uuid);
        items.len() != before
    };
    if changed {
        let _ = Command::new("gsettings")
            .args(["set", "org.gnome.shell", key, &format_gsettings_strv(&items)])
            .status();
    }
}

fn parse_gsettings_strv(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed == "@as []" || trimmed == "[]" {
        return Vec::new();
    }
    let inner = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or("");
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    let mut escaped = false;
    for ch in inner.chars() {
        if !in_quote {
            if ch == '\'' {
                in_quote = true;
                cur.clear();
            }
            continue;
        }
        if escaped {
            cur.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == '\'' {
            in_quote = false;
            out.push(cur.clone());
        } else {
            cur.push(ch);
        }
    }
    out
}

fn format_gsettings_strv(items: &[String]) -> String {
    if items.is_empty() {
        return "@as []".to_string();
    }
    let quoted: Vec<String> = items
        .iter()
        .map(|item| format!("'{}'", item.replace('\\', "\\\\").replace('\'', "\\'")))
        .collect();
    format!("[{}]", quoted.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gsettings_strv_roundtrips() {
        assert_eq!(parse_gsettings_strv("@as []"), Vec::<String>::new());
        assert_eq!(parse_gsettings_strv("[]"), Vec::<String>::new());
        let parsed = parse_gsettings_strv("['ubuntu-dock@ubuntu.com', 'natki-controls@natki.app']");
        assert_eq!(parsed, vec!["ubuntu-dock@ubuntu.com", "natki-controls@natki.app"]);
        assert_eq!(
            format_gsettings_strv(&parsed),
            "['ubuntu-dock@ubuntu.com', 'natki-controls@natki.app']"
        );
        assert_eq!(format_gsettings_strv(&[]), "@as []");
    }

    #[test]
    fn embedded_extension_assets_are_valid() {
        let meta: serde_json::Value = serde_json::from_str(METADATA_JSON).expect("valid metadata json");
        assert_eq!(meta.get("uuid").and_then(|v| v.as_str()), Some(EXTENSION_UUID));
        let versions = meta
            .get("shell-version")
            .and_then(|v| v.as_array())
            .expect("shell-version array");
        assert!(versions.iter().any(|v| v.as_str() == Some("50")));
        assert!(!EXTENSION_JS.trim().is_empty());
        assert!(EXTENSION_JS.contains("Quit Natki"));
        assert!(!EXTENSION_JS.contains("_syncMenuLabels"));
        assert!(!STYLESHEET_CSS.trim().is_empty());
        for svg in [
            NATKI_SYMBOLIC_SVG,
            PREV_SYMBOLIC_SVG,
            PLAY_SYMBOLIC_SVG,
            PAUSE_SYMBOLIC_SVG,
            NEXT_SYMBOLIC_SVG,
        ] {
            assert!(svg.contains("<svg"));
            assert!(svg.contains("fill="));
            assert!(!svg.contains("stroke="));
        }
        // verify the symbolic logo renders visible foreground pixels against a transparent background
        let tree = resvg::usvg::Tree::from_str(NATKI_SYMBOLIC_SVG, &resvg::usvg::Options::default())
            .expect("symbolic svg parses");
        let mut pixmap = resvg::tiny_skia::Pixmap::new(64, 64).expect("pixmap");
        let fit = (64.0 / tree.size().width()).min(64.0 / tree.size().height());
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::from_scale(fit, fit),
            &mut pixmap.as_mut(),
        );
        let has_fg = pixmap.data().chunks_exact(4).any(|px| px[3] > 0);
        let has_bg = pixmap.data().chunks_exact(4).any(|px| px[3] == 0);
        assert!(has_fg && has_bg);
    }

    #[test]
    fn install_extension_writes_bundle_idempotently() {
        let root = std::env::temp_dir().join(format!("natki-gnome-ext-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        install_extension_at(&root).expect("install bundle");
        for &(rel, _) in EXTENSION_FILES {
            assert!(root.join(rel).is_file(), "missing {rel}");
        }
        // second write should stay idempotent
        install_extension_at(&root).expect("idempotent reinstall");
        let _ = std::fs::remove_dir_all(&root);
    }
}
