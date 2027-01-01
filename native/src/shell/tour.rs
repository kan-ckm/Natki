// data-driven What's New carousel shown after major releases or from the sidebar / Ctrl+K

use super::audiolab_pictures::stage_frame;
use super::player::{seek_wave, WaveLook};
use super::settings_prefs::{animations_enabled, mark_tour_seen};
use super::Shell;
use crate::backend::Backend;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::planet::Look;
use crate::theme::{accent, accent_ink, bold, border_glass, border_subtle, font, panel, panel_radius, pill_active, surface, surface_hover, text_color, text_secondary, text_tertiary};
use crate::ui::{col, div, droplet, icon, id, id_at, paint, row, sub, text, text_raw, Curve, DropletStyle, El, TextOp, Ui};
use crate::widgets::{bounce, hover};
use natki_core::library::AppSettings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TourStage {
    Backup,
    Planet,
    Covers,
    Controls,
    Volume,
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
        id: "safer_backups",
        badge: "Privacy",
        title: "Backups Without Your Sign-ins",
        body: "Backup files no longer hold your Last.fm or ListenBrainz sign-ins, and restoring one keeps you signed in. If you shared a backup before, remove Natki in your Last.fm settings and reset your ListenBrainz token.",
        stage: TourStage::Backup,
    },
    TourSlideSpec {
        id: "planet",
        badge: "New look",
        title: "Natki Has a New Face",
        body: "A small planet whose ring is the song you're playing. It opens the app and lives in the corner, and small text is easier to read everywhere.",
        stage: TourStage::Planet,
    },
    TourSlideSpec {
        id: "cover_colors",
        badge: "Colors",
        title: "Colors From the Cover",
        body: "Pick Cover colors in Settings, under Customisation, and the whole app takes on the cover of the song playing. It replaces the blue look Natki used to start with.",
        stage: TourStage::Covers,
    },
    TourSlideSpec {
        id: "closer_controls",
        badge: "Player",
        title: "Controls Closer at Hand",
        body: "The player bar glides to wherever you place it, and the full player has the same waveform to scrub. On Windows, the taskbar preview has previous, play and next.",
        stage: TourStage::Controls,
    },
    TourSlideSpec {
        id: "heard_and_fixed",
        badge: "Fixed",
        title: "Volume You Can Hear",
        body: "Turning the volume down now makes a real difference. Songs also start when YouTube refuses one kind of connection, instead of failing one after another, and music videos are checked so they match.",
        stage: TourStage::Volume,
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

// covers of different moods, for the look that follows them
const COVERS: [Color; 3] = [Color::hex(0xff8a5c), Color::hex(0xe46ba8), Color::hex(0x6fa8ff)];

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
        TourStage::Backup => {
            let kept = |glyph: &'static str, wide: f32| {
                row()
                    .w_full()
                    .gap(10.0)
                    .align_center()
                    .child(icon(glyph, 15.0, accent()))
                    .child(div().w_pct(wide).h(7.0).radius(3.5).bg(text_tertiary().with_alpha(0.5)))
            };
            let file = stage_card(1.4, true).px(24.0).gap(20.0).child(kept("music", 0.72)).child(kept("playlistPlay", 0.54)).child(kept("settings", 0.64));
            let sign_ins = stage_card(1.0, false)
                .align_center()
                .gap(14.0)
                .child(row().size(64.0, 64.0).radius(32.0).center().no_shrink().bg(accent().with_alpha(0.16)).child(icon("lock", 28.0, accent())))
                .child(div().w(70.0).h(7.0).radius(3.5).bg(text_tertiary().with_alpha(0.5)));
            stage_row.child(file).child(sign_ins)
        }
        TourStage::Planet => {
            // one lap of the notes, then a rest before the next
            let look = if anim { Look::lap((t % 5.0) / 1.8, crate::planet::REST, t) } else { Look::STILL };
            stage_row.center().child(paint(move |p, r| crate::planet::draw(p.scene, r, look, 1.0)).size(192.0, 192.0).no_shrink())
        }
        TourStage::Covers => {
            let mut looks = stage_row;
            for (i, tint) in COVERS.into_iter().enumerate() {
                let lit = (t * 0.5) as usize % COVERS.len() == i;
                let mid = Color::hex(0x101014).lerp(tint, 0.16);
                looks = looks.child(
                    stage_card(1.0, lit)
                        .bg(mid)
                        .align_center()
                        .child(row().size(64.0, 64.0).radius(12.0).center().no_shrink().bg(tint).child(icon("music", 26.0, Color::hex(0x101014))))
                        .child(div().w(70.0).h(7.0).radius(3.5).bg(tint.with_alpha(0.55)))
                        .child(div().w(46.0).h(6.0).radius(3.0).bg(tint.with_alpha(0.28)))
                        .child(row().size(30.0, 30.0).radius(15.0).center().no_shrink().bg(tint).child(icon("play", 13.0, Color::hex(0x101014)))),
                );
            }
            looks
        }
        TourStage::Controls => {
            let buttons = row()
                .gap(20.0)
                .center()
                .child(icon("prev", 16.0, text_color()))
                .child(icon("pause", 20.0, text_color()))
                .child(icon("next", 16.0, text_color()));
            let wave = WaveLook { height: 34.0, idle: text_tertiary().with_alpha(0.5), sung: accent(), lit: 0.0, pulse: 0.0 };
            let bar = stage_card(1.5, true).child(stage_song("Midnight Echoes", "Nova Lane")).child(seek_wave(id("tour-wave"), "tour", 0.3 + 0.4 * ((t * 0.05) % 1.0), wave).w_full());
            let preview = stage_card(1.0, false)
                .align_center()
                .child(row().w_full().h(84.0).radius(10.0).center().bg(panel()).stroke(1.0, border_subtle()).child(crate::widgets::logo(64.0, 1.0)))
                .child(buttons);
            stage_row.child(bar).child(preview)
        }
        TourStage::Volume => {
            // down and back up, slow enough to follow
            let level = if anim { 0.55 + 0.4 * (t * 0.9).cos() } else { 0.55 };
            let wave = WaveLook { height: 20.0 + 90.0 * level * level, idle: accent(), sung: accent(), lit: 0.0, pulse: 0.0 };
            let sound = row().w_full().h(116.0).align_center().child(seek_wave(id("tour-sound"), "volume", 1.0, wave).w_full());
            let slider = row().w_full().gap(12.0).align_center().child(icon("volume", 18.0, text_color())).child(div().grow(1.0).child(stage_bar(level)));
            stage_row.child(stage_card(1.0, true).gap(16.0).px(28.0).child(sound).child(slider))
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
