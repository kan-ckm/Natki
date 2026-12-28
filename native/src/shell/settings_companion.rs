// Settings -> Companion: optional 3D VRM avatar, pose/FPS controls, custom LLM profiles, and persona.

use super::settings::{action_pill, card_group, page_title, row_divider, section_title, slider_row, toggle_row};
use super::Shell;
use crate::theme::{
    accent, accent_ink, bold, border_subtle, font, pill_active, surface_hover, text_color,
    text_secondary, text_tertiary,
};
use crate::ui::{col, droplet, id, id_at, row, text, text_raw, DropletStyle, El, Ui};
use crate::widgets::{text_field, TextFieldOpts};
use natki_core::companion::{
    Chattiness, CompanionPersona, LlmPreset, LlmProfile, PetPose,
};

pub(super) fn render<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    let mut dirty = false;
    let mut root = col().w_full().gap(4.0).child(page_title("Companion"));

    // --- General ---
    let (en_row, en_flip) = toggle_row(
        ui,
        id("comp-enable"),
        Some("artist"),
        "Enable in-app companion",
        shell.companion.config.enabled,
    );
    if en_flip {
        shell.companion.config.enabled = !shell.companion.config.enabled;
        if !shell.companion.config.enabled {
            shell.companion.chat_open = false;
        }
        dirty = true;
    }

    let open_chat_id = id("comp-open-chat");
    let test_react_id = id("comp-test-react");
    if ui.clicked(open_chat_id) && shell.companion.config.enabled {
        shell.companion.chat_open = true;
        shell.settings_ui.open = false;
    }
    if ui.clicked(test_react_id) && shell.companion.config.enabled {
        let lang = super::settings_prefs::language(&shell.settings).to_string();
        shell.companion.fire_event(
            &shell.backend,
            natki_core::companion::TriggerEvent::ManualTest,
            &lang,
            true,
            ui.time(),
        );
        shell.settings_ui.open = false;
    }

    let general_card = card_group()
        .child(en_row)
        .child(row_divider())
        .child(
            row()
                .w_full()
                .px(14.0)
                .py(10.0)
                .gap(10.0)
                .align_center()
                .child(
                    text(
                        "Off by default. When disabled, 3D meshes and textures are unloaded (0% GPU/RAM).",
                        font(12.0, text_tertiary()).lines(2),
                    )
                    .grow(1.0)
                    .min_w(0.0),
                )
                .child(action_pill(ui, test_react_id, "Test reaction", false, false))
                .child(action_pill(ui, open_chat_id, "Open chat", false, true)),
        );
    root = root.child(general_card);

    // --- 3D Character (.vrm) ---
    let pick_vrm_id = id("comp-pick-vrm");
    let clear_vrm_id = id("comp-clear-vrm");
    if ui.clicked(pick_vrm_id) {
        shell.companion.reset_vrm_error();
        shell.backend.companion_pick_vrm();
    }
    let mut want_clear_vrm = false;
    if ui.clicked(clear_vrm_id) {
        want_clear_vrm = true;
    }
    if want_clear_vrm {
        shell.companion.config.model_path = None;
        shell.companion.vrm_model_name = None;
        shell.companion.vrm_version_label = None;
        shell.companion.vrm_error = None;
        dirty = true;
    }

    let model_label = if shell.companion.vrm_loading_path.is_some() {
        "Loading model...".to_string()
    } else if let Some(name) = &shell.companion.vrm_model_name {
        match shell.companion.vrm_version_label {
            Some(ver) => format!("{name} · {ver}"),
            None => name.clone(),
        }
    } else if let Some(err) = &shell.companion.vrm_error {
        err.clone()
    } else {
        "Built-in minimalist mascot".to_string()
    };

    let (ar_row, ar_flip) = toggle_row(
        ui,
        id("comp-audio-reactive"),
        Some("graphicEq"),
        "Audio-reactive movement",
        shell.companion.config.audio_reactive,
    );
    if ar_flip {
        shell.companion.config.audio_reactive = !shell.companion.config.audio_reactive;
        dirty = true;
    }

    let (scale_row, scale_chg) = slider_row(
        ui,
        id("comp-scale"),
        "Character size",
        format!("{:.0}%", shell.companion.config.pet_scale * 100.0),
        shell.companion.config.pet_scale,
        0.6,
        1.8,
        0.05,
    );
    if let Some(v) = scale_chg {
        shell.companion.config.pet_scale = v;
        dirty = true;
    }

    // Pose droplet
    let pose_group_id = id("comp-pose-grp");
    let active_pose_id = Some(id_at("comp-pose", shell.companion.config.pose as usize));
    let pose_drop = droplet(ui, pose_group_id, active_pose_id, None, DropletStyle::accent(10.0));
    let mut pose_row = row().id(pose_group_id).w_full().gap(4.0).child(pose_drop.layer);
    for (i, pose) in PetPose::ALL.iter().enumerate() {
        let pid = id_at("comp-pose", i);
        let active = shell.companion.config.pose == *pose;
        if ui.clicked(pid) {
            shell.companion.config.pose = *pose;
            dirty = true;
        }
        pose_row = pose_row.child(
            row()
                .id(pid)
                .grow(1.0)
                .h(34.0)
                .radius(10.0)
                .center()
                .bg(if active && !pose_drop.active_drawn {
                    accent()
                } else {
                    crate::gfx::Color::TRANSPARENT
                })
                .child(text(pose.label(), bold(12.5, if active { accent_ink() } else { text_secondary() }))),
        );
    }

    // FPS cap droplet
    const FPS_OPTS: [u32; 3] = [15, 30, 60];
    let fps_group_id = id("comp-fps-grp");
    let fps_idx = FPS_OPTS.iter().position(|&f| f == shell.companion.config.fps_cap).unwrap_or(1);
    let fps_drop = droplet(ui, fps_group_id, Some(id_at("comp-fps", fps_idx)), None, DropletStyle::accent(10.0));
    let mut fps_row = row().id(fps_group_id).gap(4.0).child(fps_drop.layer);
    for (i, &fps) in FPS_OPTS.iter().enumerate() {
        let fid = id_at("comp-fps", i);
        let active = shell.companion.config.fps_cap == fps;
        if ui.clicked(fid) {
            shell.companion.config.fps_cap = fps;
            dirty = true;
        }
        fps_row = fps_row.child(
            row()
                .id(fid)
                .w(68.0)
                .h(32.0)
                .radius(10.0)
                .center()
                .bg(if active && !fps_drop.active_drawn {
                    accent()
                } else {
                    crate::gfx::Color::TRANSPARENT
                })
                .child(text_raw(format!("{fps} fps"), bold(12.0, if active { accent_ink() } else { text_secondary() }))),
        );
    }

    let char_card = card_group()
        .child(
            row()
                .w_full()
                .px(14.0)
                .py(10.0)
                .gap(10.0)
                .align_center()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text("Character model", bold(14.0, text_color())))
                        .child(text_raw(model_label, font(12.0, text_tertiary()).lines(1))),
                )
                .child(action_pill(ui, clear_vrm_id, "Use 2D", false, false))
                .child(action_pill(ui, pick_vrm_id, "Choose VRM", false, false)),
        )
        .child(row_divider())
        .child(col().w_full().px(14.0).py(10.0).gap(8.0).child(text("Pose", bold(13.0, text_color()))).child(pose_row))
        .child(row_divider())
        .child(ar_row)
        .child(row_divider())
        .child(col().w_full().px(14.0).py(6.0).child(scale_row))
        .child(row_divider())
        .child(
            row()
                .w_full()
                .px(14.0)
                .py(10.0)
                .align_center()
                .justify_between()
                .child(text("Frame rate cap", bold(13.5, text_color())))
                .child(fps_row),
        );
    root = root.child(section_title("3D character")).child(char_card);

    // --- Custom LLM Model Profiles ---
    let add_prof_id = id("comp-prof-add");
    if ui.clicked(add_prof_id) {
        let next_num = shell.companion.config.profiles.len() + 1;
        let new_id = format!("llm-{next_num}-{}", (ui.time() * 100.0) as u32);
        let prof = LlmProfile::from_preset(new_id.clone(), LlmPreset::Ollama);
        shell.companion.config.profiles.push(prof);
        shell.companion.selected_profile_idx = shell.companion.config.profiles.len() - 1;
        if shell.companion.config.chat_profile_id.is_none() {
            shell.companion.config.chat_profile_id = Some(new_id);
        }
        shell.companion.fetched_models.clear();
        shell.companion.llm_test_status = None;
        dirty = true;
    }

    let mut llm_card = card_group();
    let prof_count = shell.companion.config.profiles.len();
    if prof_count > 0 {
        if shell.companion.selected_profile_idx >= prof_count {
            shell.companion.selected_profile_idx = prof_count - 1;
        }
        let prof_grp = id("comp-prof-grp");
        let prof_drop = droplet(
            ui,
            prof_grp,
            Some(id_at("comp-prof-tab", shell.companion.selected_profile_idx)),
            None,
            DropletStyle::pill(10.0),
        );
        let mut tabs = row().id(prof_grp).gap(4.0).grow(1.0).min_w(0.0).child(prof_drop.layer);
        for (i, p) in shell.companion.config.profiles.iter().enumerate() {
            let tid = id_at("comp-prof-tab", i);
            let active = i == shell.companion.selected_profile_idx;
            if ui.clicked(tid) {
                shell.companion.selected_profile_idx = i;
                shell.companion.config.chat_profile_id = Some(p.id.clone());
                shell.companion.llm_test_status = None;
                shell.companion.models_error = None;
                dirty = true;
            }
            tabs = tabs.child(
                row()
                    .id(tid)
                    .h(32.0)
                    .px(12.0)
                    .radius(10.0)
                    .center()
                    .bg(if active && !prof_drop.active_drawn {
                        pill_active()
                    } else {
                        crate::gfx::Color::TRANSPARENT
                    })
                    .child(text_raw(p.name.clone(), bold(12.0, if active { text_color() } else { text_secondary() }).lines(1))),
            );
        }
        llm_card = llm_card.child(
            row()
                .w_full()
                .px(14.0)
                .py(8.0)
                .gap(8.0)
                .align_center()
                .child(tabs)
                .child(action_pill(ui, add_prof_id, "Add model", false, false)),
        );

        let idx = shell.companion.selected_profile_idx;
        let del_id = id("comp-prof-del");
        let fetch_id = id("comp-prof-fetch");
        let test_id = id("comp-prof-test");

        let mut want_del = false;
        if ui.clicked(del_id) {
            want_del = true;
        }
        if want_del {
            let removed = shell.companion.config.profiles.remove(idx);
            if shell.companion.config.chat_profile_id.as_deref() == Some(removed.id.as_str()) {
                shell.companion.config.chat_profile_id =
                    shell.companion.config.profiles.first().map(|p| p.id.clone());
            }
            shell.companion.selected_profile_idx = 0;
            shell.companion.fetched_models.clear();
            dirty = true;
        } else {
            // Preset picker row
            let preset_grp = id("comp-preset-grp");
            let cur_preset = shell.companion.config.profiles[idx].preset;
            let active_preset_idx = LlmPreset::ALL.iter().position(|&pr| pr == cur_preset).unwrap_or(0);
            let p_drop = droplet(ui, preset_grp, Some(id_at("comp-preset", active_preset_idx)), None, DropletStyle::subtle(8.0));
            let mut preset_row = row().id(preset_grp).w_full().gap(4.0).child(p_drop.layer);
            for (pi, &preset) in LlmPreset::ALL.iter().enumerate() {
                if pi >= 6 {
                    // keep first row crisp; users can still edit Base URL freely for any provider
                    break;
                }
                let pid = id_at("comp-preset", pi);
                let active = preset == cur_preset;
                if ui.clicked(pid) {
                    let p = &mut shell.companion.config.profiles[idx];
                    p.preset = preset;
                    p.name = preset.label().to_string();
                    p.base_url = preset.default_base_url().to_string();
                    p.model = preset.default_model().to_string();
                    shell.companion.llm_test_status = None;
                    dirty = true;
                }
                preset_row = preset_row.child(
                    row()
                        .id(pid)
                        .grow(1.0)
                        .h(30.0)
                        .radius(8.0)
                        .center()
                        .bg(if active && !p_drop.active_drawn {
                            pill_active()
                        } else {
                            crate::gfx::Color::TRANSPARENT
                        })
                        .child(text(preset.label(), bold(11.5, if active { text_color() } else { text_secondary() }).lines(1))),
                );
            }

            let p = &mut shell.companion.config.profiles[idx];
            let (name_el, name_ed, _) = text_field(
                ui,
                id("comp-prof-name"),
                &mut p.name,
                TextFieldOpts { placeholder: "Profile name", max_len: 40, height: 34.0, radius: 10.0, ..Default::default() },
            );
            let (url_el, url_ed, _) = text_field(
                ui,
                id("comp-prof-url"),
                &mut p.base_url,
                TextFieldOpts { placeholder: "http://127.0.0.1:11434/v1", max_len: 200, height: 34.0, radius: 10.0, ..Default::default() },
            );
            let (key_el, key_ed, _) = text_field(
                ui,
                id("comp-prof-key"),
                &mut p.api_key,
                TextFieldOpts { placeholder: "API key (stored locally)", max_len: 200, height: 34.0, radius: 10.0, masked: true, ..Default::default() },
            );
            let (model_el, model_ed, _) = text_field(
                ui,
                id("comp-prof-model"),
                &mut p.model,
                TextFieldOpts { placeholder: "Model name", max_len: 120, height: 34.0, radius: 10.0, ..Default::default() },
            );
            if name_ed || url_ed || key_ed || model_ed {
                dirty = true;
            }

            let cloned_prof = p.clone();
            if ui.clicked(fetch_id) && !shell.companion.models_fetching {
                shell.companion.models_fetching = true;
                shell.companion.models_error = None;
                shell.backend.companion_fetch_models(cloned_prof.clone());
            }
            if ui.clicked(test_id) && !shell.companion.llm_testing {
                shell.companion.llm_testing = true;
                shell.companion.llm_test_status = None;
                shell.backend.companion_test_llm(cloned_prof);
            }

            let status_text = if shell.companion.llm_testing {
                Some(("Testing connection...".to_string(), text_tertiary()))
            } else if let Some(res) = &shell.companion.llm_test_status {
                match res {
                    Ok(msg) => Some((format!("Connected: {msg}"), accent())),
                    Err(err) => Some((err.clone(), crate::gfx::Color::hex(0xff8a80))),
                }
            } else {
                shell.companion.models_error.as_ref().map(|e| (e.clone(), crate::gfx::Color::hex(0xff8a80)))
            };

            let mut body = col()
                .w_full()
                .px(14.0)
                .py(10.0)
                .gap(8.0)
                .child(preset_row)
                .child(name_el)
                .child(url_el)
                .child(key_el)
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .align_center()
                        .child(model_el.grow(1.0).min_w(0.0))
                        .child(action_pill(ui, fetch_id, "Fetch models", false, false))
                        .child(action_pill(ui, test_id, "Test", false, false))
                        .child(action_pill(ui, del_id, "Delete", true, false)),
                );

            if !shell.companion.fetched_models.is_empty() {
                let mut picked_model = None;
                let mut chips = row().w_full().gap(6.0);
                for (mi, mname) in shell.companion.fetched_models.iter().take(6).enumerate() {
                    let mid = id_at("comp-fetched-m", mi);
                    if ui.clicked(mid) {
                        picked_model = Some(mname.clone());
                    }
                    chips = chips.child(
                        row()
                            .id(mid)
                            .px(9.0)
                            .py(4.0)
                            .radius(8.0)
                            .bg(surface_hover())
                            .stroke(1.0, border_subtle())
                            .child(text_raw(mname.clone(), font(11.0, text_secondary()).lines(1))),
                    );
                }
                if let Some(m) = picked_model {
                    if let Some(p_mut) = shell.companion.config.profiles.get_mut(idx) {
                        p_mut.model = m;
                        dirty = true;
                    }
                }
                body = body.child(chips);
            }
            if let Some((msg, color)) = status_text {
                body = body.child(text_raw(msg, font(11.5, color).lines(2)));
            }
            llm_card = llm_card.child(row_divider()).child(body);
        }
    } else {
        llm_card = llm_card.child(
            row()
                .w_full()
                .px(14.0)
                .py(12.0)
                .gap(12.0)
                .align_center()
                .child(
                    text(
                        "No model configured. Offline reactions work without an API key; add any OpenAI-compatible endpoint for chat.",
                        font(12.5, text_secondary()).lines(2),
                    )
                    .grow(1.0)
                    .min_w(0.0),
                )
                .child(action_pill(ui, add_prof_id, "Add model", false, true)),
        );
    }
    root = root.child(section_title("AI model profiles")).child(llm_card);

    // --- Persona & Chattiness ---
    let persona_grp = id("comp-persona-grp");
    let persona_drop = droplet(
        ui,
        persona_grp,
        Some(id_at("comp-persona", shell.companion.config.persona as usize)),
        None,
        DropletStyle::accent(10.0),
    );
    let mut persona_row = row().id(persona_grp).w_full().gap(4.0).child(persona_drop.layer);
    for (i, &p) in CompanionPersona::ALL.iter().enumerate() {
        let pid = id_at("comp-persona", i);
        let active = shell.companion.config.persona == p;
        if ui.clicked(pid) {
            shell.companion.config.persona = p;
            dirty = true;
        }
        persona_row = persona_row.child(
            row()
                .id(pid)
                .grow(1.0)
                .h(34.0)
                .radius(10.0)
                .center()
                .bg(if active && !persona_drop.active_drawn {
                    accent()
                } else {
                    crate::gfx::Color::TRANSPARENT
                })
                .child(text(p.label(), bold(12.5, if active { accent_ink() } else { text_secondary() }))),
        );
    }

    let chat_grp = id("comp-chattiness-grp");
    let chat_drop = droplet(
        ui,
        chat_grp,
        Some(id_at("comp-chat-lvl", shell.companion.config.chattiness as usize)),
        None,
        DropletStyle::accent(10.0),
    );
    let mut chat_row = row().id(chat_grp).w_full().gap(4.0).child(chat_drop.layer);
    for (i, &c) in Chattiness::ALL.iter().enumerate() {
        let cid = id_at("comp-chat-lvl", i);
        let active = shell.companion.config.chattiness == c;
        if ui.clicked(cid) {
            shell.companion.config.chattiness = c;
            dirty = true;
        }
        chat_row = chat_row.child(
            row()
                .id(cid)
                .grow(1.0)
                .h(34.0)
                .radius(10.0)
                .center()
                .bg(if active && !chat_drop.active_drawn {
                    accent()
                } else {
                    crate::gfx::Color::TRANSPARENT
                })
                .child(text(c.label(), bold(12.5, if active { accent_ink() } else { text_secondary() }))),
        );
    }

    let mut persona_card = card_group()
        .child(col().w_full().px(14.0).py(10.0).gap(8.0).child(text("Personality", bold(13.0, text_color()))).child(persona_row));
    if shell.companion.config.persona == CompanionPersona::Custom {
        let (prompt_el, prompt_ed, _) = text_field(
            ui,
            id("comp-custom-prompt"),
            &mut shell.companion.config.custom_prompt,
            TextFieldOpts { placeholder: "Custom system prompt", max_len: 500, height: 36.0, radius: 10.0, ..Default::default() },
        );
        if prompt_ed {
            dirty = true;
        }
        persona_card = persona_card.child(col().w_full().pad(0.0, 14.0, 8.0, 14.0).child(prompt_el));
    }
    let (mute_row, mute_flip) = toggle_row(
        ui,
        id("comp-mute"),
        Some("volume"),
        "Mute proactive speech",
        shell.companion.config.muted,
    );
    if mute_flip {
        shell.companion.config.muted = !shell.companion.config.muted;
        dirty = true;
    }
    persona_card = persona_card
        .child(row_divider())
        .child(col().w_full().px(14.0).py(10.0).gap(8.0).child(text("Proactivity", bold(13.0, text_color()))).child(chat_row))
        .child(row_divider())
        .child(mute_row);
    root = root.child(section_title("Behavior")).child(persona_card);

    if dirty {
        shell.companion.save_config(&mut shell.settings, &shell.backend);
    }
    root
}
