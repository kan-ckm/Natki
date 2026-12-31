// a small working picture of natki, drawn with the palette it's given so a look can be tried before it's picked. it's laid
// out like the real window at about half its size: the same buttons in the same places, so what's learned here is true there

use crate::gfx::{Color, Fill, Rect, Weight};
use crate::shell::player::{seek_wave, WaveLook};
use crate::theme::{display, drawn, Palette};
use crate::ui::{col, div, icon, id, paint, row, text, text_raw, El, Id};

pub(super) const W: f32 = 640.0;
pub(super) const H: f32 = 412.0;
const RAIL: f32 = 40.0;
const DOCK: f32 = 46.0;
const DOCK_W: f32 = 470.0;
const PANE: f32 = 176.0;
const HERO: f32 = 156.0;
const FINDER: f32 = 300.0;
// how long the made up songs say they are
const SONG_LENGTH: f32 = 204.0;
pub(super) const SONG_SECS: f32 = 6.0;

struct Song {
    title: &'static str,
    artist: &'static str,
    from: Color,
    to: Color,
}

// made up songs, so nothing here stands for a real artist
const SONGS: [Song; 6] = [
    Song { title: "Midnight Echoes", artist: "Nova Lane", from: Color::hex(0x5b4bd6), to: Color::hex(0x1b1446) },
    Song { title: "Paper Moons", artist: "Ida Vale", from: Color::hex(0xf0935c), to: Color::hex(0x8a2f4a) },
    Song { title: "Glass Garden", artist: "Kite & Co", from: Color::hex(0x4fc3a1), to: Color::hex(0x12403f) },
    Song { title: "Slow Tide", artist: "Harbor Nine", from: Color::hex(0x5aa9e6), to: Color::hex(0x173a6b) },
    Song { title: "Late Trains", artist: "The Overpass", from: Color::hex(0xe0b04a), to: Color::hex(0x5a3410) },
    Song { title: "Soft Static", artist: "June Arcade", from: Color::hex(0xe26aa5), to: Color::hex(0x4a1748) },
];

const LYRICS: [&str; 6] = ["City lights go soft and low", "Every window knows your name", "Let the quiet carry on", "Midnight echoes, stay a while", "Turn it up and drift along", "We have nowhere else to be"];

#[derive(Clone, Copy)]
pub(super) struct View {
    pub pal: Palette,
    // seconds the picture has played, songs follow each other every SONG_SECS
    pub played: f32,
    pub playing: bool,
    // where the player bar sits, 0 to 1 across and 0 at the bottom to 1 at the top
    pub bar: (f32, f32),
    pub finder: f32,
    pub lyrics: f32,
    pub player: f32,
}

// what's clicked in the picture itself: the bar opens its player and the cross in the player closes it
pub(super) fn dock_id() -> Id {
    id("ob-demo-dock")
}

pub(super) fn player_close_id() -> Id {
    id("ob-demo-player-close")
}

pub(super) fn song_at(played: f32) -> usize {
    (played.max(0.0) / SONG_SECS) as usize % SONGS.len()
}

// how wide the window can be in this box
pub(super) fn fit(side: Rect) -> f32 {
    side.w.min(side.h * W / H).min(860.0)
}

// how far into its song the picture is
pub(super) fn song_part(played: f32) -> f32 {
    (played.max(0.0) / SONG_SECS).fract()
}

// the song before this one
pub(super) fn song_before(index: usize) -> usize {
    (index + SONGS.len() - 1) % SONGS.len()
}

pub(super) fn song_color(index: usize) -> Color {
    SONGS[index % SONGS.len()].from
}

