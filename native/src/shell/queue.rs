// the queue in the full player in the lyrics' place, what already played, the song playing now, then what plays next with shuffle and repeat beside it

use super::Shell;
use crate::gfx::Color;
use crate::theme::{accent, accent_ink, bold, border_glass, border_subtle, font, HOVER, panel, pill_active, surface, surface_hover, text_color, text_secondary};
use crate::ui::{col, div, icon, id, id_at, image, row, sub, text, Curve, El, HoldReorderOpts, Id, Ui};
use crate::widgets::{bounce, hover};

// how many songs either side of the current one the list shows
const SHOWN: usize = 60;
const HISTORY: usize = 30;
const THUMB: f32 = 40.0;
const GAP: f32 = 2.0;

// a row is its cover plus its padding, and rows sit this far apart, which is what a drag counts in
const PITCH: f32 = THUMB + 12.0 + GAP;
const POCKET_EXPAND: f32 = 12.0;

// one song as the list shows it, its spot in the queue and a key from its id that a drag's slide follows
struct Shown {
    at: usize,
    key: Id,
    title: String,
    artist: String,
    thumbnail: String,
}

// whether the list has been put on the playing song since the queue opened
#[derive(Default)]
struct Placed(bool);

// top is how far down the list starts, and bottom keeps the last rows clear of the corner buttons
pub(super) fn view<'a>(shell: &mut Shell, ui: &mut Ui, scale: f32, top: f32, bottom: f32) -> El<'a> {
    // the clear and cross clicks land before the rows are built, so the list shows the queue as it is now
    if ui.clicked(id("fpq-clear")) {
        shell.clear_history();
    }
    if ui.clicked(id("fpq-save-queue")) && !shell.queue.is_empty() {
        super::playlist_form::open_new(shell, shell.queue.clone());
    }
    if let Some(i) = (shell.index + 1..shell.queue.len()).find(|i| ui.clicked(id_at("fpq-remove", *i))) {
        shell.remove_from_queue(i);
    }
    let list_id = id("fpq-list");
    let after = shell.index + 1;
    let ahead = shell.queue.len().saturating_sub(after).min(SHOWN);
    let animations = super::settings_prefs::animations_enabled(&shell.settings);
    let can_reorder = shell.steer.is_none() && !shell.song_drag.is_active();
    let drag = if can_reorder {
        let opts = HoldReorderOpts { hold_secs: 0.18, hold_slop: 8.0, drag_slop: 4.0, animations };
        ui.reorder_hold(list_id, ahead, PITCH, opts, |k| id_at("fpq-grip", after + k), |k| id_at("fpq-row", after + k))
    } else {
        crate::ui::Reorder::default()
    };
    if let Some((from, to, _)) = drag.dropped {
        shell.move_in_queue(after + from, after + to);
    }
    let lift_t = ui.flag(id("fpq-lift"), drag.dragging.is_some(), if animations { 0.2 } else { 0.0 });

    let pick = |from: usize, to: usize| -> Vec<Shown> {
        shell.queue.iter().enumerate().take(to).skip(from).map(|(i, s)| Shown { at: i, key: id(&s.id), title: s.title.clone(), artist: s.artist_names(), thumbnail: s.thumbnail.clone() }).collect()
    };
    let history = pick(shell.index.saturating_sub(HISTORY), shell.index);
    let now = pick(shell.index, shell.index + 1);
    let upcoming = pick(after, after + SHOWN);

    let mut list = col().scroll_y(list_id).grow(1.0).min_h(0.0).gap(GAP).pad(0.0, 24.0, bottom, 0.0);
    if !history.is_empty() {
        list = list.child(heading("History", Some(clear_button(ui))));
        for item in history {
            list = list.child(song_row(shell, ui, scale, item, 0.55, false, None));
        }
    }
    let now_id = sub(list_id, 1);
    list = list.child(div().id(now_id).child(heading("Now playing", None)));
    for item in now {
        list = list.child(song_row(shell, ui, scale, item, 1.0, true, None));
    }
    let toggles = row()
        .gap(8.0)
        .child_if(!shell.queue.is_empty(), || toggle(ui, id("fpq-save-queue"), "playlistAdd", false))
        .child(toggle(ui, id("fpq-shuffle"), "shuffle", shell.shuffle))
        .child(toggle(ui, id("fpq-repeat"), shell.repeat.icon(), shell.repeat.is_on()));
    list = list.child(heading("Playing next", Some(toggles)));
    if upcoming.is_empty() {
        list = list.child(text("Nothing's queued after this song yet.", font(14.0, text_secondary())).margin(6.0, 0.0, 0.0, 6.0));
    }
    for (k, item) in upcoming.into_iter().enumerate() {
        let shift = ui.reorder_spring_shift(&drag, k, item.key, PITCH, POCKET_EXPAND * lift_t, animations);
        let hold_p = drag.holding.and_then(|(idx, p)| (idx == k).then_some(p));
        list = list.child(song_row(shell, ui, scale, item, 1.0, false, Some((shift, drag.lifts(k), hold_p, drag.drag_dx))));
    }
    place_on_now(ui, shell.queue_open, list_id, now_id);
    col().w_full().h_full().pad(top, 0.0, 0.0, 0.0).child(list)
}

