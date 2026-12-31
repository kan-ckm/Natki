// Audio Lab subpages: vivid illustrated Bento hub, Signal Path, FX Presets, 1..=20-band Parametric EQ (+ AutoEq), Spatial & Crossfeed, Reverb & 8D, Transition & Transport FX, and Audio Quality

use super::audiolab_pictures::{
    eight_d_picture, eq_stage_picture, loudness_picture, reverb_picture, spatial_picture, stage_frame, transport_fade_picture, volume_curve_picture,
    StageCtx,
};
use super::settings::{
    action_pill, back_button, bento_badge, bento_card_frame, bento_row, bento_toggle_card, card_group, page_title, row_divider, section_title, slider_row,
    toggle_row, transition_section, BentoMotif, PresetModalKind, MOTIF_AMBER, MOTIF_PLUM, MOTIF_SAGE, MOTIF_SLATE,
};
use super::settings_prefs::{
    animations_enabled, apply_fx_preset, build_eq_settings, clear_eq_presets, clear_fx_presets, delete_eq_preset, delete_fx_preset, eight_d_params, eq_bands,
    eq_profile_name, loudness_params, module_lossless_mode, next_custom_eq_id, pref_bool, pref_f32, pref_str, rename_eq_preset, rename_fx_preset,
    reverb_params, reverb_preset_id, reset_audio_lab_defaults, save_eq_preset, save_fx_preset, saved_eq_presets, saved_fx_presets, set_eq_bands, set_pref, set_reverb_preset,
    spatial_params, transport_effect, transport_fade_enabled, transport_fade_ms, volume_curve_params, FxPreset, SavedEqPreset, EQ_FREQS, EQ_PRESETS,
    EQ_TYPES,
};
use super::transition_picture;
use super::Shell;
use crate::audio::eq::{Band, BandKind, MAX_BANDS};
use crate::audio::reverb::{EightDParams, REVERB_PRESETS};
use crate::audio::transport_fx::TransportEffect;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{accent, accent_ink, bold, border_glass, border_subtle, display, font, mono, panel, panel_radius, pill_active, surface, surface_hover, text_color, text_secondary, text_tertiary};
use crate::ui::{col, div, droplet, icon, id, id_at, row, sub, text, text_raw, DropletStyle, El, Id, Ui};

const MAX_INLINE_PRESETS: usize = 3;
use crate::widgets::{bounce, hover, slider, text_field, TextFieldOpts};
use natki_core::autoeq::{search_models, EqFilterKind, ParametricEq};
use serde_json::json;

const MOTIF_TEAL: Color = Color::hex(0x4ea8a8);

fn stage_ctx(shell: &Shell) -> StageCtx {
    let anim = animations_enabled(&shell.settings) && !shell.restricted;
    let playing = shell.playing();
    let (spectrum, bass, level) = if playing && anim {
        shell.player.spectrum()
    } else {
        ([0.0; crate::audio::spectrum::BANDS], 0.0, 0.0)
    };
    StageCtx { anim, playing, level, bass, spectrum, time: shell.clock_at }
}

fn format_freq(freq: f32) -> String {
    if freq >= 1000.0 {
        let khz = freq / 1000.0;
        if (khz * 10.0).fract().abs() < 0.05 {
            format!("{khz:.1}k Hz")
        } else {
            format!("{khz:.2}k Hz")
        }
    } else {
        format!("{:.0} Hz", freq)
    }
}

fn eq_freq_u(freq: f32) -> f32 {
    ((freq.max(20.0) / 20.0).ln() / (1000.0f32).ln()).clamp(0.0, 1.0)
}

fn u_to_eq_freq(u: f32) -> f32 {
    (20.0 * (1000.0f32).powf(u.clamp(0.0, 1.0))).round()
}

pub(super) fn apply_parametric_eq(shell: &mut Shell, eq: ParametricEq) {
    let mut bands = Vec::with_capacity(eq.bands.len().min(MAX_BANDS));
    for b in eq.bands.into_iter().take(MAX_BANDS) {
        let kind = match b.kind {
            EqFilterKind::PK => BandKind::Peak,
            EqFilterKind::LSC => BandKind::LowShelf,
            EqFilterKind::HSC => BandKind::HighShelf,
            EqFilterKind::LPQ => BandKind::LowPass,
            EqFilterKind::HPQ => BandKind::HighPass,
        };
        bands.push(Band {
            kind,
            freq: b.freq.clamp(10.0, 24_000.0),
            gain_db: b.gain_db.clamp(-24.0, 24.0),
            q: b.q.clamp(0.1, 20.0),
            enabled: b.enabled,
        });
    }
    if bands.is_empty() {
        return;
    }
    let slug: String = eq
        .name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    let preset_id = format!("custom-{}", slug.trim_matches('-'));
    save_eq_preset(
        &mut shell.settings,
        SavedEqPreset {
            id: preset_id.clone(),
            name: eq.name.clone(),
            preamp_db: eq.preamp_db.clamp(-18.0, 12.0),
            bands: bands.clone(),
        },
    );
    set_eq_bands(&mut shell.settings, &bands, &preset_id, Some(&eq.name));
    set_pref(&mut shell.settings, &["audioLab", "eq", "enabled"], json!(true));
    set_pref(&mut shell.settings, &["audioLab", "eq", "preamp"], json!(eq.preamp_db.clamp(-18.0, 12.0)));
    shell.settings_ui.eq_selected_band = None;
    shell.settings_ui.autoeq_open = false;
    shell.apply_settings();
    shell.settings_ui.save_at = Some(shell.clock_at + 0.3);
    shell.toast(format!("Applied EQ: {}", eq.name));
}

pub(super) fn render<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    if ui.clicked(id("alab-back")) {
        shell.settings_ui.audio_lab_sub = None;
        shell.settings_ui.audiolab_reset_armed = false;
    }
    if ui.clicked(id("alab-open-eq")) {
        shell.settings_ui.audio_lab_sub = Some("eq");
        shell.settings_ui.audiolab_reset_armed = false;
    }
    if ui.clicked(id("alab-open-spatial")) {
        shell.settings_ui.audio_lab_sub = Some("spatial");
        shell.settings_ui.audiolab_reset_armed = false;
    }
    if ui.clicked(id("alab-open-reverb")) {
        shell.settings_ui.audio_lab_sub = Some("reverb");
        shell.settings_ui.audiolab_reset_armed = false;
    }
    if ui.clicked(id("alab-open-transition")) {
        shell.settings_ui.audio_lab_sub = Some("transition");
        shell.settings_ui.audiolab_reset_armed = false;
    }
    if ui.clicked(id("alab-open-volume")) {
        shell.settings_ui.audio_lab_sub = Some("volume");
        shell.settings_ui.audiolab_reset_armed = false;
    }
    if ui.clicked(id("alab-open-quality")) {
        shell.settings_ui.audio_lab_sub = Some("quality");
        shell.settings_ui.audiolab_reset_armed = false;
    }

    match shell.settings_ui.audio_lab_sub {
        Some("eq") => render_equalizer(shell, ui, dirty),
        Some("spatial") => render_spatial(shell, ui, dirty),
        Some("reverb") => render_reverb_and_8d(shell, ui, dirty),
        Some("transition") => render_transition_page(shell, ui, dirty),
        Some("volume") => render_volume_curve(shell, ui, dirty),
        Some("quality") => render_audio_quality(shell, ui, dirty),
        _ => render_hub(shell, ui, dirty),
    }
}

fn status_dot<'a>(ui: &mut Ui, dot_id: crate::ui::Id, active: bool) -> El<'a> {
    let t = ui.active_t(dot_id, active);
    div().size(6.0, 6.0).radius(3.0).bg(text_tertiary().lerp(accent(), t))
}

fn render_signal_path<'a>(shell: &Shell, ui: &mut Ui) -> El<'a> {
    let eq = build_eq_settings(&shell.settings);
    let sp = spatial_params(&shell.settings);
    let rv = reverb_params(&shell.settings);
    let ed = eight_d_params(&shell.settings);
    let ld = loudness_params(&shell.settings);
    let tfx = transport_fade_enabled(&shell.settings);
    let stats = shell.player.stats();

    let src_label = stats
        .as_ref()
        .and_then(|s| s.decoded.codec.clone())
        .or_else(|| shell.stream_meta.as_ref().map(|m| m.codec.clone()))
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| "Idle".into());
    let out_label = stats
        .as_ref()
        .map(|s| format!("{} kHz", s.output_rate / 1000))
        .unwrap_or_else(|| "48 kHz".into());

    let mut nodes: Vec<(String, bool)> = vec![(src_label, false)];
    if eq.enabled {
        nodes.push((format!("EQ {}b", eq.bands.len()), true));
    }
    if sp.crossfeed_enabled {
        nodes.push(("Crossfeed".into(), true));
    }
    if sp.mono {
        nodes.push(("Mono".into(), true));
    }
    if rv.enabled {
        nodes.push(("Reverb".into(), true));
    }
    if ed.enabled {
        nodes.push(("8D".into(), true));
    }
    if ld.enabled {
        nodes.push(("Compressor".into(), true));
    }
    if tfx {
        nodes.push(("Transport FX".into(), true));
    }
    let dsp_active = nodes.len() > 1;
    nodes.push(("Limiter".into(), false));
    nodes.push((out_label, false));

    let mut strip = row().w_full().wrap().gap(6.0).align_center();
    for (i, (label, is_fx)) in nodes.into_iter().enumerate() {
        if i > 0 {
            strip = strip.child(icon("chevron", 10.0, text_tertiary()));
        }
        strip = strip.child(
            row()
                .px(9.0)
                .py(4.0)
                .radius(999.0)
                .bg(if is_fx { accent().with_alpha(0.16) } else { pill_active() })
                .stroke(1.0, if is_fx { accent().with_alpha(0.35) } else { border_subtle() })
                .child(text(crate::i18n::tr(label.into()), mono(10.5, if is_fx { accent() } else { text_secondary() }).lines(1))),
        );
    }

    col()
        .id(id("alab-signal-path"))
        .w_full()
        .p(14.0)
        .gap(10.0)
        .radius(18.0)
        .bg(surface())
        .stroke(1.0, border_subtle())
        .child(
            row()
                .w_full()
                .justify_between()
                .align_center()
                .child(text("Signal Path", display(14.0, text_color())))
                .child(
                    row()
                        .gap(6.0)
                        .align_center()
                        .child(status_dot(ui, id("alab-sig-dot"), dsp_active))
                        .child(text(if dsp_active { "DSP active" } else { "Clean path" }, bold(11.0, if dsp_active { text_color() } else { text_secondary() }))),
                ),
        )
        .child(strip)
}

fn inline_save_bar<'a>(
    ui: &mut Ui,
    input_id: Id,
    save_btn_id: Id,
    cancel_btn_id: Id,
    buf: &mut String,
    placeholder: &'static str,
) -> (El<'a>, bool, bool) {
    let (field, _, submitted) = text_field(
        ui,
        input_id,
        buf,
        TextFieldOpts {
            placeholder,
            max_len: 48,
            height: 32.0,
            radius: 10.0,
            font_size: 12.5,
            border: true,
            bg: Some(surface_hover()),
            ..TextFieldOpts::default()
        },
    );
    let do_save = submitted || ui.clicked(save_btn_id);
    let do_cancel = ui.clicked(cancel_btn_id);
    let sh = hover(ui, save_btn_id);
    let ch = hover(ui, cancel_btn_id);
    let bar = row()
        .w_full()
        .p(8.0)
        .gap(8.0)
        .radius(14.0)
        .align_center()
        .bg(surface())
        .stroke(1.0, border_subtle())
        .child(div().grow(1.0).min_w(0.0).child(field))
        .child(
            row()
                .id(cancel_btn_id)
                .h(32.0)
                .px(12.0)
                .radius(10.0)
                .center()
                .no_shrink()
                .bg(surface_hover().with_alpha(0.6 + 0.4 * ch))
                .scale(bounce(ui, cancel_btn_id, 1.02, 0.95))
                .child(text("Cancel", bold(12.0, text_secondary().lerp(text_color(), ch)))),
        )
        .child(
            row()
                .id(save_btn_id)
                .h(32.0)
                .px(14.0)
                .radius(10.0)
                .center()
                .no_shrink()
                .bg(accent().with_alpha(0.90 + 0.10 * sh))
                .scale(bounce(ui, save_btn_id, 1.02, 0.95))
                .child(text("Save", bold(12.0, accent_ink()))),
        );
    (bar, do_save, do_cancel)
}