pub(super) fn cover<'a>(index: usize, side: f32, radius: f32) -> El<'a> {
    let index = index % SONGS.len();
    let song = &SONGS[index];
    paint(move |p, r: Rect| {
        p.scene.push_clip(r, radius);
        p.scene.fill(r, 0.0, Fill::Linear { from: (r.x, r.y), to: (r.right(), r.bottom()), start: song.from, end: song.to });
        let pale = Color::hex(0xffffff);
        let ball = |x: f32, y: f32, d: f32| Rect::new(r.x + (x - d * 0.5) * r.w, r.y + (y - d * 0.5) * r.h, d * r.w, d * r.h);
        match index {
            0 => {
                let moon = ball(0.62, 0.40, 0.46);
                p.scene.fill(moon, moon.w * 0.5, pale.with_alpha(0.82));
                let bite = ball(0.72, 0.33, 0.40);
                p.scene.fill(bite, bite.w * 0.5, song.from.lerp(song.to, 0.42));
            }
            1 => {
                for (i, d) in [0.96, 0.68, 0.40].into_iter().enumerate() {
                    let ring = ball(0.5, 0.98, d);
                    p.scene.fill(ring, ring.w * 0.5, pale.with_alpha(0.16 + 0.12 * i as f32));
                }
            }
            2 => {
                for (x, y) in [(0.36, 0.36), (0.64, 0.36), (0.36, 0.64), (0.64, 0.64)] {
                    let petal = ball(x, y, 0.40);
                    p.scene.fill(petal, petal.w * 0.5, pale.with_alpha(0.30));
                }
            }
            4 => {
                for (i, tall) in [0.34, 0.58, 0.44, 0.72, 0.50].into_iter().enumerate() {
                    p.scene.fill(Rect::new(r.x + r.w * (0.12 + 0.16 * i as f32), r.y + r.h * (1.0 - tall), r.w * 0.11, r.h * tall), 0.0, pale.with_alpha(0.34 + 0.08 * (i % 3) as f32));
                }
            }
            5 => {
                for (d, tone) in [(0.72, pale.with_alpha(0.80)), (0.50, song.from.lerp(song.to, 0.5)), (0.20, pale.with_alpha(0.80))] {
                    let disc = ball(0.5, 0.5, d);
                    p.scene.fill(disc, disc.w * 0.5, tone);
                }
            }
            _ => {
                for i in 0..4 {
                    let y = r.y + r.h * (0.42 + 0.15 * i as f32);
                    p.scene.fill(Rect::new(r.x, y, r.w, r.h * 0.07), 0.0, pale.with_alpha(0.42 - 0.08 * i as f32));
                }
                let sun = ball(0.5, 0.26, 0.24);
                p.scene.fill(sun, sun.w * 0.5, pale.with_alpha(0.88));
            }
        }
        p.scene.pop_clip();
    })
    .size(side, side)
    .no_shrink()
}

fn line<'a>(pal: &Palette, k: f32) -> El<'a> {
    div().w(24.0 * k).h(1.0).no_shrink().bg(pal.border_subtle)
}

fn rail<'a>(pal: &Palette, k: f32) -> El<'a> {
    let spot = |glyph: &'static str, side: f32, on: bool, boxed: bool| {
        let bg = if on { pal.pill_active } else if boxed { pal.surface } else { Color::TRANSPARENT };
        let ink = if on || boxed { pal.text } else { pal.text_secondary };
        let spot = row().size(side * k, side * k).no_shrink().radius(7.0 * k).center().bg(bg).child(icon(glyph, side * 0.46 * k, ink));
        if boxed { spot.stroke(1.0, pal.border_subtle) } else { spot }
    };
    let mut rail = col()
        .w(RAIL * k)
        .h_full()
        .no_shrink()
        .align_center()
        .pad(8.0 * k, 0.0, 9.0 * k, 0.0)
        .gap(3.0 * k)
        .child(crate::widgets::logo(28.0 * k, 1.0))
        .child(spot("sidebarExpand", 18.0, false, false))
        .child(line(pal, k))
        .child(spot("homeFilled", 24.0, true, false));
    for glyph in ["search", "library", "folder"] {
        rail = rail.child(spot(glyph, 23.0, false, false));
    }
    rail = rail.child(line(pal, k)).child(spot("heartFilled", 20.0, false, true)).child(spot("plus", 20.0, false, true)).child(div().grow(1.0)).child(line(pal, k));
    for glyph in ["search", "update", "info", "settings"] {
        rail = rail.child(spot(glyph, 19.0, false, false));
    }
    rail.child(row().size(15.0 * k, 15.0 * k).no_shrink().radius(7.5 * k).center().bg(pal.surface_hover).child(icon("profile", 7.5 * k, pal.text)))
}

