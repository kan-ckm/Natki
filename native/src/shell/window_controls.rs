// windows and linux draw their own minimise, maximise and close in a floating glass pill at the top right

use super::Shell;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{border_subtle, surface_hover};
use crate::ui::{icon, id, row, Curve, Id, Ui};
use crate::widgets::{bounce, hover};

const BUTTON: f32 = 24.0;
const GAP: f32 = 4.0;
const PAD_X: f32 = 4.0;
const PAD_Y: f32 = 3.0;
const TOP: f32 = 12.0;
const RIGHT: f32 = 14.0;
const CAPSULE_W: f32 = BUTTON * 3.0 + GAP * 2.0 + PAD_X * 2.0;
const CAPSULE_H: f32 = BUTTON + PAD_Y * 2.0;
const CAPSULE_BG: Color = Color::rgba(16.0 / 255.0, 16.0 / 255.0, 18.0 / 255.0, 0.86);
const CLOSE_RED: Color = Color::hex(0xe5484d);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WindowRequest {
    Minimize,
    ToggleMaximize,
    ToggleFullscreen,
    ExitFullscreen,
    Close,
    // quits even when closing only hides to the tray, for the tray's quit, profile switches and updates
    Quit,
    // opens or closes the floating miniplayer window alongside the main window
    OpenMiniPlayer { width: u32, height: u32, pinned: bool },
    CloseMiniPlayer { focus_main: bool },
    SetMiniPinned(bool),
    ResizeMiniPlayer { width: u32, height: u32 },
    // the tray icon shows or hides the window
    #[cfg(any(target_os = "linux", windows))]
    Show,
    #[cfg(any(target_os = "linux", windows))]
    Hide,
}

// where the pill ends at the top and starts from the window's right edge, so headers can clear it cleanly
pub(crate) const BOTTOM: f32 = TOP + CAPSULE_H;
pub(crate) const LEFT_FROM_RIGHT: f32 = CAPSULE_W + RIGHT;

fn shown(shell: &Shell) -> bool {
    !shell.mac && !crate::system::MOBILE
}

pub(super) fn clicks(shell: &mut Shell, ui: &Ui) {
    if !shown(shell) {
        return;
    }
    if ui.clicked(id("win-min")) {
        shell.window_request = Some(WindowRequest::Minimize);
    }
    if ui.clicked(id("win-max")) {
        shell.window_request = Some(WindowRequest::ToggleMaximize);
    }
    if ui.clicked(id("win-close")) {
        shell.window_request = Some(WindowRequest::Close);
    }
}

pub(super) fn draw(shell: &Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32) {
    if !shown(shell) {
        return;
    }
    let near = ui.input.pointer.is_some_and(|(x, y)| x > w - CAPSULE_W - RIGHT - 40.0 && y < TOP + CAPSULE_H + 36.0);
    let target_alpha = if shell.full_open && !near { 0.34 } else { 1.0 };
    let alpha = ui.anim(id("win-controls-alpha"), target_alpha, 0.24, Curve::Ios);
    let max_glyph = if shell.maximized || shell.fullscreen { "winRestore" } else { "winMax" };
    let bar = row()
        .gap(GAP)
        .pad(PAD_Y, PAD_X, PAD_Y, PAD_X)
        .radius(CAPSULE_H * 0.5)
        .bg(CAPSULE_BG)
        .stroke(1.0, border_subtle())
        .opacity(alpha)
        .child(button(ui, id("win-min"), "winMin", false))
        .child(button(ui, id("win-max"), max_glyph, false))
        .child(button(ui, id("win-close"), "winClose", true));
    ui.render(scene, text_system, bar, Rect::new(w - CAPSULE_W - RIGHT, TOP, CAPSULE_W, CAPSULE_H));
}

fn button<'a>(ui: &mut Ui, me: Id, glyph: &'static str, close: bool) -> crate::ui::El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.88);
    let bg = if close { CLOSE_RED.with_alpha(0.92 * lit) } else { surface_hover().with_alpha(lit) };
    row()
        .id(me)
        .size(BUTTON, BUTTON)
        .radius(BUTTON * 0.5)
        .center()
        .bg(bg)
        .scale(press)
        .child(icon(glyph, 11.0, Color::WHITE.with_alpha(0.80 + 0.20 * lit)))
}