fn fx_preset_summary(p: &FxPreset) -> String {
    let mut parts = Vec::new();
    if p.eq_enabled {
        parts.push("EQ");
    }
    if p.spatial.crossfeed_enabled {
        parts.push("Crossfeed");
    } else if !p.spatial.is_neutral() {
        parts.push("Stereo");
    }
    if p.reverb.enabled {
        parts.push("Reverb");
    }
    if p.eight_d.enabled {
        parts.push("8D");
    }
    if p.loudness.enabled {
        parts.push("Comp");
    }
    if p.transition_mode.as_deref() == Some("crossfade") {
        parts.push("Crossfade");
    }
    if p.transport_enabled == Some(true) {
        parts.push("Transport FX");
    }
    if p.volume_curve.is_some_and(|vc| vc.enabled) {
        parts.push("Vol Curve");
    }
    if parts.is_empty() {
        crate::i18n::tr_str("Clean").to_string()
    } else {
        parts.join(" · ")
    }
}

fn render_fx_presets_strip<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let presets = saved_fx_presets(&shell.settings);
    let save_id = id("alab-fx-save");
    let manage_id = id("alab-fx-manage");
    if ui.clicked(save_id) {
        shell.settings_ui.fx_save_open = !shell.settings_ui.fx_save_open;
        if shell.settings_ui.fx_save_open {
            shell.settings_ui.fx_name_input.clear();
        }
    }
    if !presets.is_empty() && ui.clicked(manage_id) {
        shell.settings_ui.preset_modal = Some(PresetModalKind::Fx);
        shell.settings_ui.preset_search.clear();
        shell.settings_ui.preset_renaming_id = None;
        shell.settings_ui.preset_clear_armed = false;
    }

    let mut strip = row()
        .w_full()
        .wrap()
        .gap(7.0)
        .align_center()
        .child(action_pill(ui, save_id, "Save FX preset", false, shell.settings_ui.fx_save_open));

    for (idx, preset) in presets.iter().take(MAX_INLINE_PRESETS).enumerate() {
        let me = id_at("alab-fx-p", idx);
        let del = id_at("alab-fx-del", idx);
        if ui.clicked(del) {
            delete_fx_preset(&mut shell.settings, &preset.id);
            *dirty = true;
            continue;
        }
        if ui.clicked(me) {
            apply_fx_preset(&mut shell.settings, preset);
            *dirty = true;
            shell.toast(crate::i18n::tr(format!("Applied FX: {}", preset.name).into()).into_owned());
        }
        let h = hover(ui, me);
        strip = strip.child(
            row()
                .id(me)
                .px(11.0)
                .py(6.0)
                .gap(6.0)
                .radius(999.0)
                .align_center()
                .bg(surface_hover().with_alpha(0.75 + 0.25 * h))
                .stroke(1.0, border_subtle())
                .child(text(preset.name.clone(), bold(11.5, text_color()).lines(1)))
                .child(
                    row()
                        .id(del)
                        .size(16.0, 16.0)
                        .radius(8.0)
                        .center()
                        .child(icon("close", 10.0, text_tertiary())),
                ),
        );
    }

    if !presets.is_empty() {
        let hidden = presets.len().saturating_sub(MAX_INLINE_PRESETS);
        let label = if hidden > 0 {
            crate::i18n::tr(format!("+{hidden} more · Manage ({})", presets.len()).into()).into_owned()
        } else {
            crate::i18n::tr(format!("Manage ({})", presets.len()).into()).into_owned()
        };
        let mh = hover(ui, manage_id);
        strip = strip.child(
            row()
                .id(manage_id)
                .px(11.0)
                .py(6.0)
                .gap(5.0)
                .radius(999.0)
                .align_center()
                .bg(if hidden > 0 {
                    accent().with_alpha(0.14 + 0.08 * mh)
                } else {
                    surface().lerp(surface_hover(), mh)
                })
                .stroke(1.0, if hidden > 0 { accent().with_alpha(0.32) } else { border_subtle() })
                .scale(bounce(ui, manage_id, 1.02, 0.95))
                .child(icon("list", 11.0, text_secondary().lerp(text_color(), mh)))
                .child(text(label, bold(11.5, if hidden > 0 { accent() } else { text_secondary() }).lines(1))),
        );
    }

    let anim = animations_enabled(&shell.settings);
    let save_open = shell.settings_ui.fx_save_open;
    let save_t = ui.flag(id("alab-fx-save-anim"), save_open, if !anim { 0.0 } else if save_open { 0.28 } else { 0.20 });
    let save_bar = (save_t > 0.001).then(|| {
        let (bar, do_save, do_cancel) = inline_save_bar(
            ui,
            id("alab-fx-name"),
            id("alab-fx-save-go"),
            id("alab-fx-save-cancel"),
            &mut shell.settings_ui.fx_name_input,
            "Name your FX mix...",
        );
        if save_open {
            if do_cancel {
                shell.settings_ui.fx_save_open = false;
                shell.settings_ui.fx_name_input.clear();
            } else if do_save {
                let typed = shell.settings_ui.fx_name_input.trim().to_string();
                let name = if typed.is_empty() {
                    format!("FX Mix {}", presets.len() + 1)
                } else {
                    typed
                };
                save_fx_preset(&mut shell.settings, name.clone());
                shell.settings_ui.fx_save_open = false;
                shell.settings_ui.fx_name_input.clear();
                *dirty = true;
                shell.toast(crate::i18n::tr(format!("Saved FX preset: {name}").into()).into_owned());
            }
        }
        div()
            .w_full()
            .h(50.0 * save_t)
            .clip()
            .opacity(save_t)
            .child(bar.offset(0.0, -8.0 * (1.0 - save_t)))
    });

    col().w_full().gap(8.0).child(strip).child_opt(save_bar)
}

fn hub_card<'a>(
    ui: &mut Ui,
    card_id: crate::ui::Id,
    active: bool,
    motif: BentoMotif,
    motif_col: Color,
    badge_icon: &'static str,
    status_label: &'static str,
    title: &'static str,
    subtitle: String,
    stage: El<'a>,
) -> El<'a> {
    let h = hover(ui, card_id);
    let act_t = ui.active_t(sub(card_id, 1), active);
    bento_card_frame(
        card_id,
        h,
        active,
        motif,
        motif_col,
        col()
            .w_full()
            .min_h(178.0)
            .p(14.0)
            .gap(11.0)
            .justify_between()
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .align_center()
                    .child(bento_badge(badge_icon))
                    .child(
                        row()
                            .gap(6.0)
                            .align_center()
                            .child(status_dot(ui, sub(card_id, 1), active))
                            .child(text(status_label, bold(11.0, text_secondary().lerp(text_color(), act_t))))
                            .child(icon("chevron", 13.0, text_secondary())),
                    ),
            )
            .child(stage)
            .child(
                col()
                    .gap(2.0)
                    .child(text(title, bold(14.5, text_color()).lines(1)))
                    .child(text(crate::i18n::tr(subtitle.into()), font(11.5, text_secondary()).lines(1))),
            ),
    )
}