fn window_buttons<'a>(pal: &Palette, k: f32) -> El<'a> {
    let mut buttons = row().w(48.0 * k).h(16.0 * k).radius(8.0 * k).center().gap(9.0 * k).bg(pal.surface).stroke(1.0, pal.border_subtle);
    for glyph in ["winMin", "winMax", "winClose"] {
        buttons = buttons.child(icon(glyph, 6.0 * k, pal.text_secondary));
    }
    buttons
}

// the big banner: the greeting, what's on, and the song's own cover melting into the page
fn hero<'a>(pal: &Palette, v: &View, now: usize, k: f32) -> El<'a> {
    let song = &SONGS[now];
    let (page, tint) = (pal.bg, pal.bg.lerp(song.from.lerp(song.to, 0.6), 0.34));
    let button = |glyph: &'static str, label: &'static str, main: bool| {
        let ink = if main { pal.accent_ink } else { pal.text };
        let b = row()
            .h(20.0 * k)
            .px(9.0 * k)
            .gap(5.0 * k)
            .radius(10.0 * k)
            .no_shrink()
            .align_center()
            .bg(if main { pal.accent } else { pal.surface.with_alpha(0.6) })
            .child(icon(glyph, 7.5 * k, ink))
            .child(text(label, drawn(8.0 * k, Weight::Bold, ink).lines(1)).no_shrink());
        if main { b } else { b.stroke(1.0, pal.border_glass) }
    };
    div()
        .w_full()
        .h(HERO * k)
        .no_shrink()
        .clip()
        .bg(tint)
        .child(cover(now, HERO * k, 0.0).absolute(Some(0.0), Some(0.0), None, None))
        .child(
            paint(move |p, r: Rect| {
                let art = Rect::new(r.right() - r.h - 1.0, r.y, r.h + 1.0, r.h);
                p.scene.fill(art, 0.0, Fill::Linear { from: (art.x, art.y), to: (art.x + art.w * 0.62, art.y), start: tint, end: tint.with_alpha(0.0) });
                p.scene.fill(r, 0.0, Fill::Linear { from: (r.x, r.y + r.h * 0.45), to: (r.x, r.bottom()), start: page.with_alpha(0.0), end: page });
            })
            .w_full()
            .h_full()
            .absolute(Some(0.0), None, None, Some(0.0)),
        )
        .child(
            col()
                .w_full()
                .h_full()
                .pad(18.0 * k, 14.0 * k, 26.0 * k, 14.0 * k)
                .child(text("Welcome back", display(17.0 * k, pal.text)).no_shrink())
                .child(
                    row()
                        .margin(3.0 * k, 0.0, 0.0, 0.0)
                        .gap(4.0 * k)
                        .child(text("Now playing", drawn(8.5 * k, Weight::SemiBold, pal.text_secondary).lines(1)).no_shrink())
                        .child(text_raw(song.title, drawn(8.5 * k, Weight::Bold, pal.text).lines(1)).no_shrink()),
                )
                .child(div().grow(1.0))
                .child(
                    row()
                        .gap(5.0 * k)
                        .child(if v.playing { button("pause", "Pause", true) } else { button("play", "Play", true) })
                        .child(button("queueMusic", "Add to queue", false))
                        .child(button("album", "Open album", false)),
                )
                .absolute(Some(0.0), None, None, Some(0.0)),
        )
}

