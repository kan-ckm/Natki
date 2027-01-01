// data-driven What's New carousel shown after major releases or from the sidebar / Ctrl+K

use super::audiolab_pictures::stage_frame;
use super::player::{seek_wave, WaveLook};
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
    Mute,
    Downloads,
    Video,
    System,
    SignIns,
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
        id: "pause_when_muted",
        badge: "Playback",
        title: "Mute, and the Song Waits",
        body: "Turn on Pause when muted in Settings, under Playback, and unmuting picks the song up where it stopped. Settings are shorter too, with every option in one place.",
        stage: TourStage::Mute,
    },
    TourSlideSpec {
        id: "clearer_downloads",
        badge: "Downloads",
        title: "Know How a Download Went",
        body: "Finished downloads show up like any other notice, and one you cancel no longer counts as failed. Many notices that were only in English now follow your language.",
        stage: TourStage::Downloads,
    },
    TourSlideSpec {
        id: "picked_video",
        badge: "Videos",
        title: "The Video You Picked",
        body: "Give a song its own video with Edit song and a YouTube video ID, and that is now the one you see.",
        stage: TourStage::Video,
    },
    TourSlideSpec {
        id: "system_colors",
        badge: "Colors",
        title: "In Step With Your Wallpaper",
        body: "On Linux desktops that share their colors, the System look changes with a new wallpaper right away, and buttons and switches keep your desktop's accent.",
        stage: TourStage::System,
    },
    TourSlideSpec {
        id: "sealed_sign_ins",
        badge: "Privacy",
        title: "More Sign-ins Under Lock",
        body: "Last.fm, ListenBrainz and proxy sign-ins are now encrypted on this computer too, where your system has a keyring. You stay signed in.",
        stage: TourStage::SignIns,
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
const WALLPAPERS: [Color; 3] = [Color::hex(0xff8a5c), Color::hex(0xe46ba8), Color::hex(0x6fa8ff)];

// the boxed half of a stage picture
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
        TourStage::Mute => {
            // the sound goes, the song stops with it, and both come back together
            let muted = anim && t % 5.0 > 2.5;
            let tint = if muted { text_tertiary() } else { accent() };
            let wave = WaveLook { height: if muted { 8.0 } else { 78.0 }, idle: text_tertiary().with_alpha(0.5), sung: tint, lit: 0.0, pulse: 0.0 };
            let sound = row().w_full().h(84.0).align_center().child(seek_wave(id("tour-sound"), "mute", 0.55, wave).w_full());
            let song = stage_card(1.5, !muted).gap(14.0).px(20.0).child(stage_song("Midnight Echoes", "Nova Lane")).child(sound);
            let big = |glyph: &'static str| row().size(64.0, 64.0).radius(32.0).center().no_shrink().bg(tint.with_alpha(0.16)).child(icon(glyph, 26.0, tint));
            let state = stage_card(1.0, false).align_center().gap(18.0).child(big(if muted { "mute" } else { "volume" })).child(big(if muted { "pause" } else { "play" }));
            stage_row.child(song).child(state)
        }
        TourStage::Downloads => {
            let part = if anim { (t % 6.0) / 4.0 } else { 1.0 };
            let mut list = stage_card(1.4, false).px(24.0).gap(20.0);
            for i in 0..3 {
                let done = (part * 3.0 - i as f32).clamp(0.0, 1.0);
                let end = if done >= 1.0 { icon("check", 15.0, accent()) } else { icon("download", 15.0, text_tertiary()) };
                list = list.child(row().w_full().gap(12.0).align_center().child(icon("music", 15.0, accent())).child(div().grow(1.0).child(stage_bar(done))).child(end));
            }
            let finished = part >= 1.0;
            let notice = row()
                .w_full()
                .h(48.0)
                .px(14.0)
                .gap(10.0)
                .radius(24.0)
                .align_center()
                .bg(pill_active())
                .stroke(1.0, accent().with_alpha(0.45))
                .opacity(if finished { 1.0 } else { 0.25 })
                .child(icon("check", 16.0, accent()))
                .child(div().grow(1.0).h(7.0).radius(3.5).bg(text_secondary().with_alpha(0.6)));
            stage_row.child(list).child(stage_card(1.0, finished).px(18.0).child(notice))
        }
        TourStage::Video => {
            let picked = row()
                .w_full()
                .h(36.0)
                .px(12.0)
                .gap(9.0)
                .radius(10.0)
                .align_center()
                .bg(pill_active())
                .stroke(1.0, accent().with_alpha(0.45))
                .child(icon("link", 14.0, accent()))
                .child(div().grow(1.0).h(7.0).radius(3.5).bg(text_secondary().with_alpha(0.6)));
            let edit = stage_card(1.0, false).gap(14.0).child(stage_song("Midnight Echoes", "Nova Lane")).child(row().gap(9.0).align_center().child(icon("edit", 15.0, text_secondary())).child(picked.grow(1.0)));
            let screen = div()
                .w_full()
                .grow(1.0)
                .radius(10.0)
                .bg(accent().with_alpha(0.20))
                .center()
                .child(row().size(58.0, 58.0).radius(29.0).center().no_shrink().bg(accent()).child(icon("play", 22.0, accent_ink())));
            stage_row.child(edit).child(stage_card(1.4, true).gap(12.0).child(screen).child(stage_bar(if anim { 0.2 + 0.7 * ((t * 0.06) % 1.0) } else { 0.4 })))
        }
        TourStage::System => {
            let tint = WALLPAPERS[(t * 0.5) as usize % WALLPAPERS.len()];
            let ink = Color::hex(0x101014);
            let mut papers = col().gap(10.0).no_shrink().justify_center();
            for paper in WALLPAPERS {
                let lit = paper == tint;
                papers = papers.child(row().size(84.0, 52.0).radius(10.0).no_shrink().bg(paper.with_alpha(if lit { 1.0 } else { 0.35 })).stroke(2.0, if lit { text_color() } else { Color::TRANSPARENT }));
            }
            let switch = row().size(46.0, 26.0).radius(13.0).px(3.0).align_center().justify_end().no_shrink().bg(tint).child(div().size(20.0, 20.0).radius(10.0).bg(ink));
            let line = |wide: f32, strength: f32| div().w(wide).h(7.0).radius(3.5).bg(tint.with_alpha(strength));
            let app = stage_card(1.0, false)
                .bg(ink.lerp(tint, 0.16))
                .px(28.0)
                .gap(20.0)
                .child(row().w_full().justify_between().align_center().child(line(150.0, 0.55)).child(switch))
                .child(line(220.0, 0.28))
                .child(
                    row()
                        .gap(12.0)
                        .align_center()
                        .child(row().size(44.0, 44.0).radius(22.0).center().no_shrink().bg(tint).child(icon("play", 17.0, ink)))
                        .child(row().size(44.0, 44.0).radius(22.0).center().no_shrink().bg(tint.with_alpha(0.18)).child(icon("shuffle", 16.0, tint))),
                );
            stage_row.child(papers).child(app)
        }
        TourStage::SignIns => {
            let sealed = |glyph: &'static str, wide: f32| {
                row()
                    .w_full()
                    .gap(12.0)
                    .align_center()
                    .child(icon(glyph, 15.0, text_secondary()))
                    .child(row().grow(1.0).child(div().w_pct(wide).h(7.0).radius(3.5).bg(text_tertiary().with_alpha(0.5))))
                    .child(icon("lock", 14.0, accent()))
            };
            let list = stage_card(1.4, false).px(24.0).gap(22.0).child(sealed("chart", 0.72)).child(sealed("graphicEq", 0.54)).child(sealed("link", 0.64));
            let safe = stage_card(1.0, true).align_center().child(row().size(84.0, 84.0).radius(42.0).center().no_shrink().bg(accent().with_alpha(0.16)).child(icon("lock", 36.0, accent())));
            stage_row.child(list).child(safe)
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