fn render_hub<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let ctx = stage_ctx(shell);
    let eq = build_eq_settings(&shell.settings);
    let eq_on = eq.enabled;
    let eq_count = eq.bands.len();
    let profile = eq_profile_name(&shell.settings).to_string();
    let eq_sub = if !profile.is_empty() {
        format!("{profile} · {eq_count} bands")
    } else {
        format!("{eq_count}-band parametric")
    };

    let sp = spatial_params(&shell.settings);
    let sp_on = !sp.is_neutral();
    let sp_sub = match (sp.crossfeed_enabled, sp.mono) {
        (true, true) => "Crossfeed · Mono".into(),
        (true, false) => format!("BS2B · {}%", (sp.width * 100.0).round() as i32),
        (false, true) => "Mono fold-down".into(),
        _ if sp_on => "Stereo tuning active".into(),
        _ => "Crossfeed & Stereo".into(),
    };

    let rv = reverb_params(&shell.settings);
    let ed = eight_d_params(&shell.settings);
    let rv_on = rv.enabled || ed.enabled;
    let rv_sub = match (rv.enabled, ed.enabled) {
        (true, true) => "Room · 8D orbiting".into(),
        (true, false) => format!("{}% room · {}% mix", (rv.room_size * 100.0).round() as i32, (rv.mix * 100.0).round() as i32),
        (false, true) => format!("8D · {:.2} Hz", ed.speed_hz),
        _ => "Room acoustics & 8D".into(),
    };

    let t_mode = pref_str(&shell.settings, &["playback", "transition"], "gapless");
    let t_secs = pref_f32(&shell.settings, &["playback", "crossfadeSecs"], 6.0).clamp(1.0, 12.0);
    let t_cross = t_mode == "crossfade";
    let tfx_on = transport_fade_enabled(&shell.settings);
    let tfx_eff = transport_effect(&shell.settings);
    let t_sub = if tfx_on && tfx_eff != TransportEffect::Off {
        format!("{} · {}", if t_cross { "Crossfade" } else { "Gapless" }, tfx_eff.label())
    } else if t_cross {
        format!("Crossfade · {}s", t_secs.round() as i32)
    } else {
        "Gapless playback".into()
    };
    let t_overlap = if t_cross { 0.18 + 0.62 * (t_secs - 1.0) / 11.0 } else { 0.04 };

    let loud = loudness_params(&shell.settings);
    let quality_label = match shell.settings.audio_quality.as_str() {
        "high" => "High",
        "low" => "Low",
        _ => "Auto",
    };
    let mod_mode = module_lossless_mode(&shell.settings);
    let quality_sub = match mod_mode {
        "before" => format!("{quality_label} · Lossless modules"),
        "hotswap" => format!("{quality_label} · Auto-upgrade"),
        _ => format!("{quality_label} bitrate"),
    };
    let vc = volume_curve_params(&shell.settings);
    let vc_sub = if vc.enabled {
        format!("x^{:.1} · {}%", vc.exponent, (vc.limit * 100.0).round() as i32)
    } else {
        crate::i18n::tr_str("Standard curve").to_string()
    };

    let eq_stage = stage_frame(60.0, eq_on, eq_stage_picture(ui, eq, ctx, false));
    let sp_stage = stage_frame(60.0, sp_on, spatial_picture(ui, id("alab-sp-mini"), sp, ctx));
    let rv_stage = if ed.enabled && !rv.enabled {
        stage_frame(60.0, true, eight_d_picture(ui, id("alab-8d-mini"), ed, ctx))
    } else {
        stage_frame(60.0, rv_on, reverb_picture(ui, id("alab-rv-mini"), rv, ctx))
    };
    let tr_stage = if tfx_on {
        stage_frame(60.0, true, transport_fade_picture(ui, id("alab-tfx-mini"), true, transport_fade_ms(&shell.settings), tfx_eff, ctx))
    } else {
        stage_frame(60.0, t_cross, transition_picture::picture(ui, id("alab-trans-pic"), t_overlap, t_cross))
    };

    let eq_card = hub_card(ui, id("alab-open-eq"), eq_on, BentoMotif::Bars, MOTIF_SLATE, "volume", if eq_on { "Active" } else { "Off" }, "Equalizer", eq_sub, eq_stage);
    let sp_card = hub_card(ui, id("alab-open-spatial"), sp_on, BentoMotif::Arcs, MOTIF_TEAL, "radio", if sp_on { "Active" } else { "Off" }, "Spatial & Utility", sp_sub, sp_stage);
    let rv_card = hub_card(ui, id("alab-open-reverb"), rv_on, BentoMotif::Pills, MOTIF_PLUM, "music", if rv_on { "Active" } else { "Off" }, "Reverb & 8D", rv_sub, rv_stage);
    let tr_card = hub_card(ui, id("alab-open-transition"), t_cross || tfx_on, BentoMotif::Arcs, MOTIF_SAGE, "shuffle", if t_cross || tfx_on { "Active" } else { "Gapless" }, "Transition", t_sub, tr_stage);

    let (norm_card, flip_norm) = bento_toggle_card(ui, id("alab-norm-toggle"), super::settings::BentoToggle {
            icon_name: "volume",
            title: "Even out songs",
            subtitle: if shell.settings.normalize_volume { "ReplayGain / Loudness" } else { "Original dynamics" },
            on: shell.settings.normalize_volume,
            motif: BentoMotif::Pills,
            tint: MOTIF_PLUM,
        });
    if flip_norm {
        shell.settings.normalize_volume = !shell.settings.normalize_volume;
        *dirty = true;
    }

    let q_id = id("alab-open-quality");
    let q_h = hover(ui, q_id);
    let q_card = bento_card_frame(
        q_id,
        q_h,
        false,
        BentoMotif::Blocks,
        MOTIF_AMBER,
        col()
            .w_full()
            .min_h(112.0)
            .p(14.0)
            .gap(12.0)
            .justify_between()
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .align_center()
                    .child(bento_badge("graphicEq"))
                    .child(
                        row()
                            .gap(8.0)
                            .align_center()
                            .child(
                                row()
                                    .px(10.0)
                                    .py(3.0)
                                    .radius(999.0)
                                    .bg(pill_active())
                                    .stroke(1.0, border_subtle())
                                    .child(text(quality_label, bold(11.5, text_color()))),
                            )
                            .child(icon("chevron", 14.0, text_secondary())),
                    ),
            )
            .child(
                col()
                    .gap(2.0)
                    .child(text("Audio Quality", bold(14.5, text_color()).lines(1)))
                    .child(text(crate::i18n::tr(quality_sub.into()), font(11.5, text_secondary()).lines(1))),
            ),
    );

    let loud_banner = col()
        .id(id("alab-loud-card"))
        .w_full()
        .p(14.0)
        .gap(10.0)
        .radius(18.0)
        .bg(surface())
        .stroke(1.0, if loud.enabled { accent().with_alpha(0.45) } else { border_subtle() })
        .child(
            row()
                .w_full()
                .justify_between()
                .align_center()
                .child(text("Headroom & Limiter", bold(13.5, text_color())))
                .child(
                    row()
                        .gap(6.0)
                        .align_center()
                        .child(status_dot(ui, id("alab-loud-dot"), loud.enabled))
                        .child(text(
                            if loud.enabled { "Compressor active" } else { "-0.1 dBFS safety limiter" },
                            bold(11.0, if loud.enabled { text_color() } else { text_secondary() }),
                        )),
                ),
        )
        .child(stage_frame(66.0, loud.enabled, loudness_picture(ui, id("alab-loud-mini"), loud, ctx)));

    let vol_id = id("alab-open-volume");
    let vol_h = hover(ui, vol_id);
    let vol_card = bento_card_frame(
        vol_id,
        vol_h,
        vc.enabled,
        BentoMotif::Arcs,
        MOTIF_TEAL,
        col()
            .w_full()
            .p(14.0)
            .gap(10.0)
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .align_center()
                    .gap(6.0)
                    .child(text("Volume curve", bold(13.5, text_color())).grow(1.0).min_w(0.0))
                    .child(
                        row()
                            .gap(6.0)
                            .align_center()
                            .child(status_dot(ui, id("alab-vc-dot"), vc.enabled))
                            .child(text(vc_sub, bold(11.0, if vc.enabled { text_color() } else { text_secondary() }).lines(1)))
                            .child(icon("chevron", 13.0, text_secondary())),
                    ),
            )
            .child(stage_frame(66.0, vc.enabled, volume_curve_picture(ui, id("alab-vc-mini"), vc, shell.player.volume(), ctx))),
    );

    let reset_id = id("alab-reset-all");
    if ui.clicked(reset_id) {
        if shell.settings_ui.audiolab_reset_armed {
            reset_audio_lab_defaults(&mut shell.settings);
            shell.settings_ui.eq_selected_band = None;
            shell.settings_ui.audiolab_reset_armed = false;
            shell.apply_settings();
            *dirty = true;
            shell.toast("Audio Lab reset to defaults.".into());
        } else {
            shell.settings_ui.audiolab_reset_armed = true;
        }
    } else if shell.settings_ui.audiolab_reset_armed && ui.input.pressed && !ui.pointer_in(reset_id) {
        shell.settings_ui.audiolab_reset_armed = false;
    }
    let reset_armed = shell.settings_ui.audiolab_reset_armed;
    let reset_btn = action_pill(
        ui,
        reset_id,
        if reset_armed { "Confirm reset" } else { "Reset to defaults" },
        reset_armed,
        false,
    );

    col()
        .w_full()
        .gap(12.0)
        .child(
            row()
                .w_full()
                .align_center()
                .justify_between()
                .gap(12.0)
                .child(page_title("Audio Lab"))
                .child(reset_btn),
        )
        .child(render_signal_path(shell, ui))
        .child(render_fx_presets_strip(shell, ui, dirty))
        .child(bento_row(eq_card, sp_card))
        .child(bento_row(rv_card, tr_card))
        .child(bento_row(loud_banner, vol_card))
        .child(bento_row(q_card, norm_card))
}

fn render_volume_curve<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let ctx = stage_ctx(shell);
    let vc = volume_curve_params(&shell.settings);
    let vol = shell.player.volume();

    let hero = col()
        .w_full()
        .p(14.0)
        .gap(10.0)
        .radius(18.0)
        .bg(surface())
        .stroke(1.0, border_subtle())
        .child(
            row()
                .w_full()
                .justify_between()
                .align_center()
                .child(text("Response curve", bold(13.0, text_color())))
                .child(
                    text(
                        if vc.enabled {
                            format!("{:.0}% → {:.0}%", vol * 100.0, vc.gain(vol) * 100.0)
                        } else {
                            "Standard curve".into()
                        },
                        font(11.5, text_secondary()),
                    ),
                ),
        )
        .child(stage_frame(132.0, vc.enabled, volume_curve_picture(ui, id("alab-vc-hero"), vc, vol, ctx)));

    let (r_on, flip_on) = toggle_row(ui, id("vc-on"), Some("volume"), "Custom volume curve", vc.enabled);
    if flip_on {
        set_pref(&mut shell.settings, &["audioLab", "volumeCurve", "enabled"], json!(!vc.enabled));
        *dirty = true;
    }

    let presets: [(&str, f32); 4] = [("Linear", 1.0), ("Gentle", 1.6), ("Natural", 2.2), ("Steep", 3.0)];
    let active_p = presets
        .iter()
        .position(|(_, exp)| (vc.exponent - *exp).abs() < 0.08)
        .map(|i| id_at("vc-pre", i));
    let p_drop = droplet(ui, id("vc-pre-drop"), active_p, None, DropletStyle::pill(999.0));
    let mut p_row = row().w_full().gap(8.0).wrap().child(p_drop.layer);
    for (i, (label, exp)) in presets.iter().enumerate() {
        let pid = id_at("vc-pre", i);
        if ui.clicked(pid) {
            set_pref(&mut shell.settings, &["audioLab", "volumeCurve", "enabled"], json!(true));
            set_pref(&mut shell.settings, &["audioLab", "volumeCurve", "exponent"], json!(*exp));
            *dirty = true;
        }
        let active = (vc.exponent - *exp).abs() < 0.08;
        let act_t = ui.active_t(pid, active);
        let h = hover(ui, pid);
        let bg = if active && !p_drop.active_drawn {
            pill_active()
        } else if active {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha(0.55 * h * (1.0 - act_t))
        };
        p_row = p_row.child(
            row()
                .id(pid)
                .px(13.0)
                .py(7.0)
                .radius(999.0)
                .bg(bg)
                .stroke(1.0, border_subtle().with_alpha(0.5 + 0.5 * act_t))
                .child(text(*label, bold(12.0, text_secondary().lerp(text_color(), act_t.max(h * 0.5))))),
        );
    }

    let (r_exp, exp_ch) = slider_row(ui, id("vc-exp"), "Curve steepness", format!("x^{:.1}", vc.exponent), vc.exponent, 1.0, 4.0, 0.1);
    if let Some(v) = exp_ch {
        set_pref(&mut shell.settings, &["audioLab", "volumeCurve", "exponent"], json!((v * 10.0).round() / 10.0));
        *dirty = true;
    }

    let (r_lim, lim_ch) = slider_row(
        ui,
        id("vc-lim"),
        "Max volume limit",
        format!("{:.0}%", vc.limit * 100.0),
        vc.limit,
        0.25,
        1.0,
        0.01,
    );
    if let Some(v) = lim_ch {
        set_pref(&mut shell.settings, &["audioLab", "volumeCurve", "limit"], json!((v * 100.0).round() / 100.0));
        *dirty = true;
    }

    col()
        .w_full()
        .gap(12.0)
        .child(back_button(ui, id("alab-back"), "Audio Lab"))
        .child(page_title("Volume curve"))
        .child(hero)
        .child(card_group().child(r_on))
        .child(section_title("Presets"))
        .child(p_row)
        .child(
            card_group()
                .child(r_exp)
                .child(row_divider())
                .child(r_lim),
        )
}

fn render_transition_page<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let ctx = stage_ctx(shell);
    let body = transition_section(shell, ui, dirty);
    let tfx_on = transport_fade_enabled(&shell.settings);
    let tfx_ms = transport_fade_ms(&shell.settings);
    let tfx_eff = transport_effect(&shell.settings);

    let (r_tfx, flip_tfx) = toggle_row(ui, id("tfx-on"), Some("shuffle"), "Pause & skip transitions", tfx_on);
    if flip_tfx {
        set_pref(&mut shell.settings, &["audioLab", "transport", "enabled"], json!(!tfx_on));
        *dirty = true;
    }

    let (r_len, len_ch) = slider_row(
        ui,
        id("tfx-len"),
        "Fade duration",
        format!("{:.1}s", tfx_ms / 1000.0),
        tfx_ms / 1000.0,
        0.3,
        3.0,
        0.1,
    );
    if let Some(secs) = len_ch {
        set_pref(&mut shell.settings, &["audioLab", "transport", "lengthMs"], json!(secs * 1000.0));
        *dirty = true;
    }

    let active_eff = TransportEffect::ALL
        .iter()
        .position(|&e| e == tfx_eff)
        .map(|i| id_at("tfx-eff", i));
    let eff_drop = droplet(ui, id("tfx-eff-drop"), active_eff, None, DropletStyle::accent(999.0));
    let mut eff_pills = row().w_full().wrap().gap(7.0).px(14.0).py(8.0).child(eff_drop.layer);
    for (idx, eff) in TransportEffect::ALL.iter().enumerate() {
        let me = id_at("tfx-eff", idx);
        if ui.clicked(me) {
            set_pref(&mut shell.settings, &["audioLab", "transport", "effect"], json!(eff.as_str()));
            if *eff != TransportEffect::Off {
                set_pref(&mut shell.settings, &["audioLab", "transport", "enabled"], json!(true));
            }
            *dirty = true;
        }
        let active = *eff == tfx_eff;
        let act_t = ui.active_t(me, active);
        let h = hover(ui, me);
        let bg = if active && !eff_drop.active_drawn {
            accent()
        } else if active {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha((0.75 + 0.25 * h) * (1.0 - act_t))
        };
        eff_pills = eff_pills.child(
            row()
                .id(me)
                .px(12.0)
                .py(6.0)
                .radius(999.0)
                .bg(bg)
                .scale(bounce(ui, me, 1.0, 0.94))
                .child(text(eff.label(), bold(12.0, text_color().lerp(accent_ink(), act_t)).lines(1))),
        );
    }

    let tfx_stage = stage_frame(124.0, tfx_on, transport_fade_picture(ui, id("tfx-stage-pic"), tfx_on, tfx_ms, tfx_eff, ctx));

    col()
        .w_full()
        .gap(12.0)
        .child(back_button(ui, id("alab-back"), "Audio Lab"))
        .child(page_title("Transition"))
        .child(body)
        .child(section_title("Pause & Skip Effects"))
        .child(tfx_stage)
        .child(
            card_group()
                .child(r_tfx)
                .child(eff_pills)
                .child(row_divider())
                .child(r_len),
        )
}

