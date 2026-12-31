// the shell's side of the desktop tray icon and the optional gnome top bar buttons, so closing the window can keep the music going

use super::{settings_prefs, Shell, WindowRequest};
#[cfg(target_os = "linux")]
use crate::gnome_panel::{GnomePanel, SyncMode};
use crate::tray::{TrayCommand, TrayService, TraySnapshot};

pub(crate) struct TrayState {
    service: Option<TrayService>,
    #[cfg(target_os = "linux")]
    gnome_panel: GnomePanel,
    #[cfg(target_os = "linux")]
    panel_extension_active: bool,
    // the top bar setting is applied once, when the saved settings first arrive
    #[cfg(target_os = "linux")]
    synced_top_bar_pref: bool,
    // the token the tray handed over with a show, so wayland lets the window take focus
    activation_token: Option<String>,
    window_visible: bool,
    last_sent: Option<TraySnapshot>,
    #[cfg(windows)]
    thumb_bar: Option<crate::thumb_bar::ThumbBar>,
}

impl Default for TrayState {
    fn default() -> Self {
        Self {
            service: None,
            #[cfg(target_os = "linux")]
            gnome_panel: GnomePanel::new(),
            #[cfg(target_os = "linux")]
            panel_extension_active: false,
            #[cfg(target_os = "linux")]
            synced_top_bar_pref: false,
            activation_token: None,
            window_visible: false,
            last_sent: None,
            #[cfg(windows)]
            thumb_bar: None,
        }
    }
}

impl Shell {
    pub fn start_tray(&mut self) {
        self.tray.window_visible = true;
        #[cfg(target_os = "linux")]
        self.tray.gnome_panel.sync(SyncMode::ProbeOnly, self.wake.clone());
        let initial = self.tray_snapshot();
        self.tray.last_sent = Some(initial.clone());
        self.tray.service = Some(TrayService::start(self.wake.clone(), initial));
    }

    // the same three buttons the tray menu has, on the taskbar
    #[cfg(windows)]
    pub fn start_thumb_bar(&mut self, hwnd: Option<*mut std::ffi::c_void>) {
        self.tray.thumb_bar = hwnd.and_then(|hwnd| crate::thumb_bar::ThumbBar::start(hwnd, self.wake.clone()));
        self.sync_thumb_bar();
    }

    #[cfg(windows)]
    fn sync_thumb_bar(&mut self) {
        let can = !self.profiles.gate && self.current.is_some();
        let shown = crate::thumb_bar::Shown { playing: self.playing(), can_prev: can, can_play: can, can_next: can && self.can_go_next(), lang: crate::i18n::active() };
        if let Some(bar) = self.tray.thumb_bar.as_mut() {
            bar.show(shown);
        }
    }

    // closing only hides the window when the setting is on and a tray icon is actually there to bring it back
    pub fn should_close_to_tray(&self) -> bool {
        settings_prefs::close_to_tray_enabled(&self.settings) && self.tray.service.as_ref().is_some_and(TrayService::is_online)
    }

