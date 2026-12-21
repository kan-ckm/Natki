// the docked matte bottom player bar, split into track info + like, centered transport + seekbar, and pane/volume utilities

use super::settings_prefs::animations_enabled;
use super::{cover_fade, volume, Metrics, PaneTab, Shell};
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{
    font, ACCENT, ACCENT_INK, BORDER_SUBTLE, PANEL, PANEL_RADIUS, PILL_ACTIVE, SURFACE, SURFACE_HOVER, TEXT, TEXT_SECONDARY, TEXT_TERTIARY,
};
use crate::transport::{play_glyph, skip_glyph};
use crate::ui::{col, div, icon, id, row, text_raw, El, Id, Ui};
use crate::widgets::{bounce, hover};

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, rect: Rect, m: &Metrics) {
    let song = shell.current.clone();
    let has_song = song.is_some();
    let liked = shell.current_liked();
    let (url, scale, anim) = (song.as_ref().map_or("", |s| s.thumbnail.as_str()), scene.scale(), animations_enabled(&shell.settings));
    let cover = cover_fade::cover(ui, id("pill-cover"), url, anim, |u| shell.images.get(&shell.backend, u, 44.0, 44.0, scale));
    let (title, artist, title_color) = match &song {
        Some(s) => (s.title.clone(), s.artist_names(), TEXT),
        None => (crate::i18n::tr_str("Nothing playing").to_string(), crate::i18n::tr_str("Pick a song").to_string(), TEXT_SECONDARY),
    };
    let art = cover.stack(
        44.0,
        44.0,
        8.0,
        row()
            .radius(8.0)
            .center()
            .bg(SURFACE)
            .stroke(1.0, BORDER_SUBTLE)
            .child(icon("music", 16.0, TEXT_SECONDARY)),
    );

    let buffering = shell.buffering();
    let breath = ui.flag(id("pill-buffering"), buffering, 0.3);
    let pulse = 0.5 + 0.5 * (ui.time() * 4.0).sin();
    let art = div()
        .size(44.0, 44.0)
        .no_shrink()
        .radius(8.0)
        .clip()
        .child(art)
        .child(div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).bg(Color::BLACK.with_alpha(breath * (0.3 + 0.25 * pulse))));

    let chip_id = id("pill-chip");
    let chip_lit = hover(ui, chip_id);
    let chip_press = bounce(ui, chip_id, 1.0, 0.98);
    let chip = row()
        .id(chip_id)
        .min_w(0.0)
        .gap(10.0)
        .pad(4.0, 6.0, 4.0, 4.0)
        .radius(10.0)
        .align_center()
        .bg(SURFACE_HOVER.with_alpha(chip_lit))
        .scale(chip_press)
        .child(art)
        .child(
            col()
                .min_w(0.0)
                .gap(2.0)
                .child(text_raw(title, font(13.5, title_color).lines(1)))
                .child(text_raw(artist, font(12.0, TEXT_SECONDARY).lines(1))),
        );

    let like_id = id("pill-like");
    let like_lit = hover(ui, like_id);
    let like_press = bounce(ui, like_id, 1.0, 0.90);
    let like_btn = row()
        .id(like_id)
        .size(32.0, 32.0)
        .radius(8.0)
        .center()
        .no_shrink()
        .bg(SURFACE_HOVER.with_alpha(like_lit))
        .scale(like_press)
        .opacity(if has_song { 1.0 } else { 0.35 })
        .child(icon(
            if liked { "heartFilled" } else { "heart" },
            15.0,
            if liked { ACCENT } else { TEXT_SECONDARY.lerp(TEXT, like_lit) },
        ));

    let left = row()
        .grow(3.0)
        .w(0.0)
        .min_w(if m.compact { 150.0 } else { 200.0 })
        .gap(12.0)
        .align_center()
        .child(chip)
        .child(like_btn);

    // center: transport row + seekbar with timestamps
    let play_id = id("pill-play");
    let play_lit = hover(ui, play_id);
    let play_press = bounce(ui, play_id, 1.0, 0.92);
    let play_btn = row()
        .id(play_id)
        .size(34.0, 34.0)
        .radius(17.0)
        .center()
        .no_shrink()
        .bg(ACCENT.with_alpha(0.92 + 0.08 * play_lit))
        .scale(play_press)
        .child(play_glyph(ui, play_id, shell.playing(), (13.0, 15.0), ACCENT_INK));

    let transport = row()
        .gap(8.0)
        .align_center()
        .no_shrink()
        .child(mode_button(ui, id("pill-shuffle"), "shuffle", 28.0, shell.shuffle, false))
        .child(skip_button(ui, id("pill-prev"), true, 30.0))
        .child(play_btn)
        .child(skip_button(ui, id("pill-next"), false, 30.0))
        .child(mode_button(ui, id("pill-repeat"), shell.repeat.icon(), 28.0, shell.repeat.is_on(), false));

    let duration = shell.duration();
    let position = shell.position();
    let progress = if duration > 0.0 { (position / duration) as f32 } else { 0.0 };
    let seek = id("pill-seek");
    let seek_lit = hover(ui, seek).max(if ui.dragging(seek) { 1.0 } else { 0.0 });
    let thick = 3.0 + 2.0 * seek_lit;
    let rail = div()
        .absolute(Some((14.0 - thick) * 0.5), Some(0.0), None, Some(0.0))
        .h(thick)
        .radius(thick * 0.5)
        .bg(Color::WHITE.with_alpha(0.14))
        .clip()
        .child(div().absolute(Some(0.0), None, Some(0.0), Some(0.0)).w_pct(progress.clamp(0.0, 1.0)).bg(Color::WHITE.with_alpha(0.92)));
    let seek_bar = div().id(seek).grow(1.0).min_w(60.0).h(14.0).child(rail);

    let time_pos = if has_song { clock(position) } else { "0:00".to_string() };
    let time_dur = if duration > 0.0 { clock(duration) } else { "0:00".to_string() };
    let seek_row = row()
        .w_full()
        .max_w(460.0)
        .gap(8.0)
        .align_center()
        .child(text_raw(time_pos, font(11.0, TEXT_TERTIARY).lines(1)).no_shrink())
        .child(seek_bar)
        .child(text_raw(time_dur, font(11.0, TEXT_TERTIARY).lines(1)).no_shrink());

    let center = col()
        .grow(4.0)
        .w(0.0)
        .min_w(if m.compact { 190.0 } else { 240.0 })
        .gap(2.0)
        .align_center()
        .justify_center()
        .child(transport)
        .child(seek_row);

    // right: lyrics, queue, compact volume, fullscreen expand
    let pane_on = |tab: PaneTab| shell.pane == Some(tab);
    let expand_id = id("pill-expand");
    let expand_lit = hover(ui, expand_id);
    let expand_press = bounce(ui, expand_id, 1.0, 0.92);
    let expand_btn = row()
        .id(expand_id)
        .size(30.0, 30.0)
        .radius(8.0)
        .center()
        .no_shrink()
        .bg(SURFACE_HOVER.with_alpha(expand_lit))
        .scale(expand_press)
        .opacity(if has_song { 1.0 } else { 0.35 })
        .child(icon("expand", 14.0, TEXT_SECONDARY.lerp(TEXT, expand_lit)));

    let right = row()
        .grow(3.0)
        .w(0.0)
        .min_w(if m.compact { 104.0 } else { 180.0 })
        .gap(4.0)
        .align_center()
        .justify_end()
        .child(mode_button(ui, id("pill-lyrics"), "lyrics", 30.0, false, pane_on(PaneTab::Lyrics)))
        .child(mode_button(ui, id("pill-queue"), "queue", 30.0, false, pane_on(PaneTab::Queue)))
        .child_if(!m.compact, || volume::mini(shell, ui))
        .child(expand_btn);

    let bar = row()
        .id(id("pill-body"))
        .w_full()
        .h_full()
        .px(14.0)
        .gap(12.0)
        .align_center()
        .radius(PANEL_RADIUS)
        .bg(PANEL)
        .stroke(1.0, BORDER_SUBTLE)
        .clip()
        .child(left)
        .child(center)
        .child(right);
    ui.render(scene, text_system, bar, rect);
}