fn page<'a>(pal: &Palette, v: &View, now: usize, k: f32) -> El<'a> {
    let tile = |index: usize| {
        let song = &SONGS[index];
        row()
            .grow(1.0)
            .w(0.0)
            .h(33.0 * k)
            .pad(0.0, 6.0 * k, 0.0, 4.0 * k)
            .gap(7.0 * k)
            .radius(8.0 * k)
            .bg(pal.surface)
            .stroke(1.0, pal.border_subtle)
            .child(cover(index, 25.0 * k, 5.0 * k))
            .child(
                col()
                    .grow(1.0)
                    .w(0.0)
                    .min_w(0.0)
                    .gap(1.5 * k)
                    .child(text_raw(song.title, drawn(8.5 * k, Weight::Bold, pal.text).lines(1)))
                    .child(text_raw(song.artist, drawn(6.8 * k, Weight::SemiBold, pal.text_secondary).mono().lines(1))),
            )
    };
    let tiles = |from: usize| row().w_full().no_shrink().px(14.0 * k).gap(5.0 * k).child(tile(from)).child(tile(from + 1)).child(tile(from + 2));
    let mut shelf = row().w_full().no_shrink().px(14.0 * k).gap(11.0 * k);
    for index in [2, 5, 0, 3, 4, 1] {
        shelf = shelf.child(cover(index, 80.0 * k, 9.0 * k));
    }
    col()
        .w_full()
        .h_full()
        .gap(5.0 * k)
        .child(tiles(0))
        .child(tiles(3))
        .child(hero(pal, v, now, k).margin(4.0 * k, 0.0, 0.0, 0.0))
        .child(
            col()
                .w_full()
                .no_shrink()
                .px(14.0 * k)
                .gap(1.0 * k)
                .child(text_raw("01", drawn(6.0 * k, Weight::SemiBold, pal.text_tertiary).mono()))
                .child(text("Recently played", drawn(12.0 * k, Weight::Bold, pal.text).lines(1))),
        )
        .child(shelf)
}

fn meter<'a>(pal: &Palette, v: &View, k: f32) -> El<'a> {
    let (accent, played, playing) = (pal.accent, v.played, v.playing);
    paint(move |p, r: Rect| {
        for i in 0..4 {
            let beat = if playing { 0.5 + 0.5 * (played * (5.1 + 1.3 * i as f32) + i as f32 * 1.7).sin() } else { 0.0 };
            let tall = r.h * (0.24 + 0.76 * beat);
            p.scene.fill(Rect::new(r.x + i as f32 * 2.2 * k, r.y + (r.h - tall) * 0.5, 1.3 * k, tall), 0.65 * k, accent);
        }
    })
    .size(8.0 * k, 6.0 * k)
    .no_shrink()
}

fn clock(secs: f32) -> String {
    format!("{}:{:02}", secs as u32 / 60, secs as u32 % 60)
}

