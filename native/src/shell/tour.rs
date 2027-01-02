// data-driven What's New carousel shown after major releases or from the sidebar / Ctrl+K

use super::audiolab_pictures::stage_frame;
use super::settings_prefs::{animations_enabled, mark_tour_seen};
use super::Shell;
use crate::backend::Backend;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{accent, accent_ink, bold, border_glass, border_subtle, font, panel, panel_radius, pill_active, surface, surface_hover, text_color, text_secondary, text_tertiary};
use crate::ui::{col, div, droplet, icon, id, id_at, row, sub, text, text_raw, Curve, DropletStyle, El, TextOp, Ui};
use crate::widgets::{bounce, hover};
use natki_core::library::AppSettings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TourStage {
    SignedIn,
    DoubleSpeed,
    Settled,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TourSlideSpec {
    pub id: &'static str,
    pub badge: &'static str,
    pub title: &'static str,
    pub body: &'static str,
    pub stage: TourStage,
}

pub(crate) const TOUR_SLIDES: &[TourSlideSpec] = &[
    TourSlideSpec {
        id: "spotify_stays",
        badge: "Music Sync",
        title: "Spotify Stays Signed In",
        body: "Natki no longer asks you to sign in to Spotify again every hour when you bring your music over.",
        stage: TourStage::SignedIn,
    },
    TourSlideSpec {
        id: "double_speed",
        badge: "Player",
        title: "Double Speed in the Player",
        body: "Open the three dots in the full player and turn on Double speed. The next song plays as usual.",
        stage: TourStage::DoubleSpeed,
    },
    TourSlideSpec {
        id: "smart_downloads_settle",
        badge: "Downloads",
        title: "Smart Downloads Settle Down",
        body: "Smart Downloads no longer fetches the same songs over and over, and a song you remove stays away for 30 days.",
        stage: TourStage::Settled,
    },
];

#[derive(Default)]
pub(crate) struct TourUi {
    pub(crate) tour_open: bool,
    pub(crate) slide: usize,
    slide_dir: f32,
    slide_at: f32,
    pub(crate) auto_checked: bool,
}

impl TourUi {
    pub(crate) fn open_tour(&mut self, time: f32) {
        self.tour_open = true;
        self.slide = 0;
        self.slide_dir = 1.0;
        self.slide_at = time;
    }

    pub(crate) fn close_tour(&mut self, settings: &mut AppSettings, backend: &Backend) {
        if self.tour_open {
            self.tour_open = false;
            mark_tour_seen(settings);
            backend.update_settings(settings.clone());
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.tour_open
    }

    pub(crate) fn is_animating(&self) -> bool {
        self.tour_open
    }
}

pub(crate) fn step_back(shell: &mut Shell) -> bool {
    if shell.tour.tour_open {
        shell.tour.close_tour(&mut shell.settings, &shell.backend);
        return true;
    }
    false
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, time: f32) {
    draw_tour(shell, ui, scene, text_system, w, h, time);
}

fn draw_tour(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, time: f32) {
    let slide_count = TOUR_SLIDES.len();
    if shell.tour.tour_open {
        let cur_idx = shell.tour.slide.min(slide_count.saturating_sub(1));
        let is_last = cur_idx + 1 >= slide_count;
        let key_prev = ui.input.text_ops.iter().any(|op| matches!(op, TextOp::MoveLeft { .. }));
        let key_next = ui.input.text_ops.iter().any(|op| matches!(op, TextOp::MoveRight { .. }));

        if ui.clicked(id("tour-scrim")) || ui.clicked(id("tour-close")) || ui.clicked(id("tour-skip")) {
            shell.tour.close_tour(&mut shell.settings, &shell.backend);
        } else if ui.clicked(id("tour-next")) {
            if is_last {
                shell.tour.close_tour(&mut shell.settings, &shell.backend);
            } else {
                shell.tour.slide = cur_idx + 1;
                shell.tour.slide_dir = 1.0;
                shell.tour.slide_at = time;
            }
        } else if key_next && !is_last {
            shell.tour.slide = cur_idx + 1;
            shell.tour.slide_dir = 1.0;
            shell.tour.slide_at = time;
        } else if key_prev && cur_idx > 0 {
            shell.tour.slide = cur_idx - 1;
            shell.tour.slide_dir = -1.0;
            shell.tour.slide_at = time;
        } else {
            for i in 0..slide_count {
                if ui.clicked(id_at("tour-dot", i)) && i != cur_idx {
                    shell.tour.slide_dir = if i > cur_idx { 1.0 } else { -1.0 };
                    shell.tour.slide = i;
                    shell.tour.slide_at = time;
                    break;
                }
            }
        }
    }

    let anim = animations_enabled(&shell.settings);
    let dur = if !anim {
        0.0
    } else if shell.tour.tour_open {
        0.32
    } else {
        0.22
    };
    let open = ui.flag(id("tour-modal"), shell.tour.tour_open, dur);
    if open < 0.001 {
        return;
    }

    let cur_idx = shell.tour.slide.min(slide_count.saturating_sub(1));
    let spec = &TOUR_SLIDES[cur_idx];
    let is_last = cur_idx + 1 >= slide_count;

    let full = Rect::new(0.0, 0.0, w, h);
    scene.fill(full, 0.0, Color::BLACK.with_alpha(0.58 * open));
    ui.render(scene, text_system, div().id(id("tour-scrim")).w_full().h_full(), full);

    let panel_w = (w - 48.0).clamp(360.0, 740.0);
    let panel_h = (h - 60.0).clamp(470.0, 580.0);
    let slide_age = (time - shell.tour.slide_at).max(0.0);
    let slide_e = if anim { Curve::Ios.at((slide_age / 0.34).clamp(0.0, 1.0)) } else { 1.0 };
    if anim && shell.tour.tour_open {
        ui.keep_moving();
    }

    let close_id = id("tour-close");
    let close_h = hover(ui, close_id);
    let close_p = bounce(ui, close_id, 1.0, 0.92);
    let counter = format!("{} / {}", cur_idx + 1, slide_count);

    let header = row()
        .w_full()
        .no_shrink()
        .justify_between()
        .align_center()
        .gap(10.0)
        .child(
            row()
                .gap(8.0)
                .align_center()
                .child(
                    row()
                        .h(24.0)
                        .px(10.0)
                        .gap(5.0)
                        .radius(999.0)
                        .align_center()
                        .bg(pill_active())
                        .stroke(1.0, border_subtle())
                        .child(crate::widgets::logo(32.0, 1.0))
                        .child(text(spec.badge, bold(11.5, text_secondary()))),
                )
                .child(text(counter, bold(12.0, text_secondary()))),
        )
        .child(
            row()
                .id(close_id)
                .size(32.0, 32.0)
                .radius(16.0)
                .center()
                .bg(surface().lerp(surface_hover(), close_h))
                .stroke(1.0, border_subtle())
                .scale(close_p)
                .child(icon("close", 14.0, text_color())),
        );

    let stage = div()
        .id(sub(id("tour-stage"), id(spec.id)))
        .w_full()
        .h(236.0)
        .no_shrink()
        .opacity(slide_e)
        .offset(shell.tour.slide_dir * 18.0 * (1.0 - slide_e), 0.0)
        .child(draw_stage(spec.stage, time, anim));

    let copy = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(8.0)
        .justify_center()
        .opacity(slide_e)
        .offset(shell.tour.slide_dir * 12.0 * (1.0 - slide_e), 0.0)
        .child(text(spec.title, bold(21.0, text_color()).tracking(-0.025)))
        .child(text(spec.body, font(13.5, text_secondary()).line_height(1.45)));

    let active_dot_id = Some(id_at("tour-dot", cur_idx));
    let dot_drop = droplet(ui, id("tour-dot-drop"), active_dot_id, None, DropletStyle::accent(999.0));
    let mut dots = row().gap(6.0).align_center().child(dot_drop.layer);
    for i in 0..slide_count {
        let did = id_at("tour-dot", i);
        let active = i == cur_idx;
        let dot_t = ui.active_t(sub(did, 1), active);
        let dh = hover(ui, did);
        let bg = if active && !dot_drop.active_drawn {
            accent()
        } else if active {
            Color::TRANSPARENT
        } else {
            text_tertiary().with_alpha(0.45 + 0.35 * dh)
        };
        dots = dots.child(
            div()
                .id(did)
                .w(8.0 + 14.0 * dot_t)
                .h(8.0)
                .radius(999.0)
                .bg(bg),
        );
    }

    let skip_id = id("tour-skip");
    let skip_h = hover(ui, skip_id);
    let skip_p = bounce(ui, skip_id, 1.0, 0.95);
    let next_id = id("tour-next");
    let next_h = hover(ui, next_id);
    let next_p = bounce(ui, next_id, 1.02, 0.95);

    let footer = row()
        .w_full()
        .no_shrink()
        .justify_between()
        .align_center()
        .gap(12.0)
        .child(dots)
        .child(
            row()
                .gap(8.0)
                .align_center()
                .no_shrink()
                .child_if(!is_last, || {
                    row()
                        .id(skip_id)
                        .h(34.0)
                        .px(12.0)
                        .radius(17.0)
                        .center()
                        .bg(surface_hover().with_alpha(skip_h * 0.7))
                        .scale(skip_p)
                        .child(text("Skip", bold(12.5, text_secondary().lerp(text_color(), skip_h))))
                })
                .child(
                    row()
                        .id(next_id)
                        .h(34.0)
                        .px(16.0)
                        .radius(17.0)
                        .center()
                        .bg(accent().with_alpha(0.90 + 0.10 * next_h))
                        .scale(next_p)
                        .child(text(if is_last { "Done" } else { "Continue" }, bold(12.5, accent_ink()))),
                ),
        );

    let card = col()
        .id(id("tour-panel"))
        .w(panel_w)
        .h(panel_h)
        .p(22.0)
        .gap(16.0)
        .radius(panel_radius())
        .bg(panel())
        .stroke(1.0, border_glass())
        .shadow(24.0, 64.0, Color::BLACK.with_alpha(0.55 * open * open))
        .opacity(open)
        .scale(0.95 + 0.05 * open)
        .offset(0.0, 14.0 * (1.0 - open))
        .child(header)
        .child(stage)
        .child(copy)
        .child(footer);

    ui.render(scene, text_system, row().w_full().h_full().center().child(card), full);
}

// wallpapers of different moods, for the look that follows them
fn stage_card<'a>(grow: f32, lit: bool) -> El<'a> {
    col()
        .grow(grow)
        .w(0.0)
        .min_w(0.0)
        .h_full()
        .p(14.0)
        .gap(9.0)
        .radius(14.0)
        .bg(surface())
        .stroke(1.0, if lit { accent().with_alpha(0.34) } else { border_glass() })
        .justify_center()
}

fn stage_song<'a>(title: &'static str, artist: &'static str) -> El<'a> {
    row()
        .w_full()
        .h(40.0)
        .no_shrink()
        .px(8.0)
        .gap(9.0)
        .radius(10.0)
        .align_center()
        .bg(pill_active())
        .stroke(1.0, accent().with_alpha(0.45))
        .child(row().size(26.0, 26.0).radius(7.0).center().no_shrink().bg(accent().with_alpha(0.18)).child(icon("music", 12.0, accent())))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text_raw(title, bold(11.5, text_color()).lines(1)))
                .child(text_raw(artist, font(10.0, text_secondary()).lines(1))),
        )
}

