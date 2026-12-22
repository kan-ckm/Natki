// the windows tray icon and its menu, so mochy can keep playing with the window closed
// the icon lives on the main thread, where winit's win32 message loop delivers its clicks

use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

pub use crate::tray_types::{TrayCommand, TraySnapshot};

const ID_TOGGLE: &str = "mochy-toggle";
const ID_PLAY: &str = "mochy-play";
const ID_NEXT: &str = "mochy-next";
const ID_PREV: &str = "mochy-prev";
const ID_QUIT: &str = "mochy-quit";

pub struct TrayService {
    // none when the icon couldn't be made, which keeps is_online false so closing still quits
    icon: Option<TrayIcon>,
    cmd_rx: Receiver<TrayCommand>,
}

impl TrayService {
    pub fn start(wake: Arc<dyn Fn() + Send + Sync>, initial: TraySnapshot) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();

        let (tx, wake_click) = (cmd_tx.clone(), wake.clone());
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            let cmd = match event {
                TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } => {
                    TrayCommand::ToggleWindow(None)
                }
                TrayIconEvent::Click { button: MouseButton::Middle, button_state: MouseButtonState::Up, .. } => {
                    TrayCommand::PlayPause
                }
                _ => return,
            };
            if tx.send(cmd).is_ok() {
                wake_click();
            }
        }));
        let menu_wake = wake.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let cmd = match event.id.0.as_str() {
                ID_TOGGLE => TrayCommand::ToggleWindow(None),
                ID_PLAY => TrayCommand::PlayPause,
                ID_NEXT => TrayCommand::Next,
                ID_PREV => TrayCommand::Previous,
                ID_QUIT => TrayCommand::Quit,
                _ => return,
            };
            if cmd_tx.send(cmd).is_ok() {
                menu_wake();
            }
        })));

        let icon = load_icon().and_then(|icon| {
            TrayIconBuilder::new()
                .with_icon(icon)
                .with_tooltip(format_tooltip(&initial))
                .with_menu(Box::new(build_menu(&initial)))
                .with_menu_on_left_click(false)
                .build()
                .ok()
        });
        Self { icon, cmd_rx }
    }

    pub fn is_online(&self) -> bool {
        self.icon.is_some()
    }

    pub fn poll_commands(&mut self) -> impl Iterator<Item = TrayCommand> + '_ {
        std::iter::from_fn(move || self.cmd_rx.try_recv().ok())
    }

    pub fn publish(&self, snapshot: TraySnapshot) {
        let Some(icon) = &self.icon else { return };
        icon.set_menu(Some(Box::new(build_menu(&snapshot))));
        let _ = icon.set_tooltip(Some(format_tooltip(&snapshot)));
    }
}

impl Drop for TrayService {
    fn drop(&mut self) {
        TrayIconEvent::set_event_handler(None::<fn(TrayIconEvent)>);
        MenuEvent::set_event_handler(None);
    }
}

// the exe's own icon, which build.rs embeds from assets/app-icons/icon.ico as resource 1
fn load_icon() -> Option<Icon> {
    Icon::from_resource(1, None).ok().or_else(|| {
        let decoded = image::load_from_memory(include_bytes!("../assets/app-icons/128x128@2x.png")).ok()?.to_rgba8();
        let (width, height) = decoded.dimensions();
        Icon::from_rgba(decoded.into_raw(), width, height).ok()
    })
}

fn build_menu(s: &TraySnapshot) -> Menu {
    let menu = Menu::new();
    if s.has_track && !s.track_label.is_empty() {
        let label = escape_menu_label(&truncate_label(&s.track_label, 48));
        let _ = menu.append(&MenuItem::new(label, false, None));
        let _ = menu.append(&PredefinedMenuItem::separator());
    }
    let toggle = crate::i18n::tr_str(if s.window_visible { "Hide Mochy" } else { "Show Mochy" });
    let _ = menu.append(&MenuItem::with_id(ID_TOGGLE, toggle, true, None));
    let _ = menu.append(&PredefinedMenuItem::separator());
    let play = crate::i18n::tr_str(if s.playing { "Pause" } else { "Play" });
    let _ = menu.append(&MenuItem::with_id(ID_PLAY, play, s.can_control && s.has_track, None));
    let _ = menu.append(&MenuItem::with_id(ID_NEXT, crate::i18n::tr_str("Next"), s.can_control && s.can_next, None));
    let _ = menu.append(&MenuItem::with_id(ID_PREV, crate::i18n::tr_str("Previous"), s.can_control && s.can_prev, None));
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&MenuItem::with_id(ID_QUIT, crate::i18n::tr_str("Quit"), true, None));
    menu
}

// win32 menus read & as an underline marker, so a literal one has to be doubled
fn escape_menu_label(label: &str) -> String {
    label.replace('&', "&&")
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

// win32 tooltips stop at 127 characters
fn format_tooltip(s: &TraySnapshot) -> String {
    if s.has_track && !s.track_label.is_empty() {
        truncate_label(&s.track_label, 120)
    } else {
        "Mochy Music".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_menu_label_doubles_ampersands() {
        assert_eq!(escape_menu_label("Tom & Jerry"), "Tom && Jerry");
    }

    #[test]
    fn truncate_label_clips_long_titles() {
        assert_eq!(truncate_label("Short title", 20), "Short title");
        assert_eq!(truncate_label("Very long song name here", 9), "Very long…");
    }

    #[test]
    fn tooltip_falls_back_when_stopped() {
        assert_eq!(format_tooltip(&TraySnapshot::default()), "Mochy Music");
        let playing = TraySnapshot { has_track: true, track_label: "Song — Artist".into(), ..Default::default() };
        assert_eq!(format_tooltip(&playing), "Song — Artist");
    }
}