fn render_reverb_and_8d<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let ctx = stage_ctx(shell);
    let rv = reverb_params(&shell.settings);
    let rv_preset = reverb_preset_id(&shell.settings).to_string();
    let ed = eight_d_params(&shell.settings);

    let (r_rv_on, flip_rv) = toggle_row(ui, id("rv-on"), Some("music"), "Enable reverb", rv.enabled);
    if flip_rv {
        set_pref(&mut shell.settings, &["audioLab", "reverb", "enabled"], json!(!rv.enabled));
        *dirty = true;
    }

    let active_rv = REVERB_PRESETS.iter().position(|p| p.id == rv_preset).map(|i| id_at("rv-preset", i));
    let rv_drop = droplet(ui, id("rv-preset-drop"), active_rv, None, DropletStyle::accent(999.0));
    let mut rv_pills = row().w_full().wrap().gap(7.0).px(14.0).py(8.0).child(rv_drop.layer);
    for (idx, preset) in REVERB_PRESETS.iter().enumerate() {
        let me = id_at("rv-preset", idx);
        if ui.clicked(me) {
            set_reverb_preset(&mut shell.settings, preset);
            set_pref(&mut shell.settings, &["audioLab", "reverb", "enabled"], json!(true));
            *dirty = true;
        }
        let active = rv_preset == preset.id;
        let act_t = ui.active_t(me, active);
        let h = hover(ui, me);
        let bg = if active && !rv_drop.active_drawn {
            accent()
        } else if active {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha((0.75 + 0.25 * h) * (1.0 - act_t))
        };
        rv_pills = rv_pills.child(
            row()
                .id(me)
                .px(12.0)
                .py(6.0)
                .radius(999.0)
                .bg(bg)
                .scale(bounce(ui, me, 1.0, 0.94))
                .child(text(preset.name, bold(12.0, text_color().lerp(accent_ink(), act_t)).lines(1))),
        );
    }

    let pct = |v: f32| format!("{}%", (v * 100.0).round() as i32);
    let (r_mix, mix_ch) = slider_row(ui, id("rv-mix"), "Mix", pct(rv.mix), rv.mix, 0.0, 1.0, 0.02);
    let (r_room, room_ch) = slider_row(ui, id("rv-room"), "Room size", pct(rv.room_size), rv.room_size, 0.0, 1.0, 0.02);
    let (r_damp, damp_ch) = slider_row(ui, id("rv-damp"), "Damping", pct(rv.damping), rv.damping, 0.0, 1.0, 0.02);
    let (r_wet, wet_ch) = slider_row(ui, id("rv-wet"), "Wet level", pct(rv.wet), rv.wet, 0.0, 1.0, 0.02);
    let (r_dry, dry_ch) = slider_row(ui, id("rv-dry"), "Dry level", pct(rv.dry), rv.dry, 0.0, 1.0, 0.02);
    let (r_width, width_ch) = slider_row(ui, id("rv-width"), "Stereo width", pct(rv.width), rv.width, 0.0, 1.0, 0.02);
    let (r_pre, pre_ch) = slider_row(ui, id("rv-pre"), "Pre-delay", format!("{:.0} ms", rv.pre_delay_ms), rv.pre_delay_ms, 0.0, 120.0, 1.0);
    let (r_lc, lc_ch) = slider_row(ui, id("rv-lc"), "Low cut", format!("{:.0} Hz", rv.low_cut_hz), rv.low_cut_hz, 20.0, 1000.0, 10.0);

    for (key, val) in [
        ("mix", mix_ch),
        ("roomSize", room_ch),
        ("damping", damp_ch),
        ("wet", wet_ch),
        ("dry", dry_ch),
        ("width", width_ch),
        ("preDelayMs", pre_ch),
        ("lowCutHz", lc_ch),
    ] {
        if let Some(v) = val {
            set_pref(&mut shell.settings, &["audioLab", "reverb", key], json!(v));
            set_pref(&mut shell.settings, &["audioLab", "reverb", "presetId"], json!("custom"));
            *dirty = true;
        }
    }

    // 8D Audio section
    let (r_ed_on, flip_ed) = toggle_row(ui, id("ed-on"), Some("radio"), "Enable 8D audio", ed.enabled);
    if flip_ed {
        set_pref(&mut shell.settings, &["audioLab", "eightD", "enabled"], json!(!ed.enabled));
        *dirty = true;
    }

    let ed_presets: [(&str, EightDParams); 3] = [
        ("Chill", EightDParams { enabled: true, speed_hz: 0.08, depth: 0.45, reverb_level: 0.20 }),
        ("Balanced", EightDParams { enabled: true, speed_hz: 0.15, depth: 0.85, reverb_level: 0.40 }),
        ("Extreme", EightDParams { enabled: true, speed_hz: 0.50, depth: 1.00, reverb_level: 0.85 }),
    ];
    let active_ed = ed_presets
        .iter()
        .position(|(_, p)| ed.enabled && (ed.speed_hz - p.speed_hz).abs() < 0.01 && (ed.depth - p.depth).abs() < 0.02)
        .map(|i| id_at("ed-p", i));
    let ed_drop = droplet(ui, id("ed-p-drop"), active_ed, None, DropletStyle::accent(999.0));
    let mut ed_pills = row().w_full().wrap().gap(7.0).px(14.0).py(8.0).child(ed_drop.layer);
    for (idx, (label, p)) in ed_presets.iter().enumerate() {
        let me = id_at("ed-p", idx);
        if ui.clicked(me) {
            set_pref(&mut shell.settings, &["audioLab", "eightD", "enabled"], json!(true));
            set_pref(&mut shell.settings, &["audioLab", "eightD", "speedHz"], json!(p.speed_hz));
            set_pref(&mut shell.settings, &["audioLab", "eightD", "depth"], json!(p.depth));
            set_pref(&mut shell.settings, &["audioLab", "eightD", "reverbLevel"], json!(p.reverb_level));
            *dirty = true;
        }
        let active = active_ed == Some(me);
        let act_t = ui.active_t(me, active);
        let h = hover(ui, me);
        let bg = if active && !ed_drop.active_drawn {
            accent()
        } else if active {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha((0.75 + 0.25 * h) * (1.0 - act_t))
        };
        ed_pills = ed_pills.child(
            row()
                .id(me)
                .px(12.0)
                .py(6.0)
                .radius(999.0)
                .bg(bg)
                .scale(bounce(ui, me, 1.0, 0.94))
                .child(text(*label, bold(12.0, text_color().lerp(accent_ink(), act_t)).lines(1))),
        );
    }

    let (r_spd, spd_ch) = slider_row(ui, id("ed-spd"), "Rotation speed", format!("{:.2} Hz", ed.speed_hz), ed.speed_hz, 0.05, 0.50, 0.01);
    let (r_dep, dep_ch) = slider_row(ui, id("ed-dep"), "Spatial depth", pct(ed.depth), ed.depth, 0.0, 1.0, 0.02);
    let (r_rev, rev_ch) = slider_row(ui, id("ed-rev"), "Room reverb", pct(ed.reverb_level), ed.reverb_level, 0.0, 1.0, 0.02);
    if let Some(v) = spd_ch {
        set_pref(&mut shell.settings, &["audioLab", "eightD", "speedHz"], json!(v));
        *dirty = true;
    }
    if let Some(v) = dep_ch {
        set_pref(&mut shell.settings, &["audioLab", "eightD", "depth"], json!(v));
        *dirty = true;
    }
    if let Some(v) = rev_ch {
        set_pref(&mut shell.settings, &["audioLab", "eightD", "reverbLevel"], json!(v));
        *dirty = true;
    }

    col()
        .w_full()
        .gap(12.0)
        .child(back_button(ui, id("alab-back"), "Audio Lab"))
        .child(page_title("Reverb & 8D"))
        .child(stage_frame(132.0, rv.enabled, reverb_picture(ui, id("rv-stage-pic"), rv, ctx)))
        .child(
            card_group()
                .child(r_rv_on)
                .child(rv_pills)
                .child(row_divider())
                .child(r_mix)
                .child(row_divider())
                .child(r_room)
                .child(row_divider())
                .child(r_damp)
                .child(row_divider())
                .child(r_wet)
                .child(row_divider())
                .child(r_dry)
                .child(row_divider())
                .child(r_width)
                .child(row_divider())
                .child(r_pre)
                .child(row_divider())
                .child(r_lc),
        )
        .child(section_title("8D Audio"))
        .child(stage_frame(132.0, ed.enabled, eight_d_picture(ui, id("ed-stage-pic"), ed, ctx)))
        .child(
            card_group()
                .child(r_ed_on)
                .child(ed_pills)
                .child(row_divider())
                .child(r_spd)
                .child(row_divider())
                .child(r_dep)
                .child(row_divider())
                .child(r_rev),
        )
}

