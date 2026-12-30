// data-driven What's New carousel shown after major releases or from the sidebar / Ctrl+K

use super::audiolab_pictures::stage_frame;
use super::settings_prefs::{animations_enabled, mark_tour_seen};
use super::Shell;
use crate::backend::Backend;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{accent, accent_ink, bold, border_glass, border_subtle, font, panel, panel_radius, pill_active, surface, surface_hover, text_color, text_secondary, text_tertiary};
use crate::ui::{col, div, droplet, icon, id, id_at, paint, row, sub, text, text_raw, Curve, DropletStyle, El, Painter, TextOp, Ui};
use crate::widgets::{bounce, hover};
use natki_core::library::AppSettings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TourStage {
    Player,
    UpNext,
    Dragging,
    SafeLibrary,
    Trust,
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
        id: "full_player",
        badge: "Player",
        title: "Everything in Full Player",
        body: "Like, download, the song's source, active effects and what plays next now sit together in Full Player. In the open floating player, switch EQ presets with one click.",
        stage: TourStage::Player,
    },
    TourSlideSpec {
        id: "up_next",
        badge: "Queue",
        title: "Scroll Through Up Next",
        body: "The open floating player now scrolls through your next 10 songs. Choose how many show at once, from 2 to 6, in Settings → Appearance.",
        stage: TourStage::UpNext,
    },
    TourSlideSpec {
        id: "steady_drag",
        badge: "Fixed",
        title: "Seek Without Moving Songs",
        body: "Dragging the seek bar no longer picks up the song or playlist behind the player. Only what you press moves.",
        stage: TourStage::Dragging,
    },
    TourSlideSpec {
        id: "safe_library",
        badge: "Safety",
        title: "A Library That Recovers",
        body: "Natki keeps a backup copy of your library and settings. If a file is damaged, it is restored from that copy instead of starting empty.",
        stage: TourStage::SafeLibrary,
    },
    TourSlideSpec {
        id: "trust",
        badge: "Privacy",
        title: "Checked Updates, Private Logs",
        body: "From this version on, updates are checked against the published file before they install. Logs hide passwords, addresses and your user folder, so they are safer to share when you report a problem.",
        stage: TourStage::Trust,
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
                        .child(icon("natki", 11.0, text_secondary()))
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

fn stage_tile<'a>(glyph: &'static str, size: f32, lit: bool) -> El<'a> {
    row()
        .size(size, size)
        .radius(size * 0.28)
        .center()
        .no_shrink()
        .bg(if lit { accent().with_alpha(0.18) } else { pill_active() })
        .child(icon(glyph, size * 0.46, if lit { accent() } else { text_secondary() }))
}

fn stage_song<'a>(title: &'static str, artist: &'static str, lit: bool) -> El<'a> {
    row()
        .w_full()
        .h(40.0)
        .no_shrink()
        .px(8.0)
        .gap(9.0)
        .radius(10.0)
        .align_center()
        .bg(if lit { pill_active() } else { panel() })
        .stroke(1.0, if lit { accent().with_alpha(0.45) } else { border_subtle() })
        .child(stage_tile("music", 26.0, lit))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text_raw(title, bold(11.5, text_color()).lines(1)))
                .child(text_raw(artist, font(10.0, text_secondary()).lines(1))),
        )
}

fn stage_chip<'a>(label: &'static str, lit: bool) -> El<'a> {
    row()
        .px(8.0)
        .py(3.0)
        .radius(999.0)
        .no_shrink()
        .bg(if lit { accent().with_alpha(0.18) } else { pill_active() })
        .stroke(1.0, if lit { accent().with_alpha(0.45) } else { border_subtle() })
        .child(text(label, bold(9.5, if lit { accent() } else { text_secondary() }).lines(1)))
}

fn stage_check<'a>(label: &'static str, on: f32) -> El<'a> {
    row()
        .w_full()
        .h(40.0)
        .no_shrink()
        .px(11.0)
        .gap(9.0)
        .radius(10.0)
        .align_center()
        .bg(panel())
        .stroke(1.0, border_subtle().lerp(accent().with_alpha(0.38), on))
        .child(
            row()
                .size(18.0, 18.0)
                .radius(9.0)
                .center()
                .no_shrink()
                .bg(pill_active().lerp(accent(), on))
                .child_if(on > 0.5, || icon("check", 10.0, accent_ink())),
        )
        .child(text(label, bold(11.5, text_secondary().lerp(text_color(), on)).lines(1)).grow(1.0).min_w(0.0))
}

