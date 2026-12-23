// the linux tray icon and its menu, over d-bus without gtk, so natki can keep playing with the window closed

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::thread::JoinHandle;
use std::time::Duration;

use ksni::menu::{MenuItem, StandardItem};
use ksni::{Category, Icon, Status, ToolTip, Tray, TrayMethods};
use tokio::sync::{mpsc, watch};

const NATKI_TRAY_SVG: &str = include_str!("../assets/icons/natki.svg");

static TRAY_ICONS: LazyLock<Vec<Icon>> = LazyLock::new(decode_tray_icons);

pub use crate::tray_types::{TrayCommand, TraySnapshot};

pub struct TrayService {
    cmd_rx: mpsc::UnboundedReceiver<TrayCommand>,
    state_tx: Option<watch::Sender<TraySnapshot>>,
    online: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl TrayService {
    pub fn start(wake: Arc<dyn Fn() + Send + Sync>, initial: TraySnapshot) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (state_tx, state_rx) = watch::channel(initial.clone());
        let online = Arc::new(AtomicBool::new(false));
        let online_thread = online.clone();
        let thread = std::thread::Builder::new()
            .name("natki-tray".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                rt.block_on(run_tray(initial, cmd_tx, state_rx, wake, online_thread));
            })
            .ok();
        Self {
            cmd_rx,
            state_tx: Some(state_tx),
            online,
            thread,
        }
    }

    pub fn is_online(&self) -> bool {
        self.online.load(Ordering::Acquire)
    }

    pub fn poll_commands(&mut self) -> impl Iterator<Item = TrayCommand> + '_ {
        std::iter::from_fn(move || self.cmd_rx.try_recv().ok())
    }

    pub fn publish(&self, snapshot: TraySnapshot) {
        if let Some(tx) = &self.state_tx {
            let _ = tx.send(snapshot);
        }
    }
}