fn render_equalizer<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let ctx = stage_ctx(shell);
    let enabled = pref_bool(&shell.settings, &["audioLab", "eq", "enabled"], false);
    let auto_preamp = pref_bool(&shell.settings, &["audioLab", "eq", "autoPreamp"], true);
    let preamp = pref_f32(&shell.settings, &["audioLab", "eq", "preamp"], 0.0);
    let preset_id = pref_str(&shell.settings, &["audioLab", "eq", "presetId"], "flat").to_string();
    let profile_name = eq_profile_name(&shell.settings).to_string();
    let mut bands = eq_bands(&shell.settings);
    let saved = saved_eq_presets(&shell.settings);

    let (master_row, flip_master) = toggle_row(ui, id("eq-master"), Some("volume"), "Enable equalizer", enabled);
    if flip_master {
        set_pref(&mut shell.settings, &["audioLab", "eq", "enabled"], json!(!enabled));
        *dirty = true;
    }

    let mut chip_entries: Vec<(String, String, bool)> = EQ_PRESETS
        .iter()
        .map(|p| (p.id.to_string(), p.name.to_string(), false))
        .collect();
    let mut shown_custom = 0usize;
    for s in &saved {
        let is_active = s.id == preset_id;
        if shown_custom < MAX_INLINE_PRESETS || is_active {
            chip_entries.push((s.id.clone(), s.name.clone(), true));
            shown_custom += 1;
        }
    }
    let hidden_custom = saved.len().saturating_sub(shown_custom);
    let active_chip = chip_entries.iter().position(|(pid, _, _)| *pid == preset_id).map(|idx| id_at("eq-preset", idx));
    let preset_drop = droplet(ui, id("eq-preset-drop"), active_chip, None, DropletStyle::accent(999.0));
    let mut presets_row = row().w_full().wrap().gap(7.0).margin(10.0, 0.0, 12.0, 0.0).child(preset_drop.layer);
    for (idx, (pid, pname, is_custom)) in chip_entries.iter().enumerate() {
        let me = id_at("eq-preset", idx);
        let del_id = id_at("eq-preset-del", idx);
        if *is_custom && ui.clicked(del_id) {
            delete_eq_preset(&mut shell.settings, pid);
            if preset_id == *pid {
                set_pref(&mut shell.settings, &["audioLab", "eq", "presetId"], json!("custom"));
            }
            *dirty = true;
            continue;
        }
        if ui.clicked(me) {
            if let Some(builtin) = EQ_PRESETS.iter().find(|p| p.id == pid) {
                bands = (0..6)
                    .map(|i| Band {
                        kind: BandKind::parse(EQ_TYPES[i]),
                        freq: EQ_FREQS[i],
                        gain_db: builtin.gains[i],
                        q: if i == 0 || i == 5 { 0.71 } else { 1.41 },
                        enabled: true,
                    })
                    .collect();
                set_eq_bands(&mut shell.settings, &bands, builtin.id, Some(""));
                set_pref(&mut shell.settings, &["audioLab", "eq", "enabled"], json!(true));
                shell.settings_ui.eq_selected_band = None;
                *dirty = true;
            } else if let Some(custom) = saved.iter().find(|s| s.id == *pid) {
                bands = custom.bands.clone();
                set_eq_bands(&mut shell.settings, &bands, &custom.id, Some(&custom.name));
                set_pref(&mut shell.settings, &["audioLab", "eq", "preamp"], json!(custom.preamp_db));
                set_pref(&mut shell.settings, &["audioLab", "eq", "enabled"], json!(true));
                shell.settings_ui.eq_selected_band = None;
                *dirty = true;
            }
        }
        let active = preset_id == *pid;
        let act_t = ui.active_t(me, active);
        let h = hover(ui, me);
        let bg = if active && !preset_drop.active_drawn {
            accent()
        } else if active {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha((0.75 + 0.25 * h) * (1.0 - act_t))
        };
        let mut chip = row()
            .id(me)
            .px(12.0)
            .py(7.0)
            .gap(6.0)
            .radius(999.0)
            .align_center()
            .bg(bg)
            .child(text(pname.clone(), bold(12.0, text_color().lerp(accent_ink(), act_t)).lines(1)));
        if *is_custom {
            chip = chip.child(
                row()
                    .id(del_id)
                    .size(16.0, 16.0)
                    .radius(8.0)
                    .center()
                    .child(icon("close", 10.0, text_secondary().lerp(accent_ink(), act_t))),
            );
        }
        presets_row = presets_row.child(chip);
    }

    if !saved.is_empty() {
        let manage_id = id("eq-manage-presets");
        if ui.clicked(manage_id) {
            shell.settings_ui.preset_modal = Some(PresetModalKind::Eq);
            shell.settings_ui.preset_search.clear();
            shell.settings_ui.preset_renaming_id = None;
            shell.settings_ui.preset_clear_armed = false;
        }
        let label = if hidden_custom > 0 {
            crate::i18n::tr(format!("+{hidden_custom} more · Manage ({})", saved.len()).into()).into_owned()
        } else {
            crate::i18n::tr(format!("Manage ({})", saved.len()).into()).into_owned()
        };
        let mh = hover(ui, manage_id);
        presets_row = presets_row.child(
            row()
                .id(manage_id)
                .px(11.0)
                .py(7.0)
                .gap(5.0)
                .radius(999.0)
                .align_center()
                .bg(if hidden_custom > 0 {
                    accent().with_alpha(0.14 + 0.08 * mh)
                } else {
                    surface().lerp(surface_hover(), mh)
                })
                .stroke(1.0, if hidden_custom > 0 { accent().with_alpha(0.32) } else { border_subtle() })
                .scale(bounce(ui, manage_id, 1.02, 0.95))
                .child(icon("list", 11.0, text_secondary().lerp(text_color(), mh)))
                .child(text(label, bold(11.5, if hidden_custom > 0 { accent() } else { text_secondary() }).lines(1))),
        );
    }

    if ui.clicked(id("eq-import-txt")) {
        shell.backend.import_eq_file();
    }
    if ui.clicked(id("eq-autoeq-toggle")) {
        shell.settings_ui.autoeq_open = !shell.settings_ui.autoeq_open;
        if shell.settings_ui.autoeq_open && shell.settings_ui.autoeq_models.is_none() && !shell.settings_ui.autoeq_loading {
            shell.settings_ui.autoeq_loading = true;
            shell.backend.autoeq_index(false);
        }
    }
    if ui.clicked(id("eq-add-band")) && bands.len() < MAX_BANDS {
        let new_idx = bands.len();
        bands.push(Band { kind: BandKind::Peak, freq: 1000.0, gain_db: 0.0, q: 1.41, enabled: true });
        set_eq_bands(&mut shell.settings, &bands, "custom", Some(""));
        shell.settings_ui.eq_selected_band = Some(new_idx);
        *dirty = true;
    }
    if ui.clicked(id("eq-save-preset")) {
        shell.settings_ui.eq_save_open = !shell.settings_ui.eq_save_open;
        if shell.settings_ui.eq_save_open {
            shell.settings_ui.eq_name_input = profile_name.clone();
        }
    }
    if ui.clicked(id("eq-reset")) {
        bands = (0..6)
            .map(|i| Band {
                kind: BandKind::parse(EQ_TYPES[i]),
                freq: EQ_FREQS[i],
                gain_db: 0.0,
                q: if i == 0 || i == 5 { 0.71 } else { 1.41 },
                enabled: true,
            })
            .collect();
        set_eq_bands(&mut shell.settings, &bands, "flat", None);
        set_pref(&mut shell.settings, &["audioLab", "eq", "preamp"], json!(0.0));
        shell.settings_ui.eq_selected_band = None;
        *dirty = true;
    }

    let mut tools = row()
        .w_full()
        .wrap()
        .gap(8.0)
        .margin(0.0, 0.0, 12.0, 0.0)
        .child(action_pill(ui, id("eq-import-txt"), "Import .txt", false, false))
        .child(action_pill(ui, id("eq-autoeq-toggle"), "AutoEq", false, shell.settings_ui.autoeq_open));
    if bands.len() < MAX_BANDS {
        tools = tools.child(action_pill(ui, id("eq-add-band"), "+ Add band", false, false));
    }
    tools = tools
        .child(action_pill(ui, id("eq-save-preset"), "Save preset", false, shell.settings_ui.eq_save_open))
        .child(action_pill(ui, id("eq-reset"), "Reset to Flat", false, false));

    let anim = animations_enabled(&shell.settings);
    let eq_save_open = shell.settings_ui.eq_save_open;
    let eq_save_t = ui.flag(id("eq-save-anim"), eq_save_open, if !anim { 0.0 } else if eq_save_open { 0.28 } else { 0.20 });
    let eq_save_bar = (eq_save_t > 0.001).then(|| {
        let (bar, do_save, do_cancel) = inline_save_bar(
            ui,
            id("eq-save-name"),
            id("eq-save-go"),
            id("eq-save-cancel"),
            &mut shell.settings_ui.eq_name_input,
            "Name your EQ preset...",
        );
        if eq_save_open {
            if do_cancel {
                shell.settings_ui.eq_save_open = false;
                shell.settings_ui.eq_name_input.clear();
            } else if do_save {
                let typed = shell.settings_ui.eq_name_input.trim().to_string();
                let label = if typed.is_empty() {
                    format!("Custom {} ({} bands)", saved.len() + 1, bands.len())
                } else {
                    typed
                };
                let pid = next_custom_eq_id(&saved);
                save_eq_preset(
                    &mut shell.settings,
                    SavedEqPreset { id: pid.clone(), name: label.clone(), preamp_db: preamp, bands: bands.clone() },
                );
                set_eq_bands(&mut shell.settings, &bands, &pid, Some(&label));
                shell.settings_ui.eq_save_open = false;
                shell.settings_ui.eq_name_input.clear();
                *dirty = true;
                shell.toast(crate::i18n::tr(format!("Saved preset: {label}").into()).into_owned());
            }
        }
        div()
            .w_full()
            .h(50.0 * eq_save_t)
            .clip()
            .opacity(eq_save_t)
            .child(bar.offset(0.0, -8.0 * (1.0 - eq_save_t)))
    });
    let aeq_open = shell.settings_ui.autoeq_open;
    let aeq_t = ui.flag(id("eq-autoeq-anim"), aeq_open, if !anim { 0.0 } else if aeq_open { 0.30 } else { 0.22 });
    let autoeq_drawer = (aeq_t > 0.001).then(|| {
        let drawer = render_autoeq_drawer(shell, ui);
        if aeq_t >= 0.999 {
            drawer
        } else {
            let est_h = ui.rect(id("aeq-drawer-box")).map(|r| r.h).unwrap_or(220.0).max(120.0);
            div()
                .w_full()
                .h(est_h * aeq_t)
                .clip()
                .opacity(aeq_t)
                .child(drawer.offset(0.0, -8.0 * (1.0 - aeq_t)))
        }
    });
    let eq_preview = build_eq_settings(&shell.settings);
    let graph = stage_frame(148.0, enabled, eq_stage_picture(ui, eq_preview, ctx, true)).margin(0.0, 0.0, 12.0, 0.0);

    let mut bands_card = card_group();
    let mut bands_dirty = false;
    let band_count = bands.len();
    for i in 0..band_count {
        let mut b = bands[i];
        let is_pass = matches!(b.kind, BandKind::LowPass | BandKind::HighPass);
        let selected = shell.settings_ui.eq_selected_band == Some(i);
        let type_id = id_at("eq-band-type", i);
        let freq_btn_id = id_at("eq-band-sel", i);
        let en_id = id_at("eq-band-en", i);
        let del_id = id_at("eq-band-del", i);

        if ui.clicked(type_id) {
            b.kind = b.kind.next();
            if matches!(b.kind, BandKind::LowPass | BandKind::HighPass) {
                b.gain_db = 0.0;
            }
            bands[i] = b;
            bands_dirty = true;
        }
        if ui.clicked(freq_btn_id) {
            shell.settings_ui.eq_selected_band = if selected { None } else { Some(i) };
        }
        if ui.clicked(en_id) {
            b.enabled = !b.enabled;
            bands[i] = b;
            bands_dirty = true;
        }
        if band_count > 1 && ui.clicked(del_id) {
            bands.remove(i);
            shell.settings_ui.eq_selected_band = None;
            set_eq_bands(&mut shell.settings, &bands, "custom", Some(""));
            *dirty = true;
            break;
        }

        let (sl, changed) = slider(ui, id_at("eq-band", i), b.gain_db, -15.0, 15.0, 0.5);
        if let Some(v) = changed {
            if !is_pass {
                b.gain_db = v;
                b.enabled = true;
                bands[i] = b;
                bands_dirty = true;
            }
        }

        let readout = if is_pass { "Cut".to_string() } else { format!("{:+.1} dB", b.gain_db) };
        let type_h = hover(ui, type_id);
        let sel_h = hover(ui, freq_btn_id);

        let main_row = row()
            .w_full()
            .px(12.0)
            .py(5.0)
            .gap(8.0)
            .align_center()
            .opacity(if b.enabled { 1.0 } else { 0.45 })
            .child(
                row()
                    .id(en_id)
                    .size(18.0, 18.0)
                    .radius(9.0)
                    .center()
                    .no_shrink()
                    .stroke(1.5, if b.enabled { accent() } else { text_tertiary() })
                    .child_if(b.enabled, || div().size(8.0, 8.0).radius(4.0).bg(accent())),
            )
            .child(
                row()
                    .id(type_id)
                    .w(42.0)
                    .h(24.0)
                    .radius(8.0)
                    .center()
                    .no_shrink()
                    .bg(surface_hover().with_alpha(0.85 + 0.15 * type_h))
                    .child(text(b.kind.as_str(), mono(10.0, text_color()))),
            )
            .child(
                row()
                    .id(freq_btn_id)
                    .w(66.0)
                    .h(26.0)
                    .px(6.0)
                    .radius(8.0)
                    .align_center()
                    .no_shrink()
                    .bg(surface_hover().with_alpha(0.45 * sel_h).lerp(accent().with_alpha(0.18), ui.active_t(freq_btn_id, selected)))
                    .child(text(format_freq(b.freq), mono(11.0, text_secondary().lerp(accent(), ui.active_t(freq_btn_id, selected))).lines(1))),
            )
            .child(div().grow(1.0).min_w(0.0).opacity(if is_pass { 0.3 } else { 1.0 }).child(sl))
            .child(text(readout, mono(11.5, text_color())).w(56.0).no_shrink())
            .child_if(band_count > 1, || {
                row()
                    .id(del_id)
                    .size(22.0, 22.0)
                    .radius(11.0)
                    .center()
                    .no_shrink()
                    .child(icon("close", 11.0, text_tertiary()))
            });

        bands_card = bands_card.child(main_row);
        let exp_t = ui.flag(id_at("eq-band-exp", i), selected, if !anim { 0.0 } else if selected { 0.26 } else { 0.18 });
        if exp_t > 0.001 {
            let (f_row, f_changed) = slider_row(ui, id_at("eq-band-freq", i), "Frequency", format_freq(b.freq), eq_freq_u(b.freq), 0.0, 1.0, 0.005);
            if selected {
                if let Some(u) = f_changed {
                    b.freq = u_to_eq_freq(u);
                    bands[i] = b;
                    bands_dirty = true;
                }
            }
            let (q_row, q_changed) = slider_row(ui, id_at("eq-band-q", i), "Q factor", format!("{:.2}", b.q), b.q, 0.2, 12.0, 0.05);
            if selected {
                if let Some(q) = q_changed {
                    b.q = q;
                    bands[i] = b;
                    bands_dirty = true;
                }
            }
            bands_card = bands_card.child(
                div()
                    .w_full()
                    .h(102.0 * exp_t)
                    .clip()
                    .opacity(exp_t)
                    .child(
                        col()
                            .w_full()
                            .px(10.0)
                            .py(6.0)
                            .radius(12.0)
                            .bg(surface_hover().with_alpha(0.35))
                            .offset(0.0, -6.0 * (1.0 - exp_t))
                            .child(f_row)
                            .child(q_row),
                    ),
            );
        }
    }
    if bands_dirty {
        set_eq_bands(&mut shell.settings, &bands, "custom", Some(""));
        *dirty = true;
    }

    let (auto_row, flip_auto) = toggle_row(ui, id("eq-auto-pre"), None, "Auto-preamp", auto_preamp);
    if flip_auto {
        set_pref(&mut shell.settings, &["audioLab", "eq", "autoPreamp"], json!(!auto_preamp));
        *dirty = true;
    }
    let (pre_row, pre_changed) = slider_row(ui, id("eq-preamp"), "Preamp", format!("{:+.1} dB", preamp), preamp, -18.0, 12.0, 0.5);
    if let Some(v) = pre_changed {
        set_pref(&mut shell.settings, &["audioLab", "eq", "preamp"], json!(v));
        *dirty = true;
    }
    let loud = loudness_params(&shell.settings);
    let (loud_row, flip_loud) = toggle_row(ui, id("eq-loud"), None, "Loudness compressor", loud.enabled);
    if flip_loud {
        set_pref(&mut shell.settings, &["audioLab", "loudness", "enabled"], json!(!loud.enabled));
        *dirty = true;
    }
    let loud_stage = stage_frame(92.0, loud.enabled, loudness_picture(ui, id("eq-loud-stage"), loud, ctx));
    let mut headroom_card = card_group()
        .child(auto_row)
        .child(row_divider())
        .child(pre_row)
        .child(row_divider())
        .child(loud_row);
    if loud.enabled {
        let (comp_row, comp_changed) = slider_row(
            ui,
            id("eq-loud-comp"),
            "Compression",
            format!("{}%", (loud.compression * 100.0).round() as i32),
            loud.compression,
            0.0,
            1.0,
            0.05,
        );
        if let Some(v) = comp_changed {
            set_pref(&mut shell.settings, &["audioLab", "loudness", "compression"], json!(v));
            *dirty = true;
        }
        let (boost_row, boost_changed) = slider_row(
            ui,
            id("eq-loud-boost"),
            "Boost",
            format!("+{:.1} dB", loud.boost_db),
            loud.boost_db,
            0.0,
            6.0,
            0.5,
        );
        if let Some(v) = boost_changed {
            set_pref(&mut shell.settings, &["audioLab", "loudness", "boostDb"], json!(v));
            *dirty = true;
        }
        headroom_card = headroom_card
            .child(row_divider())
            .child(comp_row)
            .child(row_divider())
            .child(boost_row);
    }

    col()
        .w_full()
        .child(back_button(ui, id("alab-back"), "Audio Lab"))
        .child(page_title("Equalizer"))
        .child(card_group().child(master_row))
        .child(presets_row)
        .child(tools)
        .child_opt(eq_save_bar)
        .child_opt(autoeq_drawer)
        .child(graph)
        .child(section_title("Bands"))
        .child(bands_card)
        .child(section_title("Headroom"))
        .child(loud_stage.margin(0.0, 0.0, 10.0, 0.0))
        .child(headroom_card)
}

