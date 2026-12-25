// the modules page in settings, add one by its link, switch it on or off, set its options or remove it, and looks stay on the phone

use super::settings::{action_pill, card_group, page_title, row_divider, section_title};
use super::Shell;
use crate::gfx::Color;
use crate::theme::{accent, accent_ink, bold, border_subtle, font, pill_active, surface_hover, text_color, text_secondary, text_tertiary};
use crate::ui::{col, div, droplet, icon, id, id_at, id_pair, row, text, DropletStyle, El, Ui};
use crate::widgets::{hover, text_field, toggle_switch, TextFieldOpts};
use natki_core::modules::Module;

#[derive(Default)]
pub(crate) struct ModulesUi {
    pub list: Vec<Module>,
    pub asked: bool,
    pub loaded: bool,
    link: String,
    pub adding: bool,
    // the module whose page is open in the list, and the text fields' values while they're typed
    open: Option<String>,
    drafts: std::collections::HashMap<(String, String), String>,
}

pub(super) fn render<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    if !shell.modules.asked {
        shell.modules.asked = true;
        shell.backend.modules();
    }
    let add = id("mod-add");
    let zip_btn = id("mod-zip");
    let (field, _, submitted) = text_field(ui, id("mod-link"), &mut shell.modules.link, TextFieldOpts { placeholder: "Paste a module URL or .zip link", max_len: 300, icon: Some("link"), ..TextFieldOpts::default() });
    let ready = !shell.modules.link.trim().is_empty() && !shell.modules.adding;
    if (ui.clicked(add) || submitted) && ready {
        shell.modules.adding = true;
        shell.backend.module_add(shell.modules.link.trim().to_string());
        shell.modules.link.clear();
    }
    if ui.clicked(zip_btn) && !shell.modules.adding {
        shell.modules.adding = true;
        shell.backend.module_pick_file();
    }
    let label = if shell.modules.adding { "Adding..." } else { "Add" };
    let adder = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(10.0).child(
        row()
            .gap(10.0)
            .child(div().grow(1.0).min_w(0.0).child(field))
            .child(action_pill(ui, add, label, false, ready))
            .child(action_pill(ui, zip_btn, "Import .zip", false, false)),
    );

    let mut page = col().w_full().child(page_title("Modules")).child(adder);
    let modules = shell.modules.list.clone();
    if modules.is_empty() {
        return page.child(text("beta unstable", font(12.5, text_tertiary()).line_height(1.4)).margin(12.0, 0.0, 0.0, 8.0));
    }
    page = page.child(section_title("Added"));
    let mut group = card_group();
    for (i, m) in modules.iter().enumerate() {
        if i > 0 {
            group = group.child(row_divider());
        }
        group = group.child(module_row(shell, ui, m, i));
    }
    page.child(group)
}

fn module_row<'a>(shell: &mut Shell, ui: &mut Ui, m: &Module, i: usize) -> El<'a> {
    let me = id_at("mod-row", i);
    let toggle = id_at("mod-on", i);
    if ui.clicked(toggle) {
        let mut next = m.clone();
        next.enabled = !next.enabled;
        shell.backend.module_save(next);
    } else if ui.clicked(me) {
        shell.modules.open = if shell.modules.open.as_deref() == Some(m.id.as_str()) { None } else { Some(m.id.clone()) };
    }
    let lit = hover(ui, me);
    let letter: String = m.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
    let badge = row()
        .size(40.0, 40.0)
        .radius(12.0)
        .center()
        .no_shrink()
        .bg(pill_active().lerp(accent(), 0.14))
        .stroke(1.0, border_subtle())
        .child(text(letter, bold(17.0, accent())));
    let mut chips = row().gap(6.0).wrap();
    for (on, label, active) in [
        (m.plays_songs(), "Songs", true),
        (m.has_lyrics(), "Lyrics", true),
        (m.resources.iter().any(|r| r == "metadata"), "Song info (not active on desktop)", false),
        (m.has_shader(), "Shader (not active on desktop)", false),
    ] {
        if on {
            chips = chips.child(
                row()
                    .px(8.0)
                    .py(2.0)
                    .radius(999.0)
                    .bg(Color::WHITE.with_alpha(if active { 0.1 } else { 0.05 }))
                    .child(text(label, bold(11.0, if active { text_secondary() } else { text_tertiary() }))),
            );
        }
    }
    let head = row()
        .id(me)
        .w_full()
        .px(14.0)
        .py(12.0)
        .gap(14.0)
        .radius(20.0)
        .align_center()
        .bg(Color::WHITE.with_alpha(0.04 * lit))
        .child(badge)
        .child(col().grow(1.0).min_w(0.0).gap(5.0).child(row().gap(8.0).align_center().child(text(m.name.clone(), bold(14.5, text_color()).lines(1))).child(text(format!("v{}", m.version), font(12.0, text_tertiary())))).child(chips))
        .child(div().id(toggle).child(toggle_switch(ui, toggle, m.enabled)));
    let open = shell.modules.open.as_deref() == Some(m.id.as_str());
    if !open {
        return head;
    }
    let remove = id_at("mod-remove", i);
    if ui.clicked(remove) {
        shell.backend.module_remove(m.id.clone());
        shell.modules.open = None;
    }
    let mut details = col().w_full().gap(10.0).pad(0.0, 16.0, 14.0, 68.0);
    if !m.description.is_empty() {
        details = details.child(text(m.description.clone(), font(13.0, text_secondary()).line_height(1.4)));
    }
    let who = m.author.clone().map(|a| format!("By {a} · {}", m.base)).unwrap_or_else(|| m.base.clone());
    details = details.child(text(who, font(12.0, text_tertiary()).lines(1)));
    for (k, setting) in m.settings.iter().enumerate() {
        details = details.child(setting_row(shell, ui, m, setting, i, k));
    }
    details = details.child(row().child(action_pill(ui, remove, "Remove", true, false)));
    col().w_full().child(head).child(details)
}

