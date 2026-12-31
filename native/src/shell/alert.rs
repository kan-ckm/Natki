// a small centred card that says what happened and offers what to do next, for playback errors, updates and anything that shouldn't just be a toast

use super::Shell;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{accent, accent_ink, bold, border_glass, border_subtle, font, panel, surface, surface_hover, text_color, text_secondary};
use crate::ui::{col, div, icon, id, id_at, row, text, El, Ui};
use crate::widgets::{bounce, hover};

// Apple dark-mode system red reserved strictly for actual error glyphs inside a neutral macOS-style emblem
const SYS_RED: Color = Color::hex(0xff453a);
const WIDTH: f32 = 420.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum AlertTone {
    Info,
    Warn,
    Error,
}

impl AlertTone {
    fn glyph_color(self) -> Color {
        match self {
            Self::Info | Self::Warn => text_color(),
            Self::Error => SYS_RED,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum AlertAction {
    Retry,
    Skip,
    SignInYouTube,
    EnableYouTubePlayback,
    SwitchIpVersion,
    ResetYouTubeSession,
    Dismiss,
}

impl AlertAction {
    fn label(self) -> &'static str {
        match self {
            Self::Retry => "Try again",
            Self::Skip => "Next song",
            Self::SignInYouTube => "Sign in YouTube Music",
            Self::EnableYouTubePlayback => "Enable YouTube playback",
            Self::SwitchIpVersion => "Switch IPv4 / IPv6",
            Self::ResetYouTubeSession => "Reset session",
            Self::Dismiss => "OK",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Alert {
    pub tone: AlertTone,
    pub icon: &'static str,
    pub title: String,
    pub message: String,
    // the last one is the main button, drawn with the theme accent
    pub actions: Vec<AlertAction>,
}

impl Alert {
    pub fn styled(
        tone: AlertTone,
        icon: &'static str,
        title: impl Into<String>,
        message: impl Into<String>,
        actions: Vec<AlertAction>,
    ) -> Self {
        Self { tone, icon, title: title.into(), message: message.into(), actions }
    }
}

// the popup over everything, for a song that couldn't play or an update
#[derive(Default)]
pub(crate) struct Alerts {
    pub(super) open: Option<Alert>,
    // the copy it fades out with
    shown: Option<Alert>,
    // where in the queue the song it's about sits
    song: Option<usize>,
    // the last playback error already raised, so the same one isn't raised every frame
    reported: Option<String>,
}

impl Alerts {
    pub(super) fn raise(&mut self, alert: Alert) {
        self.open = Some(alert);
    }

    pub(super) fn raise_about(&mut self, song: usize, alert: Alert) {
        self.song = Some(song);
        self.open = Some(alert);
    }

    // closes it and says which song it was about
    pub(super) fn dismiss(&mut self) -> Option<usize> {
        self.open = None;
        self.song.take()
    }

    // another song starts, so news about the last one is over, while an update's popup stays
    pub(super) fn song_starts(&mut self) {
        if self.song.is_some() {
            self.dismiss();
        }
        self.reported = None;
    }

    // whether this playback error hasn't been raised yet
    pub(super) fn is_new_error(&mut self, message: &str) -> bool {
        let new = self.reported.as_deref() != Some(message);
        if new {
            self.reported = Some(message.to_string());
        }
        new
    }

    pub(super) fn forget_error(&mut self) {
        self.reported = None;
    }
}

// which button was pressed this frame if any, and a click on the dim around the card counts as dismiss
pub(super) fn clicked(shell: &Shell, ui: &Ui) -> Option<AlertAction> {
    let alert = shell.alerts.open.as_ref()?;
    if ui.clicked(id("alert-scrim")) {
        return Some(AlertAction::Dismiss);
    }
    alert.actions.iter().enumerate().find(|(i, _)| ui.clicked(id_at("alert-btn", *i))).map(|(_, a)| *a)
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32) {
    let anim = super::settings_prefs::animations_enabled(&shell.settings);
    let dur = if !anim {
        0.0
    } else if shell.alerts.open.is_some() {
        0.34
    } else {
        0.22
    };
    let open = ui.flag(id("alert"), shell.alerts.open.is_some(), dur);
    if open < 0.001 {
        if shell.alerts.open.is_none() {
            shell.alerts.shown = None;
        }
        return;
    }
    // the card stays readable while it fades out, so it keeps the last words it showed
    if let Some(alert) = &shell.alerts.open {
        shell.alerts.shown = Some(alert.clone());
    }
    let Some(alert) = shell.alerts.shown.clone() else { return };
    let full = Rect::new(0.0, 0.0, w, h);
    scene.fill(full, 0.0, Color::BLACK.with_alpha(0.5 * open));
    ui.render(scene, text_system, div().id(id("alert-scrim")).w_full().h_full(), full);

    let badge = row()
        .size(44.0, 44.0)
        .radius(13.0)
        .center()
        .bg(surface())
        .stroke(1.0, border_subtle())
        .scale(0.86 + 0.14 * open)
        .child(icon(alert.icon, 20.0, alert.tone.glyph_color()));

    let count = alert.actions.len();
    let mut buttons = row().w_full().gap(8.0).wrap().margin(18.0, 0.0, 0.0, 0.0);
    for (i, action) in alert.actions.iter().enumerate() {
        buttons = buttons.child(button(ui, i, action.label(), i + 1 == count));
    }
    let card = col()
        .id(id("alert-card"))
        .w(WIDTH)
        .p(22.0)
        .gap(6.0)
        .radius(30.0)
        .bg(panel())
        .stroke(1.0, border_glass())
        .shadow(24.0, 70.0, Color::BLACK.with_alpha(0.5 * open * open))
        .opacity(open)
        .scale(0.94 + 0.06 * open)
        .offset(0.0, 12.0 * (1.0 - open))
        .child(badge.margin(0.0, 0.0, 10.0, 0.0))
        .child(text(crate::i18n::tr(alert.title.as_str().into()), bold(19.0, text_color()).tracking(-0.02)))
        .child(text(crate::i18n::tr(alert.message.as_str().into()), font(14.0, text_secondary()).line_height(1.38)))
        .child(buttons);
    let layer = row().w_full().h_full().center().child(card);
    ui.render(scene, text_system, layer, full);
}

fn button<'a>(ui: &mut Ui, index: usize, label: &'static str, main: bool) -> El<'a> {
    let me = id_at("alert-btn", index);
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.02, 0.95);
    let (bg, fg) = if main {
        (accent().with_alpha(0.92 + 0.08 * lit), accent_ink())
    } else {
        (surface_hover().with_alpha(0.82 + 0.18 * lit), text_color())
    };
    row()
        .id(me)
        .grow(1.0)
        .min_w(110.0)
        .h(42.0)
        .px(12.0)
        .radius(21.0)
        .center()
        .bg(bg)
        .scale(press)
        .child(text(label, bold(14.0, fg)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn popup() -> Alert {
        Alert::styled(AlertTone::Warn, "info", "Title", "Message", vec![AlertAction::Dismiss])
    }

    #[test]
    fn a_new_song_only_closes_news_about_the_last_one() {
        let mut alerts = Alerts::default();
        alerts.raise_about(3, popup());
        alerts.song_starts();
        assert!(alerts.open.is_none());

        alerts.raise(popup());
        alerts.song_starts();
        assert!(alerts.open.is_some());
        assert_eq!(alerts.dismiss(), None);
    }

    #[test]
    fn the_same_error_is_raised_once_until_a_song_starts() {
        let mut alerts = Alerts::default();
        assert!(alerts.is_new_error("no sound"));
        assert!(!alerts.is_new_error("no sound"));
        assert!(alerts.is_new_error("no network"));
        alerts.song_starts();
        assert!(alerts.is_new_error("no network"));
    }
}