// the first time the queue shows after opening, it lands with the playing song at the top and history a scroll up
fn place_on_now(ui: &mut Ui, open: bool, list: Id, now: Id) {
    let memory = sub(list, 2);
    if !open {
        ui.memory::<Placed>(memory).0 = false;
        return;
    }
    if ui.memory::<Placed>(memory).0 {
        return;
    }
    let (Some(view), Some(at)) = (ui.rect(list), ui.rect(now)) else { return };
    let offset = ui.scroll_offset(list);
    ui.scroll_to(list, (at.y - view.y + offset).max(0.0));
    ui.memory::<Placed>(memory).0 = true;
}

fn heading<'a>(words: &'static str, side: Option<El<'a>>) -> El<'a> {
    row().justify_between().align_center().h(44.0).margin(14.0, 0.0, 4.0, 0.0).child(text(words, bold(20.0, text_color()).tracking(-0.04))).child_opt(side)
}

// one song with its cover, name and artist, the playing one sits lit and what already played sits back a little, and one still to come has a grip and a cross under the pointer
fn song_row<'a>(shell: &mut Shell, ui: &mut Ui, scale: f32, item: Shown, alpha: f32, playing: bool, upcoming: Option<(f32, bool, Option<f32>, f32)>) -> El<'a> {
    let Shown { at: i, title, artist, thumbnail, .. } = item;
    let me = id_at("fpq-row", i);
    if ui.context_clicked(me) {
        if let Some(song) = shell.queue.get(i).cloned() {
            super::sheet::open_queued(shell, song, i, me, ui.input.pointer);
        }
    }
    let lit = hover(ui, me);
    let picture = shell.images.get(&shell.backend, &thumbnail, THUMB, THUMB, scale);
    let art = div()
        .size(THUMB, THUMB)
        .no_shrink()
        .radius(8.0)
        .bg(surface())
        .clip()
        .child_opt(picture.map(|p| image(p).size(THUMB, THUMB)))
        .child_if(playing, || div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().bg(Color::BLACK.with_alpha(0.45)).child(icon("volume", 15.0, text_color())));
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(2.0)
        .child(text(title, bold(14.0, text_color()).lines(1)).min_w(0.0))
        .child(text(artist, font(12.5, text_secondary()).lines(1)).min_w(0.0));
    let mut r = row()
        .id(me)
        .gap(12.0)
        .p(6.0)
        .radius(12.0)
        .align_center()
        .opacity(alpha + (1.0 - alpha) * lit)
        .bg(if playing { surface().lerp(surface_hover(), lit) } else { surface_hover().with_alpha(lit) })
        .child(art)
        .child(words);
    let Some((shift, lifted, hold_p, drag_dx)) = upcoming else { return r };
    if let Some(p) = hold_p {
        r = r.bg(surface_hover().with_alpha((0.55 + 0.35 * p).min(1.0))).stroke(1.0, border_glass().with_alpha(0.55 * p)).scale(1.0 - 0.014 * p);
    }
    // the buttons stay while the pointer is on them, since that takes the hover off the row itself
    let over = ui.pointer_in(me) || lifted;
    let shown = ui.anim(sub(me, 3), if over { 1.0 } else { 0.0 }, HOVER, Curve::Ease);
    if shown > 0.01 {
        r = r.child(small_button(ui, id_at("fpq-remove", i), "close", shown));
        // the steered phone can't be told a new order, so there's nothing to drag
        if shell.steer.is_none() {
            r = r.child(small_button(ui, id_at("fpq-grip", i), "list", shown));
        }
    }
    if lifted {
        let sway = (drag_dx * 0.12).clamp(-10.0, 10.0);
        r = r
            .bg(surface_hover().lerp(panel(), 0.25))
            .stroke(1.0, border_glass())
            .shadow(10.0, 24.0, Color::BLACK.with_alpha(0.45))
            .scale(1.02)
            .opacity(1.0)
            .offset(sway, shift);
        return r;
    }
    r.offset(0.0, shift)
}

// a round icon button that fades in with its row
pub(super) fn small_button<'a>(ui: &mut Ui, me: Id, glyph: &'static str, shown: f32) -> El<'a> {
    let lit = hover(ui, me);
    row()
        .id(me)
        .size(30.0, 30.0)
        .no_shrink()
        .radius(15.0)
        .center()
        .opacity(shown)
        .bg(surface_hover().with_alpha(lit))
        .child(icon(glyph, 14.0, text_secondary().lerp(text_color(), lit)))
}

// a small pill beside the history heading that forgets what already played
fn clear_button<'a>(ui: &mut Ui) -> El<'a> {
    let me = id("fpq-clear");
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.04, 0.94);
    row()
        .id(me)
        .h(30.0)
        .px(14.0)
        .radius(15.0)
        .center()
        .bg(surface().lerp(surface_hover(), lit))
        .stroke(1.0, border_subtle())
        .scale(press)
        .child(text("Clear", bold(13.0, text_color())))
}

// a small round toggle, filled with accent while it's on
fn toggle<'a>(ui: &mut Ui, me: Id, glyph: &'static str, on: bool) -> El<'a> {
    let lit = hover(ui, me);
    let on_t = ui.active_t(me, on);
    let press = bounce(ui, me, 1.06, 0.92);
    row()
        .id(me)
        .size(32.0, 32.0)
        .radius(16.0)
        .center()
        .bg(pill_active().lerp(surface_hover(), lit).lerp(accent(), on_t))
        .scale(press)
        .child(icon(glyph, 14.0, text_color().lerp(accent_ink(), on_t)))
}
