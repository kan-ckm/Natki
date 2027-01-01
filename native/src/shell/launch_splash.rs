// the launch splash: the notes go once round the natki planet, colouring its ring, over a greeting, then it flies into the top-left rail

use super::settings_prefs::{animations_enabled, profile_name};
use super::Shell;
use crate::gfx::{Align, Color, Fill, Rect, Scene, TextSystem};
use crate::pages::home::Feed;
use crate::planet::{self, Look};
use crate::theme::{bg, bold, text_color};
use crate::ui::{div, id, row, text_raw, Curve, Ui};

const MIN_HOLD_SECS: f32 = 1.55;
const MAX_READY_WAIT_SECS: f32 = 2.60;
const HARD_TIMEOUT_SECS: f32 = 3.20;

const LOGO_IN_SECS: f32 = 0.42;
const TEXT_IN_SECS: f32 = 0.40;
const TEXT_FADE_OUT_SECS: f32 = 0.30;
const MORPH_DELAY_SECS: f32 = 0.18;
const MORPH_DUR_SECS: f32 = 0.64;
const EXIT_TOTAL_SECS: f32 = MORPH_DELAY_SECS + MORPH_DUR_SECS;

// whole pixels to a cell
const LOGO_START_SIZE: f32 = 288.0;
// how far above the middle of the window it hangs, with the greeting under it
const LOGO_UP: f32 = 72.0;
// how long the lap takes, just under the shortest hold so it's seen to finish. the first run opens with it too
pub(super) const LAP_SECS: f32 = 1.5;

// where the logo stands before it goes anywhere. the first run picks the planet up from here
pub(super) fn logo_box(w: f32, h: f32) -> Rect {
    Rect::new((w - LOGO_START_SIZE) * 0.5, h * 0.5 - LOGO_UP - LOGO_START_SIZE * 0.5, LOGO_START_SIZE, LOGO_START_SIZE)
}

#[derive(Default)]
pub(crate) struct LaunchSplash {
    started_at: Option<f32>,
    text_ready_at: Option<f32>,
    exit_started_at: Option<f32>,
    done: bool,
}

impl LaunchSplash {
    pub fn new() -> Self {
        Self::default()
    }

    // a saved frame is of the page, so the greeting never covers it
    pub(crate) fn skip(&mut self) {
        self.done = true;
    }