fn dock<'a>(pal: &Palette, v: &View, now: usize, wide: f32, k: f32) -> El<'a> {
    let song = &SONGS[now];
    let pulse = if v.playing { 0.5 + 0.5 * (v.played * 7.0).sin() } else { 0.0 };
    let look = WaveLook { height: 10.0 * k, idle: pal.text.with_alpha(0.22), sung: pal.accent, lit: 0.0, pulse };
    let small = |glyph: &'static str| icon(glyph, 8.5 * k, pal.text_secondary);
    let time = |secs: f32| text_raw(clock(secs), drawn(6.0 * k, Weight::SemiBold, pal.text_tertiary).mono()).no_shrink();
    // clicking the cover or the names opens the player, the rest of the bar has its own buttons
    let chip = row()
        .id(dock_id())
        .h(36.0 * k)
        .gap(7.0 * k)
        .no_shrink()
        .child(cover(now, 28.0 * k, 6.0 * k))
        .child(
            col()
                .w(74.0 * k)
                .gap(2.0 * k)
                .child(text_raw(song.title, drawn(8.5 * k, Weight::Bold, pal.text).lines(1)))
                .child(row().gap(3.0 * k).child(meter(pal, v, k)).child(text_raw(song.artist, drawn(7.0 * k, Weight::SemiBold, pal.text_secondary).lines(1)))),
        );
    let at = song_part(v.played);
    let center = col()
        .grow(1.0)
        .w(0.0)
        .min_w(0.0)
        .align_center()
        .gap(2.0 * k)
        .child(
            row()
                .gap(9.0 * k)
                .child(small("shuffle"))
                .child(icon("prev", 9.5 * k, pal.text))
                .child(row().size(19.0 * k, 19.0 * k).radius(9.5 * k).center().bg(pal.accent).child(icon(if v.playing { "pause" } else { "play" }, 8.0 * k, pal.accent_ink)))
                .child(icon("next", 9.5 * k, pal.text))
                .child(small("repeat")),
        )
        .child(row().w_full().gap(5.0 * k).child(time(at * SONG_LENGTH)).child(seek_wave(id("ob-demo-wave"), song.title, at, look).grow(1.0).min_w(0.0)).child(time(SONG_LENGTH)));
    let pane_open = row().size(17.0 * k, 17.0 * k).radius(5.0 * k).center().bg(pal.pill_active.with_alpha(pal.pill_active.a * v.lyrics)).child(icon("lyrics", 8.5 * k, pal.text_secondary.lerp(pal.text, v.lyrics)));
    // the volume gives up its place when the lyrics take theirs, as in the real bar
    let volume = row().w(50.0 * k * (1.0 - v.lyrics)).no_shrink().clip().opacity(1.0 - v.lyrics).gap(5.0 * k).child(small("volume")).child(div().w(34.0 * k).h(1.5 * k).no_shrink().radius(k).bg(pal.accent));
    row()
        .w(wide * k)
        .h(DOCK * k)
        .px(9.0 * k)
        .gap(9.0 * k)
        .radius(16.0 * k)
        .bg(pal.panel.lerp(pal.surface_hover, 0.35))
        .stroke(1.0, pal.border_glass)
        .shadow(8.0 * k, 24.0 * k, Color::BLACK.with_alpha(0.45))
        .child(chip)
        .child(row().gap(8.0 * k).no_shrink().child(small("heart")).child(small("download")))
        .child(center)
        .child(row().gap(7.0 * k).no_shrink().child(pane_open).child(small("queue")).child(volume).child(small("miniPlayer")).child(small("expand")))
}

fn words<'a>(v: &View, ink: Color, size: f32, k: f32) -> El<'a> {
    let at = v.played * 0.55;
    let line = at as usize;
    // the words glide up in the last quarter of each line
    let glide = crate::ui::Curve::Ios.at((at.fract() - 0.72) / 0.28);
    let tall = size * 2.92;
    let mut words = col().w_full().offset(0.0, -(glide + 1.0) * tall * k);
    for i in 0..9 {
        let far = i as f32 - 2.0 - glide;
        let lit = (1.0 - far.abs()).clamp(0.0, 1.0);
        words = words.child(
            row()
                .w_full()
                .h(tall * k)
                .no_shrink()
                .child(text_raw(LYRICS[(line + i) % LYRICS.len()], drawn(size * k, Weight::Bold, ink.with_alpha(0.26 + 0.74 * lit)).line_height(1.15))),
        );
    }
    words
}

fn lyrics_pane<'a>(pal: &Palette, v: &View, k: f32) -> El<'a> {
    let tabs = row()
        .h(16.0 * k)
        .px(2.0 * k)
        .radius(8.0 * k)
        .bg(pal.surface)
        .child(row().size(17.0 * k, 13.0 * k).center().child(icon("queue", 7.0 * k, pal.text_secondary)))
        .child(row().size(17.0 * k, 13.0 * k).radius(6.5 * k).center().bg(pal.pill_active).child(icon("lyrics", 7.0 * k, pal.text)));
    col()
        .w(PANE * k)
        .h_full()
        .pad(30.0 * k, 9.0 * k, 0.0, 9.0 * k)
        .gap(8.0 * k)
        .bg(pal.panel)
        .stroke(1.0, pal.border_subtle)
        .child(row().w_full().no_shrink().justify_between().child(tabs).child(row().size(16.0 * k, 16.0 * k).radius(8.0 * k).center().bg(pal.surface).child(icon("close", 6.0 * k, pal.text))))
        .child(text("Lyrics", drawn(9.5 * k, Weight::Bold, pal.text).lines(1)).no_shrink())
        .child(div().w_full().grow(1.0).h(0.0).min_h(0.0).clip().child(words(v, pal.text, 13.0, k)))
}

