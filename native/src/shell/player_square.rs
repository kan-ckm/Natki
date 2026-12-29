// the full player's square look, the cover as a rounded card in the middle of its side with the seek bar and song under it, and nothing dissolving or reflected

use super::cover_fade;
use super::player::{action_discs, seek_line_with_dur, time_row, transport_row, Stage, LYRICS_FROM};
use super::settings_prefs::{animations_enabled, blur_enabled};
use super::Shell;
use crate::gfx::{Align, Color, Rect, Scene, TextSystem};
use crate::theme::{display, font, surface, text_color};
use crate::ui::{col, div, id, row, sub, text, El, Ui};
use crate::widgets::{bounce, hover};

// the card's rounded corners, its share of the room left of the lyrics, and how much of the window's height it may take
const RADIUS: f32 = 16.0;
const SIDE_FRAC: f32 = 0.6;
const HEIGHT_FRAC: f32 = 0.5;

// from the card down, the gap, the times with the seek bar, title and artist, then the transport that comes and goes
const INFO_GAP: f32 = 22.0;
const INFO_H: f32 = 104.0;
const TRANSPORT_H: f32 = 66.0;
const MARGIN: f32 = 22.0;

// a little shade over the whole wash, since nothing darkens the lyrics side the way the edge to edge look's panel does
const SHADE: f32 = 0.24;

// where the card sits for a window, worked out once a frame before anything is drawn
pub(super) struct Card {
    x: f32,
    y: f32,
    side: f32,
    // how far the card rises when the transport shows and would otherwise run off the bottom
    lift_room: f32,
}

impl Card {
    pub fn new(w: f32, h: f32) -> Self {
        let room = w * LYRICS_FROM;
        let side = (room * SIDE_FRAC).min(h * HEIGHT_FRAC).min(h - INFO_GAP - INFO_H - MARGIN * 2.0).max(96.0);
        // centred in the window while the transport rests, nudged up only when the song under it wouldn't fit
        let y = ((h - side) * 0.5).min(h - MARGIN - INFO_H - INFO_GAP - side).max(MARGIN);
        let overflow = y + side + INFO_GAP + INFO_H + TRANSPORT_H + MARGIN - h;
        Self { x: (room - side) * 0.5, y, side, lift_room: overflow.clamp(0.0, (y - MARGIN).max(0.0)) }
    }

    // the pointer over the bottom of the card or the song under it, where the transport wakes up
    pub fn near_info(&self, x: f32, y: f32) -> bool {
        x > self.x - 40.0 && x < self.x + self.side + 40.0 && y > self.y + self.side * 0.7
    }
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, stage: &Stage, card: &Card) {
    let Stage { w, h, url, song, anim, controls_vis, .. } = *stage;
    let (s, side) = (scene.scale(), card.side);
    scene.fill(Rect::new(0.0, 0.0, w, h), 0.0, Color::BLACK.with_alpha(SHADE));

    // the card rises with the transport the same way the edge to edge look's title settles
    let lift = card.lift_room * controls_vis;
    let rect = Rect::new(card.x, card.y - lift, side, side);
    let still = cover_fade::cover(ui, id("fp-cover"), url, anim, |u| shell.images.get(&shell.backend, u, side, side, s));
    let live = shell.yt_video_image.or(shell.canvas_image);
    let live_fade = ui.flag(sub(id("fp-canvas-fade"), song), live.is_some(), if anim { 0.45 } else { 0.0 });
    scene.soft(rect.translate(0.0, 18.0), RADIUS, 44.0, Color::BLACK.with_alpha(0.45));
    if super::settings_prefs::player_visualizer_enabled(&shell.settings) {
        let cover_tint = shell.images.theme(url);
        shell.visualizer.draw_halo(scene, rect, RADIUS, cover_tint);
    }
    if still.gap() > 0.001 && live_fade < 0.999 {
        scene.fill(rect, RADIUS, surface());
    }
    if live_fade < 0.999 {
        still.draw(scene, rect, RADIUS, 1.0);
    }
    if let Some(cv) = live.filter(|_| live_fade > 0.001) {
        scene.image(cv, rect, RADIUS, live_fade);
    }
    scene.stroke(rect, RADIUS, 1.0, Color::WHITE.with_alpha(0.10));

    let top = rect.bottom() + INFO_GAP;
    let info = info(shell, ui, side, controls_vis);
    ui.render(scene, text_system, info, Rect::new(card.x, top, side, (h - top).max(0.0)));
}

