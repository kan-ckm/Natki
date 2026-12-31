// a floating glass capsule at the foot of the page with a bare Apple HIG glyph, hover-pause, and smooth fade-out

use super::settings_prefs::blur_enabled;
use super::Shell;
use std::time::Duration;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{border_glass, font, glass_tint, panel, text_color, DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION};
use crate::ui::{icon, id, row, text, Ui};
use crate::widgets::icon_button;

// Apple dark-mode system colors reserved strictly for bare Warn/Error glyphs (no tinted circle/ring)
const SYS_ORANGE: Color = Color::hex(0xff9f0a);
const SYS_RED: Color = Color::hex(0xff453a);

const SHORT_SECS: f32 = 3.4;
const INFO_SECS: f32 = 4.0;
const WARN_SECS: f32 = 5.0;
const ERROR_SECS: f32 = 5.5;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ToastTone {
    Success,
    Info,
    Warn,
    Error,
}

impl ToastTone {
    fn secs(self) -> f32 {
        match self {
            Self::Success => SHORT_SECS,
            Self::Info => INFO_SECS,
            Self::Warn => WARN_SECS,
            Self::Error => ERROR_SECS,
        }
    }

    pub(crate) fn glyph_color(self) -> Color {
        match self {
            Self::Success | Self::Info => text_color().with_alpha(0.90),
            Self::Warn => SYS_ORANGE,
            Self::Error => SYS_RED,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ToastItem {
    pub message: String,
    pub tone: ToastTone,
    pub icon: &'static str,
    pub duration: f32,
}

// the message on screen, when it first showed, and the copy it fades out with
#[derive(Default)]
pub(crate) struct Toasts {
    now: Option<(ToastItem, Option<f32>)>,
    pub(super) shown: Option<ToastItem>,
}

impl Toasts {
    pub(super) fn is_showing(&self) -> bool {
        self.now.is_some()
    }

    // how long until it has to be drawn again to go away, zero until its first frame
    pub(super) fn next_wake(&self, time: f32) -> Option<Duration> {
        let (item, shown) = self.now.as_ref()?;
        Some(shown.map_or(Duration::ZERO, |since| Duration::from_secs_f32((item.duration + 0.05 - (time - since)).max(0.0))))
    }

    // hovering keeps it from running out
    fn tick(&mut self, now: f32, hovered: bool) {
        let Some((item, shown)) = &mut self.now else { return };
        if hovered {
            *shown = Some(now);
        }
        let over = now - *shown.get_or_insert(now) > item.duration;
        if over {
            self.now = None;
        } else {
            self.shown = Some(item.clone());
        }
    }
}

impl Shell {
    // classify on the original english key before translating so tones/icons stay consistent across languages
    pub(crate) fn toast(&mut self, message: String) {
        let (tone, icon, duration) = classify_toast(&message);
        self.show_toast(message, tone, icon, duration);
    }

    // for messages that name a song, whose title shouldn't be read for the tone
    pub(crate) fn toast_as(&mut self, message: String, tone: ToastTone, icon: &'static str) {
        self.show_toast(message, tone, icon, tone.secs());
    }

    fn show_toast(&mut self, message: String, tone: ToastTone, icon: &'static str, duration: f32) {
        let text = crate::i18n::tr(message.into()).into_owned();
        self.toasts.now = Some((ToastItem { message: text, tone, icon, duration }, None));
    }
}

pub(crate) fn classify_toast(msg: &str) -> (ToastTone, &'static str, f32) {
    let lower = msg.to_ascii_lowercase();
    let has_any = |keys: &[&str]| keys.iter().any(|k| lower.contains(k));

    if has_any(&[
        "couldn't",
        "failed",
        "invalid",
        "error",
        "didn't match",
        "broken",
        "damaged",
        "unreachable",
    ]) {
        let ic = if has_any(&["passcode", "auth", "token", "cookie", "session"]) {
            "lock"
        } else {
            "info"
        };
        return (ToastTone::Error, ic, ERROR_SECS);
    }

    if has_any(&[
        "first",
        "empty",
        "bot",
        "paused",
        "limiting",
        "wait ",
        "nothing here",
        "aren't any",
        "no songs",
        "isn't around",
        "doesn't have",
        "isn't part",
        "don't have",
        "no download",
        "expired",
        "oops",
    ]) {
        let ic = if has_any(&["wait ", "bot", "paused", "limiting"]) {
            "clock"
        } else if has_any(&["token", "cookie", "passcode", "expired"]) {
            "lock"
        } else if has_any(&["lyrics"]) {
            "lyrics"
        } else {
            "info"
        };
        return (ToastTone::Warn, ic, WARN_SECS);
    }

    if has_any(&[
        "copied",
        "dropped",
        "connected",
        "paired",
        "imported",
        "exported",
        "merged",
        "restored",
        "synced",
        "upgraded",
        "pinned",
        "undid",
        "marked",
        "applied",
        "saved",
        "updated",
        "added",
        "indexed",
        "cleared",
        "removed",
        "unlinked",
        "reset",
        "all set",
        "look good",
        "new release",
        "up to date",
        "following ",
        "unfollowed ",
        "already",
        "is on",
        "up next",
        "play next",
        "playing again",
        "will play",
    ]) {
        let ic = if has_any(&["copied", "dropped", "link"]) {
            "link"
        } else if has_any(&["lyrics"]) {
            "lyrics"
        } else if has_any(&["queue", "up next", "play next", "playing again", "will play"]) {
            "queueMusic"
        } else if has_any(&["download", "offline", "saved"]) {
            "download"
        } else if has_any(&["paired", "device"]) {
            "phone"
        } else if has_any(&["is on"]) {
            "play"
        } else {
            "check"
        };
        return (ToastTone::Success, ic, SHORT_SECS);
    }

    let ic = if has_any(&["sleep", "timer"]) {
        "clock"
    } else if has_any(&["radio"]) {
        "radio"
    } else if has_any(&["sync", "copying", "download"]) {
        "download"
    } else if has_any(&["playing on", "playing from", "computer"]) {
        "phone"
    } else if has_any(&["switched to ip"]) {
        "link"
    } else {
        "music"
    };
    (ToastTone::Info, ic, INFO_SECS)
}

// updates hover-pause countdown and close clicks for either the standalone capsule or the Dynamic Island bay
pub(crate) fn tick(shell: &mut Shell, ui: &Ui, now: f32, hover_id: crate::ui::Id) {
    if ui.clicked(id("toast-close")) {
        shell.toasts.now = None;
    }
    shell.toasts.tick(now, ui.hovered(hover_id));
}

// foot is where whatever floats at the bottom of the page begins, and the toast sits just above it
pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, main: Rect, foot: f32, now: f32) {
    tick(shell, ui, now, id("toast-pill"));
    let on = ui.flag(id("toast"), shell.toasts.is_showing(), if shell.toasts.is_showing() { 0.32 } else { 0.22 });
    if on < 0.001 {
        if !shell.toasts.is_showing() {
            shell.toasts.shown = None;
        }
        return;
    }
    let Some(item) = shell.toasts.shown.clone() else { return };

    // bare 15px glyph beside 13px text (matches adjacent text weight; no colored halo/ring)
    let glyph = icon(item.icon, 15.0, item.tone.glyph_color()).no_shrink();

    let glass_on = blur_enabled(&shell.settings);
    let mut pill = row()
        .id(id("toast-pill"))
        .gap(9.0)
        .pad(9.0, 10.0, 9.0, 15.0)
        .radius(20.0)
        .max_w(560.0)
        .bg(if glass_on { glass_tint() } else { panel() })
        .stroke(1.0, border_glass())
        .shadow(12.0, 32.0, Color::BLACK.with_alpha(0.42 * on * on))
        .opacity(on)
        .scale(0.96 + 0.04 * on)
        .offset(0.0, 12.0 * (1.0 - on))
        .child(glyph)
        .child(text(item.message, font(13.0, text_color()).lines(2)).min_w(0.0))
        .child(icon_button(ui, id("toast-close"), "close", (12.0, 12.0), 28.0, 0.7));
    if glass_on {
        pill = pill.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.85);
    }
    let bar = row().w_full().justify_center().px(24.0).child(pill);
    ui.render(scene, text_system, bar, Rect::new(main.x, foot - 78.0, main.w, 54.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_toast_leaves_on_time_with_nothing_else_drawing() {
        let mut toasts = Toasts::default();
        assert_eq!(toasts.next_wake(0.0), None);
        toasts.now = Some((ToastItem { message: "Saved.".into(), tone: ToastTone::Success, icon: "check", duration: SHORT_SECS }, None));
        assert_eq!(toasts.next_wake(10.0), Some(Duration::ZERO));

        toasts.tick(10.0, false);
        let left = toasts.next_wake(10.0).expect("on screen").as_secs_f32();
        toasts.tick(10.0 + left, false);
        assert!(!toasts.is_showing() && toasts.shown.is_some());
    }

    #[test]
    fn hovering_keeps_a_toast() {
        let mut toasts = Toasts::default();
        toasts.now = Some((ToastItem { message: "Saved.".into(), tone: ToastTone::Success, icon: "check", duration: SHORT_SECS }, None));
        toasts.tick(0.0, false);
        toasts.tick(9.0, true);
        assert!(toasts.is_showing());
        toasts.tick(9.0 + SHORT_SECS + 0.1, false);
        assert!(!toasts.is_showing());
    }

    #[test]
    fn classify_toast_assigns_expected_tones_and_icons() {
        let (t, ic, _) = classify_toast("Link copied.");
        assert_eq!((t, ic), (ToastTone::Success, "link"));

        let (t, ic, _) = classify_toast("Connected to Spotify.");
        assert_eq!((t, ic), (ToastTone::Success, "check"));
        assert_ne!(ic, "sparkles");

        let (t, ic, _) = classify_toast("Following Sơn Tùng M-TP.");
        assert_eq!((t, ic), (ToastTone::Success, "check"));

        let (t, ic, _) = classify_toast("Unfollowed Sơn Tùng M-TP.");
        assert_eq!((t, ic), (ToastTone::Success, "check"));

        let (t, ic, _) = classify_toast("New release from Sơn Tùng M-TP.");
        assert_eq!((t, ic), (ToastTone::Success, "check"));

        let (t, ic, _) = classify_toast("All followed artists are up to date.");
        assert_eq!((t, ic), (ToastTone::Success, "check"));

        let (t, ic, _) = classify_toast("Switched to IPv4. Retrying...");
        assert_eq!((t, ic), (ToastTone::Info, "link"));

        let (t, ic, _) = classify_toast("Starting radio.");
        assert_eq!((t, ic), (ToastTone::Info, "radio"));

        let (t, ic, _) = classify_toast("Nothing here to play yet.");
        assert_eq!((t, ic), (ToastTone::Warn, "info"));

        let (t, ic, _) = classify_toast("Sleep timer finished.");
        assert_eq!((t, ic), (ToastTone::Info, "clock"));

        let (t, ic, _) = classify_toast("Couldn't copy link. Try again.");
        assert_eq!((t, ic), (ToastTone::Error, "info"));
    }
}