// the big player: the cover on the left, the words on the right, over the song's own colours
fn player<'a>(v: &View, now: usize, k: f32) -> El<'a> {
    let song = &SONGS[now];
    let (from, to) = (song.from.lerp(Color::BLACK, 0.52), song.to.lerp(Color::BLACK, 0.62));
    let white = Color::WHITE;
    let faint = white.with_alpha(0.62);
    let pulse = if v.playing { 0.5 + 0.5 * (v.played * 7.0).sin() } else { 0.0 };
    let look = WaveLook { height: 11.0 * k, idle: white.with_alpha(0.26), sung: white, lit: 0.0, pulse };
    let disc = |glyph: &'static str| row().size(19.0 * k, 19.0 * k).no_shrink().radius(9.5 * k).center().bg(Color::BLACK.with_alpha(0.28)).stroke(1.0, white.with_alpha(0.10)).child(icon(glyph, 7.5 * k, white));
    let at = song_part(v.played);
    let time = |secs: f32| text_raw(clock(secs), drawn(7.0 * k, Weight::SemiBold, white.with_alpha(0.86)).mono());
    let mode = |label: &'static str, on: bool| {
        row().h(15.0 * k).px(7.0 * k).radius(7.5 * k).center().bg(white.with_alpha(if on { 0.92 } else { 0.0 })).child(text(label, drawn(7.0 * k, Weight::Bold, if on { Color::hex(0x0c0e16) } else { faint }).lines(1)))
    };
    let left = col()
        .w(204.0 * k)
        .no_shrink()
        .gap(7.0 * k)
        .child(cover(now, 204.0 * k, 9.0 * k))
        .child(row().w_full().margin(2.0 * k, 0.0, 0.0, 0.0).justify_between().child(time(at * SONG_LENGTH)).child(time(SONG_LENGTH)))
        .child(seek_wave(id("ob-demo-player-wave"), song.title, at, look).w_full())
        .child(
            row()
                .w_full()
                .gap(6.0 * k)
                .child(
                    col()
                        .grow(1.0)
                        .w(0.0)
                        .min_w(0.0)
                        .gap(1.5 * k)
                        .child(text_raw(song.title, drawn(10.5 * k, Weight::Bold, white).lines(1)))
                        .child(text_raw(song.artist, drawn(8.0 * k, Weight::SemiBold, faint).lines(1))),
                )
                .child(disc("heart"))
                .child(disc("download")),
        )
        .child(
            row()
                .w_full()
                .justify_center()
                .margin(4.0 * k, 0.0, 0.0, 0.0)
                .gap(18.0 * k)
                .child(icon("shuffle", 9.0 * k, faint))
                .child(icon("prev", 13.0 * k, white))
                .child(icon(if v.playing { "pause" } else { "play" }, 17.0 * k, white))
                .child(icon("next", 13.0 * k, white))
                .child(icon("repeat", 9.0 * k, faint)),
        );
    div()
        .w_full()
        .h_full()
        .bg(to)
        .child(paint(move |p, r: Rect| p.scene.fill(r, 0.0, Fill::Linear { from: (r.x, r.y), to: (r.right(), r.bottom()), start: from, end: to })).w_full().h_full().absolute(Some(0.0), None, None, Some(0.0)))
        .child(
            row()
                .w_full()
                .h_full()
                .pad(28.0 * k, 44.0 * k, 0.0, 66.0 * k)
                .gap(64.0 * k)
                .align_center()
                .child(left)
                .child(div().grow(1.0).w(0.0).min_w(0.0).h(280.0 * k).clip().child(words(v, white, 19.0, k))),
        )
        .child(
            row()
                .gap(5.0 * k)
                .child(disc("close").id(player_close_id()))
                .child(disc("expand"))
                .child(disc("graphicEq"))
                .child(row().h(19.0 * k).px(2.0 * k).radius(9.5 * k).bg(Color::BLACK.with_alpha(0.28)).child(mode("Standard", true)).child(mode("Focus", false)))
                .absolute(Some(12.0 * k), None, None, Some(12.0 * k)),
        )
        .child(col().gap(5.0 * k).child(disc("volume")).child(disc("lyrics")).child(disc("more")).child(disc("queue")).absolute(None, Some(12.0 * k), Some(12.0 * k), None))
}