    // hides the static rail logo mark while the flying splash logo takes its place
    pub fn hides_corner_logo(&self) -> bool {
        !self.done
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SplashVisual {
    scrim_alpha: f32,
    glow_alpha: f32,
    logo_rect: Rect,
    logo_alpha: f32,
    text_alpha: f32,
    text_dy: f32,
    finished: bool,
}

fn splash_visual(elapsed: f32, text_age: Option<f32>, exit_age: Option<f32>, w: f32, h: f32, target: Rect) -> SplashVisual {
    let (cx0, cy0) = (w * 0.5, h * 0.5 - LOGO_UP);
    let logo_in = Curve::Ios.at((elapsed / LOGO_IN_SECS).clamp(0.0, 1.0));
    let logo_scale_in = 0.84 + 0.16 * logo_in;
    let start_size = LOGO_START_SIZE * logo_scale_in;
    let text_in = text_age.map_or(0.0, |a| Curve::Ios.at(((a - 0.10) / TEXT_IN_SECS).clamp(0.0, 1.0)));

    match exit_age {
        None => SplashVisual {
            scrim_alpha: 1.0,
            glow_alpha: logo_in,
            logo_rect: Rect::new(cx0 - start_size * 0.5, cy0 - start_size * 0.5, start_size, start_size),
            logo_alpha: logo_in,
            text_alpha: text_in,
            text_dy: 12.0 * (1.0 - text_in),
            finished: false,
        },
        Some(ea) => {
            let text_out = Curve::Ios.at((ea / TEXT_FADE_OUT_SECS).clamp(0.0, 1.0));
            let morph_t = Curve::Ios.at(((ea - MORPH_DELAY_SECS) / MORPH_DUR_SECS).clamp(0.0, 1.0));
            let scrim_fade = Curve::FastOutSlowIn.at(((ea - 0.22) / 0.50).clamp(0.0, 1.0));

            let (tcx, tcy) = (target.x + target.w * 0.5, target.y + target.h * 0.5);
            let cx = cx0 + (tcx - cx0) * morph_t;
            let cy = cy0 + (tcy - cy0) * morph_t;
            let end_size = target.w.max(16.0);
            let size = start_size + (end_size - start_size) * morph_t;

            SplashVisual {
                scrim_alpha: (1.0 - scrim_fade).clamp(0.0, 1.0),
                glow_alpha: (logo_in * (1.0 - scrim_fade)).clamp(0.0, 1.0),
                logo_rect: Rect::new(cx - size * 0.5, cy - size * 0.5, size, size),
                logo_alpha: logo_in,
                text_alpha: text_in * (1.0 - text_out),
                text_dy: 12.0 * (1.0 - text_in) - 10.0 * text_out,
                finished: ea >= EXIT_TOTAL_SECS,
            }
        }
    }
}

fn greeting_line(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        crate::i18n::tr_str("Hello").to_string()
    } else {
        crate::i18n::tr(format!("Hello, {trimmed}").into()).into_owned()
    }
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, stage: super::WindowNow, fallback_target: Rect) {
    let super::WindowNow { w, h, time } = stage;
    if shell.launch_splash.done {
        return;
    }
    if shell.onboarding.open || shell.profiles.gate || (shell.settings_loaded && !animations_enabled(&shell.settings)) {
        shell.launch_splash.done = true;
        // Request one handoff frame so rail::sidebar renders the static corner icon, then settles to 0 FPS.
        ui.keep_moving();
        if !shell.onboarding.open && !shell.profiles.gate {
            let target = ui.rect(id("corner-logo-mark")).unwrap_or(fallback_target);
            planet::draw(scene, target, Look::STILL, 1.0);
        }
        return;
    }

    let started_at = *shell.launch_splash.started_at.get_or_insert(time);
    let elapsed = (time - started_at).max(0.0);

    let text_ready_at = if shell.settings_loaded || elapsed >= 0.35 {
        Some(*shell.launch_splash.text_ready_at.get_or_insert(time))
    } else {
        shell.launch_splash.text_ready_at
    };
    let text_age = text_ready_at.map(|t| (time - t).max(0.0));

    let app_ready = shell.settings_loaded && shell.library_empty.is_some() && !matches!(shell.home.feed, Feed::Loading);
    let timed_out = (shell.settings_loaded && elapsed >= MAX_READY_WAIT_SECS) || elapsed >= HARD_TIMEOUT_SECS;
    if shell.launch_splash.exit_started_at.is_none() && elapsed >= MIN_HOLD_SECS && (app_ready || timed_out) {
        shell.launch_splash.exit_started_at = Some(time);
    }
    let exit_age = shell.launch_splash.exit_started_at.map(|t| (time - t).max(0.0));

    let target = ui.rect(id("corner-logo-mark")).unwrap_or(fallback_target);
    let vis = splash_visual(elapsed, text_age, exit_age, w, h, target);
    if vis.finished {
        shell.launch_splash.done = true;
        // rail::sidebar ran earlier this frame with done == false, so keep painting the landed mark and request one handoff frame.
        ui.keep_moving();
        planet::draw(scene, vis.logo_rect, Look::STILL, vis.logo_alpha);
        return;
    }

    ui.keep_moving();
    let full = Rect::new(0.0, 0.0, w, h);

    if vis.scrim_alpha > 0.001 {
        scene.fill(full, 0.0, bg().with_alpha(vis.scrim_alpha));
    }
    if vis.glow_alpha > 0.001 {
        scene.fill(
            full,
            0.0,
            Fill::Radial {
                center: (w * 0.5, h * 0.5 - LOGO_UP),
                radius: (260.0, 200.0),
                inner: planet::GLOW.with_alpha(0.18 * vis.glow_alpha),
                outer: Color::TRANSPARENT,
                eased: true,
            },
        );
    }
    if vis.scrim_alpha > 0.25 {
        ui.render(scene, text_system, div().id(id("splash-blocker")).w_full().h_full(), full);
    }

    if vis.text_alpha > 0.01 {
        let label = greeting_line(&profile_name(&shell.settings));
        let text_rect = Rect::new(24.0, h * 0.5 + 44.0, (w - 48.0).max(120.0), 40.0);
        let greeting = row()
            .w_full()
            .h_full()
            .center()
            .opacity(vis.text_alpha)
            .offset(0.0, vis.text_dy)
            .child(text_raw(label, bold(22.0, text_color()).tracking(-0.02).align(Align::Center).lines(1)));
        ui.render(scene, text_system, greeting, text_rect);
    }

    let look = Look::lap(Curve::Ease.at((elapsed / LAP_SECS).clamp(0.0, 1.0)), planet::REST, elapsed);
    planet::draw(scene, vis.logo_rect, look, vis.logo_alpha);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_phase_centers_logo_and_fades_greeting_after_ready() {
        let target = Rect::new(29.0, 29.0, 22.0, 22.0);
        let early = splash_visual(0.8, None, None, 1200.0, 800.0, target);
        assert_eq!(early.scrim_alpha, 1.0);
        assert!(!early.finished);
        assert_eq!(early.text_alpha, 0.0);
        assert!((early.logo_rect.w - LOGO_START_SIZE).abs() < 0.1);
        assert!((early.logo_rect.x + early.logo_rect.w * 0.5 - 600.0).abs() < 0.1);

        let held = splash_visual(1.2, Some(0.8), None, 1200.0, 800.0, target);
        assert!((held.text_alpha - 1.0).abs() < 0.01);
        assert!(!held.finished);
    }

    #[test]
    fn exit_phase_fades_text_first_then_morphs_logo_to_corner() {
        let target = Rect::new(29.0, 29.0, 22.0, 22.0);
        let early_exit = splash_visual(2.0, Some(1.6), Some(0.28), 1200.0, 800.0, target);
        assert!(early_exit.text_alpha < 0.05);
        assert!(early_exit.logo_rect.w > 40.0);
        assert!(!early_exit.finished);

        let mid_exit = splash_visual(2.2, Some(1.8), Some(0.50), 1200.0, 800.0, target);
        assert!(mid_exit.logo_rect.x > target.x && mid_exit.logo_rect.x < 560.0);
        assert!(mid_exit.logo_rect.w > target.w && mid_exit.logo_rect.w < LOGO_START_SIZE);
        assert!(mid_exit.scrim_alpha < 1.0 && mid_exit.scrim_alpha > 0.0);

        let done = splash_visual(2.6, Some(2.2), Some(EXIT_TOTAL_SECS), 1200.0, 800.0, target);
        assert!(done.finished);
        assert_eq!(done.scrim_alpha, 0.0);
        assert_eq!(done.text_alpha, 0.0);
        assert!((done.logo_alpha - 1.0).abs() < 0.001);
        assert!((done.logo_rect.x - target.x).abs() < 0.1);
        assert!((done.logo_rect.y - target.y).abs() < 0.1);
        assert!((done.logo_rect.w - target.w).abs() < 0.1);
    }

    #[test]
    fn greeting_line_formats_with_and_without_name() {
        let empty = greeting_line("   ");
        assert!(!empty.is_empty());
        assert!(!empty.contains(','));

        let named = greeting_line("  Minh  ");
        assert!(named.contains("Minh"));
    }
}
