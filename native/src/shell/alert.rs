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

    #[allow(dead_code)]
    pub fn problem(title: impl Into<String>, message: impl Into<String>, actions: Vec<AlertAction>) -> Self {
        Self::styled(AlertTone::Error, "info", title, message, actions)
    }
}

// which button was pressed this frame if any, and a click on the dim around the card counts as dismiss
pub(super) fn clicked(shell: &Shell, ui: &Ui) -> Option<AlertAction> {
    let alert = shell.alert.as_ref()?;
    if ui.clicked(id("alert-scrim")) {
        return Some(AlertAction::Dismiss);
    }
    alert.actions.iter().enumerate().find(|(i, _)| ui.clicked(id_at("alert-btn", *i))).map(|(_, a)| *a)
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32) {
    let anim = super::settings_prefs::animations_enabled(&shell.settings);
    let dur = if !anim {
        0.0
    } else if shell.alert.is_some() {
        0.34
    } else {
        0.22
    };
    let open = ui.flag(id("alert"), shell.alert.is_some(), dur);
    if open < 0.001 {
        if shell.alert.is_none() {
            shell.alert_shown = None;
        }
        return;
    }
    // the card stays readable while it fades out, so it keeps the last words it showed
    if let Some(alert) = &shell.alert {
        shell.alert_shown = Some(alert.clone());
    }
    let Some(alert) = shell.alert_shown.clone() else { return };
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
