// the right pane with the queue or lyrics, beside the page on wide windows and over it with a scrim on narrow ones

use super::settings_prefs::{animations_enabled, blur_enabled, element_blur_enabled, high_bloom_enabled, romanize_enabled};
use super::{cover_fade, lyrics, Metrics, PaneTab, Shell};
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{
    bg, bold, border_glass, border_subtle, font, glass_tint, mono, panel, panel_radius, pill_active, surface, surface_hover, text_color,
    text_secondary, text_tertiary, DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, HOVER, OUTER_GAP,
};
use crate::ui::{col, div, droplet, hover_droplet, icon, id, id_at, image, row, sub, text, Curve, DropletStyle, El, HoldReorderOpts, Id, Ui};
use crate::widgets::{bounce, hover};

// an up next row is its cover plus padding, which is what a drag in the pane counts in
const QUEUE_PITCH: f32 = 52.0;
const QUEUE_ROW_H: f32 = 52.0;
const QUEUE_POCKET_EXPAND: f32 = 12.0;

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, m: &Metrics, rect: Rect, open: f32, seamless: bool) {
    let full = Rect::new(0.0, 0.0, m.width, m.height);
    if !m.pane_beside {
        // dark scrim without expensive full-screen blur, letting the pane's frosted glass carry the depth
        scene.fill(full, 0.0, Color::BLACK.with_alpha(0.52 * open));
        ui.render(scene, text_system, div().id(id("pane-scrim")), full);
    }

    let tab = shell.shown_pane;
    let active_tab_id = match tab {
        PaneTab::Queue => id("pane-tab-queue"),
        PaneTab::Lyrics => id("pane-tab-lyrics"),
    };
    let tab_drop = droplet(ui, id("pane-tab-drop"), Some(active_tab_id), None, DropletStyle::subtle(13.0));
    let header = row()
        .justify_between()
        .align_center()
        .pad(header_top(shell.mac), 14.0, 10.0, 14.0)
        .child(
            row()
                .gap(4.0)
                .p(3.0)
                .radius(999.0)
                .bg(surface())
                .stroke(1.0, border_subtle())
                .child(tab_drop.layer)
                .child(tab_button(ui, id("pane-tab-queue"), "queue", tab == PaneTab::Queue, tab_drop.active_drawn))
                .child(tab_button(ui, id("pane-tab-lyrics"), "lyrics", tab == PaneTab::Lyrics, tab_drop.active_drawn)),
        )
        .child(close_button(ui));
    let heading = match tab {
        PaneTab::Queue => "Up next",
        PaneTab::Lyrics => "Lyrics",
    };
    if tab == PaneTab::Queue && !shell.queue.is_empty() && ui.clicked(id("pane-save-queue")) {
        super::playlist_form::open_new(shell, shell.queue.clone());
    }
    let body = match tab {
        PaneTab::Queue => queue(shell, ui, scene.scale()),
        PaneTab::Lyrics => {
            let look = pane_lyrics(shell);
            if let Some(t) = lyrics::clicked_time(ui, &look, &shell.lyrics) {
                shell.seek_to_lyric(t);
            }
            let now = shell.lyrics_clock();
            let sung = lyrics::sung_line(&shell.lyrics, now);
            lyrics::follow(ui, &look, &shell.lyrics, sung);
            lyrics::view(ui, &shell.lyrics, sung, &look, now)
        }
    };
    let sub_action: Option<El<'_>> = if tab == PaneTab::Lyrics && shell.current.is_some() {
        Some(super::lyrics_menu::chip(ui, id("pane-lyrics-src"), source_name(shell)))
    } else if tab == PaneTab::Queue && !shell.queue.is_empty() {
        let save_id = id("pane-save-queue");
        let h = hover(ui, save_id);
        let s = bounce(ui, save_id, 1.0, 0.94);
        Some(
            row()
                .id(save_id)
                .h(26.0)
                .px(10.0)
                .gap(5.0)
                .radius(13.0)
                .align_center()
                .no_shrink()
                .bg(surface().lerp(surface_hover(), h))
                .stroke(1.0, border_subtle())
                .scale(s)
                .child(icon("playlistAdd", 13.0, text_secondary().lerp(text_color(), h)))
                .child(text("Save as playlist", font(11.5, text_secondary().lerp(text_color(), h)).lines(1))),
        )
    } else {
        None
    };
    let inner = col()
        .w_full()
        .h_full()
        .opacity(open)
        .offset(24.0 * (1.0 - open), 0.0)
        .child(header)
        .child(div().h(1.0).w_full().no_shrink().bg(border_subtle()))
        .child(
            row()
                .pad(10.0, 14.0, 6.0, 16.0)
                .justify_between()
                .align_center()
                .child(text(heading, bold(16.0, text_color()).tracking(-0.02)))
                .child_opt(sub_action),
        )
        .child(body);
    let mut pane = col().w_full().h_full().radius(if m.pane_beside && seamless { 0.0 } else { panel_radius() }).clip().child(inner);
    if m.pane_beside {
        if seamless {
            pane = pane.bg(bg().lerp(panel(), 0.55));
        } else {
            pane = pane.bg(panel()).stroke(1.0, border_subtle());
        }
    } else {
        let glass_on = blur_enabled(&shell.settings);
        if glass_on {
            pane = pane.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.85);
        }
        pane = pane
            .bg(if glass_on { glass_tint() } else { panel() })
            .stroke(1.0, border_glass())
            .shadow(0.0, 28.0, Color::BLACK.with_alpha(0.55 * open));
    }
    ui.render(scene, text_system, pane, rect);
    if m.pane_beside && seamless {
        scene.fill(Rect::new(rect.x, rect.y, 1.0, rect.h), 0.0, border_subtle());
    }
}

