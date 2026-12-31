// Apple Dynamic Island-inspired morphing state and live-activity bay for the floating refractive dock

use super::player::clock;
use super::settings_prefs::{self, pref_bool, set_pref};
use super::{multi_select, toast, Shell};
use crate::gfx::{Color, Rect};
use crate::theme::{
    accent, border_glass, border_subtle, bold, font, mono, panel_radius, pill_active, surface, surface_hover,
    text_color, text_secondary, text_tertiary, DOCK_H,
};
use crate::ui::{col, div, icon, id, id_at, row, text, text_raw, El, Id, Spring, Ui};
use crate::widgets::{bounce, hover, icon_button};
use natki_core::youtube::models::SongItem;
use serde_json::json;

// asymmetric Apple Dynamic Island springs: gentle elastic bloom on open, crisper faster retraction on close
const OPEN_STIFFNESS: f32 = 340.0;
const OPEN_DAMPING: f32 = 0.78;
const CLOSE_STIFFNESS: f32 = 680.0;
const CLOSE_DAMPING: f32 = 0.92;
const BAY_OPEN_STIFFNESS: f32 = 380.0;
const BAY_OPEN_DAMPING: f32 = 0.88;
const BAY_CLOSE_STIFFNESS: f32 = 760.0;
const BAY_CLOSE_DAMPING: f32 = 0.96;

const IMPULSE_VEL: f32 = 135.0;

const H_COMPACT: f32 = DOCK_H;
const H_TOAST: f32 = 122.0;
const H_MULTI: f32 = 124.0;
// with the fewest rows; each one more adds a row and its gap
const H_EXPANDED: f32 = 202.0;
const ROW_H: f32 = 38.0;
const ROW_GAP: f32 = 6.0;
// the list scrolls through this many upcoming songs, the queue pane has the rest
const UP_NEXT_MAX: usize = 10;

const W_COMPACT: f32 = 0.0;
const W_TOAST: f32 = 0.0;
const W_MULTI: f32 = 20.0;
const W_EXPANDED: f32 = 44.0;

