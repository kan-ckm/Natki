// per-song speed, pitch, and EQ preset tuning panel inside the song action sheet

use super::settings_prefs::{saved_eq_presets, EQ_PRESETS};
use super::Shell;
use crate::gfx::Color;
use crate::theme::{accent, accent_ink, bold, font, surface, surface_hover, text_color, text_secondary};
use crate::ui::{col, div, droplet, icon, id, id_at, row, text, DropletStyle, El, Ui};
use crate::widgets::{bounce, hover, slider};
use natki_core::library::SongTuning;
use natki_core::youtube::models::SongItem;

const SPEED_PRESETS: [f32; 5] = [0.75, 0.85, 1.0, 1.25, 1.5];
const PITCH_PRESETS: [f32; 5] = [-2.0, -1.0, 0.0, 1.0, 2.0];

pub(super) fn clicks(shell: &mut Shell, ui: &Ui, song: &SongItem) {
    if ui.clicked(id("sheet-back")) {
        shell.sheet.step_back();
        return;
    }
    let mut tuning = shell.song_tunings.get(&song.id).cloned().unwrap_or_default();
    let mut changed = false;

    for (idx, &spd) in SPEED_PRESETS.iter().enumerate() {
        if ui.clicked(id_at("st-spd-p", idx)) {
            tuning.speed = spd;
            changed = true;
        }
    }
    for (idx, &st) in PITCH_PRESETS.iter().enumerate() {
        if ui.clicked(id_at("st-pit-p", idx)) {
            tuning.pitch_semitones = st;
            changed = true;
        }
    }
    let eq_ids = eq_preset_ids(shell);
    for (idx, (pid, _)) in eq_ids.iter().enumerate() {
        if ui.clicked(id_at("st-eq-p", idx)) {
            tuning.eq_preset_id = pid.clone();
            changed = true;
        }
    }
    if ui.clicked(id("st-reset")) {
        shell.set_song_tuning(song.id.clone(), None);
        return;
    }
    if changed {
        shell.set_song_tuning(song.id.clone(), Some(tuning));
    }
}

fn eq_preset_ids(shell: &Shell) -> Vec<(Option<String>, String)> {
    let mut out = vec![(None, "Global".to_string())];
    for p in EQ_PRESETS {
        out.push((Some(p.id.to_string()), p.name.to_string()));
    }
    for s in saved_eq_presets(&shell.settings) {
        out.push((Some(s.id), s.name));
    }
    out
}

