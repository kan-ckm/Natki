// sleep timer state and menu page rendered inside the shared anchored sheet panel

use super::sheet::{head};
use super::Shell;
use crate::gfx::{Align, Color};
use crate::theme::{accent, accent_ink, bold, border_subtle, font, pill_active, surface, surface_hover, text_color, text_secondary};
use crate::ui::{col, div, droplet, icon, id, id_at, row, text, DropletStyle, El, Id, Ui};
use crate::widgets::{bounce, hover, text_field, toggle_switch, TextFieldOpts};
use std::time::{Duration, Instant};

const PRESETS: [u32; 8] = [1, 5, 10, 15, 25, 30, 45, 60];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Mode {
    #[default]
    Off,
    Counting {
        end_at: Instant,
        total_secs: u64,
    },
    Paused {
        remaining_secs: f64,
        total_secs: u64,
    },
    EndOfSong,
}

pub(crate) struct SleepTimer {
    mode: Mode,
    idle_minutes: u32,
    custom_h: String,
    custom_m: String,
    custom_s: String,
}

impl Default for SleepTimer {
    fn default() -> Self {
        Self {
            mode: Mode::Off,
            idle_minutes: 30,
            custom_h: String::new(),
            custom_m: "30".into(),
            custom_s: "00".into(),
        }
    }
}

impl SleepTimer {
    pub fn is_active(&self) -> bool {
        !matches!(self.mode, Mode::Off)
    }

    pub fn is_running(&self) -> bool {
        matches!(self.mode, Mode::Counting { .. })
    }

    pub fn is_end_of_song(&self) -> bool {
        matches!(self.mode, Mode::EndOfSong)
    }

    pub fn start_minutes(&mut self, minutes: u32) {
        self.start_seconds(minutes.max(1) as u64 * 60);
    }

    pub fn start_seconds(&mut self, secs: u64) {
        let secs = secs.max(1);
        self.mode = Mode::Counting { end_at: Instant::now() + Duration::from_secs(secs), total_secs: secs };
    }

    pub fn start_end_of_song(&mut self) {
        self.mode = Mode::EndOfSong;
    }

    pub fn pause(&mut self) {
        if let Mode::Counting { end_at, total_secs } = self.mode {
            let rem = end_at.saturating_duration_since(Instant::now()).as_secs_f64();
            self.mode = Mode::Paused { remaining_secs: rem, total_secs };
        }
    }

    pub fn resume(&mut self) {
        if let Mode::Paused { remaining_secs, total_secs } = self.mode {
            let rem = remaining_secs.max(1.0);
            self.mode = Mode::Counting { end_at: Instant::now() + Duration::from_secs_f64(rem), total_secs };
        }
    }

    pub fn adjust_seconds(&mut self, delta: i64) {
        match self.mode {
            Mode::Counting { end_at, total_secs } => {
                let rem = end_at.saturating_duration_since(Instant::now()).as_secs_f64();
                let next = (rem + delta as f64).max(1.0);
                let total = total_secs.max(next.ceil() as u64);
                self.mode = Mode::Counting { end_at: Instant::now() + Duration::from_secs_f64(next), total_secs: total };
            }
            Mode::Paused { remaining_secs, total_secs } => {
                let next = (remaining_secs + delta as f64).max(1.0);
                let total = total_secs.max(next.ceil() as u64);
                self.mode = Mode::Paused { remaining_secs: next, total_secs: total };
            }
            Mode::Off | Mode::EndOfSong => {
                let mins = (self.idle_minutes as i64 + delta / 60).max(1) as u32;
                self.idle_minutes = mins;
            }
        }
    }

    pub fn clear(&mut self) {
        self.mode = Mode::Off;
    }

    // returns true once when a live countdown hits zero so playback pauses
    pub fn tick(&mut self) -> bool {
        if let Mode::Counting { end_at, .. } = self.mode {
            if Instant::now() >= end_at {
                self.mode = Mode::Off;
                return true;
            }
        }
        false
    }

    // returns true once when end of song mode is active as a track finishes
    pub fn take_end_of_song(&mut self) -> bool {
        if matches!(self.mode, Mode::EndOfSong) {
            self.mode = Mode::Off;
            true
        } else {
            false
        }
    }

    // short status shown on the player sheet row and the player corner while active
    pub fn badge(&self) -> Option<String> {
        match self.mode {
            Mode::Off => None,
            Mode::EndOfSong => Some("End of song".into()),
            Mode::Counting { end_at, .. } => {
                let secs = end_at.saturating_duration_since(Instant::now()).as_secs_f64().ceil() as u64;
                Some(format_clock(secs, secs >= 3600))
            }
            Mode::Paused { remaining_secs, .. } => {
                let secs = remaining_secs.ceil() as u64;
                Some(format!("{} paused", format_clock(secs, secs >= 3600)))
            }
        }
    }