fn render_autoeq_drawer<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    if ui.clicked(id("aeq-refresh")) && !shell.settings_ui.autoeq_loading {
        shell.settings_ui.autoeq_loading = true;
        shell.backend.autoeq_index(true);
    }
    let (search_el, _, _) = text_field(
        ui,
        id("aeq-search"),
        &mut shell.settings_ui.autoeq_query,
        TextFieldOpts {
            placeholder: "Search headphones",
            max_len: 64,
            icon: Some("search"),
            clearable: true,
            height: 36.0,
            radius: 18.0,
            font_size: 13.0,
            ..TextFieldOpts::default()
        },
    );

    let mut list = col().scroll_y(id("aeq-scroll")).w_full().h(220.0).gap(4.0).pad(4.0, 12.0, 4.0, 0.0);
    let mut loading_toast: Option<String> = None;
    let status = if shell.settings_ui.autoeq_loading {
        crate::i18n::tr_str("Loading AutoEq database...").to_string()
    } else if let Some(all) = shell.settings_ui.autoeq_models.as_ref() {
        let hits = search_models(all, &shell.settings_ui.autoeq_query, 40);
        for (idx, model) in hits.iter().enumerate() {
            if let Some(entry) = model.entries.first() {
                let me = id_at("aeq-item", idx);
                if ui.clicked(me) {
                    shell.backend.autoeq_preset(entry.clone());
                    loading_toast = Some(crate::i18n::tr(format!("Loading {}...", model.name).into()).into_owned());
                }
                let h = hover(ui, me);
                list = list.child(
                    row()
                        .id(me)
                        .w_full()
                        .min_h(44.0)
                        .px(12.0)
                        .py(6.0)
                        .gap(10.0)
                        .radius(10.0)
                        .align_center()
                        .bg(surface_hover().with_alpha(0.55 * h))
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(1.0)
                                .child(text(model.name.clone(), bold(13.0, text_color()).lines(1)))
                                .child(text(entry.source_label(), font(11.0, text_secondary()).lines(1))),
                        )
                        .child(
                            row()
                                .px(8.0)
                                .py(3.0)
                                .radius(999.0)
                                .bg(pill_active())
                                .no_shrink()
                                .child(text(model.form.label(), bold(10.5, text_secondary()))),
                        ),
                );
            }
        }
        if hits.is_empty() {
            crate::i18n::tr_str("No matching headphones found.").to_string()
        } else {
            crate::i18n::tr(format!("{} models cached", all.len()).into()).into_owned()
        }
    } else {
        crate::i18n::tr_str("Press Refresh to load the AutoEq database.").to_string()
    };
    if let Some(msg) = loading_toast {
        shell.toast(msg);
    }

    col()
        .id(id("aeq-drawer-box"))
        .w_full()
        .radius(16.0)
        .bg(surface())
        .stroke(1.0, border_subtle())
        .p(12.0)
        .gap(8.0)
        .margin(0.0, 0.0, 12.0, 0.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .align_center()
                .child(div().grow(1.0).min_w(0.0).child(search_el))
                .child(action_pill(ui, id("aeq-refresh"), "Refresh", false, false)),
        )
        .child(text(status, font(11.5, text_tertiary())).px(4.0))
        .child(list)
}

fn render_spatial<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let ctx = stage_ctx(shell);
    let sp = spatial_params(&shell.settings);

    let (cf_row, flip_cf) = toggle_row(ui, id("sp-cf-on"), Some("radio"), "Headphone crossfeed", sp.crossfeed_enabled);
    if flip_cf {
        set_pref(&mut shell.settings, &["audioLab", "spatial", "crossfeedEnabled"], json!(!sp.crossfeed_enabled));
        *dirty = true;
    }

    let presets: [(&str, f32, f32); 3] = [("Default", 700.0, 4.5), ("Chu Moy", 700.0, 6.0), ("Meier", 650.0, 9.5)];
    let active_p = presets
        .iter()
        .position(|(_, fc, fd)| (sp.crossfeed_cutoff_hz - *fc).abs() < 2.0 && (sp.crossfeed_feed_db - *fd).abs() < 0.2)
        .map(|i| id_at("sp-cf-p", i));
    let p_drop = droplet(ui, id("sp-cf-drop"), active_p, None, DropletStyle::accent(999.0));
    let mut preset_pills = row().w_full().wrap().gap(7.0).px(14.0).py(6.0).child(p_drop.layer);
    for (idx, (label, fc, fd)) in presets.iter().enumerate() {
        let me = id_at("sp-cf-p", idx);
        if ui.clicked(me) {
            set_pref(&mut shell.settings, &["audioLab", "spatial", "crossfeedCutoff"], json!(*fc));
            set_pref(&mut shell.settings, &["audioLab", "spatial", "crossfeedFeed"], json!(*fd));
            set_pref(&mut shell.settings, &["audioLab", "spatial", "crossfeedEnabled"], json!(true));
            *dirty = true;
        }
        let active = active_p == Some(me);
        let act_t = ui.active_t(me, active);
        let h = hover(ui, me);
        let bg = if active && !p_drop.active_drawn {
            accent()
        } else if active {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha((0.75 + 0.25 * h) * (1.0 - act_t))
        };
        preset_pills = preset_pills.child(
            row()
                .id(me)
                .px(12.0)
                .py(6.0)
                .radius(999.0)
                .bg(bg)
                .scale(bounce(ui, me, 1.0, 0.94))
                .child(text(*label, bold(12.0, text_color().lerp(accent_ink(), act_t)).lines(1))),
        );
    }

    let (fc_row, fc_changed) = slider_row(ui, id("sp-cf-fc"), "Cutoff", format!("{:.0} Hz", sp.crossfeed_cutoff_hz), sp.crossfeed_cutoff_hz, 300.0, 2000.0, 10.0);
    if let Some(v) = fc_changed {
        set_pref(&mut shell.settings, &["audioLab", "spatial", "crossfeedCutoff"], json!(v));
        *dirty = true;
    }
    let (fd_row, fd_changed) = slider_row(ui, id("sp-cf-fd"), "Feed", format!("{:.1} dB", sp.crossfeed_feed_db), sp.crossfeed_feed_db, 1.0, 15.0, 0.5);
    if let Some(v) = fd_changed {
        set_pref(&mut shell.settings, &["audioLab", "spatial", "crossfeedFeed"], json!(v));
        *dirty = true;
    }
    let (mix_row, mix_changed) = slider_row(ui, id("sp-cf-mix"), "Mix", format!("{}%", (sp.crossfeed_mix * 100.0).round() as i32), sp.crossfeed_mix, 0.0, 1.0, 0.05);
    if let Some(v) = mix_changed {
        set_pref(&mut shell.settings, &["audioLab", "spatial", "crossfeedMix"], json!(v));
        *dirty = true;
    }

    let (mono_row, flip_mono) = toggle_row(ui, id("sp-mono"), Some("volume"), "Mono fold-down", sp.mono);
    if flip_mono {
        set_pref(&mut shell.settings, &["audioLab", "spatial", "mono"], json!(!sp.mono));
        *dirty = true;
    }
    let bal_pct = (sp.balance * 100.0).round() as i32;
    let bal_label = if bal_pct < 0 {
        format!("L{}", -bal_pct)
    } else if bal_pct > 0 {
        format!("R{bal_pct}")
    } else {
        "Center".to_string()
    };
    let (bal_row, bal_changed) = slider_row(ui, id("sp-bal"), "Balance", bal_label, sp.balance, -1.0, 1.0, 0.05);
    if let Some(v) = bal_changed {
        set_pref(&mut shell.settings, &["audioLab", "spatial", "balance"], json!(v));
        *dirty = true;
    }
    let (w_row, w_changed) = slider_row(ui, id("sp-width"), "Stereo width", format!("{}%", (sp.width * 100.0).round() as i32), sp.width, 0.0, 2.0, 0.05);
    if let Some(v) = w_changed {
        set_pref(&mut shell.settings, &["audioLab", "spatial", "width"], json!(v));
        *dirty = true;
    }
    let mb_label = if sp.mono_bass_hz < 40.0 { "Off".to_string() } else { format!("{:.0} Hz", sp.mono_bass_hz) };
    let (mb_row, mb_changed) = slider_row(ui, id("sp-mb"), "Mono bass", mb_label, sp.mono_bass_hz, 0.0, 300.0, 10.0);
    if let Some(v) = mb_changed {
        set_pref(&mut shell.settings, &["audioLab", "spatial", "monoBassHz"], json!(if v < 40.0 { 0.0 } else { v }));
        *dirty = true;
    }
    let (swap_row, flip_swap) = toggle_row(ui, id("sp-swap"), Some("swap"), "Swap L / R", sp.swap_channels);
    if flip_swap {
        set_pref(&mut shell.settings, &["audioLab", "spatial", "swapChannels"], json!(!sp.swap_channels));
        *dirty = true;
    }
    let (inv_l_row, flip_inv_l) = toggle_row(ui, id("sp-inv-l"), None, "Invert left phase", sp.invert_left);
    if flip_inv_l {
        set_pref(&mut shell.settings, &["audioLab", "spatial", "invertLeft"], json!(!sp.invert_left));
        *dirty = true;
    }
    let (inv_r_row, flip_inv_r) = toggle_row(ui, id("sp-inv-r"), None, "Invert right phase", sp.invert_right);
    if flip_inv_r {
        set_pref(&mut shell.settings, &["audioLab", "spatial", "invertRight"], json!(!sp.invert_right));
        *dirty = true;
    }
    if ui.clicked(id("sp-reset")) {
        set_pref(&mut shell.settings, &["audioLab", "spatial"], json!({}));
        *dirty = true;
    }

    col()
        .w_full()
        .gap(10.0)
        .child(back_button(ui, id("alab-back"), "Audio Lab"))
        .child(page_title("Spatial & Utility"))
        .child(stage_frame(134.0, !sp.is_neutral(), spatial_picture(ui, id("sp-stage-pic"), sp, ctx)))
        .child(section_title("Headphone crossfeed"))
        .child(
            card_group()
                .child(cf_row)
                .child(preset_pills)
                .child(row_divider())
                .child(fc_row)
                .child(row_divider())
                .child(fd_row)
                .child(row_divider())
                .child(mix_row),
        )
        .child(section_title("Stereo & Utility"))
        .child(
            card_group()
                .child(mono_row)
                .child(row_divider())
                .child(bal_row)
                .child(row_divider())
                .child(w_row)
                .child(row_divider())
                .child(mb_row)
                .child(row_divider())
                .child(swap_row)
                .child(row_divider())
                .child(inv_l_row)
                .child(row_divider())
                .child(inv_r_row),
        )
        .child(row().margin(6.0, 0.0, 0.0, 0.0).child(action_pill(ui, id("sp-reset"), "Reset to default", false, false)))
}