pub(super) fn build<'a>(shell: &mut Shell, ui: &mut Ui, song: &SongItem) -> (Vec<El<'a>>, f32) {
    let mut tuning = shell.song_tunings.get(&song.id).cloned().unwrap_or_default();
    let mut slider_dirty = false;

    let head = row()
        .w_full()
        .h(40.0)
        .align_center()
        .gap(6.0)
        .child(
            row()
                .id(id("sheet-back"))
                .size(32.0, 32.0)
                .radius(16.0)
                .center()
                .bg(surface_hover().with_alpha(hover(ui, id("sheet-back"))))
                .scale(bounce(ui, id("sheet-back"), 1.0, 0.92))
                .child(icon("arrowLeft", 16.0, text_color())),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text("Tune song", bold(14.5, text_color()).lines(1)))
                .child(text(song.title.clone(), font(11.5, text_secondary()).lines(1))),
        );

    let (spd_sl, spd_ch) = slider(ui, id("st-spd-sl"), tuning.speed, 0.5, 2.0, 0.05);
    if let Some(v) = spd_ch {
        tuning.speed = (v * 20.0).round() / 20.0;
        slider_dirty = true;
    }
    let active_spd = SPEED_PRESETS
        .iter()
        .position(|&s| (s - tuning.speed).abs() < 0.01)
        .map(|i| id_at("st-spd-p", i));
    let spd_drop = droplet(ui, id("st-spd-drop"), active_spd, None, DropletStyle::accent(999.0));
    let mut spd_pills = row().w_full().wrap().gap(5.0).child(spd_drop.layer);
    for (idx, &s) in SPEED_PRESETS.iter().enumerate() {
        let me = id_at("st-spd-p", idx);
        let active = active_spd == Some(me);
        let act_t = ui.active_t(me, active);
        let bg = if active && !spd_drop.active_drawn {
            accent()
        } else if active {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha((0.7 + 0.3 * hover(ui, me)) * (1.0 - act_t))
        };
        spd_pills = spd_pills.child(
            row()
                .id(me)
                .px(9.0)
                .py(5.0)
                .radius(999.0)
                .bg(bg)
                .scale(bounce(ui, me, 1.0, 0.94))
                .child(text(format!("{s:.2}x"), bold(11.0, text_color().lerp(accent_ink(), act_t)).lines(1))),
        );
    }

    let (pit_sl, pit_ch) = slider(ui, id("st-pit-sl"), tuning.pitch_semitones, -12.0, 12.0, 0.5);
    if let Some(v) = pit_ch {
        tuning.pitch_semitones = (v * 2.0).round() / 2.0;
        slider_dirty = true;
    }
    let active_pit = PITCH_PRESETS
        .iter()
        .position(|&p| (p - tuning.pitch_semitones).abs() < 0.05)
        .map(|i| id_at("st-pit-p", i));
    let pit_drop = droplet(ui, id("st-pit-drop"), active_pit, None, DropletStyle::accent(999.0));
    let mut pit_pills = row().w_full().wrap().gap(5.0).child(pit_drop.layer);
    for (idx, &p) in PITCH_PRESETS.iter().enumerate() {
        let me = id_at("st-pit-p", idx);
        let active = active_pit == Some(me);
        let act_t = ui.active_t(me, active);
        let bg = if active && !pit_drop.active_drawn {
            accent()
        } else if active {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha((0.7 + 0.3 * hover(ui, me)) * (1.0 - act_t))
        };
        let label = if p > 0.0 { format!("+{p:.0}") } else { format!("{p:.0}") };
        pit_pills = pit_pills.child(
            row()
                .id(me)
                .px(10.0)
                .py(5.0)
                .radius(999.0)
                .bg(bg)
                .scale(bounce(ui, me, 1.0, 0.94))
                .child(text(label, bold(11.0, text_color().lerp(accent_ink(), act_t)).lines(1))),
        );
    }

    let eq_ids = eq_preset_ids(shell);
    let active_eq = eq_ids
        .iter()
        .position(|(pid, _)| *pid == tuning.eq_preset_id)
        .map(|i| id_at("st-eq-p", i));
    let eq_drop = droplet(ui, id("st-eq-drop"), active_eq, None, DropletStyle::accent(999.0));
    let mut eq_pills = row().w_full().wrap().gap(5.0).child(eq_drop.layer);
    for (idx, (_, label)) in eq_ids.iter().enumerate() {
        let me = id_at("st-eq-p", idx);
        let active = active_eq == Some(me);
        let act_t = ui.active_t(me, active);
        let bg = if active && !eq_drop.active_drawn {
            accent()
        } else if active {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha((0.7 + 0.3 * hover(ui, me)) * (1.0 - act_t))
        };
        eq_pills = eq_pills.child(
            row()
                .id(me)
                .px(10.0)
                .py(5.0)
                .radius(999.0)
                .bg(bg)
                .scale(bounce(ui, me, 1.0, 0.94))
                .child(text(label.clone(), bold(11.0, text_color().lerp(accent_ink(), act_t)).lines(1))),
        );
    }

    if slider_dirty {
        shell.set_song_tuning(song.id.clone(), Some(tuning.clone()));
    }

    let speed_card = col()
        .w_full()
        .p(12.0)
        .gap(8.0)
        .radius(14.0)
        .bg(surface())
        .child(
            row()
                .w_full()
                .justify_between()
                .align_center()
                .child(text("Speed", bold(13.0, text_color())))
                .child(text(format!("{:.2}x", tuning.speed), bold(12.0, accent()))),
        )
        .child(spd_sl)
        .child(spd_pills);

    let pitch_card = col()
        .w_full()
        .p(12.0)
        .gap(8.0)
        .radius(14.0)
        .bg(surface())
        .child(
            row()
                .w_full()
                .justify_between()
                .align_center()
                .child(text("Pitch", bold(13.0, text_color())))
                .child(text(format!("{:+.1} st", tuning.pitch_semitones), bold(12.0, accent()))),
        )
        .child(pit_sl)
        .child(pit_pills);

    let eq_card = col()
        .w_full()
        .p(12.0)
        .gap(8.0)
        .radius(14.0)
        .bg(surface())
        .child(text("EQ preset", bold(13.0, text_color())))
        .child(eq_pills);

    let reset_btn = row()
        .id(id("st-reset"))
        .w_full()
        .h(36.0)
        .radius(12.0)
        .center()
        .bg(surface_hover().with_alpha(0.75 + 0.25 * hover(ui, id("st-reset"))))
        .scale(bounce(ui, id("st-reset"), 1.01, 0.97))
        .opacity(if tuning == SongTuning::default() { 0.45 } else { 1.0 })
        .child(text("Reset tuning", bold(12.5, text_color())));

    let anim = super::settings_prefs::animations_enabled(&shell.settings) && !shell.restricted;
    let playing = shell.playing();
    let (spectrum, bass, level) = if playing && anim { shell.player.spectrum() } else { ([0.0; crate::audio::spectrum::BANDS], 0.0, 0.0) };
    let ctx = super::audiolab_pictures::StageCtx { anim, playing, level, bass, spectrum, time: shell.clock_at };
    let tuned = (tuning.speed - 1.0).abs() > 0.01 || tuning.pitch_semitones.abs() > 0.05;
    let stage = super::audiolab_pictures::stage_frame(
        82.0,
        tuned,
        super::audiolab_pictures::speed_pitch_picture(ui, id("st-stage-pic"), tuning.speed, tuning.pitch_semitones, ctx),
    );

    let est_h = 464.0 + ((eq_ids.len() / 3) as f32 * 28.0);
    (vec![head, stage, speed_card, pitch_card, eq_card, div().h(2.0), reset_btn], est_h)
}