    fn display_state(&self) -> (u64, f32, bool, &'static str) {
        let idle_secs = self.idle_minutes as u64 * 60;
        match self.mode {
            Mode::Off => (idle_secs, 1.0, idle_secs >= 3600, "Ready"),
            Mode::EndOfSong => (0, 1.0, false, "Stops after this song"),
            Mode::Counting { end_at, total_secs } => {
                let rem = end_at.saturating_duration_since(Instant::now()).as_secs_f64();
                let frac = if total_secs > 0 { (rem / total_secs as f64).clamp(0.0, 1.0) as f32 } else { 0.0 };
                let secs = rem.ceil() as u64;
                (secs, frac, secs >= 3600 || total_secs >= 3600, "Counting down")
            }
            Mode::Paused { remaining_secs, total_secs } => {
                let frac = if total_secs > 0 { (remaining_secs / total_secs as f64).clamp(0.0, 1.0) as f32 } else { 0.0 };
                let secs = remaining_secs.ceil() as u64;
                (secs, frac, secs >= 3600 || total_secs >= 3600, "Paused")
            }
        }
    }

    fn active_preset(&self) -> Option<u32> {
        match self.mode {
            Mode::Counting { total_secs, .. } | Mode::Paused { total_secs, .. } if total_secs % 60 == 0 => Some((total_secs / 60) as u32),
            Mode::Off => Some(self.idle_minutes),
            _ => None,
        }
    }
}

pub(super) fn clicks(shell: &mut Shell, ui: &Ui) {
    if ui.clicked(id("sheet-back")) {
        shell.sheet.step_back();
        return;
    }
    if ui.clicked(id("st-minus")) {
        shell.sleep_timer.adjust_seconds(-60);
    }
    if ui.clicked(id("st-plus")) {
        shell.sleep_timer.adjust_seconds(60);
    }
    if ui.clicked(id("st-main")) {
        match shell.sleep_timer.mode {
            Mode::Counting { .. } => shell.sleep_timer.pause(),
            Mode::Paused { .. } => shell.sleep_timer.resume(),
            Mode::Off | Mode::EndOfSong => {
                let mins = shell.sleep_timer.idle_minutes;
                shell.sleep_timer.start_minutes(mins);
            }
        }
    }
    for (i, &mins) in PRESETS.iter().enumerate() {
        if ui.clicked(id_at("st-preset", i)) {
            shell.sleep_timer.idle_minutes = mins;
            shell.sleep_timer.start_minutes(mins);
        }
    }
    if ui.clicked(id("st-eos")) {
        if shell.sleep_timer.is_end_of_song() {
            shell.sleep_timer.clear();
        } else {
            shell.sleep_timer.start_end_of_song();
        }
    }
    if ui.clicked(id("st-cancel")) && shell.sleep_timer.is_active() {
        shell.sleep_timer.clear();
        shell.sheet.close();
    }
}