fn render_audio_quality<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let opts = [("auto", "Auto"), ("high", "High"), ("low", "Low")];
    let active_id = opts.iter().position(|(val, _)| shell.settings.audio_quality == *val).map(|idx| id_at("aq-opt", idx));
    let aq_drop = droplet(ui, id("aq-opt-drop"), active_id, None, DropletStyle::pill(20.0));
    let mut group = card_group().child(aq_drop.layer);
    for (idx, (val, title)) in opts.iter().enumerate() {
        let me = id_at("aq-opt", idx);
        if ui.clicked(me) {
            shell.settings.audio_quality = (*val).to_string();
            shell.settings.high_quality_audio = *val != "low";
            *dirty = true;
        }
        let active = shell.settings.audio_quality == *val;
        let act_t = ui.active_t(me, active);
        let h = hover(ui, me);
        let bg = if active && !aq_drop.active_drawn {
            pill_active()
        } else if active {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha(0.55 * h * (1.0 - act_t))
        };
        if idx > 0 {
            group = group.child(row_divider());
        }
        group = group.child(
            row()
                .id(me)
                .w_full()
                .min_h(52.0)
                .px(16.0)
                .py(12.0)
                .gap(12.0)
                .radius(20.0)
                .bg(bg)
                .child(text(*title, bold(14.0, text_secondary().lerp(text_color(), act_t.max(h * 0.5)))).grow(1.0).min_w(0.0))
                .child(
                    div()
                        .size(18.0, 18.0)
                        .radius(9.0)
                        .stroke(2.0, text_tertiary().lerp(accent(), act_t))
                        .center()
                        .child_if(act_t > 0.01, || {
                            div()
                                .size(8.0 * (0.4 + 0.6 * act_t), 8.0 * (0.4 + 0.6 * act_t))
                                .radius(4.0)
                                .bg(accent().with_alpha(act_t))
                        }),
                ),
        );
    }

    let mod_mode = module_lossless_mode(&shell.settings).to_string();
    let mod_opts = [("off", "Off"), ("before", "Before play"), ("hotswap", "Hot-swap")];
    let mod_active = mod_opts.iter().position(|(v, _)| mod_mode == *v).map(|i| id_at("aq-mod", i));
    let mod_drop = droplet(ui, id("aq-mod-drop"), mod_active, None, DropletStyle::pill(999.0));
    let mut mod_chips = row().w_full().gap(8.0).wrap().child(mod_drop.layer);
    for (idx, (val, label)) in mod_opts.iter().enumerate() {
        let mid = id_at("aq-mod", idx);
        if ui.clicked(mid) && mod_mode != *val {
            set_pref(&mut shell.settings, &["audioLab", "moduleLosslessMode"], json!(*val));
            set_pref(&mut shell.settings, &["audioLab", "preferModuleLossless"], json!(*val == "before"));
            *dirty = true;
        }
        let active = mod_mode == *val;
        let act_t = ui.active_t(mid, active);
        let h = hover(ui, mid);
        let bg = if active && !mod_drop.active_drawn {
            pill_active()
        } else if active {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha(0.55 * h * (1.0 - act_t))
        };
        mod_chips = mod_chips.child(
            row()
                .id(mid)
                .px(13.0)
                .py(7.0)
                .radius(999.0)
                .bg(bg)
                .stroke(1.0, border_subtle().with_alpha(0.5 + 0.5 * act_t))
                .child(text(*label, bold(12.0, text_secondary().lerp(text_color(), act_t.max(h * 0.5))))),
        );
    }
    let mod_hint = match mod_mode.as_str() {
        "before" => "Waits for module lossless stream before starting playback.",
        "hotswap" => "Starts YouTube instantly, then aligns and crossfades to lossless mid-song.",
        _ => "Always stream from YouTube Music unless a module fallback is needed.",
    };
    let mod_card = col()
        .w_full()
        .px(16.0)
        .py(14.0)
        .gap(10.0)
        .child(
            row()
                .gap(8.0)
                .align_center()
                .child(icon("download", 15.0, text_secondary()))
                .child(text("Module lossless", bold(14.0, text_color()))),
        )
        .child(mod_chips)
        .child(text(mod_hint, font(11.5, text_tertiary()).line_height(1.35)));

    col()
        .w_full()
        .gap(12.0)
        .child(back_button(ui, id("alab-back"), "Audio Lab"))
        .child(page_title("Audio Quality"))
        .child(group)
        .child(card_group().child(mod_card))
}