// the quick search answers with playlists, artists and commands, and hands a song's name on to YouTube Music
fn finder<'a>(pal: &Palette, shown: f32, k: f32) -> El<'a> {
    let hint = |words: &'static str| text_raw(words, drawn(7.0 * k, Weight::Bold, pal.accent).lines(1)).no_shrink();
    let note = |words: &'static str| text(words, drawn(7.0 * k, Weight::SemiBold, pal.text_tertiary).lines(1)).no_shrink();
    let mut rows = col().w_full().p(5.0 * k).gap(2.0 * k);
    let song = crate::i18n::tr("Search YouTube Music for \"moon\"".into()).into_owned();
    for (i, (glyph, title, kind)) in [("playlistPlay", "Moonlit drive".to_string(), "Playlist"), ("artist", "Moon Harbor".to_string(), "Artist"), ("search", song, "Search")].into_iter().enumerate() {
        let on = i == 0;
        rows = rows.child(
            row()
                .w_full()
                .h(26.0 * k)
                .px(8.0 * k)
                .gap(8.0 * k)
                .radius(7.0 * k)
                .bg(if on { pal.pill_active } else { Color::TRANSPARENT })
                .child(icon(glyph, 10.0 * k, if on { pal.accent } else { pal.text_secondary }))
                .child(text_raw(title, drawn(9.5 * k, Weight::SemiBold, if on { pal.text } else { pal.text_secondary }).lines(1)).grow(1.0).w(0.0).min_w(0.0))
                .child(row().h(14.0 * k).px(5.0 * k).no_shrink().radius(4.0 * k).center().bg(pal.surface_hover).child(text(kind, drawn(7.0 * k, Weight::Bold, pal.text_tertiary).lines(1)))),
        );
    }
    let cmd = if cfg!(target_os = "macos") { "⌘K" } else { "Ctrl+K" };
    col()
        .w(FINDER * k)
        .radius(13.0 * k)
        .clip()
        .bg(pal.panel.lerp(pal.surface, 0.5))
        .stroke(1.0, pal.border_glass)
        .shadow(16.0 * k, 44.0 * k, Color::BLACK.with_alpha(0.6 * shown * shown))
        .child(
            row()
                .w_full()
                .h(30.0 * k)
                .px(10.0 * k)
                .gap(8.0 * k)
                .child(icon("search", 10.5 * k, pal.accent))
                .child(row().grow(1.0).gap(1.5 * k).child(text_raw("moon", drawn(10.0 * k, Weight::SemiBold, pal.text))).child(div().w(1.2).h(11.0 * k).bg(pal.accent)))
                .child(row().h(14.0 * k).px(5.0 * k).radius(4.0 * k).center().bg(pal.surface_hover).child(text_raw("Esc", drawn(7.0 * k, Weight::Bold, pal.text_tertiary)))),
        )
        .child(div().w_full().h(1.0).bg(pal.border_glass))
        .child(rows)
        .child(row().w_full().h(18.0 * k).px(10.0 * k).gap(6.0 * k).child(hint("↑↓")).child(note("Navigate")).child(hint("Enter")).child(note("Run")).child(div().grow(1.0)).child(hint(cmd)))
        .opacity(shown)
        .scale(0.94 + 0.06 * shown)
        .offset(0.0, -10.0 * k * (1.0 - shown))
}