fn stage_bar<'a>(done: f32) -> El<'a> {
    div().w_full().h(5.0).no_shrink().radius(2.5).bg(pill_active()).child(div().w_pct(done).h(5.0).radius(2.5).bg(accent()))
}

// steps that light up one after another, hold, then start over
fn stage_step(t: f32, i: usize) -> f32 {
    let phase = (t * 0.6).rem_euclid(3.0) - i as f32 * 0.35;
    Curve::Ios.at((phase / 0.3).clamp(0.0, 1.0))
}

fn draw_stage<'a>(stage: TourStage, time: f32, anim: bool) -> El<'a> {
    // a still picture shows every step finished
    let t = if anim { time } else { 4.0 };
    let stage_row = row().w_full().h_full().p(12.0).gap(12.0).align_center();
    let inner = match stage {
        TourStage::Player => {
            let presets = ["Flat", "Bass", "Vocal"];
            let on = ((t * 0.6) as usize) % presets.len();
            let sheet = stage_card(1.35, true)
                .child(row().gap(5.0).align_center().child(stage_chip("YouTube", false)).child(stage_chip("EQ", true)).child(stage_chip("8D", true)))
                .child(
                    row()
                        .w_full()
                        .gap(9.0)
                        .align_center()
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(2.0)
                                .child(text_raw("Midnight Echoes", bold(17.0, text_color()).lines(1)))
                                .child(text_raw("Nova Lane", font(11.5, text_secondary()).lines(1))),
                        )
                        .child(stage_tile("heartFilled", 30.0, true))
                        .child(stage_tile("download", 30.0, false)),
                )
                .child(stage_bar(0.3 + 0.4 * ((t * 0.05) % 1.0)))
                .child(
                    row()
                        .w_full()
                        .gap(18.0)
                        .center()
                        .child(icon("prev", 16.0, text_color()))
                        .child(icon("pause", 20.0, text_color()))
                        .child(icon("next", 16.0, text_color())),
                );
            let mut eq = stage_card(1.0, false).child(text("Quick audio", bold(11.5, text_color()).lines(1)));
            for (i, name) in presets.into_iter().enumerate() {
                eq = eq.child(
                    row()
                        .w_full()
                        .h(36.0)
                        .no_shrink()
                        .px(10.0)
                        .gap(8.0)
                        .radius(10.0)
                        .align_center()
                        .bg(if i == on { pill_active() } else { panel() })
                        .stroke(1.0, if i == on { accent().with_alpha(0.45) } else { border_subtle() })
                        .child(icon("graphicEq", 12.0, if i == on { accent() } else { text_tertiary() }))
                        .child(text(name, bold(11.5, if i == on { text_color() } else { text_secondary() }).lines(1))),
                );
            }
            stage_row.child(sheet).child(eq)
        }
        TourStage::UpNext => {
            let songs = [
                ("Silver Horizon", "Aster Vale"),
                ("Late Night Mix", "Nova Lane"),
                ("Paper Lanterns", "Mira Sol"),
                ("Slow Tides", "Harbor Kids"),
                ("Glass Garden", "Aster Vale"),
                ("Northbound", "Mira Sol"),
            ];
            let travel = 138.0;
            let y = if anim { (0.5 - 0.5 * (t * 0.7).cos()) * travel } else { 0.0 };
            let mut list = col().w_full().no_shrink().gap(6.0).offset(0.0, -y);
            for (title, artist) in songs {
                list = list.child(stage_song(title, artist, false));
            }
            let queue = stage_card(1.4, true)
                .child(text("Up next", bold(11.5, text_color()).lines(1)))
                .child(
                    row()
                        .w_full()
                        .h(132.0)
                        .no_shrink()
                        .gap(7.0)
                        .child(div().grow(1.0).w(0.0).min_w(0.0).h_full().clip().radius(10.0).child(list))
                        .child(
                            div().w(4.0).h_full().no_shrink().radius(2.0).bg(pill_active()).child(
                                div().w(4.0).h(44.0).radius(2.0).bg(accent()).offset(0.0, 88.0 * y / travel),
                            ),
                        ),
                );
            let mut picks = row().gap(4.0).align_center();
            for n in ["2", "3", "4", "5", "6"] {
                let on = n == "3";
                picks = picks.child(
                    row()
                        .size(26.0, 26.0)
                        .radius(13.0)
                        .center()
                        .no_shrink()
                        .bg(if on { accent() } else { pill_active() })
                        .child(text_raw(n, bold(11.0, if on { accent_ink() } else { text_secondary() }).tabular())),
                );
            }
            let choice = stage_card(1.0, false)
                .child(stage_tile("queueMusic", 34.0, true))
                .child(text("Up next songs shown", bold(12.0, text_color()).lines(2)))
                .child(picks);
            stage_row.child(queue).child(choice)
        }
        TourStage::Dragging => {
            let u = if anim { 0.5 - 0.38 * (t * 0.9).cos() } else { 0.6 };
            let seek = paint(move |p: &mut Painter<'_>, r: Rect| {
                let cy = r.y + r.h * 0.5;
                let x = r.x + r.w * u;
                p.scene.fill(Rect::new(r.x, cy - 3.0, r.w, 6.0), 3.0, pill_active());
                p.scene.fill(Rect::new(r.x, cy - 3.0, r.w * u, 6.0), 3.0, accent());
                p.scene.soft(Rect::new(x - 13.0, cy - 13.0, 26.0, 26.0), 13.0, 6.0, accent().with_alpha(0.30));
                p.scene.fill(Rect::new(x - 7.0, cy - 7.0, 14.0, 14.0), 7.0, text_color());
            })
            .w_full()
            .h_full();
            let cards = row()
                .w_full()
                .gap(10.0)
                .child(div().grow(1.0).w(0.0).min_w(0.0).child(stage_song("Late Night Mix", "Nova Lane", false)))
                .child(div().grow(1.0).w(0.0).min_w(0.0).child(stage_song("Slow Tides", "Harbor Kids", false)))
                .child(div().grow(1.0).w(0.0).min_w(0.0).child(stage_song("Glass Garden", "Aster Vale", false)));
            let dock = col()
                .w_full()
                .p(14.0)
                .gap(8.0)
                .radius(18.0)
                .bg(panel())
                .stroke(1.0, accent().with_alpha(0.40))
                .child(
                    row()
                        .w_full()
                        .gap(9.0)
                        .align_center()
                        .child(stage_tile("music", 30.0, true))
                        .child(text_raw("Midnight Echoes", bold(12.5, text_color()).lines(1)).grow(1.0).min_w(0.0))
                        .child(icon("volume", 14.0, text_secondary())),
                )
                .child(div().w_full().h(26.0).no_shrink().child(seek));
            col().w_full().h_full().p(18.0).gap(16.0).justify_center().child(cards).child(dock)
        }
        TourStage::SafeLibrary => {
            let steps = ["Damaged file set aside", "Last good copy restored", "Your library is back"];
            let mut left = stage_card(1.2, false);
            for (i, label) in steps.into_iter().enumerate() {
                left = left.child(stage_check(label, stage_step(t, i)));
            }
            let right = stage_card(1.0, true)
                .child(stage_tile("libraryFilled", 40.0, true))
                .child(text("Library", bold(14.0, text_color()).lines(1)))
                .child(text("A backup copy is always kept", font(11.0, text_secondary()).lines(2)))
                .child(stage_bar(stage_step(t, 2).max(0.12)));
            stage_row.child(left).child(right)
        }
        TourStage::Trust => {
            let update = stage_card(1.0, true)
                .child(stage_tile("update", 34.0, true))
                .child(stage_check("Download complete", stage_step(t, 0)))
                .child(stage_check("Matches the published file", stage_step(t, 1)));
            let mut log = stage_card(1.0, false).child(
                row()
                    .gap(8.0)
                    .align_center()
                    .child(stage_tile("lock", 26.0, false))
                    .child(text_raw("natki.log", bold(12.0, text_color()).lines(1))),
            );
            for label in ["Passwords", "IP addresses", "Your user folder"] {
                log = log.child(
                    row()
                        .w_full()
                        .h(32.0)
                        .no_shrink()
                        .px(10.0)
                        .gap(8.0)
                        .radius(9.0)
                        .align_center()
                        .justify_between()
                        .bg(panel())
                        .stroke(1.0, border_subtle())
                        .child(text(label, font(11.0, text_secondary()).lines(1)))
                        .child(stage_chip("Hidden", true)),
                );
            }
            stage_row.child(update).child(log)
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