pub(super) fn build<'a>(shell: &mut Shell, ui: &mut Ui, show_back: bool) -> (Vec<El<'a>>, f32) {
    let field_opts = |placeholder: &'static str| TextFieldOpts {
        placeholder,
        max_len: 2,
        digits_only: true,
        font_size: 16.0,
        height: 36.0,
        radius: 10.0,
        bg: Some(Color::hex(0x232323)),
        ..TextFieldOpts::default()
    };
    let (h_field, _, h_done) = text_field(ui, id("st-h"), &mut shell.sleep_timer.custom_h, field_opts("00"));
    let (m_field, _, m_done) = text_field(ui, id("st-m"), &mut shell.sleep_timer.custom_m, field_opts("00"));
    let (s_field, _, s_done) = text_field(ui, id("st-s"), &mut shell.sleep_timer.custom_s, field_opts("00"));
    clamp_digits(&mut shell.sleep_timer.custom_h, 99);
    clamp_digits(&mut shell.sleep_timer.custom_m, 59);
    clamp_digits(&mut shell.sleep_timer.custom_s, 59);

    let custom_total = parse_u64(&shell.sleep_timer.custom_h) * 3600 + parse_u64(&shell.sleep_timer.custom_m) * 60 + parse_u64(&shell.sleep_timer.custom_s);
    if custom_total > 0 && (ui.clicked(id("st-set-custom")) || h_done || m_done || s_done) {
        shell.sleep_timer.start_seconds(custom_total);
    }

    let (secs, frac, show_h, status_label) = shell.sleep_timer.display_state();
    let clock_str = if shell.sleep_timer.is_end_of_song() { "End of song".into() } else { format_clock(secs, show_h) };
    let clock_size = if shell.sleep_timer.is_end_of_song() { 22.0 } else { 34.0 };
    let is_running = shell.sleep_timer.is_running();
    let is_paused = matches!(shell.sleep_timer.mode, Mode::Paused { .. });
    let is_active = shell.sleep_timer.is_active();
    let is_eos = shell.sleep_timer.is_end_of_song();
    let active_preset = shell.sleep_timer.active_preset();

    let header = if show_back {
        head(ui, "Sleep timer")
    } else {
        row()
            .h(36.0)
            .px(4.0)
            .gap(10.0)
            .align_center()
            .child(
                row()
                    .size(30.0, 30.0)
                    .radius(15.0)
                    .center()
                    .bg(pill_active().lerp(accent(), 0.14))
                    .stroke(1.0, border_subtle())
                    .child(icon("clock", 14.0, accent())),
            )
            .child(text("Sleep timer", bold(14.5, text_color())))
    };

    let progress_bar = div()
        .w_full()
        .h(5.0)
        .radius(2.5)
        .bg(surface_hover())
        .clip()
        .child(div().h_full().w_pct(frac).radius(2.5).bg(accent()));

    let main_id = id("st-main");
    let main_lit = hover(ui, main_id);
    let main_press = bounce(ui, main_id, 1.03, 0.96);
    let main_label = if is_running { "Pause" } else if is_paused { "Resume" } else { "Start" };
    let controls = row()
        .w_full()
        .justify_center()
        .align_center()
        .gap(8.0)
        .child(step_pill(ui, id("st-minus"), "-1m"))
        .child(
            row()
                .id(main_id)
                .h(38.0)
                .px(22.0)
                .radius(19.0)
                .center()
                .bg(accent().with_alpha(0.92 + 0.08 * main_lit))
                .scale(main_press)
                .child(text(main_label, bold(13.5, accent_ink()))),
        )
        .child(step_pill(ui, id("st-plus"), "+1m"));

    let countdown_card = col()
        .w_full()
        .pad(14.0, 14.0, 12.0, 14.0)
        .gap(10.0)
        .radius(16.0)
        .bg(surface())
        .align_center()
        .child(text(clock_str, bold(clock_size, text_color()).tracking(-0.02).align(Align::Center)).w_full())
        .child(progress_bar)
        .child(text(crate::i18n::tr(status_label.into()), font(11.5, text_secondary()).align(Align::Center)).w_full())
        .child(controls);

    let active_preset_id = active_preset.and_then(|m| PRESETS.iter().position(|&p| p == m)).map(|idx| id_at("st-preset", idx));
    let preset_drop = droplet(ui, id("st-preset-drop"), active_preset_id, None, DropletStyle::accent(10.0));
    let mut quick_grid = col().w_full().gap(6.0).child(preset_drop.layer);
    for (r_idx, slice) in PRESETS.chunks(4).enumerate() {
        let mut r = row().w_full().gap(6.0);
        for (c_idx, &mins) in slice.iter().enumerate() {
            let idx = r_idx * 4 + c_idx;
            let me = id_at("st-preset", idx);
            let lit = hover(ui, me);
            let picked = active_preset == Some(mins);
            let act_t = ui.active_t(me, picked);
            let bg = if picked && !preset_drop.active_drawn {
                accent()
            } else if picked {
                Color::TRANSPARENT
            } else {
                surface_hover().with_alpha((0.65 + 0.35 * lit) * (1.0 - act_t))
            };
            let label = if mins < 60 { format!("{mins}m") } else { "1h".into() };
            r = r.child(
                row()
                    .id(me)
                    .grow(1.0)
                    .h(32.0)
                    .radius(10.0)
                    .center()
                    .bg(bg)
                    .child(text(label, bold(12.0, text_color().lerp(accent_ink(), act_t)))),
            );
        }
        quick_grid = quick_grid.child(r);
    }
    let quick_card = col()
        .w_full()
        .pad(10.0, 12.0, 10.0, 12.0)
        .gap(6.0)
        .radius(16.0)
        .bg(surface())
        .child(text("Quick set", bold(11.5, text_secondary())))
        .child(quick_grid);

    let set_id = id("st-set-custom");
    let can_set = custom_total > 0;
    let set_lit = if can_set { hover(ui, set_id) } else { 0.0 };
    let set_label = if can_set {
        format!("Set for {}", format_clock(custom_total, custom_total >= 3600))
    } else {
        "Enter a time".into()
    };
    fn time_col<'a>(field: El<'a>, caption: &'static str) -> El<'a> {
        col().grow(1.0).min_w(0.0).gap(3.0).align_center().child(field).child(text(caption, font(10.5, text_secondary())))
    }
    let custom_card = col()
        .w_full()
        .pad(11.0, 12.0, 11.0, 12.0)
        .gap(8.0)
        .radius(16.0)
        .bg(surface())
        .child(text("Custom time", bold(12.5, text_color())))
        .child(
            row()
                .w_full()
                .gap(6.0)
                .align_center()
                .child(time_col(h_field, "Hours"))
                .child(text(":", bold(16.0, text_secondary())).margin(0.0, 0.0, 12.0, 0.0))
                .child(time_col(m_field, "Minutes"))
                .child(text(":", bold(16.0, text_secondary())).margin(0.0, 0.0, 12.0, 0.0))
                .child(time_col(s_field, "Seconds")),
        )
        .child(
            row()
                .id(set_id)
                .w_full()
                .h(34.0)
                .radius(12.0)
                .center()
                .bg(if can_set { accent().with_alpha(0.92 + 0.08 * set_lit) } else { surface_hover().with_alpha(0.6) })
                .child(text(set_label, bold(12.5, if can_set { accent_ink() } else { text_secondary() }))),
        );

    let eos_id = id("st-eos");
    let eos_lit = hover(ui, eos_id);
    let cancel_id = id("st-cancel");
    let cancel_lit = if is_active { hover(ui, cancel_id) } else { 0.0 };
    let footer_group = col()
        .w_full()
        .radius(16.0)
        .bg(surface())
        .clip()
        .child(
            row()
                .id(eos_id)
                .w_full()
                .h(42.0)
                .px(13.0)
                .gap(10.0)
                .align_center()
                .bg(surface_hover().with_alpha(eos_lit))
                .child(icon("clock", 15.0, text_color().with_alpha(0.85)))
                .child(text("End after current song", font(13.0, text_color())).grow(1.0).min_w(0.0))
                .child(toggle_switch(ui, eos_id, is_eos)),
        )
        .child_if(is_active, || {
            row()
                .id(cancel_id)
                .w_full()
                .h(40.0)
                .px(13.0)
                .gap(10.0)
                .align_center()
                .bg(surface_hover().with_alpha(cancel_lit))
                .child(icon("close", 14.0, Color::hex(0xff8a80)))
                .child(text("Cancel timer", bold(13.0, Color::hex(0xff8a80))))
        });

    let est = 20.0 + 40.0 + 160.0 + 104.0 + 136.0 + if is_active { 82.0 } else { 42.0 } + 32.0;
    (vec![header, countdown_card, quick_card, custom_card, footer_group], est)
}