// the window itself, width wide and in natki's own proportions
pub(super) fn window<'a>(v: View, width: f32) -> El<'a> {
    let k = width / W;
    let pal = v.pal;
    let now = song_at(v.played);
    let top = v.bar.1.clamp(0.0, 1.0);
    let main_w = W - RAIL;
    let free = main_w - DOCK_W - 32.0;
    let dock_x = RAIL + 16.0 + free * v.bar.0;
    let dock_y = (H - DOCK - 14.0) * (1.0 - v.bar.1) + 14.0 * v.bar.1;

    let mut inner = div()
        .w_full()
        .h_full()
        .radius(20.0 * k)
        .clip()
        .bg(pal.bg)
        .child(rail(&pal, k).absolute(Some(0.0), None, None, Some(0.0)))
        .child(div().w(1.0).h_full().bg(pal.border_subtle).absolute(Some(0.0), None, None, Some(RAIL * k)))
        .child(
            div()
                .w((main_w - 1.0 - PANE * v.lyrics) * k)
                .h_full()
                .clip()
                .pad((28.0 + (DOCK - 6.0) * top) * k, 0.0, 0.0, 0.0)
                .absolute(Some(0.0), None, None, Some((RAIL + 1.0) * k))
                .child(page(&pal, &v, now, k)),
        );
    if v.lyrics > 0.001 {
        inner = inner.child(lyrics_pane(&pal, &v, k).absolute(Some(0.0), None, None, Some((W - PANE) * k)).offset(PANE * k * (1.0 - v.lyrics), 0.0));
    }
    // the bar makes room for the lyrics the way the real one does
    let beside = RAIL + 12.0;
    let dock_x = dock_x + (beside - dock_x) * v.lyrics;
    let wide = DOCK_W + (W - PANE - 12.0 - beside - DOCK_W) * v.lyrics;
    inner = inner.child(div().absolute(Some(dock_y * k), None, None, Some(dock_x * k)).child(dock(&pal, &v, now, wide, k)));
    inner = inner.child(window_buttons(&pal, k).absolute(Some(7.0 * k), Some(7.0 * k), None, None));
    if v.player > 0.001 {
        // it comes up from where the bar is, like the real one
        let away = if top > 0.5 { -H } else { H };
        let up = crate::ui::Curve::Ios.at(v.player);
        inner = inner.child(player(&v, now, k).absolute(Some(0.0), None, None, Some(0.0)).offset(0.0, away * k * (1.0 - up)));
    }
    if v.finder > 0.001 {
        inner = inner
            .child(div().w_full().h_full().bg(Color::BLACK.with_alpha(0.46 * v.finder)).absolute(Some(0.0), None, None, Some(0.0)))
            .child(div().absolute(Some(68.0 * k), None, None, Some((W - FINDER) * 0.5 * k)).child(finder(&pal, v.finder, k)));
    }
    div()
        .w(width)
        .h(H * k)
        .no_shrink()
        .radius(20.0 * k)
        .shadow(26.0 * k, 70.0 * k, Color::BLACK.with_alpha(0.62))
        .child(inner)
        .child(div().w_full().h_full().radius(20.0 * k).stroke(1.0, pal.border_glass).absolute(Some(0.0), None, None, Some(0.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn songs_follow_each_other_and_come_round() {
        assert_eq!(song_at(0.0), 0);
        assert_eq!(song_at(SONG_SECS + 0.1), 1);
        assert_eq!(song_at(SONG_SECS * SONGS.len() as f32 + 0.1), 0);
        assert_eq!(song_at(-3.0), 0);
        assert_eq!((song_before(0), song_before(3)), (SONGS.len() - 1, 2));
    }
}
