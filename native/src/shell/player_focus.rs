// Focus / Study Full Player mode (live clock, Pomodoro timer, ambient bass halo) and lock-free GPU visualizer renderer

use super::cover_fade;
use super::player::{clock, seek_line, Stage};
use super::settings_prefs::{blur_enabled, element_blur_enabled, player_visualizer_enabled};
use super::lyrics_peek::{self, PeekLook};
use super::{sheet, Shell};
use crate::audio::spectrum::BANDS;
use crate::gfx::{Align, Color, Rect, Scene, TextSystem};
use crate::theme::{
    accent, accent_ink, bold, border_glass, border_subtle, font, glass_tint, panel, panel_radius, surface, surface_hover, text_color,
    text_secondary, text_tertiary, display, mono, DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION,
};
use crate::transport::{play_glyph, skip_glyph};
use crate::ui::{col, div, droplet, icon, id, id_at, paint, row, text, text_raw, DropletStyle, Painter, Ui};
use crate::widgets::{bounce, hover};

// what the buttons down the right edge take, kept clear on both sides so the lyric stays centred
const SIDE_DOCK: f32 = 76.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum FocusPreset {
    #[default]
    Focus25,
    Deep50,
    Break5,
}

impl FocusPreset {
    pub(crate) const ALL: [FocusPreset; 3] = [Self::Focus25, Self::Deep50, Self::Break5];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Focus25 => "25m Focus",
            Self::Deep50 => "50m Deep",
            Self::Break5 => "5m Break",
        }
    }

    pub(crate) fn secs(self) -> f32 {
        match self {
            Self::Focus25 => 25.0 * 60.0,
            Self::Deep50 => 50.0 * 60.0,
            Self::Break5 => 5.0 * 60.0,
        }
    }

    pub(crate) fn is_break(self) -> bool {
        matches!(self, Self::Break5)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FocusDone {
    pub was_break: bool,
    pub pause_music: bool,
}

pub(crate) struct FocusTimer {
    pub preset: FocusPreset,
    pub running: bool,
    pub remaining_secs: f32,
    pub total_secs: f32,
    last_tick: f32,
    pub completed_sessions: u32,
    pub pause_music_on_end: bool,
}

impl Default for FocusTimer {
    fn default() -> Self {
        let secs = FocusPreset::Focus25.secs();
        Self {
            preset: FocusPreset::Focus25,
            running: false,
            remaining_secs: secs,
            total_secs: secs,
            last_tick: 0.0,
            completed_sessions: 0,
            pause_music_on_end: false,
        }
    }
}

impl FocusTimer {
    pub(crate) fn select(&mut self, preset: FocusPreset) {
        self.preset = preset;
        self.running = false;
        self.remaining_secs = preset.secs();
        self.total_secs = preset.secs();
        self.last_tick = 0.0;
    }

    pub(crate) fn toggle(&mut self, now: f32) {
        if self.remaining_secs <= 0.5 {
            self.remaining_secs = self.preset.secs();
            self.total_secs = self.preset.secs();
        }
        self.running = !self.running;
        self.last_tick = if self.running { now } else { 0.0 };
    }

    pub(crate) fn reset(&mut self) {
        self.running = false;
        self.remaining_secs = self.preset.secs();
        self.total_secs = self.preset.secs();
        self.last_tick = 0.0;
    }

    pub(crate) fn tick(&mut self, now: f32) -> Option<FocusDone> {
        if !self.running {
            return None;
        }
        if self.last_tick <= 0.0 {
            self.last_tick = now;
            return None;
        }
        let dt = (now - self.last_tick).max(0.0);
        self.last_tick = now;
        self.remaining_secs = (self.remaining_secs - dt).max(0.0);
        if self.remaining_secs <= 0.0 {
            self.running = false;
            self.last_tick = 0.0;
            let was_break = self.preset.is_break();
            if !was_break {
                self.completed_sessions = self.completed_sessions.saturating_add(1);
            }
            return Some(FocusDone { was_break, pause_music: self.pause_music_on_end });
        }
        None
    }

    pub(crate) fn remaining_text(&self) -> String {
        let total = self.remaining_secs.ceil().max(0.0) as u32;
        format!("{:02}:{:02}", total / 60, total % 60)
    }

    pub(crate) fn progress(&self) -> f32 {
        if self.total_secs <= 0.0 {
            return 0.0;
        }
        (1.0 - self.remaining_secs / self.total_secs).clamp(0.0, 1.0)
    }
}

pub(crate) struct VisualizerState {
    pub bars: [f32; BANDS],
    pub bass: f32,
    pub vocal: f32,
}

impl Default for VisualizerState {
    fn default() -> Self {
        Self { bars: [0.0; BANDS], bass: 0.0, vocal: 0.0 }
    }
}

impl VisualizerState {
    // returns true while bars still have visible energy or playback is driving them; false allows 0 FPS idle
    pub(crate) fn step(&mut self, raw: ([f32; BANDS], f32, f32), playing: bool, enabled: bool, dt: f32) -> bool {
        let dt = dt.clamp(0.0, 0.064);
        let (target_bars, target_bass, target_vocal) = if playing && enabled {
            raw
        } else {
            ([0.0; BANDS], 0.0, 0.0)
        };
        let mut moving = false;
        let step_val = |cur: f32, tgt: f32| -> f32 {
            let rate = if tgt > cur { 22.0 } else { 7.5 };
            let next = cur + (tgt - cur) * (1.0 - (-dt * rate).exp());
            if next < 0.004 && tgt == 0.0 { 0.0 } else { next }
        };
        for (cur, tgt) in self.bars.iter_mut().zip(target_bars.iter()) {
            *cur = step_val(*cur, *tgt);
            if *cur > 0.004 {
                moving = true;
            }
        }
        self.bass = step_val(self.bass, target_bass);
        self.vocal = step_val(self.vocal, target_vocal);
        if self.bass > 0.004 || self.vocal > 0.004 {
            moving = true;
        }
        moving || (playing && enabled)
    }

    pub(crate) fn energy(&self) -> f32 {
        let max_bar = self.bars.iter().copied().fold(0.0f32, f32::max);
        max_bar.max(self.bass).max(self.vocal)
    }

    pub(crate) fn draw_halo(&self, scene: &mut Scene, rect: Rect, radius: f32, cover_tint: Option<Color>) {
        let level = (self.bass * 0.72 + self.vocal * 0.28).clamp(0.0, 1.0);
        if level < 0.015 {
            return;
        }
        let spread = 6.0 + 10.0 * level;
        let blur = 46.0 + 22.0 * level;
        let glow = match cover_tint {
            Some(c) => c.lerp(accent(), 0.25).with_alpha(0.04 + 0.085 * level),
            None => accent().with_alpha(0.045 * level),
        };
        scene.soft(rect.outset(spread), radius + spread * 0.45, blur, glow);
    }

    pub(crate) fn draw_strip(&self, scene: &mut Scene, rect: Rect, alpha: f32, align_left: bool) {
        let energy = self.energy();
        let vis_alpha = alpha * (energy * 4.0).clamp(0.0, 1.0);
        if energy < 0.005 || vis_alpha <= 0.01 || rect.w < 20.0 || rect.h < 6.0 {
            return;
        }
        let count = BANDS;
        let gap = ((rect.w * 0.014).clamp(2.5, 5.0)).min(rect.w / (count as f32 * 2.0));
        let bar_w = ((rect.w - gap * (count - 1) as f32) / count as f32).clamp(2.0, 4.5);
        let total_w = count as f32 * bar_w + (count - 1) as f32 * gap;
        let start_x = if align_left {
            rect.x
        } else {
            rect.x + (rect.w - total_w) * 0.5
        };
        let mid_y = rect.y + rect.h * 0.5;
        let tint_base = accent().lerp(Color::WHITE, 0.35);
        for (i, &val) in self.bars.iter().enumerate() {
            // gentle center-weighted acoustic silhouette so outer edges stay calm
            let center_dist = ((i as f32 + 0.5) / count as f32 - 0.5).abs() * 2.0;
            let envelope = 1.0 - 0.22 * center_dist * center_dist;
            let bh = (rect.h * (0.14 + 0.86 * val * envelope)).clamp(2.5, rect.h);
            let x = start_x + i as f32 * (bar_w + gap);
            let bar_alpha = vis_alpha * (0.28 + 0.64 * val.clamp(0.0, 1.0));
            scene.fill(Rect::new(x, mid_y - bh * 0.5, bar_w, bh), bar_w * 0.5, tint_base.with_alpha(bar_alpha));
        }
    }
}

pub(super) fn clicks(shell: &mut Shell, ui: &Ui, time: f32) {
    if !shell.full_open || !shell.fp_focus_mode {
        return;
    }
    for (i, preset) in FocusPreset::ALL.into_iter().enumerate() {
        if ui.clicked(id_at("fp-focus-preset", i)) {
            shell.focus_timer.select(preset);
            return;
        }
    }
    if ui.clicked(id("fp-focus-toggle")) {
        shell.focus_timer.toggle(time);
        return;
    }
    if ui.clicked(id("fp-focus-reset")) {
        shell.focus_timer.reset();
        return;
    }
    if ui.clicked(id("fp-focus-pause-opt")) {
        shell.focus_timer.pause_music_on_end = !shell.focus_timer.pause_music_on_end;
        return;
    }
    if ui.clicked(id("fp-focus-sleep")) {
        sheet::open_sleep_timer(shell, id("fp-focus-sleep"));
    }
}

pub(super) fn draw(
    shell: &mut Shell,
    ui: &mut Ui,
    scene: &mut Scene,
    text_system: &mut TextSystem,
    stage: &Stage,
) {
    let Stage { w, h, url, anim, .. } = *stage;
    let glass_on = blur_enabled(&shell.settings);
    let scale = scene.scale();

    // calm dark veil over the warped cover backdrop
    scene.fill(Rect::new(0.0, 0.0, w, h), 0.0, Color::BLACK.with_alpha(0.56));

    // live clock
    let (hr, min, _, date_label) = natki_core::library::local_clock_now();
    let clock_text = format!("{hr:02}:{min:02}");
    let clock_size = (w * 0.088).clamp(58.0, 96.0);

    // ambient halo softly breathing behind the Pomodoro card
    let card_w = (w - 64.0).clamp(300.0, 476.0);
    let card_h = 186.0;
    let halo_rect = Rect::new((w - card_w) * 0.5, h * 0.34, card_w, card_h);
    if player_visualizer_enabled(&shell.settings) {
        let cover_tint = shell.images.theme(url);
        shell.visualizer.draw_halo(scene, halo_rect, 22.0, cover_tint);
    }

    // Pomodoro card
    let active_preset_id = FocusPreset::ALL
        .iter()
        .position(|&p| p == shell.focus_timer.preset)
        .map(|i| id_at("fp-focus-preset", i));
    let p_drop = droplet(ui, id("fp-focus-preset-drop"), active_preset_id, None, DropletStyle::accent(999.0));
    let mut presets_bar = row()
        .p(3.0)
        .gap(2.0)
        .radius(999.0)
        .bg(surface().with_alpha(0.75))
        .stroke(1.0, border_subtle())
        .child(p_drop.layer);
    for (i, preset) in FocusPreset::ALL.into_iter().enumerate() {
        let me = id_at("fp-focus-preset", i);
        let on = preset == shell.focus_timer.preset;
        let on_t = ui.active_t(me, on);
        let h_btn = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.95);
        let bg_btn = if on && !p_drop.active_drawn {
            accent()
        } else if on {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha(h_btn * (1.0 - on_t))
        };
        presets_bar = presets_bar.child(
            row()
                .id(me)
                .h(26.0)
                .px(11.0)
                .radius(999.0)
                .center()
                .bg(bg_btn)
                .scale(press)
                .child(text(preset.label(), bold(11.5, text_secondary().lerp(accent_ink(), on_t)).lines(1))),
        );
    }

    let toggle_id = id("fp-focus-toggle");
    let toggle_press = bounce(ui, toggle_id, 1.03, 0.94);
    let reset_id = id("fp-focus-reset");
    let reset_lit = hover(ui, reset_id);
    let reset_press = bounce(ui, reset_id, 1.0, 0.94);
    let sleep_id = id("fp-focus-sleep");
    let sleep_lit = hover(ui, sleep_id);
    let sleep_press = bounce(ui, sleep_id, 1.0, 0.94);
    let opt_id = id("fp-focus-pause-opt");
    let opt_on = shell.focus_timer.pause_music_on_end;
    let opt_t = ui.active_t(opt_id, opt_on);
    let opt_lit = hover(ui, opt_id);
    let opt_press = bounce(ui, opt_id, 1.0, 0.95);
    let timer_progress = shell.focus_timer.progress();

    let mut focus_card = col()
        .w(card_w)
        .p(18.0)
        .gap(12.0)
        .radius((panel_radius() + 6.0).clamp(6.0, 26.0))
        .align_center()
        .bg(if glass_on { glass_tint() } else { panel().with_alpha(0.84) })
        .stroke(1.0, border_glass())
        .child(presets_bar)
        .child(text_raw(shell.focus_timer.remaining_text(), display(40.0, text_color()).tabular().lines(1)))
        .child(
            div()
                .w_full()
                .h(4.0)
                .radius(2.0)
                .bg(surface_hover())
                .clip()
                .child(div().absolute(Some(0.0), None, Some(0.0), Some(0.0)).w_pct(timer_progress).bg(accent())),
        )
        .child(
            row()
                .gap(8.0)
                .align_center()
                .child(
                    row()
                        .id(toggle_id)
                        .h(32.0)
                        .px(18.0)
                        .gap(6.0)
                        .radius(999.0)
                        .center()
                        .bg(accent())
                        .scale(toggle_press)
                        .child(icon(if shell.focus_timer.running { "pause" } else { "play" }, 11.0, accent_ink()))
                        .child(text(if shell.focus_timer.running { "Pause" } else { "Start" }, bold(12.5, accent_ink()).lines(1))),
                )
                .child(
                    row()
                        .id(reset_id)
                        .h(32.0)
                        .px(12.0)
                        .radius(999.0)
                        .center()
                        .bg(surface().lerp(surface_hover(), reset_lit))
                        .stroke(1.0, border_subtle())
                        .scale(reset_press)
                        .child(text("Reset", bold(12.0, text_secondary().lerp(text_color(), reset_lit)).lines(1))),
                )
                .child(
                    row()
                        .id(sleep_id)
                        .h(32.0)
                        .px(12.0)
                        .gap(5.0)
                        .radius(999.0)
                        .center()
                        .bg(surface().lerp(surface_hover(), sleep_lit))
                        .stroke(1.0, border_subtle())
                        .scale(sleep_press)
                        .child(icon("clock", 12.0, text_secondary().lerp(text_color(), sleep_lit)))
                        .child(text(
                            shell.sleep_timer.badge().unwrap_or_else(|| crate::i18n::tr_str("Sleep").to_string()),
                            bold(12.0, text_secondary().lerp(text_color(), sleep_lit)).lines(1),
                        )),
                ),
        )
        .child(
            row()
                .w_full()
                .justify_between()
                .align_center()
                .child(
                    row()
                        .id(opt_id)
                        .h(26.0)
                        .px(10.0)
                        .gap(5.0)
                        .radius(999.0)
                        .align_center()
                        .bg(surface().lerp(surface_hover(), opt_lit).lerp(accent().with_alpha(0.22), opt_t))
                        .stroke(1.0, border_subtle().lerp(accent().with_alpha(0.45), opt_t))
                        .scale(opt_press)
                        .child(icon("check", 11.0, text_tertiary().lerp(accent(), opt_t)))
                        .child(text("Pause music on finish", font(11.0, text_secondary().lerp(text_color(), opt_t)).lines(1))),
                )
                .child(text_raw(
                    format!("{}: {}", crate::i18n::tr_str("Sessions"), shell.focus_timer.completed_sessions),
                    mono(10.5, text_tertiary()).lines(1),
                )),
        );
    if glass_on {
        focus_card = focus_card.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.80);
    }

    // live spectrum strip between Pomodoro card and bottom dock
    let bars = shell.visualizer.bars;
    let vis_on = player_visualizer_enabled(&shell.settings);
    let vis_strip = vis_on.then(|| {
        paint(move |p: &mut Painter<'_>, r: Rect| {
            let dummy = VisualizerState { bars, bass: 0.0, vocal: 0.0 };
            dummy.draw_strip(p.scene, r, 0.85, false);
        })
        .w((w * 0.34).clamp(180.0, 320.0))
        .h(34.0)
    });

    // the line being sung, on its own
    let peek = PeekLook { id: id("fp-focus-lyric"), width: (w - SIDE_DOCK * 2.0).clamp(240.0, 760.0), animations: anim, blur: element_blur_enabled(&shell.settings) };
    let lyric_line = lyrics_peek::draw(ui, text_system, &shell.lyrics, &peek, shell.lyrics_clock());

    // compact centered now-playing dock reusing fp-seek / fp-prev / fp-play / fp-next
    let dock_w = (w - 48.0).clamp(300.0, 520.0);
    let (title, artist) = match &shell.current {
        Some(s) => (s.title.clone(), s.artist_names()),
        None => (crate::i18n::tr_str("Nothing playing").to_string(), crate::i18n::tr_str("Pick a song").to_string()),
    };
    let cover = cover_fade::cover(ui, id("fp-focus-cover"), url, anim, |u| shell.images.get(&shell.backend, u, 46.0, 46.0, scale));
    let art = cover.stack(
        46.0,
        46.0,
        9.0,
        row().radius(9.0).center().bg(surface()).child(icon("music", 16.0, text_tertiary())),
    );
    let (position, duration) = (shell.shown_position(), shell.duration());
    let prev_id = id("fp-prev");
    let play_id = id("fp-play");
    let next_id = id("fp-next");
    let play_lit = hover(ui, play_id);
    let play_press = bounce(ui, play_id, 1.04, 0.92);
    let prev_lit = hover(ui, prev_id);
    let next_lit = hover(ui, next_id);

    let mut dock = col()
        .w(dock_w)
        .pad(10.0, 14.0, 8.0, 14.0)
        .gap(4.0)
        .radius((panel_radius() + 4.0).clamp(6.0, 22.0))
        .bg(if glass_on { glass_tint() } else { panel().with_alpha(0.84) })
        .stroke(1.0, border_glass())
        .child(
            row()
                .w_full()
                .gap(12.0)
                .align_center()
                .child(art.size(46.0, 46.0).no_shrink().radius(9.0).clip())
                .child(
                    col()
                        .grow(1.0)
                        .w(0.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text_raw(title, bold(13.5, text_color()).lines(1)))
                        .child(text_raw(artist, font(11.5, text_secondary()).lines(1))),
                )
                .child(
                    row()
                        .gap(4.0)
                        .align_center()
                        .no_shrink()
                        .child(
                            row()
                                .id(prev_id)
                                .size(30.0, 30.0)
                                .radius(15.0)
                                .center()
                                .bg(surface_hover().with_alpha(prev_lit))
                                .child(skip_glyph(ui, prev_id, true, ui.clicked(prev_id), (15.0, 11.0), text_color())),
                        )
                        .child(
                            row()
                                .id(play_id)
                                .size(38.0, 38.0)
                                .radius(19.0)
                                .center()
                                .bg(accent().with_alpha(0.92 + 0.08 * play_lit))
                                .scale(play_press)
                                .child(play_glyph(ui, play_id, shell.playing(), (14.0, 16.0), accent_ink())),
                        )
                        .child(
                            row()
                                .id(next_id)
                                .size(30.0, 30.0)
                                .radius(15.0)
                                .center()
                                .bg(surface_hover().with_alpha(next_lit))
                                .child(skip_glyph(ui, next_id, false, ui.clicked(next_id), (15.0, 11.0), text_color())),
                        ),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .align_center()
                .child(text_raw(clock(position), mono(10.5, text_tertiary()).lines(1)).no_shrink())
                .child(div().grow(1.0).min_w(0.0).child(seek_line(shell, ui, 20.0)))
                .child(text_raw(clock(duration), mono(10.5, text_tertiary()).lines(1)).no_shrink()),
        );
    if glass_on {
        dock = dock.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.80);
    }

    let root = col()
        .w_full()
        .h_full()
        .pad(64.0, 24.0, 28.0, 24.0)
        .align_center()
        .justify_center()
        .gap(16.0)
        .child(
            col()
                .align_center()
                .gap(2.0)
                .child(text_raw(clock_text, display(clock_size, text_color()).tabular().lines(1)))
                .child(text_raw(date_label, font(14.0, text_secondary()).align(Align::Center).lines(1))),
        )
        .child(focus_card)
        .child_opt(vis_strip)
        .child_opt(lyric_line)
        .child(dock);

    ui.render(scene, text_system, root, Rect::new(0.0, 0.0, w, h));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_timer_switches_presets_runs_and_completes_once() {
        let mut t = FocusTimer::default();
        assert_eq!(t.remaining_text(), "25:00");
        t.select(FocusPreset::Break5);
        assert_eq!(t.remaining_text(), "05:00");
        t.select(FocusPreset::Focus25);
        t.pause_music_on_end = true;
        t.toggle(10.0);
        assert!(t.running);
        assert_eq!(t.tick(10.0 + 100.0), None);
        assert_eq!(t.remaining_secs, 1400.0);
        let done = t.tick(10.0 + 1500.0).expect("timer should finish");
        assert!(!done.was_break);
        assert!(done.pause_music);
        assert!(!t.running);
        assert_eq!(t.completed_sessions, 1);
        assert_eq!(t.tick(10.0 + 1600.0), None);
        t.reset();
        assert_eq!(t.remaining_text(), "25:00");
    }

    #[test]
    fn visualizer_state_attacks_and_decays_to_zero_idle() {
        let mut v = VisualizerState::default();
        let mut raw = [0.0; BANDS];
        raw[0] = 0.9;
        assert!(v.step((raw, 0.9, 0.3), true, true, 0.016));
        assert!(v.bars[0] > 0.1 && v.bass > 0.1);

        // once paused, energy decays strictly to zero and returns false so render sleeps at 0 FPS
        let mut active = true;
        for _ in 0..200 {
            active = v.step(([0.0; BANDS], 0.0, 0.0), false, true, 0.032);
            if !active {
                break;
            }
        }
        assert!(!active);
        assert_eq!(v.energy(), 0.0);
    }
}