    pub fn take_tray_activation_token(&mut self) -> Option<String> {
        self.tray.activation_token.take()
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn top_bar_extension_active(&self) -> bool {
        self.tray.panel_extension_active
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn set_top_bar_controls(&mut self, enable: bool) {
        self.tray.synced_top_bar_pref = true;
        self.tray.gnome_panel.sync(SyncMode::SetEnabled(enable), self.wake.clone());
    }

    // turns the top bar buttons back on at startup for someone who had them on, once the saved settings land
    #[cfg(target_os = "linux")]
    pub(crate) fn sync_top_bar_pref_once(&mut self) {
        if self.tray.service.is_none() || self.tray.synced_top_bar_pref {
            return;
        }
        self.tray.synced_top_bar_pref = true;
        if settings_prefs::top_bar_controls_enabled(&self.settings) {
            self.tray.gnome_panel.sync(SyncMode::StartupEnable, self.wake.clone());
        }
    }

    pub fn set_tray_window_visible(&mut self, visible: bool) {
        self.tray.window_visible = visible;
        self.sync_tray();
    }

    // picks up the top bar extension's state and runs what the tray menu asked for
    pub(crate) fn poll_tray(&mut self) {
        #[cfg(target_os = "linux")]
        {
        let updates: Vec<_> = self.tray.gnome_panel.poll_updates().collect();
        let mut panel_changed = false;
        for update in updates {
            if self.tray.panel_extension_active != update.active {
                self.tray.panel_extension_active = update.active;
                panel_changed = true;
            }
            if let Some(msg) = update.toast {
                self.toast(msg);
            }
        }
        if panel_changed {
            self.sync_tray();
        }
        }
        let Some(service) = self.tray.service.as_mut() else { return };
        let cmds: Vec<TrayCommand> = service.poll_commands().collect();
        #[cfg(windows)]
        let cmds: Vec<TrayCommand> = cmds.into_iter().chain(self.tray.thumb_bar.iter().flat_map(|bar| bar.presses())).collect();
        for cmd in cmds {
            match cmd {
                TrayCommand::ShowWindow(token) => {
                    self.tray.activation_token = token;
                    self.window_request = Some(WindowRequest::Show);
                }
                TrayCommand::HideWindow => self.window_request = Some(WindowRequest::Hide),
                TrayCommand::ToggleWindow(token) => self.window_request = Some(toggle_window_request(&mut self.tray, token)),
                TrayCommand::Quit => self.window_request = Some(WindowRequest::Quit),
                _ if self.profiles.gate => {}
                TrayCommand::PlayPause => self.toggle_play(),
                TrayCommand::Next => self.next(),
                TrayCommand::Previous => self.previous(),
            }
        }
    }

    // sends the tray the player's state whenever what its menu shows changed
    pub(crate) fn sync_tray(&mut self) {
        #[cfg(windows)]
        self.sync_thumb_bar();
        if self.tray.service.is_none() {
            return;
        }
        let snapshot = self.tray_snapshot();
        if self.tray.last_sent.as_ref() == Some(&snapshot) {
            return;
        }
        self.tray.last_sent = Some(snapshot.clone());
        if let Some(service) = &self.tray.service {
            service.publish(snapshot);
        }
    }

    fn tray_snapshot(&self) -> TraySnapshot {
        let has_track = self.current.is_some();
        let track_label = self
            .current
            .as_ref()
            .map(|s| {
                let artists = s.artist_names();
                if artists.is_empty() { s.title.clone() } else { format!("{} — {artists}", s.title) }
            })
            .unwrap_or_default();
        TraySnapshot {
            window_visible: self.tray.window_visible,
            playing: self.playing(),
            has_track,
            track_label,
            can_next: self.can_go_next(),
            can_prev: has_track,
            can_control: !self.profiles.gate,
            #[cfg(target_os = "linux")]
            hide_icon: self.tray.panel_extension_active,
            #[cfg(windows)]
            hide_icon: false,
            lang: crate::i18n::active(),
        }
    }
}

// a click on the tray icon hides a window that's showing and brings back one that isn't
fn toggle_window_request(tray: &mut TrayState, token: Option<String>) -> WindowRequest {
    if tray.window_visible {
        WindowRequest::Hide
    } else {
        tray.activation_token = token;
        WindowRequest::Show
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_window_hides_whenever_window_is_visible() {
        let mut tray = TrayState { window_visible: true, ..Default::default() };
        assert_eq!(toggle_window_request(&mut tray, Some("tok-1".into())), WindowRequest::Hide);
        assert_eq!(tray.activation_token, None);

        tray.window_visible = false;
        assert_eq!(toggle_window_request(&mut tray, Some("tok-2".into())), WindowRequest::Show);
        assert_eq!(tray.activation_token.as_deref(), Some("tok-2"));
    }
}