fn mode_button<'a>(ui: &mut Ui, me: Id, name: &'static str, size: f32, on: bool, pane: bool) -> El<'a> {
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.90);
    let lit = if on || pane { 1.0 } else { h };
    let bg = if pane {
        PILL_ACTIVE
    } else if on {
        PILL_ACTIVE.with_alpha(0.75 + 0.25 * h)
    } else {
        SURFACE_HOVER.with_alpha(h)
    };
    row()
        .id(me)
        .size(size, size)
        .radius(8.0)
        .center()
        .no_shrink()
        .bg(bg)
        .scale(press)
        .child(icon(name, 14.0, TEXT_SECONDARY.lerp(TEXT, lit)))
        .child_if(on, || {
            div()
                .absolute(None, None, Some(2.0), Some((size - 3.5) * 0.5))
                .size(3.5, 3.5)
                .radius(1.75)
                .bg(ACCENT)
        })
}

fn skip_button<'a>(ui: &mut Ui, me: Id, backwards: bool, size: f32) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.90);
    let pressed = ui.clicked(me);
    let glyph = skip_glyph(ui, me, backwards, pressed, (16.0, 12.0), TEXT_SECONDARY.lerp(TEXT, lit));
    row().id(me).size(size, size).radius(8.0).center().no_shrink().bg(SURFACE_HOVER.with_alpha(lit)).scale(press).child(glyph)
}

fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}