// the times over the seek bar, the title and who sang it centred under that, and the transport when it's awake
fn info<'a>(shell: &mut Shell, ui: &mut Ui, side: f32, controls_vis: f32) -> El<'a> {
    let (title, from, linked_artist) = match &shell.current {
        Some(s) => {
            let album = s.album.as_ref().map(|a| a.name.clone()).unwrap_or_default();
            let artists = s.artist_names();
            let linked = s.artists.iter().any(|a| a.id.is_some());
            (s.title.clone(), if album.is_empty() { artists } else { format!("{artists} — {album}") }, linked)
        }
        None => (crate::i18n::tr_str("Nothing playing").to_string(), crate::i18n::tr_str("Pick a song").to_string(), false),
    };
    let (position, duration) = (shell.shown_position(), shell.duration());
    let progress = if duration > 0.0 { (position / duration) as f32 } else { 0.0 };
    let info_id = id("fp-song-info");
    let artist_id = id("fp-artist-link");
    let lit = if shell.current.is_some() { hover(ui, info_id) } else { 0.0 };
    let artist_lit = if linked_artist { hover(ui, artist_id) } else { 0.0 };
    let press = if shell.current.is_some() { bounce(ui, info_id, 1.0, 0.985) } else { 1.0 };
    let glass_on = blur_enabled(&shell.settings);
    let transport = transport_row(shell, ui).margin(10.0, 0.0, 0.0, 0.0).opacity(controls_vis * controls_vis).offset(0.0, 10.0 * (1.0 - controls_vis));
    let inset = (side * 0.04).clamp(6.0, 18.0);
    let vis_bars = shell.visualizer.bars;
    let vis_energy = shell.visualizer.energy();
    let vis_strip = (super::settings_prefs::player_visualizer_enabled(&shell.settings) && vis_energy > 0.005).then(|| {
        let w_strip = (side * 0.68).clamp(120.0, 220.0);
        crate::ui::row().w_full().justify_center().margin(0.0, 0.0, 6.0, 0.0).child(
            crate::ui::paint(move |p: &mut crate::ui::Painter<'_>, r: Rect| {
                let dummy = super::player_focus::VisualizerState { bars: vis_bars, bass: 0.0, vocal: 0.0 };
                dummy.draw_strip(p.scene, r, 0.72, false);
            })
            .w(w_strip)
            .h(14.0),
        )
    });

    col()
        .w_full()
        .child_opt(vis_strip)
        .child(col().w_full().px(inset).child(time_row(position, duration)).child(seek_line_with_dur(ui, progress, duration, animations_enabled(&shell.settings)).margin(4.0, 0.0, 0.0, 0.0)))
        .child(
            row()
                .w_full()
                .px(inset)
                .margin(8.0, 0.0, 0.0, 0.0)
                .gap(8.0)
                .align_center()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            div()
                                .id(info_id)
                                .w_full()
                                .pad(3.0, 8.0, 2.0, 8.0)
                                .margin(0.0, -8.0, 0.0, -8.0)
                                .radius(10.0)
                                .bg(Color::WHITE.with_alpha(0.09 * lit))
                                .scale(press)
                                .child(text(title, display(17.5, text_color()).lines(1).align(Align::Left)).w_full()),
                        )
                        .child(
                            div()
                                .id(artist_id)
                                .w_full()
                                .min_w(0.0)
                                .child(text(from, font(13.5, Color::WHITE.with_alpha(0.68 + 0.28 * artist_lit)).lines(1)).w_full()),
                        ),
                )
                .child(action_discs(shell, ui, glass_on)),
        )
        .child(transport)
}