fn tab_button<'a>(ui: &mut Ui, me: Id, name: &'static str, active: bool, drop_drawn: bool) -> El<'a> {
    let h = hover(ui, me);
    let on_t = ui.active_t(me, active);
    let lit = on_t.max(h);
    let bg = if active && !drop_drawn {
        pill_active()
    } else if active {
        Color::TRANSPARENT
    } else {
        surface_hover().with_alpha(h * (1.0 - on_t))
    };
    row()
        .id(me)
        .size(30.0, 26.0)
        .radius(13.0)
        .center()
        .bg(bg)
        .child(icon(name, 14.0, text_secondary().lerp(text_color(), lit)))
}

fn close_button<'a>(ui: &mut Ui) -> El<'a> {
    let me = id("pane-close");
    let h = hover(ui, me);
    let s = bounce(ui, me, 1.0, 0.92);
    row()
        .id(me)
        .size(32.0, 32.0)
        .radius(16.0)
        .center()
        .bg(surface().lerp(surface_hover(), h))
        .stroke(1.0, border_subtle())
        .scale(s)
        .child(icon("close", 13.5, text_secondary().lerp(text_color(), h)))
}

// the name on the source chip, the source in use or what's happening
pub(super) fn source_name(shell: &Shell) -> String {
    match &shell.lyrics {
        super::LyricsState::Found(l) if shell.lyrics_source.is_none() => format!("Auto · {}", l.provider_name),
        super::LyricsState::Found(l) => l.provider_name.clone(),
        super::LyricsState::Finding => "Looking...".into(),
        _ => "Pick a source".into(),
    }
}

// the pane's lyrics are 24px lines scaled by the user's preference, with a generous right pad so the 1.06x active scale never clips
fn pane_lyrics(shell: &Shell) -> lyrics::LyricsLook {
    let scale_pref = (shell.settings.lyrics_size as f32).clamp(0.8, 1.35);
    let size = (24.0 * scale_pref).clamp(18.0, 34.0);
    lyrics::LyricsLook {
        view: id("pane-lyrics"),
        size,
        gap: size * 0.85,
        pad: (14.0, 30.0, 48.0, 20.0),
        follow_at: 0.32,
        blur_step: 2.5,
        blur_enabled: shell.settings.lyrics_blur && element_blur_enabled(&shell.settings),
        high_bloom: high_bloom_enabled(&shell.settings),
        romanize: romanize_enabled(&shell.settings),
        animations: animations_enabled(&shell.settings),
        bloom_shader: shell.lyrics_bloom.clone(),
        edge_fade: false,
        compact: false,
    }
}