fn stage_bar<'a>(done: f32) -> El<'a> {
    div().w_full().h(5.0).no_shrink().radius(2.5).bg(pill_active()).child(div().w_pct(done).h(5.0).radius(2.5).bg(accent()))
}

fn draw_stage<'a>(stage: TourStage, time: f32, anim: bool) -> El<'a> {
    let t = if anim { time } else { 4.0 };
    let stage_row = row().w_full().h_full().p(12.0).gap(12.0).align_center();
    let inner = match stage {
        TourStage::SignedIn => {
            // the hours go by and the songs keep coming
            let step = if anim { t % 6.0 } else { 5.0 };
            let service = row().size(84.0, 84.0).radius(26.0).center().no_shrink().bg(accent().with_alpha(0.16)).child(icon("spotify", 40.0, accent()));
            let mut hours = row().gap(10.0).justify_center();
            for i in 0..4 {
                let passed = step > 1.0 + i as f32;
                let (glyph, color) = if passed { ("check", accent()) } else { ("clock", text_tertiary()) };
                hours = hours.child(row().size(28.0, 28.0).radius(14.0).center().no_shrink().bg(pill_active()).child(icon(glyph, 13.0, color)));
            }
            let songs = stage_card(1.3, false).px(20.0).child(stage_song("Midnight Echoes", "Nova Lane")).child(stage_song("Paper Lanterns", "Iris Vale")).child(stage_song("Slow Tide", "Harbor Kids"));
            stage_row.child(stage_card(1.0, true).align_center().gap(20.0).child(service).child(hours)).child(songs)
        }
        TourStage::DoubleSpeed => {
            let on = !anim || t % 4.0 > 1.4;
            // at its own pace first, then twice as fast
            let at = if anim { t % 4.0 } else { 3.0 };
            let done = 0.2 + 0.1 * at + 0.1 * (at - 1.4).max(0.0);
            let dots = row().size(36.0, 36.0).radius(18.0).center().no_shrink().bg(pill_active()).child(icon("more", 15.0, text_color()));
            let player = stage_card(1.3, false).px(22.0).gap(20.0).child(row().w_full().gap(12.0).align_center().child(row().grow(1.0).child(stage_song("Midnight Echoes", "Nova Lane"))).child(dots)).child(stage_bar(done));
            let switch = row().px(9.0).py(4.0).radius(999.0).no_shrink().bg(if on { accent() } else { surface_hover() }).child(text(if on { "On" } else { "Off" }, bold(11.0, if on { accent_ink() } else { text_secondary() })));
            let menu_row = row().w_full().gap(12.0).align_center().child(icon("speed", 18.0, text_color())).child(text("Double speed", bold(13.0, text_color())).grow(1.0).min_w(0.0)).child(switch);
            stage_row.child(player).child(stage_card(1.0, on).px(20.0).child(menu_row))
        }
        TourStage::Settled => {
            let gone = !anim || t % 5.0 > 1.6;
            let mut covers = row().w_full().gap(14.0).justify_center();
            for (i, glyph) in ["music", "headphones", "moon", "heart"].into_iter().enumerate() {
                let out = i == 2 && gone;
                let badge = if out { "minusCircle" } else { "check" };
                let color = if out { text_tertiary() } else { accent() };
                let cover = row().size(78.0, 78.0).radius(16.0).center().no_shrink().opacity(if out { 0.3 } else { 1.0 }).bg(pill_active()).stroke(1.0, border_glass()).child(icon(glyph, 26.0, text_secondary()));
                covers = covers.child(col().gap(12.0).align_center().no_shrink().child(cover).child(icon(badge, 16.0, color)));
            }
            stage_row.child(stage_card(1.0, true).child(covers))
        }
    };
    stage_frame(236.0, true, inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn tour_slides_have_unique_ids_and_non_empty_copy() {
        let mut ids = HashSet::new();
        for slide in TOUR_SLIDES {
            assert!(ids.insert(slide.id), "duplicate slide id {}", slide.id);
            assert!(!slide.badge.trim().is_empty());
            assert!(!slide.title.trim().is_empty());
            assert!(!slide.body.trim().is_empty());
        }
    }

    #[test]
    fn tour_open_and_close_update_state_cleanly() {
        let mut ui = TourUi::default();
        assert!(!ui.is_open());
        ui.open_tour(1.0);
        assert!(ui.is_open());
        assert_eq!(ui.slide, 0);
        ui.tour_open = false;
        assert!(!ui.is_open());
    }
}