// Unified glass popover manager for Custom FX Mixes and Custom EQ Presets (search, quick-save, rename, delete, 2-step delete all)
pub(super) fn draw_presets_modal(
    shell: &mut Shell,
    ui: &mut Ui,
    scene: &mut Scene,
    text_system: &mut TextSystem,
    w: f32,
    h: f32,
) -> bool {
    if shell.settings_ui.preset_modal.is_some() && (ui.clicked(id("pm-scrim")) || ui.clicked(id("pm-close"))) {
        shell.settings_ui.close_preset_modal();
    }

    let anim = animations_enabled(&shell.settings);
    let dur = if !anim {
        0.0
    } else if shell.settings_ui.preset_modal.is_some() {
        0.30
    } else {
        0.20
    };
    let open = ui.flag(id("alab-preset-modal"), shell.settings_ui.preset_modal.is_some(), dur);
    if open < 0.001 {
        return false;
    }
    let interactive = shell.settings_ui.preset_modal.is_some();
    if let Some(k) = shell.settings_ui.preset_modal {
        shell.settings_ui.preset_modal_last = k;
    }
    let kind = shell.settings_ui.preset_modal.unwrap_or(shell.settings_ui.preset_modal_last);

    let mut dirty = false;
    let full = Rect::new(0.0, 0.0, w, h);
    scene.fill(full, 0.0, Color::BLACK.with_alpha(0.56 * open));
    ui.render(scene, text_system, div().id(id("pm-scrim")).w_full().h_full(), full);

    let (title, glyph, new_placeholder) = match kind {
        PresetModalKind::Fx => ("Custom FX Mixes", "list", "Save current mix as..."),
        PresetModalKind::Eq => ("Custom EQ Presets", "graphicEq", "Save current EQ as..."),
    };

    let fx_list = if kind == PresetModalKind::Fx { saved_fx_presets(&shell.settings) } else { Vec::new() };
    let eq_list = if kind == PresetModalKind::Eq { saved_eq_presets(&shell.settings) } else { Vec::new() };
    let total_count = if kind == PresetModalKind::Fx { fx_list.len() } else { eq_list.len() };
    let q = shell.settings_ui.preset_search.trim().to_lowercase();

    struct RowItem {
        id: String,
        name: String,
        summary: String,
        active: bool,
    }
    let active_eq_id = pref_str(&shell.settings, &["audioLab", "eq", "presetId"], "flat").to_string();
    let items: Vec<RowItem> = match kind {
        PresetModalKind::Fx => fx_list
            .iter()
            .filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q))
            .map(|p| RowItem { id: p.id.clone(), name: p.name.clone(), summary: fx_preset_summary(p), active: false })
            .collect(),
        PresetModalKind::Eq => eq_list
            .iter()
            .filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q))
            .map(|p| RowItem {
                id: p.id.clone(),
                name: p.name.clone(),
                summary: format!("{} bands · {:+.1} dB", p.bands.len(), p.preamp_db),
                active: p.id == active_eq_id,
            })
            .collect(),
    };

    let (search_el, _, _) = text_field(
        ui,
        id("pm-search"),
        &mut shell.settings_ui.preset_search,
        TextFieldOpts {
            placeholder: "Search saved presets...",
            icon: Some("search"),
            clearable: true,
            height: 36.0,
            radius: 12.0,
            font_size: 13.0,
            border: true,
            bg: Some(surface()),
            ..TextFieldOpts::default()
        },
    );

    let name_buf = match kind {
        PresetModalKind::Fx => &mut shell.settings_ui.fx_name_input,
        PresetModalKind::Eq => &mut shell.settings_ui.eq_name_input,
    };
    let (new_el, _, new_sub) = text_field(
        ui,
        id("pm-new-name"),
        name_buf,
        TextFieldOpts {
            placeholder: new_placeholder,
            max_len: 48,
            height: 34.0,
            radius: 10.0,
            font_size: 12.5,
            border: true,
            bg: Some(surface()),
            ..TextFieldOpts::default()
        },
    );
    if interactive && (new_sub || ui.clicked(id("pm-new-save"))) {
        match kind {
            PresetModalKind::Fx => {
                let typed = shell.settings_ui.fx_name_input.trim().to_string();
                let name = if typed.is_empty() { format!("FX Mix {}", fx_list.len() + 1) } else { typed };
                save_fx_preset(&mut shell.settings, name.clone());
                shell.settings_ui.fx_name_input.clear();
                dirty = true;
                shell.toast(crate::i18n::tr(format!("Saved FX preset: {name}").into()).into_owned());
            }
            PresetModalKind::Eq => {
                let bands = eq_bands(&shell.settings);
                let preamp = pref_f32(&shell.settings, &["audioLab", "eq", "preamp"], 0.0);
                let typed = shell.settings_ui.eq_name_input.trim().to_string();
                let label = if typed.is_empty() {
                    format!("Custom {} ({} bands)", eq_list.len() + 1, bands.len())
                } else {
                    typed
                };
                let pid = next_custom_eq_id(&eq_list);
                save_eq_preset(
                    &mut shell.settings,
                    SavedEqPreset { id: pid.clone(), name: label.clone(), preamp_db: preamp, bands: bands.clone() },
                );
                set_eq_bands(&mut shell.settings, &bands, &pid, Some(&label));
                shell.settings_ui.eq_name_input.clear();
                dirty = true;
                shell.toast(crate::i18n::tr(format!("Saved preset: {label}").into()).into_owned());
            }
        }
    }

    let mut list_col = col().w_full().gap(6.0).pad(10.0, 16.0, 12.0, 16.0);
    if items.is_empty() {
        list_col = list_col.child(
            col()
                .w_full()
                .p(28.0)
                .gap(6.0)
                .radius(14.0)
                .bg(surface())
                .stroke(1.0, border_subtle())
                .align_center()
                .child(icon(glyph, 20.0, text_tertiary()))
                .child(text(
                    if total_count == 0 { "No custom presets saved yet." } else { "No presets match your search." },
                    font(13.0, text_secondary()),
                )),
        );
    } else {
        for (idx, item) in items.iter().enumerate() {
            let renaming = shell.settings_ui.preset_renaming_id.as_deref() == Some(item.id.as_str());
            if renaming {
                let (ren_field, _, ren_sub) = text_field(
                    ui,
                    id("pm-rename-field"),
                    &mut shell.settings_ui.preset_rename_input,
                    TextFieldOpts {
                        placeholder: "Preset name...",
                        max_len: 48,
                        height: 30.0,
                        radius: 8.0,
                        font_size: 12.5,
                        border: true,
                        bg: Some(surface_hover()),
                        ..TextFieldOpts::default()
                    },
                );
                if ui.clicked(id("pm-rename-no")) {
                    shell.settings_ui.preset_renaming_id = None;
                    shell.settings_ui.preset_rename_input.clear();
                } else if ren_sub || ui.clicked(id("pm-rename-ok")) {
                    let next_name = shell.settings_ui.preset_rename_input.clone();
                    let ok = match kind {
                        PresetModalKind::Fx => rename_fx_preset(&mut shell.settings, &item.id, next_name),
                        PresetModalKind::Eq => rename_eq_preset(&mut shell.settings, &item.id, next_name),
                    };
                    if ok {
                        dirty = true;
                        shell.toast("Renamed preset.".into());
                    }
                    shell.settings_ui.preset_renaming_id = None;
                    shell.settings_ui.preset_rename_input.clear();
                }
                let ok_h = hover(ui, id("pm-rename-ok"));
                let no_h = hover(ui, id("pm-rename-no"));
                list_col = list_col.child(
                    row()
                        .w_full()
                        .no_shrink()
                        .p(8.0)
                        .gap(6.0)
                        .radius(12.0)
                        .align_center()
                        .bg(surface())
                        .stroke(1.0, accent().with_alpha(0.35))
                        .child(div().grow(1.0).min_w(0.0).child(ren_field))
                        .child(
                            row()
                                .id(id("pm-rename-no"))
                                .size(28.0, 28.0)
                                .radius(8.0)
                                .center()
                                .no_shrink()
                                .bg(surface_hover().with_alpha(0.6 + 0.4 * no_h))
                                .child(icon("close", 12.0, text_secondary())),
                        )
                        .child(
                            row()
                                .id(id("pm-rename-ok"))
                                .size(28.0, 28.0)
                                .radius(8.0)
                                .center()
                                .no_shrink()
                                .bg(accent().with_alpha(0.90 + 0.10 * ok_h))
                                .child(icon("check", 12.0, accent_ink())),
                        ),
                );
                continue;
            }

            let apply_id = id_at("pm-apply", idx);
            let edit_id = id_at("pm-edit", idx);
            let del_id = id_at("pm-del", idx);
            if ui.clicked(del_id) {
                match kind {
                    PresetModalKind::Fx => delete_fx_preset(&mut shell.settings, &item.id),
                    PresetModalKind::Eq => {
                        delete_eq_preset(&mut shell.settings, &item.id);
                        if active_eq_id == item.id {
                            set_pref(&mut shell.settings, &["audioLab", "eq", "presetId"], json!("custom"));
                        }
                    }
                }
                dirty = true;
                continue;
            }
            if ui.clicked(edit_id) {
                shell.settings_ui.preset_renaming_id = Some(item.id.clone());
                shell.settings_ui.preset_rename_input = item.name.clone();
                shell.settings_ui.preset_clear_armed = false;
                continue;
            }
            if ui.clicked(apply_id) {
                match kind {
                    PresetModalKind::Fx => {
                        if let Some(p) = fx_list.iter().find(|p| p.id == item.id) {
                            apply_fx_preset(&mut shell.settings, p);
                            dirty = true;
                            shell.toast(crate::i18n::tr(format!("Applied FX: {}", p.name).into()).into_owned());
                            shell.settings_ui.close_preset_modal();
                        }
                    }
                    PresetModalKind::Eq => {
                        if let Some(p) = eq_list.iter().find(|p| p.id == item.id) {
                            set_eq_bands(&mut shell.settings, &p.bands, &p.id, Some(&p.name));
                            set_pref(&mut shell.settings, &["audioLab", "eq", "preamp"], json!(p.preamp_db));
                            set_pref(&mut shell.settings, &["audioLab", "eq", "enabled"], json!(true));
                            shell.settings_ui.eq_selected_band = None;
                            dirty = true;
                            shell.toast(crate::i18n::tr(format!("Applied EQ: {}", p.name).into()).into_owned());
                            shell.settings_ui.close_preset_modal();
                        }
                    }
                }
            }

            let ah = hover(ui, apply_id);
            let eh = hover(ui, edit_id);
            let dh = hover(ui, del_id);
            list_col = list_col.child(
                row()
                    .id(apply_id)
                    .w_full()
                    .no_shrink()
                    .px(12.0)
                    .py(10.0)
                    .gap(10.0)
                    .radius(12.0)
                    .align_center()
                    .bg(surface().lerp(surface_hover(), ah))
                    .stroke(1.0, if item.active { accent().with_alpha(0.45) } else { border_subtle() })
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(item.name.clone(), bold(13.0, if item.active { accent() } else { text_color() }).lines(1)))
                            .child(text(crate::i18n::tr(item.summary.clone().into()), font(11.0, text_secondary()).lines(1))),
                    )
                    .child(
                        row()
                            .id(edit_id)
                            .size(28.0, 28.0)
                            .radius(8.0)
                            .center()
                            .no_shrink()
                            .bg(surface_hover().with_alpha(0.25 + 0.65 * eh))
                            .child(icon("edit", 12.0, text_secondary().lerp(text_color(), eh))),
                    )
                    .child(
                        row()
                            .id(del_id)
                            .size(28.0, 28.0)
                            .radius(8.0)
                            .center()
                            .no_shrink()
                            .bg(surface_hover().with_alpha(0.25 + 0.65 * dh))
                            .child(icon("close", 12.0, text_secondary().lerp(Color::hex(0xff6b6b), dh))),
                    ),
            );
        }
    }

    let clear_id = id("pm-clear-all");
    let armed = shell.settings_ui.preset_clear_armed;
    if interactive && total_count > 0 && ui.clicked(clear_id) {
        if armed {
            match kind {
                PresetModalKind::Fx => clear_fx_presets(&mut shell.settings),
                PresetModalKind::Eq => {
                    clear_eq_presets(&mut shell.settings);
                    if eq_list.iter().any(|p| p.id == active_eq_id) {
                        set_pref(&mut shell.settings, &["audioLab", "eq", "presetId"], json!("custom"));
                    }
                }
            }
            shell.settings_ui.preset_clear_armed = false;
            dirty = true;
            shell.toast("Cleared all custom presets.".into());
        } else {
            shell.settings_ui.preset_clear_armed = true;
        }
    }

    let close_h = hover(ui, id("pm-close"));
    let save_h = hover(ui, id("pm-new-save"));
    let clear_h = hover(ui, clear_id);
    let danger = Color::hex(0xff6b6b);

    let panel_w = (w - 48.0).clamp(340.0, 560.0);
    let panel_h = (h - 80.0).clamp(380.0, 520.0);
    let modal = col()
        .id(id("pm-card"))
        .w(panel_w)
        .h(panel_h)
        .radius(panel_radius())
        .bg(panel())
        .stroke(1.0, border_glass())
        .shadow(24.0, 64.0, Color::BLACK.with_alpha(0.55 * open * open))
        .opacity(open)
        .scale(0.95 + 0.05 * open)
        .offset(0.0, 12.0 * (1.0 - open))
        .clip()
        .child(
            row()
                .w_full()
                .h(58.0)
                .no_shrink()
                .px(18.0)
                .gap(10.0)
                .align_center()
                .justify_between()
                .child(
                    row()
                        .gap(10.0)
                        .align_center()
                        .child(
                            row()
                                .size(30.0, 30.0)
                                .radius(10.0)
                                .center()
                                .bg(surface_hover())
                                .stroke(1.0, border_subtle())
                                .child(icon(glyph, 14.0, text_color())),
                        )
                        .child(text(title, bold(16.0, text_color())))
                        .child(
                            row()
                                .px(8.0)
                                .py(2.0)
                                .radius(999.0)
                                .bg(pill_active())
                                .child(text_raw(format!("{total_count}"), bold(11.0, text_secondary()).tabular())),
                        ),
                )
                .child(
                    row()
                        .id(id("pm-close"))
                        .size(30.0, 30.0)
                        .radius(15.0)
                        .center()
                        .bg(surface().lerp(surface_hover(), close_h))
                        .stroke(1.0, border_subtle())
                        .scale(bounce(ui, id("pm-close"), 1.0, 0.92))
                        .child(icon("close", 13.0, text_color())),
                ),
        )
        .child(
            col()
                .w_full()
                .no_shrink()
                .px(16.0)
                .pad(0.0, 16.0, 12.0, 16.0)
                .gap(8.0)
                .child(search_el)
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .align_center()
                        .child(div().grow(1.0).min_w(0.0).child(new_el))
                        .child(
                            row()
                                .id(id("pm-new-save"))
                                .h(34.0)
                                .px(14.0)
                                .radius(10.0)
                                .center()
                                .no_shrink()
                                .bg(accent().with_alpha(0.90 + 0.10 * save_h))
                                .scale(bounce(ui, id("pm-new-save"), 1.02, 0.95))
                                .child(text("Save", bold(12.0, accent_ink()))),
                        ),
                ),
        )
        .child(div().w_full().h(1.0).no_shrink().bg(border_subtle()))
        .child(div().grow(1.0).h(0.0).min_h(0.0).w_full().scroll_y(id("pm-scroll")).child(list_col))
        .child(div().w_full().h(1.0).no_shrink().bg(border_subtle()))
        .child(
            row()
                .w_full()
                .h(52.0)
                .no_shrink()
                .px(16.0)
                .align_center()
                .justify_between()
                .child(text(crate::i18n::tr(format!("{total_count} saved").into()), font(12.0, text_secondary())))
                .child_if(total_count > 0, || {
                    let arm_t = ui.active_t(sub(clear_id, 1), armed);
                    row()
                        .id(clear_id)
                        .h(30.0)
                        .px(12.0)
                        .radius(15.0)
                        .center()
                        .bg(surface().lerp(surface_hover(), clear_h).lerp(danger.with_alpha(0.22 + 0.08 * clear_h), arm_t))
                        .stroke(1.0, border_subtle().lerp(danger.with_alpha(0.55), arm_t))
                        .scale(bounce(ui, clear_id, 1.02, 0.95))
                        .child(text(
                            if armed { "Confirm delete all" } else { "Delete all" },
                            bold(11.5, text_secondary().lerp(danger, arm_t.max(clear_h))),
                        ))
                }),
        );

    ui.render(scene, text_system, row().w_full().h_full().center().child(modal), full);
    dirty
}