fn queue<'a>(shell: &mut Shell, ui: &mut Ui, scale: f32) -> El<'a> {
    let has_current = shell.current.is_some();
    let after = if has_current { shell.index + 1 } else { 0 };
    let list_id = id("pane-queue");
    let ahead = shell.queue.len().saturating_sub(after).min(60);
    // the cross and a finished drag change the queue before the rows are built from it
    if let Some(i) = (after..shell.queue.len()).find(|i| ui.clicked(id_at("queue-remove", *i))) {
        shell.remove_from_queue(i);
    }
    let animations = animations_enabled(&shell.settings);
    let can_reorder = shell.steer.is_none() && !shell.song_drag.is_active();
    let drag = if can_reorder {
        let opts = HoldReorderOpts { hold_secs: 0.18, hold_slop: 8.0, drag_slop: 4.0, animations };
        ui.reorder_hold(list_id, ahead, QUEUE_PITCH, opts, |k| id_at("queue-grip", after + k), |k| id_at("queue-row", after + k))
    } else {
        crate::ui::Reorder::default()
    };
    if let Some((from, _, _)) = drag.dragging {
        if !ui.pointer_in(list_id) && drag.drag_dx.abs() > 64.0 {
            if let (Some(song), Some(ptr)) = (shell.queue.get(after + from).cloned(), drag.pointer) {
                shell.song_drag.handoff_from_reorder(song, ptr, ui.time(), Some(after + from));
            }
        }
    }
    if let Some((from, to, _)) = drag.dropped {
        if !shell.song_drag.is_active() {
            shell.move_in_queue(after + from, after + to);
        }
    }
    let lift_t = ui.flag(id("pane-queue-lift"), drag.dragging.is_some(), if animations { 0.2 } else { 0.0 });
    let mut list = col().scroll_y(list_id).grow(1.0).min_h(0.0).pad(8.0, 14.0, 28.0, 14.0);
    if let Some(song) = shell.current.clone() {
        let anim = animations_enabled(&shell.settings);
        let cover = cover_fade::cover(ui, id("pane-cover"), &song.thumbnail, anim, |u| shell.images.get(&shell.backend, u, 46.0, 46.0, scale));
        let art = cover.stack(46.0, 46.0, 10.0, div().radius(10.0).bg(surface()));
        let now = row()
            .gap(11.0)
            .p(12.0)
            .radius(14.0)
            .bg(surface())
            .stroke(0.75, border_subtle())
            .margin(0.0, 0.0, 10.0, 0.0)
            .child(art)
            .child(col().gap(2.0).min_w(0.0).grow(1.0).child(text(song.title.clone(), font(14.0, text_color()).lines(1))).child(text(song.artist_names(), font(12.0, text_secondary()).lines(1))));
        list = list.child(now);
    } else if shell.queue.is_empty() && !shell.song_drag.is_song_active() {
        return list.child(text("Nothing playing yet. Pick a song from your home.", font(14.0, text_secondary()).line_height(1.4)).margin(6.0, 2.0, 0.0, 2.0));
    }
    let upcoming: Vec<(usize, natki_core::youtube::models::SongItem)> = shell.queue.iter().cloned().enumerate().skip(after).take(60).collect();

    // External song drag hover detection inside the Queue pane
    let ext_slot: Option<usize> = if shell.song_drag.is_song_active() {
        if let (Some(list_rect), Some((px, py))) = (ui.rect(list_id), ui.input.pointer) {
            if list_rect.contains(px, py) {
                let mut slot = upcoming.len();
                for (k, (i, _)) in upcoming.iter().enumerate() {
                    if let Some(rr) = ui.rect(id_at("queue-row", *i)) {
                        if py < rr.y + rr.h * 0.5 {
                            slot = k;
                            break;
                        }
                    }
                }
                shell.song_drag.register_queue_slot(after + slot, slot == 0);
                Some(slot)
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    if upcoming.is_empty() && ext_slot.is_none() {
        // youtube's radio for the song fills this in a moment after it starts
        return list.child(text("Finding what plays next...", font(13.0, text_secondary())).margin(6.0, 2.0, 0.0, 2.0));
    }
    list = list.child(text(crate::i18n::tr_str("Up next").to_uppercase(), mono(10.0, text_tertiary())).margin(4.0, 2.0, 6.0, 2.0));
    let ext_bar = || {
        div()
            .w_full()
            .h(3.0)
            .margin(3.0, 4.0, 3.0, 4.0)
            .radius(2.0)
            .no_shrink()
            .bg(crate::theme::accent())
    };
    let mut lifted_card: Option<El<'a>> = None;
    let hovered_row = drag.dragging.is_none().then(|| {
        upcoming.iter().find_map(|(i, _)| {
            let me = id_at("queue-row", *i);
            (ui.pointer_in(me) || ui.hovered(me)).then_some(me)
        })
    }).flatten();
    let h_drop = hover_droplet(ui, id("pane-queue-hover-drop"), hovered_row, None, DropletStyle::hover(10.0));
    let mut rows_box = col().w_full().child(h_drop.layer);
    for (k, (i, next)) in upcoming.iter().enumerate() {
        if ext_slot == Some(k) {
            rows_box = rows_box.child(ext_bar());
        }
        let i = *i;
        let me = id_at("queue-row", i);
        if !has_current && ui.clicked(me) && !drag.suppresses_click() {
            shell.play_queued(i);
            return list.child(rows_box);
        }
        if ui.context_clicked(me) && !drag.suppresses_click() {
            super::sheet::open_queued(shell, next.clone(), i, me, ui.input.pointer);
        }
        let h = hover(ui, me);
        let cover = shell.covers(scale).get(&next.thumbnail, 40.0, 40.0);
        let art = match cover {
            Some(c) => image(c).size(40.0, 40.0).radius(8.0),
            None => div().size(40.0, 40.0).no_shrink().radius(8.0).bg(surface()),
        };
        let shift = ui.reorder_spring_shift(&drag, k, id(&next.id), QUEUE_PITCH, QUEUE_POCKET_EXPAND * lift_t, animations);
        let lifted = drag.lifts(k);
        let hold_p = drag.holding.and_then(|(idx, p)| (idx == k).then_some(p));
        // the buttons stay while the pointer is on them, since that takes the hover off the row itself
        let shown = ui.anim(sub(me, 3), if ui.pointer_in(me) || lifted { 1.0 } else { 0.0 }, HOVER, Curve::Ease);
        let row_bg = if let Some(p) = hold_p {
            surface_hover().with_alpha((0.55 + 0.35 * p).min(1.0))
        } else if h_drop.active_drawn {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha(h)
        };
        let mut r = row()
            .id(me)
            .w_full()
            .h(QUEUE_ROW_H)
            .no_shrink()
            .gap(11.0)
            .p(6.0)
            .radius(10.0)
            .align_center()
            .bg(row_bg)
            .child(art)
            .child(col().gap(2.0).min_w(0.0).grow(1.0).child(text(next.title.clone(), font(13.0, text_color()).lines(1))).child(text(next.artist_names(), font(11.5, text_secondary()).lines(1))));
        if let Some(p) = hold_p {
            r = r.stroke(1.0, border_glass().with_alpha(0.55 * p)).scale(1.0 - 0.014 * p);
        }
        if shown > 0.01 {
            r = r.child(super::queue::small_button(ui, id_at("queue-remove", i), "close", shown));
            if shell.steer.is_none() {
                r = r.child(super::queue::small_button(ui, id_at("queue-grip", i), "list", shown));
            }
        }
        if lifted {
            let sway = (drag.drag_dx * 0.14).clamp(-10.0, 10.0);
            let mut card = r
                .bg(surface_hover().lerp(panel(), 0.25))
                .stroke(1.0, border_glass())
                .shadow(10.0, 24.0, Color::BLACK.with_alpha(0.45))
                .scale(1.02)
                .offset(sway, 0.0);
            if blur_enabled(&shell.settings) {
                card = card.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.75);
            }
            lifted_card = Some(card);
            rows_box = rows_box.child(div().w_full().h(QUEUE_ROW_H).no_shrink());
        } else {
            rows_box = rows_box.child(r.offset(0.0, shift));
        }
    }
    if ext_slot == Some(upcoming.len()) {
        rows_box = rows_box.child(ext_bar());
    }
    list = list.child(rows_box);
    if let Some(card) = lifted_card {
        let card_y = lifted_card_y(drag.grab_row_y, ui.rect(list_id), ui.input.pointer.map(|(_, py)| py), drag.pointer_dy, QUEUE_ROW_H);
        return div().grow(1.0).min_h(0.0).w_full().clip().child(list).child(
            div()
                .absolute(Some(card_y), Some(14.0), None, Some(14.0))
                .child(card),
        );
    }
    list
}

fn lifted_card_y(grab_row_y: Option<f32>, list_rect: Option<Rect>, pointer_y: Option<f32>, pointer_dy: f32, row_h: f32) -> f32 {
    let Some(lr) = list_rect else { return 0.0; };
    let max_y = (lr.h - row_h).max(0.0);
    let raw = match grab_row_y {
        Some(ry) => (ry - lr.y) + pointer_dy,
        None => pointer_y.map_or(0.0, |py| py - lr.y - row_h * 0.5),
    };
    raw.clamp(0.0, max_y)
}

// windows and linux place their window controls in the top-right corner, so keep the docked pane header well below them
fn header_top(mac: bool) -> f32 {
    if mac || crate::system::MOBILE { 14.0 } else { (super::window_controls::BOTTOM - OUTER_GAP + 30.0).max(14.0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_mac_pane_header_clears_window_controls() {
        assert_eq!(header_top(true), 14.0);
        assert!(OUTER_GAP + header_top(false) >= super::super::window_controls::BOTTOM + 24.0);
    }

    #[test]
    fn lifted_card_y_tracks_grabbed_row_and_clamps_to_list() {
        let lr = Rect::new(800.0, 120.0, 320.0, 400.0);
        assert_eq!(lifted_card_y(Some(320.0), Some(lr), Some(340.0), 0.0, 52.0), 200.0);
        assert_eq!(lifted_card_y(Some(320.0), Some(lr), Some(380.0), 40.0, 52.0), 240.0);
        assert_eq!(lifted_card_y(Some(320.0), Some(lr), Some(100.0), -250.0, 52.0), 0.0);
        assert_eq!(lifted_card_y(Some(320.0), Some(lr), Some(700.0), 300.0, 52.0), 348.0);
        assert_eq!(lifted_card_y(None, Some(lr), Some(220.0), 0.0, 52.0), 74.0);
        assert_eq!(lifted_card_y(Some(320.0), None, Some(340.0), 10.0, 52.0), 0.0);
    }
}
