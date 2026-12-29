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
    DragFolders,
    SmartMulti,
    MediaServers,
    LibraryDoctor,
    DesktopCli,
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
        id: "drag_folders",
        badge: "Organize",
        title: "Drag, Drop & Playlist Folders",
        body: "Drag songs into sidebar playlists or hover Library to drop inside, reorder Queue and Home playlists, drag tracks or playlists out to share links, and group playlists into collapsible folders.",
        stage: TourStage::DragFolders,
    },
    TourSlideSpec {
        id: "smart_multi",
        badge: "Library",
        title: "Smart Playlists & Multi-Select",
        body: "Browse 5 auto-updating Smart Playlists, save the current Queue as a playlist, and use Ctrl+Click or Shift+Click to queue, download, drag, or edit songs in bulk.",
        stage: TourStage::SmartMulti,
    },
    TourSlideSpec {
        id: "self_hosted_plus",
        badge: "Sources",
        title: "WebDAV, Plex, DLNA & Radio",
        body: "Connect WebDAV folders, Plex servers, LAN DLNA/UPnP devices, and Internet Radio or Podcast RSS feeds with automatic FLAC upgrade and offline caching for remote tracks.",
        stage: TourStage::MediaServers,
    },
    TourSlideSpec {
        id: "doctor_backup",
        badge: "Safety",
        title: "Library Doctor & Folder Backups",
        body: "Skip duplicate songs when adding to playlists, scan and repair duplicates, broken links, or empty folders with Library Doctor, and keep playlist folders intact in Backup v2.",
        stage: TourStage::LibraryDoctor,
    },
    TourSlideSpec {
        id: "ctl_discord",
        badge: "Desktop",
        title: "Linux CLI, Discord & Audio Reset",
        body: "Stream Waybar or Quickshell JSON with natki ctl status --watch and control playback from scripts, share Discord Rich Presence automatically, or reset Audio Lab in two clicks.",
        stage: TourStage::DesktopCli,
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

fn draw_stage<'a>(stage: TourStage, time: f32, anim: bool) -> El<'a> {
    let inner = match stage {
        TourStage::DragFolders => {
            let t = if anim { time } else { 0.8 };
            let lift = if anim { (t * 2.2).sin() * 2.5 } else { -1.5 };
            let pulse = if anim { 0.65 + 0.35 * (t * 2.6).sin() } else { 1.0 };

            let left = col()
                .grow(1.1)
                .min_w(0.0)
                .h_full()
                .p(12.0)
                .gap(8.0)
                .radius(14.0)
                .bg(surface())
                .stroke(1.0, border_subtle())
                .justify_center()
                .child(
                    row()
                        .w_full()
                        .h(46.0)
                        .px(10.0)
                        .gap(9.0)
                        .radius(11.0)
                        .align_center()
                        .bg(pill_active().lerp(surface(), 0.25))
                        .stroke(1.0, border_glass())
                        .child(
                            col()
                                .size(30.0, 30.0)
                                .p(3.0)
                                .gap(2.0)
                                .radius(8.0)
                                .no_shrink()
                                .bg(panel())
                                .child(
                                    row()
                                        .grow(1.0)
                                        .gap(2.0)
                                        .child(div().grow(1.0).h_full().radius(3.0).bg(accent().with_alpha(0.65)))
                                        .child(div().grow(1.0).h_full().radius(3.0).bg(text_tertiary().with_alpha(0.35))),
                                )
                                .child(
                                    row()
                                        .grow(1.0)
                                        .gap(2.0)
                                        .child(div().grow(1.0).h_full().radius(3.0).bg(text_tertiary().with_alpha(0.28)))
                                        .child(div().grow(1.0).h_full().radius(3.0).bg(accent().with_alpha(0.38))),
                                ),
                        )
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(1.0)
                                .child(text("Vibe folder", bold(12.0, text_color()).lines(1)))
                                .child(text_raw("4 playlists", font(10.5, text_secondary()).lines(1))),
                        )
                        .child(icon("chevronDown", 12.0, text_secondary())),
                )
                .child(
                    row()
                        .w_full()
                        .h(36.0)
                        .px(10.0)
                        .gap(8.0)
                        .radius(10.0)
                        .align_center()
                        .bg(panel())
                        .stroke(1.0, border_subtle())
                        .child(icon("list", 12.0, text_secondary()))
                        .child(text("Hover Library to drop", font(11.0, text_secondary()).lines(1))),
                )
                .child(
                    row()
                        .w_full()
                        .h(36.0)
                        .px(10.0)
                        .gap(8.0)
                        .radius(10.0)
                        .align_center()
                        .bg(panel())
                        .stroke(1.0, border_subtle())
                        .child(icon("music", 12.0, text_secondary()))
                        .child(text("Home & Queue drag", font(11.0, text_secondary()).lines(1))),
                );

            let rail = paint(move |p: &mut Painter<'_>, r: Rect| {
                let cy = r.y + r.h * 0.5;
                p.scene.fill(Rect::new(r.x + 2.0, cy - 1.0, (r.w - 4.0).max(2.0), 2.0), 1.0, border_subtle());
                for k in 0..2 {
                    let u = if anim { (t * 0.72 + k as f32 * 0.5) % 1.0 } else { 0.35 + k as f32 * 0.35 };
                    let x = r.x + 4.0 + (r.w - 8.0).max(2.0) * u;
                    let a = (1.0 - (u - 0.5).abs() * 1.9).clamp(0.18, 1.0);
                    p.scene.soft(Rect::new(x - 3.5, cy - 3.5, 7.0, 7.0), 3.5, 2.0, accent().with_alpha(0.90 * a));
                }
            })
            .w_full()
            .h_full();

            let right = col()
                .grow(1.1)
                .min_w(0.0)
                .h_full()
                .p(14.0)
                .gap(10.0)
                .radius(14.0)
                .bg(surface())
                .stroke(1.0, accent().with_alpha(0.32 * pulse))
                .justify_center()
                .child(
                    row()
                        .w_full()
                        .p(10.0)
                        .gap(9.0)
                        .radius(12.0)
                        .align_center()
                        .bg(pill_active())
                        .stroke(1.0, border_glass())
                        .offset(0.0, lift)
                        .child(
                            row()
                                .size(30.0, 30.0)
                                .radius(8.0)
                                .center()
                                .no_shrink()
                                .bg(accent().with_alpha(0.18))
                                .child(icon("music", 14.0, accent())),
                        )
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(1.0)
                                .child(text_raw("Late Night Mix", bold(12.0, text_color()).lines(1)))
                                .child(text_raw("+3 more", font(10.5, accent()).lines(1))),
                        ),
                )
                .child(
                    row()
                        .w_full()
                        .h(38.0)
                        .px(11.0)
                        .gap(8.0)
                        .radius(10.0)
                        .align_center()
                        .bg(panel())
                        .stroke(1.0, accent().with_alpha(0.45 * pulse))
                        .child(icon("plus", 12.0, accent()))
                        .child(text("Queue", bold(11.5, text_color()))),
                );

            row()
                .w_full()
                .h_full()
                .p(12.0)
                .gap(10.0)
                .align_center()
                .child(left)
                .child(div().w(34.0).h_full().no_shrink().child(rail))
                .child(right)
        }
        TourStage::SmartMulti => {
            let t = if anim { time } else { 0.8 };
            let items = [("Recently added", "clock"), ("Top this month", "chart"), ("Lossless & FLAC", "graphicEq")];
            let active_idx = if anim { ((t * 0.55) as usize) % items.len() } else { 0 };
            let mut left = col().grow(1.15).min_w(0.0).h_full().justify_center().gap(7.0);
            for (i, (label, glyph)) in items.iter().enumerate() {
                let on = i == active_idx;
                left = left.child(
                    row()
                        .w_full()
                        .h(44.0)
                        .px(11.0)
                        .gap(9.0)
                        .radius(11.0)
                        .align_center()
                        .bg(surface())
                        .stroke(1.0, if on { accent().with_alpha(0.50) } else { border_subtle() })
                        .child(
                            row()
                                .size(26.0, 26.0)
                                .radius(8.0)
                                .center()
                                .no_shrink()
                                .bg(if on { accent().with_alpha(0.18) } else { pill_active() })
                                .child(icon(glyph, 12.0, if on { accent() } else { text_secondary() })),
                        )
                        .child(text(*label, bold(12.0, if on { text_color() } else { text_secondary() }).lines(1))),
                );
            }

            let right = col()
                .grow(1.1)
                .min_w(0.0)
                .h_full()
                .p(14.0)
                .gap(10.0)
                .radius(14.0)
                .bg(surface())
                .stroke(1.0, border_glass())
                .justify_between()
                .child(
                    col()
                        .gap(6.0)
                        .child(
                            row()
                                .w_full()
                                .h(30.0)
                                .px(9.0)
                                .gap(7.0)
                                .radius(8.0)
                                .align_center()
                                .bg(pill_active())
                                .child(icon("check", 11.0, accent()))
                                .child(text_raw("Midnight Echoes", font(11.0, text_color()).lines(1))),
                        )
                        .child(
                            row()
                                .w_full()
                                .h(30.0)
                                .px(9.0)
                                .gap(7.0)
                                .radius(8.0)
                                .align_center()
                                .bg(pill_active())
                                .child(icon("check", 11.0, accent()))
                                .child(text_raw("Silver Horizon", font(11.0, text_color()).lines(1))),
                        )
                        .child(
                            row()
                                .w_full()
                                .h(30.0)
                                .px(9.0)
                                .gap(7.0)
                                .radius(8.0)
                                .align_center()
                                .bg(panel())
                                .stroke(1.0, border_subtle())
                                .child(icon("list", 11.0, text_secondary()))
                                .child(text("Save queue as playlist", font(11.0, text_secondary()).lines(1))),
                        ),
                )
                .child(
                    row()
                        .w_full()
                        .h(34.0)
                        .px(10.0)
                        .gap(6.0)
                        .radius(999.0)
                        .align_center()
                        .justify_between()
                        .bg(panel())
                        .stroke(1.0, border_glass())
                        .child(text("3 selected", bold(10.5, text_color())))
                        .child(
                            row()
                                .gap(5.0)
                                .align_center()
                                .child(
                                    row()
                                        .px(8.0)
                                        .py(3.0)
                                        .radius(999.0)
                                        .bg(accent())
                                        .child(text("Queue", bold(10.0, accent_ink()))),
                                )
                                .child(
                                    row()
                                        .px(8.0)
                                        .py(3.0)
                                        .radius(999.0)
                                        .bg(pill_active())
                                        .child(text("Download", bold(10.0, text_secondary()))),
                                ),
                        ),
                );

            row().w_full().h_full().p(12.0).gap(12.0).align_center().child(left).child(right)
        }
        TourStage::MediaServers => {
            let t = if anim { time } else { 1.1 };
            let servers = [("WebDAV", "PROPFIND"), ("Plex", "Media server"), ("DLNA · Radio", "LAN · RSS")];
            let active_idx = if anim { ((t * 0.55) as usize) % servers.len() } else { 0 };
            let mut left = col().grow(1.15).min_w(0.0).h_full().justify_center().gap(8.0);
            for (i, (name, sub_lbl)) in servers.iter().enumerate() {
                let on = i == active_idx;
                let pulse = if on && anim { 0.72 + 0.28 * (t * 2.8).sin() } else { 1.0 };
                left = left.child(
                    row()
                        .w_full()
                        .h(44.0)
                        .px(11.0)
                        .gap(9.0)
                        .radius(11.0)
                        .align_center()
                        .bg(surface())
                        .stroke(1.0, if on { accent().with_alpha(0.55 * pulse) } else { border_subtle() })
                        .child(
                            div()
                                .size(8.0, 8.0)
                                .radius(4.0)
                                .no_shrink()
                                .bg(if on { accent() } else { text_tertiary().with_alpha(0.45) }),
                        )
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(1.0)
                                .child(text_raw((*name).to_string(), bold(12.0, if on { text_color() } else { text_secondary() }).lines(1)))
                                .child(text_raw((*sub_lbl).to_string(), font(10.5, text_tertiary()).lines(1))),
                        )
                        .child_if(on, || {
                            row()
                                .px(6.0)
                                .py(2.0)
                                .radius(999.0)
                                .bg(pill_active())
                                .child(text("Direct play", bold(9.5, accent())))
                        }),
                );
            }

            let rail = paint(move |p: &mut Painter<'_>, r: Rect| {
                let cy = r.y + r.h * 0.5;
                p.scene.fill(Rect::new(r.x + 2.0, cy - 1.0, (r.w - 4.0).max(2.0), 2.0), 1.0, border_subtle());
                for k in 0..3 {
                    let u = if anim { (t * 0.78 + k as f32 * 0.33) % 1.0 } else { 0.25 + k as f32 * 0.25 };
                    let x = r.x + 4.0 + (r.w - 8.0).max(2.0) * u;
                    let a = (1.0 - (u - 0.5).abs() * 1.9).clamp(0.18, 1.0);
                    p.scene.soft(Rect::new(x - 4.0, cy - 4.0, 8.0, 8.0), 4.0, 2.5, accent().with_alpha(0.90 * a));
                }
            })
            .w_full()
            .h_full();

            let bars = paint(move |p: &mut Painter<'_>, r: Rect| {
                let count = 14usize;
                let gap = 3.5;
                let bw = ((r.w - gap * (count - 1) as f32) / count as f32).max(2.0);
                for i in 0..count {
                    let u = i as f32 / count as f32;
                    let wave = ((t * 3.1 + u * 6.0).sin() * 0.5 + 0.5) * 0.72 + 0.2;
                    let bh = (r.h - 4.0) * wave;
                    let x = r.x + i as f32 * (bw + gap);
                    p.scene.fill(
                        Rect::new(x, r.y + r.h - bh, bw, bh),
                        bw * 0.4,
                        accent().with_alpha(0.35 + 0.55 * wave),
                    );
                }
            })
            .w_full()
            .h_full();

            let right = col()
                .grow(1.1)
                .min_w(0.0)
                .h_full()
                .p(14.0)
                .gap(10.0)
                .radius(14.0)
                .bg(surface())
                .stroke(1.0, accent().with_alpha(0.32))
                .justify_between()
                .child(
                    row()
                        .w_full()
                        .align_center()
                        .justify_between()
                        .child(
                            row()
                                .gap(7.0)
                                .align_center()
                                .child(icon("natki", 15.0, accent()))
                                .child(text_raw("FLAC", bold(11.5, text_color()))),
                        )
                        .child(
                            row()
                                .px(7.0)
                                .py(2.0)
                                .gap(4.0)
                                .radius(999.0)
                                .align_center()
                                .bg(pill_active())
                                .stroke(1.0, border_subtle())
                                .child(icon("download", 9.5, text_secondary()))
                                .child(text("Offline cache", bold(9.5, text_secondary()))),
                        ),
                )
                .child(div().grow(1.0).w_full().min_h(0.0).child(bars))
                .child(
                    row()
                        .w_full()
                        .align_center()
                        .justify_between()
                        .child(text("Synced lyrics", font(11.0, text_secondary())))
                        .child(icon("check", 12.0, accent())),
                );

            row()
                .w_full()
                .h_full()
                .p(12.0)
                .gap(10.0)
                .align_center()
                .child(left)
                .child(div().w(44.0).h_full().no_shrink().child(rail))
                .child(right)
        }
        TourStage::LibraryDoctor => {
            let t = if anim { time } else { 1.4 };
            let checks = [("Duplicates", "0"), ("Broken refs", "0"), ("Empty folders", "0")];
            let mut left = col().grow(1.15).min_w(0.0).h_full().justify_center().gap(8.0);
            for (i, (label, count)) in checks.iter().enumerate() {
                let phase = ((t * 0.6) - i as f32 * 0.25).rem_euclid(2.2);
                let check_t = if phase < 0.2 {
                    0.0
                } else if phase < 0.5 {
                    Curve::Ios.at((phase - 0.2) / 0.3)
                } else if phase < 1.65 {
                    1.0
                } else if phase < 1.95 {
                    1.0 - Curve::Ios.at((phase - 1.65) / 0.3)
                } else {
                    0.0
                };
                left = left.child(
                    row()
                        .w_full()
                        .h(40.0)
                        .px(11.0)
                        .gap(9.0)
                        .radius(10.0)
                        .align_center()
                        .justify_between()
                        .bg(surface())
                        .stroke(1.0, border_subtle().lerp(accent().with_alpha(0.38), check_t))
                        .child(
                            row()
                                .gap(8.0)
                                .align_center()
                                .child(
                                    row()
                                        .size(18.0, 18.0)
                                        .radius(9.0)
                                        .center()
                                        .no_shrink()
                                        .bg(pill_active().lerp(accent(), check_t))
                                        .child_if(check_t > 0.5, || icon("check", 10.0, accent_ink())),
                                )
                                .child(text(*label, bold(12.0, text_secondary().lerp(text_color(), check_t)).lines(1))),
                        )
                        .child(text_raw((*count).to_string(), bold(11.5, text_tertiary()).tabular())),
                );
            }

            let right = col()
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .p(14.0)
                .gap(12.0)
                .radius(14.0)
                .bg(surface())
                .stroke(1.0, accent().with_alpha(0.35))
                .justify_between()
                .child(
                    row()
                        .gap(10.0)
                        .align_center()
                        .child(
                            row()
                                .size(34.0, 34.0)
                                .radius(10.0)
                                .center()
                                .no_shrink()
                                .bg(accent().with_alpha(0.16))
                                .child(icon("download", 16.0, accent())),
                        )
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(2.0)
                                .child(text_raw("natki-backup.json", bold(12.0, text_color()).lines(1)))
                                .child(text("Backup v2 · Folders", font(11.0, text_secondary()).lines(1))),
                        ),
                )
                .child(
                    col()
                        .gap(8.0)
                        .child(div().w_full().h(5.0).radius(2.5).bg(pill_active()).child(div().w_pct(0.84).h(5.0).radius(2.5).bg(accent())))
                        .child(
                            row()
                                .gap(6.0)
                                .child(row().px(10.0).py(4.0).radius(999.0).bg(accent()).child(text("Merge", bold(11.0, accent_ink()))))
                                .child(row().px(10.0).py(4.0).radius(999.0).bg(pill_active()).child(text("Replace", bold(11.0, text_secondary())))),
                        ),
                );

            row().w_full().h_full().p(12.0).gap(12.0).align_center().child(left).child(right)
        }
        TourStage::DesktopCli => {
            let t = if anim { time } else { 0.8 };
            let pct = if anim { (32.0 + ((t * 0.45).sin() * 0.5 + 0.5) * 48.0).round() as u32 } else { 54 };
            let json_line = format!("{{\"class\":\"playing\",\"percentage\":{pct}}}");

            let cli_card = col()
                .grow(1.25)
                .min_w(0.0)
                .h_full()
                .p(14.0)
                .gap(10.0)
                .radius(14.0)
                .bg(surface())
                .stroke(1.0, border_glass())
                .justify_between()
                .child(
                    row()
                        .w_full()
                        .align_center()
                        .justify_between()
                        .child(text_raw("natki ctl status --watch", bold(11.5, text_color()).lines(1)))
                        .child(
                            row()
                                .px(7.0)
                                .py(2.0)
                                .radius(999.0)
                                .bg(pill_active())
                                .child(text("Waybar JSON", bold(9.5, accent()))),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .p(10.0)
                        .radius(10.0)
                        .bg(panel())
                        .stroke(1.0, border_subtle())
                        .child(text_raw(json_line, font(11.0, text_secondary()).tabular().lines(1))),
                )
                .child(
                    div()
                        .w_full()
                        .h(5.0)
                        .radius(2.5)
                        .bg(pill_active())
                        .child(div().w_pct(pct as f32 / 100.0).h(5.0).radius(2.5).bg(accent())),
                );

            let side = col()
                .grow(0.95)
                .min_w(0.0)
                .h_full()
                .justify_center()
                .gap(10.0)
                .child(
                    row()
                        .w_full()
                        .p(12.0)
                        .gap(9.0)
                        .radius(12.0)
                        .align_center()
                        .bg(surface())
                        .stroke(1.0, accent().with_alpha(0.32))
                        .child(
                            div()
                                .size(8.0, 8.0)
                                .radius(4.0)
                                .no_shrink()
                                .bg(accent()),
                        )
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(1.0)
                                .child(text("Discord", bold(12.0, text_color()).lines(1)))
                                .child(text("Rich Presence active", font(10.5, text_secondary()).lines(1))),
                        ),
                )
                .child(
                    row()
                        .w_full()
                        .p(12.0)
                        .gap(9.0)
                        .radius(12.0)
                        .align_center()
                        .bg(surface())
                        .stroke(1.0, border_subtle())
                        .child(icon("update", 14.0, text_secondary()))
                        .child(text("Reset Audio Lab", bold(12.0, text_color()).lines(1))),
                );

            row().w_full().h_full().p(12.0).gap(12.0).align_center().child(cli_card).child(side)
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