// tall enough for the rows asked for, but never for more than the queue has or the window can hold
fn expanded_height(rows: usize, upcoming: usize, room: f32) -> f32 {
    let least = settings_prefs::ISLAND_ROWS[0];
    let extra = rows.min(upcoming).saturating_sub(least);
    (H_EXPANDED + extra as f32 * (ROW_H + ROW_GAP)).min(room).max(H_EXPANDED)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum IslandMode {
    #[default]
    Compact,
    Toast,
    MultiSelect,
    Expanded,
}

impl IslandMode {
    fn metrics(self) -> (f32, f32, f32) {
        let pr = panel_radius();
        match self {
            Self::Compact => (H_COMPACT, W_COMPACT, (pr + 12.0).clamp(6.0, 30.0)),
            Self::Toast => (H_TOAST, W_TOAST, (pr + 14.0).clamp(8.0, 32.0)),
            Self::MultiSelect => (H_MULTI, W_MULTI, (pr + 14.0).clamp(8.0, 32.0)),
            Self::Expanded => (H_EXPANDED, W_EXPANDED, (pr + 16.0).clamp(10.0, 34.0)),
        }
    }

    pub(crate) fn is_open(self) -> bool {
        !matches!(self, Self::Compact)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct IslandFrame {
    pub rect: Rect,
    pub radius: f32,
    pub bay_alpha: f32,
    pub bay_height: f32,
    pub shown_mode: IslandMode,
    pub morph_energy: f32,
    // at the top of the window it opens downwards
    pub down: bool,
    // how long the bar is before the dock draws it in, and how far in it is, 1 when only the cover is left
    pub full_w: f32,
    pub small: f32,
}

impl IslandFrame {
    pub(crate) fn border_color(self) -> Color {
        border_glass().lerp(accent().with_alpha(0.42), self.morph_energy * 0.85)
    }
}

pub(crate) struct IslandState {
    pub expanded: bool,
    expanded_h: f32,
    h: Spring,
    w_extra: Spring,
    r: Spring,
    bay_t: Spring,
    shown_mode: IslandMode,
    last_song_id: Option<String>,
    last_playing: bool,
    settled: bool,
}

impl Default for IslandState {
    fn default() -> Self {
        Self {
            expanded: false,
            expanded_h: H_EXPANDED,
            h: Spring::at(H_COMPACT),
            w_extra: Spring::at(W_COMPACT),
            r: Spring::at(IslandMode::Compact.metrics().2),
            bay_t: Spring::at(0.0),
            shown_mode: IslandMode::Compact,
            last_song_id: None,
            last_playing: false,
            settled: true,
        }
    }
}

pub(crate) fn is_active(shell: &Shell, floating: bool) -> bool {
    floating && !shell.full_open && !shell.onboarding.active()
}

pub(crate) struct IslandInputs<'a> {
    pub anim: bool,
    pub restricted: bool,
    pub has_toast: bool,
    pub has_multi: bool,
    pub song_id: Option<&'a str>,
    pub playing: bool,
    pub rows: usize,
    pub upcoming: usize,
    pub base_rect: Rect,
    pub main: Rect,
    pub down: bool,
}

impl IslandState {
    pub fn is_animating(&self) -> bool {
        !self.settled
    }

    fn step_springs(&mut self, target: IslandMode, dt: f32, anim: bool) {
        let (mut target_h, target_w, target_r) = target.metrics();
        if target == IslandMode::Expanded {
            target_h = self.expanded_h;
        }
        let target_bay = if target.is_open() { 1.0 } else { 0.0 };
        if !anim {
            self.h = Spring::at(target_h);
            self.w_extra = Spring::at(target_w);
            self.r = Spring::at(target_r);
            self.bay_t = Spring::at(target_bay);
            self.shown_mode = target;
            self.settled = true;
            return;
        }
        let growing = target_h >= self.h.x - 0.5;
        let (k, z) = if growing { (OPEN_STIFFNESS, OPEN_DAMPING) } else { (CLOSE_STIFFNESS, CLOSE_DAMPING) };
        let (bk, bz) = if target.is_open() {
            (BAY_OPEN_STIFFNESS, BAY_OPEN_DAMPING)
        } else {
            (BAY_CLOSE_STIFFNESS, BAY_CLOSE_DAMPING)
        };
        if target.is_open() {
            self.shown_mode = target;
        }
        self.h.step(target_h, k, z, dt);
        self.w_extra.step(target_w, k, z, dt);
        self.r.step(target_r, k, z, dt);
        self.bay_t.step(target_bay, bk, bz, dt);
        self.settled = self.h.settled(target_h)
            && self.w_extra.settled(target_w)
            && self.r.settled(target_r)
            && self.bay_t.settled(target_bay);
        if self.settled && !target.is_open() {
            self.shown_mode = IslandMode::Compact;
        }
    }

    pub(crate) fn step(&mut self, ui: &mut Ui, input: IslandInputs<'_>) -> IslandFrame {
        let IslandInputs { anim, restricted, has_toast, has_multi, song_id, playing, rows, upcoming, base_rect, main, down } = input;
        if anim && !restricted {
            let song_changed = song_id.is_some() && song_id != self.last_song_id.as_deref();
            let play_flipped = self.last_song_id.is_some() && playing != self.last_playing;
            if song_changed || play_flipped {
                self.w_extra.v = (self.w_extra.v + IMPULSE_VEL).min(260.0);
                self.settled = false;
            }
        }
        if self.last_song_id.as_deref() != song_id {
            self.last_song_id = song_id.map(str::to_string);
        }
        self.last_playing = playing;

        let target = if has_toast {
            IslandMode::Toast
        } else if has_multi {
            IslandMode::MultiSelect
        } else if self.expanded {
            IslandMode::Expanded
        } else {
            IslandMode::Compact
        };

        let room = if down { main.bottom() - base_rect.y } else { base_rect.bottom() - main.y };
        self.expanded_h = expanded_height(rows, upcoming, room - 10.0);
        if target == IslandMode::Expanded && self.shown_mode == IslandMode::Compact {
            ui.scroll_to(id("island-upnext-scroll"), 0.0);
        }
        self.step_springs(target, ui.dt(), anim);
        if !self.settled {
            ui.keep_moving();
        }

        let cur_h = self.h.x.max(H_COMPACT);
        let max_extra = (main.w - 20.0 - base_rect.w).max(0.0);
        let extra_w = self.w_extra.x.clamp(-10.0, max_extra);
        let total_w = (base_rect.w + extra_w).max(320.0);
        let cx = base_rect.x + base_rect.w * 0.5;
        let min_x = main.x + 10.0;
        let max_x = (main.right() - 10.0 - total_w).max(min_x);
        let x = (cx - total_w * 0.5).clamp(min_x, max_x);
        let y = if down { base_rect.y } else { base_rect.bottom() - cur_h };
        let morph_energy = ((self.h.v.abs() / 650.0) + (self.w_extra.v.abs() / 450.0)).clamp(0.0, 1.0);

        IslandFrame {
            rect: Rect::new(x, y, total_w, cur_h),
            radius: self.r.x.clamp(4.0, 34.0),
            bay_alpha: self.bay_t.x.clamp(0.0, 1.0),
            bay_height: (cur_h - DOCK_H).max(0.0),
            shown_mode: self.shown_mode,
            morph_energy,
            down,
            full_w: total_w,
            small: 0.0,
        }
    }
}

pub(crate) fn handle_clicks(shell: &mut Shell, ui: &Ui, now: f32) {
    // collapse drawer when full-screen overlays open
    if shell.full_open || shell.settings_ui.open || shell.palette_ui.open || shell.onboarding.active() {
        shell.island.expanded = false;
    }

    let _ = toast::tick_and_active(shell, ui, now, id("pill-body"));
    if shell.multi_select.is_active() {
        let _ = multi_select::handle_clicks(shell, ui);
    }

    if ui.clicked(id("island-toggle")) || ui.clicked(id("island-chevron")) {
        shell.island.expanded = !shell.island.expanded;
        return;
    }

    if shell.island.expanded {
        if ui.input.pressed
            && !ui.pointer_in(id("pill-body"))
            && !shell.sheet.is_open()
            && !shell.settings_ui.open
            && !shell.palette_ui.open
        {
            shell.island.expanded = false;
        }
        for i in 0..UP_NEXT_MAX {
            if ui.clicked(id_at("island-upnext", i)) {
                let target_idx = shell.index + 1 + i;
                if target_idx < shell.queue.len() {
                    shell.play_queued(target_idx);
                    shell.island.expanded = false;
                }
                return;
            }
        }
        if ui.clicked(id("island-dsp-eq")) {
            let next = !pref_bool(&shell.settings, &["audioLab", "eq", "enabled"], false);
            set_pref(&mut shell.settings, &["audioLab", "eq", "enabled"], json!(next));
            let ov = shell
                .current
                .as_ref()
                .and_then(|s| shell.song_tunings.get(&s.id))
                .and_then(|t| t.eq_preset_id.as_deref());
            shell.player.set_eq(settings_prefs::build_eq_settings_for(&shell.settings, ov));
            shell.backend.update_settings(shell.settings.clone());
            return;
        }
        if ui.clicked(id("island-dsp-spatial")) {
            let next = !pref_bool(&shell.settings, &["audioLab", "spatial", "crossfeedEnabled"], false);
            set_pref(&mut shell.settings, &["audioLab", "spatial", "crossfeedEnabled"], json!(next));
            shell.player.set_spatial(settings_prefs::spatial_params(&shell.settings));
            shell.backend.update_settings(shell.settings.clone());
            return;
        }
        if ui.clicked(id("island-dsp-reverb")) {
            let next = !pref_bool(&shell.settings, &["audioLab", "reverb", "enabled"], false);
            set_pref(&mut shell.settings, &["audioLab", "reverb", "enabled"], json!(next));
            shell.player.set_reverb(settings_prefs::reverb_params(&shell.settings));
            shell.backend.update_settings(shell.settings.clone());
            return;
        }
        if ui.clicked(id("island-dsp-8d")) {
            let next = !pref_bool(&shell.settings, &["audioLab", "eightD", "enabled"], false);
            set_pref(&mut shell.settings, &["audioLab", "eightD", "enabled"], json!(next));
            shell.player.set_eight_d(settings_prefs::eight_d_params(&shell.settings));
            shell.backend.update_settings(shell.settings.clone());
            return;
        }
        if ui.clicked(id("island-eq-cycle")) {
            let label = settings_prefs::cycle_eq_preset(&mut shell.settings);
            let ov = shell
                .current
                .as_ref()
                .and_then(|s| shell.song_tunings.get(&s.id))
                .and_then(|t| t.eq_preset_id.as_deref());
            shell.player.set_eq(settings_prefs::build_eq_settings_for(&shell.settings, ov));
            shell.backend.update_settings(shell.settings.clone());
            shell.toast(format!("EQ: {label}"));
            return;
        }
        if ui.clicked(id("island-sleep-15")) {
            shell.sleep_timer.start_minutes(15);
            return;
        }
        if ui.clicked(id("island-sleep-30")) {
            shell.sleep_timer.start_minutes(30);
            return;
        }
        if ui.clicked(id("island-sleep-eos")) {
            shell.sleep_timer.start_end_of_song();
            return;
        }
        if ui.clicked(id("island-sleep-off")) {
            shell.sleep_timer.clear();
        }
    }
}

pub(crate) fn build_bay<'a>(shell: &mut Shell, ui: &mut Ui, frame: IslandFrame, scale: f32) -> Option<El<'a>> {
    if frame.bay_height < 1.0 || frame.shown_mode == IslandMode::Compact {
        return None;
    }
    let a = frame.bay_alpha;
    let body = match frame.shown_mode {
        IslandMode::Compact => return None,
        IslandMode::Toast => {
            let item = shell.toast_shown.clone()?;
            build_toast_bay(ui, item)
        }
        IslandMode::MultiSelect => {
            let count = shell.multi_select.len();
            let can_remove = shell.multi_select.can_remove();
            row()
                .w_full()
                .h_full()
                .px(14.0)
                .center()
                .child(multi_select::batch_controls(ui, count, can_remove))
        }
        IslandMode::Expanded => build_expanded_bay(shell, ui, scale),
    };
    Some(
        div()
            .w_full()
            .grow(1.0)
            .h(0.0)
            .min_h(0.0)
            .clip()
            .child(
                div()
                    .w_full()
                    .h_full()
                    .opacity(a)
                    .scale(0.95 + 0.05 * a)
                    .offset(0.0, (1.0 - a) * if frame.down { -8.0 } else { 8.0 })
                    .child(body),
            ),
    )
}

fn build_toast_bay<'a>(ui: &mut Ui, item: toast::ToastItem) -> El<'a> {
    row()
        .w_full()
        .h_full()
        .px(16.0)
        .gap(10.0)
        .align_center()
        .child(icon(item.icon, 15.0, item.tone.glyph_color()).no_shrink())
        .child(text(item.message, font(13.0, text_color()).lines(1)).grow(1.0).min_w(0.0))
        .child(icon_button(ui, id("toast-close"), "close", (12.0, 12.0), 28.0, 0.7))
}

fn build_expanded_bay<'a>(shell: &mut Shell, ui: &mut Ui, scale: f32) -> El<'a> {
    let up_next: Vec<SongItem> = shell.queue.iter().skip(shell.index + 1).take(UP_NEXT_MAX).cloned().collect();

    let mut left_col = col()
        .grow(1.1)
        .w(0.0)
        .min_w(0.0)
        .h_full()
        .gap(6.0)
        .justify_center()
        .child(text("Up next", mono(10.0, text_tertiary()).lines(1)).px(4.0));
    if up_next.is_empty() {
        left_col = left_col.child(
            row()
                .h(56.0)
                .px(8.0)
                .gap(8.0)
                .align_center()
                .radius(10.0)
                .bg(surface().with_alpha(0.45))
                .child(icon("queueMusic", 14.0, text_tertiary()))
                .child(text("No upcoming tracks", font(12.0, text_secondary()).lines(1))),
        );
    } else {
        // the space on the right keeps the scrollbar off the durations
        let mut list = col().scroll_y(id("island-upnext-scroll")).grow(1.0).min_h(0.0).w_full().pad(0.0, 8.0, 0.0, 0.0).gap(ROW_GAP);
        for (i, song) in up_next.iter().enumerate() {
            let me = id_at("island-upnext", i);
            let h = hover(ui, me);
            let press = bounce(ui, me, 1.0, 0.985);
            let art = shell
                .images
                .get(&shell.backend, &song.thumbnail, 30.0, 30.0, scale)
                .map(|img| crate::ui::image(img).size(30.0, 30.0).radius(7.0).no_shrink())
                .unwrap_or_else(|| {
                    row()
                        .size(30.0, 30.0)
                        .radius(7.0)
                        .center()
                        .no_shrink()
                        .bg(surface())
                        .child(icon("music", 13.0, text_secondary()))
                });
            let dur = song.duration.filter(|&d| d > 0).map(|d| clock(d as f64));
            list = list.child(
                row()
                    .id(me)
                    .w_full()
                    .h(ROW_H)
                    .no_shrink()
                    .px(6.0)
                    .gap(9.0)
                    .radius(9.0)
                    .align_center()
                    .bg(surface_hover().with_alpha(h))
                    .scale(press)
                    .child(art)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(1.0)
                            .child(text_raw(song.title.clone(), bold(12.5, text_color()).lines(1)))
                            .child(text_raw(song.artist_names(), font(11.0, text_secondary()).lines(1))),
                    )
                    .child_opt(dur.map(|d| text_raw(d, mono(10.0, text_tertiary()).lines(1)).no_shrink())),
            );
        }
        left_col = left_col.child(list);
    }

    let eq_on = pref_bool(&shell.settings, &["audioLab", "eq", "enabled"], false);
    let spatial_on = pref_bool(&shell.settings, &["audioLab", "spatial", "crossfeedEnabled"], false);
    let reverb_on = pref_bool(&shell.settings, &["audioLab", "reverb", "enabled"], false);
    let eight_d_on = pref_bool(&shell.settings, &["audioLab", "eightD", "enabled"], false);
    let eq_preset = settings_prefs::active_eq_preset_label(&shell.settings);
    let sleep_badge = shell.sleep_timer.badge();
    let sleep_active = shell.sleep_timer.is_active();
    let sleep_eos = shell.sleep_timer.is_end_of_song();

    let cyc_id = id("island-eq-cycle");
    let cyc_h = hover(ui, cyc_id);
    let cyc_press = bounce(ui, cyc_id, 1.0, 0.94);
    let audio_header = row()
        .w_full()
        .justify_between()
        .align_center()
        .px(2.0)
        .gap(6.0)
        .child(text("Quick audio", mono(10.0, text_tertiary()).lines(1)).no_shrink())
        .child(
            row()
                .id(cyc_id)
                .h(18.0)
                .px(6.0)
                .gap(4.0)
                .radius(999.0)
                .align_center()
                .bg(surface().lerp(surface_hover(), cyc_h))
                .stroke(1.0, if eq_on { accent().with_alpha(0.45) } else { border_subtle() })
                .scale(cyc_press)
                .child(icon("swap", 9.5, if eq_on { accent() } else { text_tertiary() }))
                .child(text_raw(eq_preset, mono(9.5, if eq_on { accent() } else { text_secondary() }).lines(1))),
        );

    let dsp_row = row()
        .w_full()
        .gap(5.0)
        .align_center()
        .child(quick_toggle(ui, id("island-dsp-eq"), "graphicEq", "EQ", eq_on))
        .child(quick_toggle(ui, id("island-dsp-spatial"), "volume", "Spatial", spatial_on))
        .child(quick_toggle(ui, id("island-dsp-reverb"), "music", "Reverb", reverb_on))
        .child(quick_toggle(ui, id("island-dsp-8d"), "radio", "8D", eight_d_on));

    let sleep_row = row()
        .w_full()
        .gap(5.0)
        .align_center()
        .child(quick_chip(ui, id("island-sleep-15"), "15m", false))
        .child(quick_chip(ui, id("island-sleep-30"), "30m", false))
        .child(quick_chip(ui, id("island-sleep-eos"), "End of song", sleep_eos))
        .child(quick_chip(ui, id("island-sleep-off"), "Off", !sleep_active));

    let sleep_header = row()
        .w_full()
        .justify_between()
        .align_center()
        .px(2.0)
        .child(text("Sleep timer", mono(10.0, text_tertiary()).lines(1)))
        .child_opt(sleep_badge.map(|b| text_raw(b, mono(10.0, accent()).lines(1))));

    let right_col = col()
        .grow(1.0)
        .w(0.0)
        .min_w(0.0)
        .h_full()
        .gap(6.0)
        .justify_center()
        .child(audio_header)
        .child(dsp_row)
        .child(div().h(2.0).no_shrink())
        .child(sleep_header)
        .child(sleep_row);

    row()
        .w_full()
        .h_full()
        .pad(12.0, 16.0, 10.0, 16.0)
        .gap(14.0)
        .align_center()
        .child(left_col)
        .child(div().w(1.0).h(88.0).no_shrink().bg(border_subtle()))
        .child(right_col)
}

fn quick_toggle<'a>(ui: &mut Ui, me: Id, glyph: &'static str, label: &'static str, on: bool) -> El<'a> {
    let h = hover(ui, me);
    let t = ui.active_t(me, on);
    let press = bounce(ui, me, 1.0, 0.94);
    let bg = surface().lerp(surface_hover(), h * (1.0 - t)).lerp(pill_active(), t);
    let stroke_col = border_subtle().lerp(accent().with_alpha(0.55), t);
    let fg = text_secondary().lerp(text_color(), t.max(h));
    row()
        .id(me)
        .grow(1.0)
        .h(30.0)
        .px(6.0)
        .gap(4.0)
        .radius(9.0)
        .center()
        .bg(bg)
        .stroke(1.0, stroke_col)
        .scale(press)
        .child(icon(glyph, 12.5, if on { accent() } else { fg }).no_shrink())
        .child(text(label, bold(11.5, fg).lines(1)))
}

fn quick_chip<'a>(ui: &mut Ui, me: Id, label: &'static str, on: bool) -> El<'a> {
    let h = hover(ui, me);
    let t = ui.active_t(me, on);
    let press = bounce(ui, me, 1.0, 0.94);
    let bg = surface().lerp(surface_hover(), h * (1.0 - t)).lerp(pill_active(), t);
    let stroke_col = border_subtle().lerp(accent().with_alpha(0.50), t);
    let fg = text_secondary().lerp(text_color(), t.max(h));
    row()
        .id(me)
        .h(26.0)
        .px(8.0)
        .radius(8.0)
        .center()
        .no_shrink()
        .bg(bg)
        .stroke(1.0, stroke_col)
        .scale(press)
        .child(text(label, font(11.0, fg).lines(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_open_island_grows_with_its_rows_but_stays_inside_the_window() {
        let row = ROW_H + ROW_GAP;
        assert_eq!(expanded_height(2, 10, 900.0), H_EXPANDED);
        assert_eq!(expanded_height(5, 10, 900.0), H_EXPANDED + 3.0 * row);
        assert_eq!(expanded_height(6, 3, 900.0), H_EXPANDED + row, "no empty room when the queue is short");
        assert_eq!(expanded_height(6, 0, 900.0), H_EXPANDED);
        assert_eq!(expanded_height(6, 10, 300.0), 300.0);

        let mut s = IslandState { expanded_h: expanded_height(5, 10, 900.0), ..Default::default() };
        for _ in 0..180 {
            s.step_springs(IslandMode::Expanded, 1.0 / 60.0, true);
        }
        assert!(!s.is_animating(), "a taller island should settle to 0 FPS too");
        assert!((s.h.x - s.expanded_h).abs() < 0.1);
    }

    #[test]
    fn island_morphs_open_and_settles_to_idle() {
        let mut s = IslandState::default();
        let exp_r = IslandMode::Expanded.metrics().2;
        for _ in 0..120 {
            s.step_springs(IslandMode::Expanded, 1.0 / 60.0, true);
        }
        assert!(!s.is_animating(), "island should settle to 0 FPS");
        assert!((s.h.x - H_EXPANDED).abs() < 0.1);
        assert!((s.w_extra.x - W_EXPANDED).abs() < 0.1);
        assert!((s.r.x - exp_r).abs() < 0.1);
        assert!((s.bay_t.x - 1.0).abs() < 0.01);
        assert_eq!(s.shown_mode, IslandMode::Expanded);
    }

    #[test]
    fn island_closes_faster_than_it_opens() {
        let mut open = IslandState::default();
        let mut open_steps = 0;
        while open_steps < 180 {
            open.step_springs(IslandMode::Expanded, 1.0 / 60.0, true);
            open_steps += 1;
            if !open.is_animating() {
                break;
            }
        }
        let mut close_steps = 0;
        while close_steps < 180 {
            open.step_springs(IslandMode::Compact, 1.0 / 60.0, true);
            close_steps += 1;
            if !open.is_animating() {
                break;
            }
        }
        assert!(
            close_steps < open_steps,
            "closing ({close_steps} frames) must settle faster than opening ({open_steps} frames)"
        );
    }

    #[test]
    fn island_snaps_instantly_when_animations_disabled() {
        let mut s = IslandState::default();
        let exp_r = IslandMode::Expanded.metrics().2;
        s.step_springs(IslandMode::Expanded, 1.0 / 60.0, false);
        assert!(s.settled);
        assert_eq!(s.h.x, H_EXPANDED);
        assert_eq!(s.w_extra.x, W_EXPANDED);
        assert_eq!(s.r.x, exp_r);
        assert_eq!(s.bay_t.x, 1.0);
        assert_eq!(s.shown_mode, IslandMode::Expanded);

        s.step_springs(IslandMode::Compact, 1.0 / 60.0, false);
        assert!(s.settled);
        assert_eq!(s.h.x, H_COMPACT);
        assert_eq!(s.shown_mode, IslandMode::Compact);
    }
}