// one of a module's options, a row of choices, a switch or a line to type in
fn setting_row<'a>(shell: &mut Shell, ui: &mut Ui, m: &Module, s: &natki_core::modules::Setting, i: usize, k: usize) -> El<'a> {
    let value = m.values.get(&s.key).cloned().unwrap_or_else(|| s.default.clone());
    let save = |shell: &mut Shell, v: String| {
        let mut next = m.clone();
        next.values.insert(s.key.clone(), v);
        shell.backend.module_save(next);
    };
    let title = text(s.label.clone(), bold(13.0, text_color()));
    match s.kind.as_str() {
        "select" => {
            let active_opt_id = s.options.iter().position(|opt| *opt == value).map(|o| id_pair("mod-opt", i * 64 + k, o));
            let opt_drop = droplet(ui, id_pair("mod-opt-drop", i, k), active_opt_id, None, DropletStyle::accent(999.0));
            let mut chips = row().gap(6.0).wrap().child(opt_drop.layer);
            for (o, option) in s.options.iter().enumerate() {
                let me = id_pair("mod-opt", i * 64 + k, o);
                if ui.clicked(me) && *option != value {
                    save(shell, option.clone());
                }
                let on = *option == value;
                let act_t = ui.active_t(me, on);
                let lit = hover(ui, me);
                let bg = if on && !opt_drop.active_drawn {
                    accent()
                } else if on {
                    Color::TRANSPARENT
                } else {
                    surface_hover().with_alpha((0.75 + 0.25 * lit) * (1.0 - act_t))
                };
                chips = chips.child(
                    row()
                        .id(me)
                        .px(12.0)
                        .py(6.0)
                        .radius(999.0)
                        .bg(bg)
                        .child(text(option.clone(), bold(12.0, text_color().lerp(accent_ink(), act_t)))),
                );
            }
            col().gap(6.0).child(title).child(chips)
        }
        "toggle" => {
            let me = id_pair("mod-flag", i, k);
            let on = value == "true";
            if ui.clicked(me) {
                save(shell, (!on).to_string());
            }
            row().id(me).w_full().align_center().justify_between().child(title).child(toggle_switch(ui, me, on))
        }
        _ => {
            let key = (m.id.clone(), s.key.clone());
            let draft = shell.modules.drafts.entry(key.clone()).or_insert_with(|| value.clone());
            let (field, _, submitted) = text_field(ui, id_pair("mod-text", i, k), draft, TextFieldOpts { placeholder: "", max_len: 200, ..TextFieldOpts::default() });
            if submitted {
                let v = draft.clone();
                save(shell, v);
            }
            col().gap(6.0).child(title).child(field).child(row().gap(4.0).child(icon("check", 11.0, text_tertiary())).child(text("Press return to save", font(11.5, text_tertiary()))))
        }
    }
}