impl Drop for TrayService {
    fn drop(&mut self) {
        self.online.store(false, Ordering::Release);
        // drop the watch sender first so the background loop exits cleanly before join
        self.state_tx.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct NatkiTray {
    snapshot: TraySnapshot,
    cmd_tx: mpsc::UnboundedSender<TrayCommand>,
    wake: Arc<dyn Fn() + Send + Sync>,
    online: Arc<AtomicBool>,
}

impl NatkiTray {
    fn send(&self, cmd: TrayCommand) {
        if self.cmd_tx.send(cmd).is_ok() {
            (self.wake)();
        }
    }
}

impl Tray for NatkiTray {
    fn id(&self) -> String {
        "natki".into()
    }

    fn category(&self) -> Category {
        Category::ApplicationStatus
    }

    fn title(&self) -> String {
        "Natki".into()
    }

    fn status(&self) -> Status {
        if self.snapshot.hide_icon {
            Status::Passive
        } else {
            Status::Active
        }
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        TRAY_ICONS.clone()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            icon_name: String::new(),
            icon_pixmap: TRAY_ICONS.clone(),
            title: "Natki".into(),
            description: format_tooltip(&self.snapshot),
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let token = read_activation_token();
        self.send(TrayCommand::ToggleWindow(token));
    }

    fn secondary_activate(&mut self, _x: i32, _y: i32) {
        if self.snapshot.can_control && self.snapshot.has_track {
            self.send(TrayCommand::PlayPause);
        }
    }

    fn watcher_online(&self) {
        self.online.store(true, Ordering::Release);
    }

    fn watcher_offline(&self, _reason: ksni::OfflineReason) -> bool {
        self.online.store(false, Ordering::Release);
        true
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items = Vec::new();
        if !self.snapshot.hide_icon
            && self.snapshot.has_track
            && !self.snapshot.track_label.is_empty()
        {
            items.push(
                StandardItem {
                    label: escape_dbusmenu_label(&truncate_label(&self.snapshot.track_label, 48)),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
            items.push(MenuItem::Separator);
        }

        let (vis_label, vis_icon, hide_action) = if self.snapshot.window_visible {
            ("Hide Natki", "view-conceal-symbolic", true)
        } else {
            ("Show Natki", "view-restore-symbolic", false)
        };
        items.push(
            StandardItem {
                label: crate::i18n::tr_str(vis_label).into(),
                icon_name: vis_icon.into(),
                activate: Box::new(move |this: &mut Self| {
                    if hide_action {
                        this.send(TrayCommand::HideWindow);
                    } else {
                        let token = read_activation_token();
                        this.send(TrayCommand::ShowWindow(token));
                    }
                }),
                ..Default::default()
            }
            .into(),
        );

        if !self.snapshot.hide_icon {
            items.push(MenuItem::Separator);

            let (play_label, play_icon) = if self.snapshot.playing {
                ("Pause", "media-playback-pause-symbolic")
            } else {
                ("Play", "media-playback-start-symbolic")
            };
            items.push(
                StandardItem {
                    label: crate::i18n::tr_str(play_label).into(),
                    icon_name: play_icon.into(),
                    enabled: self.snapshot.can_control && self.snapshot.has_track,
                    activate: Box::new(|this: &mut Self| this.send(TrayCommand::PlayPause)),
                    ..Default::default()
                }
                .into(),
            );
            items.push(
                StandardItem {
                    label: crate::i18n::tr_str("Next").into(),
                    icon_name: "media-skip-forward-symbolic".into(),
                    enabled: self.snapshot.can_control && self.snapshot.can_next,
                    activate: Box::new(|this: &mut Self| this.send(TrayCommand::Next)),
                    ..Default::default()
                }
                .into(),
            );
            items.push(
                StandardItem {
                    label: crate::i18n::tr_str("Previous").into(),
                    icon_name: "media-skip-backward-symbolic".into(),
                    enabled: self.snapshot.can_control && self.snapshot.can_prev,
                    activate: Box::new(|this: &mut Self| this.send(TrayCommand::Previous)),
                    ..Default::default()
                }
                .into(),
            );
        }

        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: crate::i18n::tr_str("Quit").into(),
                icon_name: "application-exit-symbolic".into(),
                activate: Box::new(|this: &mut Self| this.send(TrayCommand::Quit)),
                ..Default::default()
            }
            .into(),
        );
        items
    }
}

async fn run_tray(
    initial: TraySnapshot,
    cmd_tx: mpsc::UnboundedSender<TrayCommand>,
    mut state_rx: watch::Receiver<TraySnapshot>,
    wake: Arc<dyn Fn() + Send + Sync>,
    online: Arc<AtomicBool>,
) {
    let tray = NatkiTray {
        snapshot: initial,
        cmd_tx,
        wake,
        online: online.clone(),
    };
    let Ok(handle) = tray.assume_sni_available(false).spawn().await else {
        online.store(false, Ordering::Release);
        return;
    };
    online.store(true, Ordering::Release);

    while state_rx.changed().await.is_ok() {
        let next = state_rx.borrow_and_update().clone();
        let _ = handle.update(|t| t.snapshot = next).await;
    }
    online.store(false, Ordering::Release);
    handle.shutdown().await;
}

fn read_activation_token() -> Option<String> {
    ksni::current_xdg_activation_token().or_else(|| {
        // some compositors deliver the activation token right after dispatching the tray action
        std::thread::sleep(Duration::from_millis(1));
        ksni::current_xdg_activation_token()
    })
}

fn decode_tray_icons() -> Vec<Icon> {
    let svg = NATKI_TRAY_SVG.replace("currentColor", "#ffffff");
    let Ok(tree) = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()) else {
        return Vec::new();
    };
    [32u32, 64, 128]
        .into_iter()
        .filter_map(|size| render_white_svg_argb32(&tree, size))
        .collect()
}

fn render_white_svg_argb32(tree: &resvg::usvg::Tree, size: u32) -> Option<Icon> {
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    let svg_size = tree.size();
    let target = size as f32 * 0.80;
    let fit = (target / svg_size.width()).min(target / svg_size.height());
    let dx = (size as f32 - svg_size.width() * fit) * 0.5;
    let dy = (size as f32 - svg_size.height() * fit) * 0.5;
    resvg::render(
        tree,
        resvg::tiny_skia::Transform::from_row(fit, 0.0, 0.0, fit, dx, dy),
        &mut pixmap.as_mut(),
    );
    // the tray spec wants straight, not premultiplied, argb32 in network byte order
    let mut data = Vec::with_capacity((size * size * 4) as usize);
    for px in pixmap.data().chunks_exact(4) {
        let alpha = px[3];
        if alpha == 0 {
            data.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            data.extend_from_slice(&[alpha, 255, 255, 255]);
        }
    }
    Some(Icon {
        width: size as i32,
        height: size as i32,
        data,
    })
}

fn escape_dbusmenu_label(label: &str) -> String {
    label.replace('_', "__")
}

fn truncate_label(label: &str, max_chars: usize) -> String {
    let mut chars = label.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{}…", prefix.trim_end())
    } else {
        prefix
    }
}