fn step_pill<'a>(ui: &mut Ui, me: Id, label: &'static str) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.03, 0.95);
    row()
        .id(me)
        .h(34.0)
        .px(12.0)
        .radius(17.0)
        .center()
        .bg(Color::WHITE.with_alpha(0.10 + 0.08 * lit))
        .scale(press)
        .child(text(label, bold(12.0, text_color())))
}

fn parse_u64(s: &str) -> u64 {
    s.trim().parse::<u64>().unwrap_or(0)
}

fn clamp_digits(s: &mut String, max: u64) {
    if let Ok(n) = s.parse::<u64>() {
        if n > max {
            *s = max.to_string();
        }
    }
}

fn format_clock(total_secs: u64, force_hours: bool) -> String {
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    let s = total_secs % 60;
    if force_hours || h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleep_timer_counts_pauses_and_clears() {
        let mut st = SleepTimer::default();
        assert!(!st.is_active());
        st.start_minutes(15);
        assert!(st.is_running());
        assert!(st.badge().is_some());
        st.pause();
        assert!(!st.is_running());
        assert!(st.is_active());
        st.resume();
        assert!(st.is_running());
        st.clear();
        assert!(!st.is_active());
    }

    #[test]
    fn sleep_timer_end_of_song_triggers_once() {
        let mut st = SleepTimer::default();
        st.start_end_of_song();
        assert!(st.is_end_of_song());
        assert!(st.take_end_of_song());
        assert!(!st.is_active());
        assert!(!st.take_end_of_song());
    }
}