fn format_tooltip(snapshot: &TraySnapshot) -> String {
    if snapshot.has_track && !snapshot.track_label.is_empty() {
        snapshot.track_label.clone()
    } else {
        "Natki Music".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_tray_icons_decode_as_argb32() {
        let icons = decode_tray_icons();
        assert_eq!(icons.len(), 3);
        assert_eq!((icons[0].width, icons[0].height), (32, 32));
        assert_eq!((icons[1].width, icons[1].height), (64, 64));
        assert_eq!((icons[2].width, icons[2].height), (128, 128));
        for icon in icons {
            assert_eq!(icon.data.len(), (icon.width * icon.height * 4) as usize);
            let mut has_white = false;
            let mut has_transparent = false;
            for px in icon.data.chunks_exact(4) {
                if px[0] == 0 {
                    assert_eq!(px, [0, 0, 0, 0]);
                    has_transparent = true;
                } else {
                    assert_eq!(&px[1..], [255, 255, 255]);
                    has_white = true;
                }
            }
            assert!(has_white && has_transparent);
            let cx = (icon.width / 2) as usize;
            let cy = (icon.height / 2) as usize;
            let center_idx = (cy * icon.width as usize + cx) * 4;
            assert_eq!(icon.data[center_idx], 0);
        }
    }

    #[test]
    fn escape_dbusmenu_label_doubles_underscores() {
        assert_eq!(escape_dbusmenu_label("lofi_beats_01"), "lofi__beats__01");
    }

    #[test]
    fn truncate_label_clips_long_titles() {
        assert_eq!(truncate_label("Short title", 20), "Short title");
        assert_eq!(truncate_label("Very long song name here", 9), "Very long…");
    }

    #[test]
    fn tooltip_falls_back_when_stopped() {
        let snap = TraySnapshot::default();
        assert_eq!(format_tooltip(&snap), "Natki Music");
        let playing = TraySnapshot {
            has_track: true,
            track_label: "Bairan — Banjaare".into(),
            ..Default::default()
        };
        assert_eq!(format_tooltip(&playing), "Bairan — Banjaare");
    }

    #[test]
    fn menu_label_follows_window_visibility() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
        let online = Arc::new(AtomicBool::new(true));
        let mut tray = NatkiTray {
            snapshot: TraySnapshot {
                window_visible: true,
                hide_icon: true,
                ..Default::default()
            },
            cmd_tx: tx,
            wake,
            online,
        };
        crate::i18n::set_choice("en");
        let label = |items: Vec<MenuItem<NatkiTray>>| match items.into_iter().next() {
            Some(MenuItem::Standard(item)) => item.label,
            _ => panic!("expected first item to be standard menu item"),
        };
        assert_eq!(label(tray.menu()), "Hide Natki");
        tray.snapshot.window_visible = false;
        assert_eq!(label(tray.menu()), "Show Natki");
    }
}
