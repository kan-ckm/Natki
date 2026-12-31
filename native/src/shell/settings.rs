// the settings modal, a rounded card over a dim scrim with a category sidebar and live search on the left and card groups on the right, and on a phone a full screen page under the tabs

use super::devices;
use super::settings_integrations::{self, IntegrationsUi};
use super::settings_prefs::{
    animated_covers_enabled, animations_enabled, autoplay_enabled, background_restriction_enabled, blur_enabled, blur_quality,
    canvas_background_enabled, canvas_high_quality, element_blur_enabled, high_bloom_enabled, high_quality_stream, pref_bool, pref_f32, pref_str,
    replay_gain_mode, romanize_enabled, search_matches, set_pref, square_player, yt_video_enabled, Category, ISLAND_ROWS,
    network_ip_version, network_potoken_url, network_proxy_enabled, network_proxy_host_port, network_proxy_pass, network_proxy_scheme, network_proxy_user,
};
use super::transition_picture;
use super::Shell;
use crate::backend::format_bytes;
use crate::gfx::{BlurQuality, Color, Fill, ImageId, Rect, Scene, TextSystem};
use crate::theme::{
    accent, accent_ink, bg, bold, border_glass, border_subtle, display, font, mono, panel, panel_radius, pill_active, surface, surface_hover,
    text_color, text_secondary, text_tertiary,
};
use crate::ui::{col, div, droplet, icon, id, id_at, paint, row, text, text_raw, DropletStyle, El, Id, Painter, Ui};
use crate::widgets::{bounce, filter_capsule, hover, slider, text_field, toggle_switch, TextFieldOpts};
use natki_core::autoeq::AutoEqModel;
use natki_core::library::AppSettings;
use natki_core::youtube::session::{ProxyConfig, ProxyScheme};
use serde_json::json;

const DANGER: Color = Color::hex(0xff8a80);
pub(super) const GREEN: Color = Color::hex(0x4ade80);

// desaturated accents for subtle top-right bento geometric motifs
pub(super) const MOTIF_SLATE: Color = Color::hex(0x6e84a3);
pub(super) const MOTIF_SAGE: Color = Color::hex(0x6b8c82);
pub(super) const MOTIF_AMBER: Color = Color::hex(0x9a8268);
pub(super) const MOTIF_PLUM: Color = Color::hex(0x837494);
const MOTIF_ROSE: Color = Color::hex(0x8e727c);

const SIDEBAR_GROUPS: &[(&str, &[Category])] = &[
    ("Listening", &[Category::AudioLab, Category::Playback, Category::Local]),
    ("Look & feel", &[Category::NowPlaying, Category::Appearance, Category::Behavior]),
    ("Library & sync", &[Category::Integrations, Category::MediaServers, Category::Companion, Category::Storage, Category::Devices, Category::Modules]),
    ("System", &[Category::Profiles, Category::Advanced, Category::Experimental, Category::About]),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PresetModalKind {
    Fx,
    Eq,
}

pub(crate) struct SettingsUi {
    pub open: bool,
    pub category: Category,
    pub search: String,
    pub audio_lab_sub: Option<&'static str>,
    pub devices: devices::DevicesUi,
    pub integrations: IntegrationsUi,
    pub media_servers: super::settings_sources::MediaServersUi,
    pub proxy_host: String,
    pub proxy_user: String,
    pub proxy_pass: String,
    pub proxy_synced: bool,
    pub proxy_testing: bool,
    pub proxy_status: Option<Result<u64, String>>,
    pub potoken_url: String,
    pub potoken_testing: bool,
    pub potoken_status: Option<Result<u64, String>>,
    pub eq_selected_band: Option<usize>,
    pub autoeq_open: bool,
    pub autoeq_query: String,
    pub autoeq_loading: bool,
    pub autoeq_models: Option<Vec<AutoEqModel>>,
    pub fx_save_open: bool,
    pub fx_name_input: String,
    pub eq_save_open: bool,
    pub eq_name_input: String,
    pub preset_modal: Option<PresetModalKind>,
    pub preset_modal_last: PresetModalKind,
    pub preset_search: String,
    pub preset_renaming_id: Option<String>,
    pub preset_rename_input: String,
    pub preset_clear_armed: bool,
    pub audiolab_reset_armed: bool,
    pub doctor_report: Option<natki_core::library::LibraryDoctorReport>,
    pub doctor_busy: bool,
    // typing saves a moment after the last key, so each letter isn't a write to disk
    pub save_at: Option<f32>,
}

impl Default for SettingsUi {
    fn default() -> Self {
        Self {
            open: false,
            category: Category::AudioLab,
            search: String::new(),
            audio_lab_sub: None,
            devices: devices::DevicesUi::default(),
            integrations: IntegrationsUi::default(),
            media_servers: super::settings_sources::MediaServersUi::default(),
            proxy_host: String::new(),
            proxy_user: String::new(),
            proxy_pass: String::new(),
            proxy_synced: false,
            proxy_testing: false,
            proxy_status: None,
            potoken_url: String::new(),
            potoken_testing: false,
            potoken_status: None,
            eq_selected_band: None,
            autoeq_open: false,
            autoeq_query: String::new(),
            autoeq_loading: false,
            autoeq_models: None,
            fx_save_open: false,
            fx_name_input: String::new(),
            eq_save_open: false,
            eq_name_input: String::new(),
            preset_modal: None,
            preset_modal_last: PresetModalKind::Fx,
            preset_search: String::new(),
            preset_renaming_id: None,
            preset_rename_input: String::new(),
            preset_clear_armed: false,
            audiolab_reset_armed: false,
            doctor_report: None,
            doctor_busy: false,
            save_at: None,
        }
    }
}

impl SettingsUi {
    pub(crate) fn close_preset_modal(&mut self) {
        self.preset_modal = None;
        self.preset_search.clear();
        self.preset_renaming_id = None;
        self.preset_rename_input.clear();
        self.preset_clear_armed = false;
    }

    pub(crate) fn open_at(&mut self, cat: Category, backend: &crate::backend::Backend) {
        self.open = true;
        self.category = cat;
        self.audio_lab_sub = None;
        self.audiolab_reset_armed = false;
        self.fx_save_open = false;
        self.eq_save_open = false;
        self.close_preset_modal();
        self.proxy_synced = false;
        self.devices.reset_sub();
        self.integrations.reset();
        backend.storage_stats();
        backend.link_state();
    }

    pub(crate) fn close(&mut self, backend: &crate::backend::Backend) {
        if self.devices.is_pairing() {
            backend.link_close_pairing();
        }
        self.open = false;
        self.audiolab_reset_armed = false;
        self.fx_save_open = false;
        self.eq_save_open = false;
        self.close_preset_modal();
        self.devices.reset_sub();
        self.integrations.reset();
    }
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32) {
    // handle scrim / close clicks from previous frame before computing open animation
    if shell.settings_ui.open && shell.settings_ui.preset_modal.is_none() && (ui.clicked(id("sp-close")) || ui.clicked(id("sp-scrim"))) {
        shell.settings_ui.close(&shell.backend);
        ui.blur();
    }

    save_if_due(shell, ui);

    let anim = animations_enabled(&shell.settings);
    let dur = if !anim {
        0.0
    } else if shell.settings_ui.open {
        0.48
    } else {
        0.32
    };
    let open = ui.flag(id("settings-modal"), shell.settings_ui.open, dur);
    if open <= 0.001 {
        return;
    }
    nav_clicks(shell, ui);

    let full = Rect::new(0.0, 0.0, w, h);
    scene.fill(full, 0.0, Color::BLACK.with_alpha(0.46 * open));
    // scrim captures pointer clicks outside the card
    ui.render(scene, text_system, div().id(id("sp-scrim")).w_full().h_full(), full);

    let card_w = (w - 48.0).min(980.0).max(580.0);
    let card_h = (h - 56.0).min(720.0).max(460.0);
    let card_rect = Rect::new((w - card_w) * 0.5, (h - card_h) * 0.5, card_w, card_h);

    let mut dirty_settings = false;
    let mut reset_defaults = false;
    let sidebar_w = (card_w * 0.29).clamp(236.0, 296.0);
    let sidebar = build_sidebar(shell, ui, sidebar_w, (28.0, 14.0, 0.0, 18.0));
    let right = build_right_pane(shell, ui, &mut dirty_settings, &mut reset_defaults, (52.0, 40.0, 44.0, 36.0));
    apply_changes(shell, ui, dirty_settings, reset_defaults);

    let close_id = id("sp-close");
    let ch = hover(ui, close_id);
    let cs = bounce(ui, close_id, 1.0, 0.92);
    let close_btn = row()
        .id(close_id)
        .size(32.0, 32.0)
        .radius(10.0)
        .center()
        .bg(surface_hover().lerp(pill_active(), ch))
        .stroke(1.0, border_subtle())
        .scale(cs)
        .child(icon("close", 14.0, text_color()))
        .absolute(Some(18.0), Some(18.0), None, None);

    // Two-layer opaque modal surface (no inner backdrop blur over the opaque card/scrim that double-darkens on close fade)
    let card = row()
        .id(id("sp-card"))
        .w_full()
        .h_full()
        .radius((panel_radius() + 6.0).clamp(6.0, 26.0))
        .bg(panel())
        .stroke(1.0, border_glass())
        .shadow(28.0, 90.0, Color::BLACK.with_alpha(0.55 * open * open))
        .clip()
        .opacity(open)
        .scale(0.96 + 0.04 * open)
        .offset(0.0, 18.0 * (1.0 - open))
        .child(sidebar)
        .child(div().w(1.0).h_full().no_shrink().bg(border_subtle()))
        .child(right)
        .child(close_btn);

    ui.render(scene, text_system, card, card_rect);
    if super::settings_audiolab::draw_presets_modal(shell, ui, scene, text_system, w, h) {
        apply_changes(shell, ui, true, false);
    }
}

// a change still waiting to be saved goes to disk once its moment has passed or the settings close, before anything can return early
fn save_if_due(shell: &mut Shell, ui: &mut Ui) {
    let now = ui.time();
    if shell.settings_ui.save_at.is_some_and(|at| now >= at || !shell.settings_ui.open) {
        shell.settings_ui.save_at = None;
        shell.backend.update_settings(shell.settings.clone());
    } else if shell.settings_ui.save_at.is_some() {
        ui.keep_moving();
    }
}

// a category or a search result picked in the sidebar
fn nav_clicks(shell: &mut Shell, ui: &mut Ui) {
    if !shell.settings_ui.open {
        return;
    }
    let prev_cat = shell.settings_ui.category;
    for cat in Category::ALL {
        if ui.clicked(id_at("sp-cat", cat as usize)) {
            if prev_cat == Category::Devices && cat != Category::Devices && shell.settings_ui.devices.is_pairing() {
                shell.backend.link_close_pairing();
            }
            shell.settings_ui.category = cat;
            shell.settings_ui.audio_lab_sub = None;
            shell.settings_ui.devices.reset_sub();
            shell.settings_ui.integrations.reset();
            if cat == Category::Storage {
                shell.backend.storage_stats();
                shell.settings_ui.doctor_busy = true;
                shell.backend.diagnose_library();
            } else if cat == Category::Devices && !super::settings_prefs::category_coming_soon(Category::Devices) {
                shell.backend.link_state();
            }
        }
    }
    // search result clicks jump straight into the matching category/subpage
    let hits = search_matches(&shell.settings_ui.search);
    for (idx, hit) in hits.iter().enumerate() {
        if ui.clicked(id_at("sp-hit", idx)) {
            shell.settings_ui.category = hit.cat;
            shell.settings_ui.audio_lab_sub = hit.sub.filter(|_| hit.cat == Category::AudioLab);
            shell.settings_ui.integrations.reset();
            shell.settings_ui.integrations.sub = hit.sub.filter(|_| hit.cat == Category::Integrations);
            shell.settings_ui.search.clear();
            ui.blur();
        }
    }
}

// changes apply at once and reach the disk a moment after the last one, and a reset puts every setting back first
fn apply_changes(shell: &mut Shell, ui: &Ui, mut dirty: bool, reset: bool) {
    if reset {
        #[cfg(target_os = "linux")]
        let was_top_bar = crate::shell::settings_prefs::top_bar_controls_enabled(&shell.settings);
        shell.settings = AppSettings::default();
        shell.settings_ui.proxy_synced = false;
        shell.settings_ui.proxy_status = None;
        shell.settings_ui.proxy_testing = false;
        shell.settings_ui.potoken_status = None;
        shell.settings_ui.potoken_testing = false;
        #[cfg(target_os = "linux")]
        if was_top_bar {
            shell.set_top_bar_controls(false);
        }
        dirty = true;
        shell.toast("All settings reset to default.".into());
    }
    if dirty {
        shell.apply_settings();
        shell.settings_ui.save_at = Some(ui.time() + 0.6);
    }
}

fn build_sidebar<'a>(shell: &mut Shell, ui: &mut Ui, width: f32, pad: (f32, f32, f32, f32)) -> El<'a> {
    let (search_el, _, _) = text_field(
        ui,
        id("sp-search"),
        &mut shell.settings_ui.search,
        TextFieldOpts {
            placeholder: "Search settings",
            max_len: 48,
            icon: Some("search"),
            clearable: true,
            height: 38.0,
            radius: 19.0,
            font_size: 13.0,
            ..TextFieldOpts::default()
        },
    );

    // Reserve BAR_HIT (14px) on the right so the scrollbar never overlaps category buttons
    let mut list = col().scroll_y(id("sp-list-scroll")).grow(1.0).min_h(0.0).w_full().gap(2.0).pad(8.0, 14.0, 16.0, 0.0);
    let query = shell.settings_ui.search.trim();
    let active_cat_id = query.is_empty().then(|| id_at("sp-cat", shell.settings_ui.category as usize));
    let cat_drop = droplet(ui, id("sp-cat-drop"), active_cat_id, Some(id("sp-list-scroll")), DropletStyle::pill(10.0));
    if !query.is_empty() {
        let hits = search_matches(query);
        if hits.is_empty() {
            list = list.child(text("No settings match that.", font(13.0, text_secondary())).margin(10.0, 0.0, 0.0, 10.0));
        } else {
            for (idx, hit) in hits.into_iter().enumerate() {
                let me = id_at("sp-hit", idx);
                let h = hover(ui, me);
                list = list.child(
                    col()
                        .id(me)
                        .w_full()
                        .pad(10.0, 14.0, 10.0, 14.0)
                        .radius(12.0)
                        .gap(2.0)
                        .bg(surface().lerp(surface_hover(), h))
                        .child(text(hit.title, bold(13.5, text_color()).lines(1)))
                        .child(text(hit.cat.label(), font(11.5, text_secondary()).lines(1))),
                );
            }
        }
    } else {
        for (g_idx, (group_label, cats)) in SIDEBAR_GROUPS.iter().enumerate() {
            list = list.child(
                text(*group_label, bold(11.0, text_tertiary()).tracking(0.04))
                    .margin(if g_idx == 0 { 4.0 } else { 10.0 }, 0.0, 3.0, 10.0),
            );
            for &cat in *cats {
                let me = id_at("sp-cat", cat as usize);
                let active = shell.settings_ui.category == cat;
                let act_t = ui.active_t(me, active);
                let h = hover(ui, me);
                let bg = if active && !cat_drop.active_drawn {
                    pill_active()
                } else if active {
                    Color::TRANSPARENT
                } else {
                    surface_hover().with_alpha(h * (1.0 - act_t))
                };
                let soon = super::settings_prefs::category_coming_soon(cat);
                let badge = row()
                    .size(26.0, 26.0)
                    .radius(7.0)
                    .center()
                    .no_shrink()
                    .bg(surface().lerp(Color::TRANSPARENT, act_t))
                    .child(icon(cat.icon(), 13.5, text_secondary().lerp(text_color(), act_t)));
                let item = row()
                    .id(me)
                    .w_full()
                    .min_h(34.0)
                    .px(8.0)
                    .py(4.0)
                    .gap(10.0)
                    .radius(10.0)
                    .opacity(if soon && !active { 0.68 } else { 1.0 })
                    .bg(bg)
                    .stroke(1.0, if active && !cat_drop.active_drawn { border_subtle() } else { Color::TRANSPARENT })
                    .child(badge)
                    .child(text(cat.label(), bold(13.0, text_secondary().lerp(text_color(), act_t.max(h * 0.5))).lines(1)).grow(1.0).min_w(0.0))
                    .child_if(soon, || {
                        row()
                            .px(7.0)
                            .py(2.0)
                            .radius(999.0)
                            .bg(surface_hover())
                            .stroke(1.0, border_subtle())
                            .no_shrink()
                            .child(text("Coming soon", bold(10.0, text_tertiary()).lines(1)))
                    });
                list = list.child(item);
            }
        }
    }

    let list_wrap = col().grow(1.0).min_h(0.0).w_full().clip().child(cat_drop.layer).child(list);

    col()
        .w(width)
        .h_full()
        .no_shrink()
        .pad(pad.0, pad.1, pad.2, pad.3)
        .bg(panel())
        .child(text("Settings", display(28.0, text_color())).margin(0.0, 0.0, 12.0, 6.0))
        .child(search_el)
        .child(list_wrap)
}

fn build_right_pane<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool, reset_defaults: &mut bool, pad: (f32, f32, f32, f32)) -> El<'a> {
    let scroll_id = id_at("sp-pane", shell.settings_ui.category as usize);
    let body = match shell.settings_ui.category {
        Category::AudioLab => super::settings_audiolab::render(shell, ui, dirty),
        Category::Playback => render_playback(shell, ui, dirty),
        Category::NowPlaying => render_now_playing(shell, ui, dirty),
        Category::Behavior => render_behavior(shell, ui, dirty),
        Category::Appearance => render_appearance(shell, ui, dirty),
        Category::Storage => render_storage(shell, ui),
        Category::Devices if super::settings_prefs::category_coming_soon(Category::Devices) => coming_soon_category_page(
            "swap",
            "Device integration",
            "Phone pairing, LAN sync, and remote playback control are under development and will be available soon.",
        ),
        Category::Devices => devices::render(shell, ui, dirty),
        Category::Integrations => settings_integrations::render(shell, ui, dirty),
        Category::MediaServers => super::settings_sources::render(shell, ui),
        Category::Companion => coming_soon_category_page(
            "artist",
            "Companion",
            "A 3D companion that listens along with you is under development and will be available soon.",
        ),
        Category::Modules if super::settings_prefs::category_coming_soon(Category::Modules) => coming_soon_category_page(
            "flask",
            "Modules",
            "Custom audio sources, lyrics providers, and extension modules are under development and will be available soon.",
        ),
        Category::Modules => super::settings_modules::render(shell, ui),
        Category::Profiles => super::profiles::settings_page(shell, ui),
        Category::Local => render_local(shell, ui, dirty),
        Category::Advanced => render_advanced(shell, ui, dirty, reset_defaults),
        Category::Experimental => render_experimental(shell, ui),
        Category::About => super::about::render(shell, ui, dirty),
    };
    // while a phone is steered, these same settings win on it too, so a line up top says so
    let body = match shell.steering_remote_name().filter(|_| shell.steer.is_some()) {
        Some(phone) => col()
            .w_full()
            .child(text(crate::i18n::tr(format!("While you control {phone}, the settings you change here change there too.").into()), font(13.0, text_secondary()).line_height(1.4)).margin(0.0, 0.0, 14.0, 6.0))
            .child(body),
        None => body,
    };
    col().scroll_y(scroll_id).grow(1.0).min_w(0.0).h_full().pad(pad.0, pad.1, pad.2, pad.3).child(body)
}

// shared helpers for section titles, card groups and rows
pub(super) fn section_title<'a>(label: &'static str) -> El<'a> {
    text(label, bold(12.5, text_secondary()).tracking(0.01)).margin(18.0, 0.0, 8.0, 8.0)
}

pub(super) fn page_title<'a>(label: &'static str) -> El<'a> {
    text(label, display(26.0, text_color())).margin(0.0, 0.0, 14.0, 4.0)
}

pub(super) fn card_group<'a>() -> El<'a> {
    col().w_full().radius((panel_radius() + 2.0).clamp(4.0, 22.0)).bg(surface()).stroke(1.0, border_subtle()).pad(6.0, 6.0, 6.0, 6.0).gap(2.0)
}

pub(super) fn row_divider<'a>() -> El<'a> {
    div().w_full().h(1.0).px(14.0).child(div().w_full().h(1.0).bg(border_subtle()))
}

fn coming_soon_category_page<'a>(glyph: &'static str, title: &'static str, body: &'static str) -> El<'a> {
    col()
        .w_full()
        .gap(12.0)
        .child(page_title(title))
        .child(
            col()
                .w_full()
                .pad(24.0, 22.0, 24.0, 22.0)
                .gap(12.0)
                .radius(18.0)
                .bg(surface())
                .stroke(1.0, border_subtle())
                .align_center()
                .child(
                    row()
                        .size(44.0, 44.0)
                        .radius(13.0)
                        .center()
                        .bg(surface_hover())
                        .stroke(1.0, border_subtle())
                        .child(icon(glyph, 20.0, text_color())),
                )
                .child(text("Under development", bold(16.0, text_color())))
                .child(text(body, font(13.0, text_secondary()).line_height(1.45).align(crate::gfx::Align::Center)))
                .child(
                    row()
                        .px(10.0)
                        .py(4.0)
                        .radius(999.0)
                        .bg(pill_active())
                        .stroke(1.0, border_subtle())
                        .child(text("Coming soon", bold(11.0, text_tertiary()))),
                ),
        )
}

pub(super) fn light_badge<'a>(icon_name: &'static str) -> El<'a> {
    badge(icon(icon_name, 16.0, text_color()))
}

pub(super) fn logo_badge<'a>() -> El<'a> {
    badge(crate::widgets::logo(32.0, 1.0))
}

fn badge<'a>(mark: El<'a>) -> El<'a> {
    row()
        .size(34.0, 34.0)
        .radius(17.0)
        .center()
        .no_shrink()
        .bg(surface_hover())
        .stroke(1.0, border_subtle())
        .child(mark)
}

pub(super) fn back_button<'a>(ui: &mut Ui, me: Id, label: &'static str) -> El<'a> {
    let h = hover(ui, me);
    row()
        .id(me)
        .self_start()
        .gap(6.0)
        .px(12.0)
        .py(7.0)
        .radius(999.0)
        .bg(surface().lerp(surface_hover(), h))
        .margin(0.0, 0.0, 14.0, 0.0)
        .child(icon("arrowLeft", 14.0, text_color()))
        .child(text(label, bold(13.0, text_color())))
}

pub(super) fn coming_soon_row<'a>(icon_name: &'static str, title: &'static str) -> El<'a> {
    row()
        .w_full()
        .min_h(52.0)
        .px(14.0)
        .py(10.0)
        .gap(13.0)
        .align_center()
        .opacity(0.68)
        .child(light_badge(icon_name))
        .child(text(title, bold(14.0, text_secondary())).grow(1.0).min_w(0.0))
        .child(crate::widgets::coming_soon_pill())
}

pub(super) fn toggle_row<'a>(
    ui: &mut Ui,
    me: Id,
    icon_name: Option<&'static str>,
    title: &'static str,
    on: bool,
) -> (El<'a>, bool) {
    toggle_row_inner(ui, me, icon_name, title, None, on)
}

pub(super) fn toggle_row_note<'a>(
    ui: &mut Ui,
    me: Id,
    icon_name: Option<&'static str>,
    title: &'static str,
    note: (&'static str, Color),
    on: bool,
) -> (El<'a>, bool) {
    toggle_row_inner(ui, me, icon_name, title, Some(note), on)
}

fn toggle_row_inner<'a>(
    ui: &mut Ui,
    me: Id,
    icon_name: Option<&'static str>,
    title: &'static str,
    note: Option<(&'static str, Color)>,
    on: bool,
) -> (El<'a>, bool) {
    let flipped = ui.clicked(me);
    let h = hover(ui, me);
    let copy = match note {
        Some((msg, color)) => col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(text(title, bold(14.0, text_color())))
            .child(text(msg, font(11.5, color).lines(2))),
        None => col().grow(1.0).min_w(0.0).child(text(title, bold(14.0, text_color()))),
    };
    let mut r = row()
        .id(me)
        .w_full()
        .min_h(52.0)
        .px(14.0)
        .py(10.0)
        .gap(13.0)
        .radius(10.0)
        .bg(surface_hover().with_alpha(0.55 * h));
    if let Some(ic) = icon_name {
        r = r.child(light_badge(ic));
    }
    r = r.child(copy).child(toggle_switch(ui, me, on));
    (r, flipped)
}

pub(super) fn action_pill<'a>(ui: &mut Ui, me: Id, label: impl crate::ui::IntoText<'a>, danger: bool, solid: bool) -> El<'a> {
    let h = hover(ui, me);
    let s = bounce(ui, me, 1.02, 0.96);
    let (bg, fg) = if solid {
        (accent().with_alpha(0.92 + 0.08 * h), accent_ink())
    } else if danger {
        (Color::rgba(1.0, 0.35, 0.35, 0.14 + 0.08 * h), DANGER)
    } else {
        (surface_hover().with_alpha(0.75 + 0.25 * h), text_color())
    };
    row()
        .id(me)
        .h(36.0)
        .px(16.0)
        .radius(12.0)
        .center()
        .no_shrink()
        .bg(bg)
        .scale(s)
        .child(text(label, bold(13.0, fg).lines(1)))
}

pub(super) fn slider_row<'a>(
    ui: &mut Ui,
    me: Id,
    title: impl crate::ui::IntoText<'a>,
    val_label: String,
    value: f32,
    min: f32,
    max: f32,
    step: f32,
) -> (El<'a>, Option<f32>) {
    let (sl, changed) = slider(ui, me, value, min, max, step);
    let head = row()
        .w_full()
        .justify_between()
        .align_center()
        .child(text(title, bold(14.0, text_color())))
        .child(
            row()
                .px(10.0)
                .py(3.0)
                .radius(999.0)
                .bg(surface_hover())
                .stroke(1.0, border_subtle())
                .child(text(val_label, mono(11.5, text_color()))),
        );
    let block = col().w_full().px(14.0).py(10.0).gap(6.0).child(head).child(sl);
    (block, changed)
}

#[derive(Clone, Copy)]
pub(super) enum BentoMotif {
    Arcs,
    Blocks,
    Bars,
    Pills,
    Grid,
}

fn paint_bento_motif(p: &mut Painter<'_>, r: Rect, motif: BentoMotif, tint: Color) {
    p.scene.push_clip(r, 16.0);
    p.scene.fill(
        r,
        16.0,
        Fill::Radial {
            center: (r.right() - 18.0, r.y + 18.0),
            radius: (r.w * 0.58, r.h * 0.85),
            inner: tint.with_alpha(0.09),
            outer: tint.with_alpha(0.0),
            eased: true,
        },
    );
    let fill = tint.with_alpha(0.08);
    let stroke = tint.with_alpha(0.14);
    match motif {
        BentoMotif::Arcs => {
            let (cx, cy) = (r.right() - 8.0, r.y + 6.0);
            for (rad, a_fill, a_stroke) in [(60.0f32, 0.05f32, 0.12f32), (38.0, 0.07, 0.14), (20.0, 0.10, 0.0)] {
                let circle = Rect::new(cx - rad, cy - rad, rad * 2.0, rad * 2.0);
                p.scene.fill(circle, rad, tint.with_alpha(a_fill));
                if a_stroke > 0.0 {
                    p.scene.stroke(circle, rad, 1.0, tint.with_alpha(a_stroke));
                }
            }
        }
        BentoMotif::Blocks => {
            let b1 = Rect::new(r.right() - 46.0, r.y - 14.0, 64.0, 48.0);
            let b2 = Rect::new(r.right() - 24.0, r.y + 14.0, 42.0, 42.0);
            p.scene.fill(b1, 14.0, fill);
            p.scene.stroke(b1, 14.0, 1.0, stroke);
            p.scene.fill(b2, 11.0, tint.with_alpha(0.11));
        }
        BentoMotif::Bars => {
            let heights = [34.0f32, 54.0, 40.0, 62.0, 28.0];
            let (bw, gap) = (8.0f32, 5.0f32);
            let start_x = r.right() - (heights.len() as f32 * (bw + gap)) + 2.0;
            for (i, bh) in heights.into_iter().enumerate() {
                let bar = Rect::new(start_x + i as f32 * (bw + gap), r.y - 10.0, bw, bh);
                p.scene.fill(bar, 4.0, tint.with_alpha(if i % 2 == 1 { 0.13 } else { 0.07 }));
            }
        }
        BentoMotif::Pills => {
            let p1 = Rect::new(r.right() - 62.0, r.y - 6.0, 82.0, 24.0);
            let p2 = Rect::new(r.right() - 42.0, r.y + 24.0, 58.0, 20.0);
            p.scene.fill(p1, 12.0, fill);
            p.scene.stroke(p1, 12.0, 1.0, stroke);
            p.scene.fill(p2, 10.0, tint.with_alpha(0.11));
        }
        BentoMotif::Grid => {
            let (sz, gap) = (26.0f32, 6.0f32);
            let x0 = r.right() - (sz * 2.0 + gap) + 10.0;
            let y0 = r.y - 8.0;
            for row_i in 0..2 {
                for col_i in 0..2 {
                    let cell = Rect::new(x0 + col_i as f32 * (sz + gap), y0 + row_i as f32 * (sz + gap), sz, sz);
                    let a = if (row_i + col_i) % 2 == 0 { 0.11 } else { 0.06 };
                    p.scene.fill(cell, 7.0, tint.with_alpha(a));
                    p.scene.stroke(cell, 7.0, 1.0, stroke);
                }
            }
        }
    }
    p.scene.pop_clip();
}

pub(super) fn bento_row<'a>(left: El<'a>, right: El<'a>) -> El<'a> {
    row()
        .w_full()
        .gap(12.0)
        .child(left.grow(1.0).w(0.0).min_w(0.0))
        .child(right.grow(1.0).w(0.0).min_w(0.0))
}

pub(super) fn bento_badge<'a>(icon_name: &'static str) -> El<'a> {
    row()
        .size(34.0, 34.0)
        .radius(10.0)
        .center()
        .no_shrink()
        .bg(surface_hover())
        .stroke(1.0, border_subtle())
        .child(icon(icon_name, 16.0, text_color()))
}

pub(super) fn bento_card_frame<'a>(me: Id, h: f32, active_border: bool, motif: BentoMotif, tint: Color, content: El<'a>) -> El<'a> {
    div()
        .id(me)
        .radius(16.0)
        .bg(surface().lerp(surface_hover(), h))
        .stroke(1.0, if active_border { accent().with_alpha(0.45) } else { border_subtle() })
        .clip()
        .child(paint(move |p: &mut Painter<'_>, r: Rect| paint_bento_motif(p, r, motif, tint)).absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)))
        .child(content)
}

// a switch drawn as a card
pub(super) struct BentoToggle {
    pub(super) icon_name: &'static str,
    pub(super) title: &'static str,
    pub(super) subtitle: &'static str,
    pub(super) on: bool,
    pub(super) motif: BentoMotif,
    pub(super) tint: Color,
}

pub(super) fn bento_toggle_card<'a>(ui: &mut Ui, me: Id, card: BentoToggle) -> (El<'a>, bool) {
    let BentoToggle { icon_name, title, subtitle, on, motif, tint } = card;
    let flipped = ui.clicked(me);
    let h = hover(ui, me);
    let inner = col()
        .w_full()
        .min_h(112.0)
        .p(16.0)
        .gap(14.0)
        .justify_between()
        .child(
            row()
                .w_full()
                .justify_between()
                .align_center()
                .child(bento_badge(icon_name))
                .child(toggle_switch(ui, me, on)),
        )
        .child(
            col()
                .w_full()
                .min_w(0.0)
                .gap(2.0)
                .child(text(title, bold(14.5, text_color()).lines(1)))
                .child(text(subtitle, font(12.0, text_secondary()).lines(1))),
        );
    (bento_card_frame(me, h, false, motif, tint, inner), flipped)
}

// playback

fn render_playback<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let remember = pref_bool(&shell.settings, &["playback", "rememberState"], true);
    let keep_shuffle = pref_bool(&shell.settings, &["playback", "persistentShuffle"], false);
    let skip_silence = pref_bool(&shell.settings, &["playback", "skipSilence"], false);
    let no_auto_skip = pref_bool(&shell.settings, &["playback", "disableAutoSkip"], false);
    let timeout = pref_f32(&shell.settings, &["playback", "skipTimeoutSecs"], 12.0);

    let (r_norm, f_norm) = toggle_row(ui, id("pb-norm"), Some("volume"), "Even out songs", shell.settings.normalize_volume);
    let r_mute = coming_soon_row("mute", "Pause when muted");
    let (r_rem, f_rem) = toggle_row(ui, id("pb-rem"), Some("clock"), "Save last state", remember);
    let (r_shuf, f_shuf) = toggle_row(ui, id("pb-shuf"), Some("shuffle"), "Keep shuffle on", keep_shuffle);
    let (r_sil, f_sil) = toggle_row(ui, id("pb-sil"), Some("next"), "Skip silence", skip_silence);
    let (r_fail, f_fail) = toggle_row(ui, id("pb-fail"), Some("pause"), "Don't skip on failure", no_auto_skip);
    let (r_to, to_changed) = slider_row(ui, id("pb-timeout"), "Skip timeout", format!("{}s", timeout as i32), timeout, 5.0, 30.0, 1.0);
    let autoplay = autoplay_enabled(&shell.settings);
    let (r_auto, f_auto) = toggle_row(ui, id("pb-autoplay"), Some("radio"), "Autoplay", autoplay);
    if f_auto {
        set_pref(&mut shell.settings, &["playback", "autoplay"], json!(!autoplay));
        *dirty = true;
    }
    let r_rg = replaygain_mode_row(shell, ui, dirty);
    let transition = transition_section(shell, ui, dirty);

    if f_norm {
        shell.settings.normalize_volume = !shell.settings.normalize_volume;
        *dirty = true;
    }
    if f_rem {
        set_pref(&mut shell.settings, &["playback", "rememberState"], json!(!remember));
        *dirty = true;
    }
    if f_shuf {
        set_pref(&mut shell.settings, &["playback", "persistentShuffle"], json!(!keep_shuffle));
        *dirty = true;
    }
    if f_sil {
        set_pref(&mut shell.settings, &["playback", "skipSilence"], json!(!skip_silence));
        *dirty = true;
    }
    if f_fail {
        set_pref(&mut shell.settings, &["playback", "disableAutoSkip"], json!(!no_auto_skip));
        *dirty = true;
    }
    if let Some(v) = to_changed {
        set_pref(&mut shell.settings, &["playback", "skipTimeoutSecs"], json!(v));
        *dirty = true;
    }

    col()
        .w_full()
        .child(page_title("Playback"))
        .child(
            card_group()
                .child(r_auto)
                .child(row_divider())
                .child(r_norm)
                .child(row_divider())
                .child(r_rg)
                .child(row_divider())
                .child(r_mute)
                .child(row_divider())
                .child(r_rem)
                .child(row_divider())
                .child(r_shuf),
        )
        .child(section_title("Transition"))
        .child(transition)
        .child(section_title("Skipping & Recovery"))
        .child(card_group().child(r_sil).child(row_divider()).child(r_fail).child(row_divider()).child(r_to))
}

fn replaygain_mode_row<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    use natki_core::replaygain::ReplayGainMode;
    let opts = [
        (ReplayGainMode::Track, "Track"),
        (ReplayGainMode::Album, "Album"),
    ];
    let current = replay_gain_mode(&shell.settings);
    let active_id = opts
        .iter()
        .position(|(m, _)| *m == current)
        .map(|idx| id_at("pb-rg", idx));
    let rg_drop = droplet(ui, id("pb-rg-drop"), active_id, None, DropletStyle::accent(999.0));
    let mut pills = row().gap(6.0).child(rg_drop.layer);
    for (idx, (mode, label)) in opts.into_iter().enumerate() {
        let me = id_at("pb-rg", idx);
        if ui.clicked(me) && mode != current {
            set_pref(&mut shell.settings, &["playback", "replayGainMode"], json!(mode.as_str()));
            *dirty = true;
        }
        let active = mode == current;
        let act_t = ui.active_t(me, active);
        let h = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.94);
        let bg = if active && !rg_drop.active_drawn {
            accent()
        } else if active {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha((0.75 + 0.25 * h) * (1.0 - act_t))
        };
        pills = pills.child(
            row()
                .id(me)
                .h(30.0)
                .px(12.0)
                .radius(999.0)
                .center()
                .bg(bg)
                .scale(press)
                .child(text(label, bold(12.0, text_color().lerp(accent_ink(), act_t)).lines(1))),
        );
    }
    let copy = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(text("ReplayGain mode", bold(14.0, text_color())))
        .child(text("Per-song or album loudness for local files", font(12.5, text_secondary())));
    row()
        .w_full()
        .min_h(52.0)
        .px(14.0)
        .py(10.0)
        .gap(13.0)
        .child(light_badge("volume"))
        .child(copy)
        .child(pills)
}

// gapless or crossfade, each a card with a sliding liquid droplet selection ring and fade length below
pub(super) fn transition_section<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let mode = pref_str(&shell.settings, &["playback", "transition"], "gapless").to_string();
    let secs = pref_f32(&shell.settings, &["playback", "crossfadeSecs"], 6.0).clamp(1.0, 12.0);
    let modes = [("gapless", "Gapless", 0.04), ("crossfade", "Crossfade", 0.18 + 0.62 * (secs - 1.0) / 11.0)];
    let active_idx = modes.iter().position(|(key, _, _)| *key == mode);
    let tr_drop = droplet(
        ui,
        id("pb-transition-drop"),
        active_idx.map(|i| id_at("pb-transition", i)),
        None,
        DropletStyle { radius: 24.0, fill: pill_active().lerp(surface(), 0.35), stroke: Some(accent().with_alpha(0.50)), gloss: 0.7 },
    );
    let mut cards = row().w_full().gap(10.0).child(tr_drop.layer);
    for (i, (key, label, overlap)) in modes.iter().enumerate() {
        let me = id_at("pb-transition", i);
        if ui.clicked(me) && mode != *key {
            set_pref(&mut shell.settings, &["playback", "transition"], json!(key));
            *dirty = true;
        }
        let picked = mode == *key;
        let h = hover(ui, me);
        let lit = ui.active_t(me, picked);
        let bg = if picked && !tr_drop.active_drawn {
            pill_active().lerp(surface(), 0.35)
        } else if picked {
            Color::TRANSPARENT
        } else {
            surface().lerp(surface_hover(), h * (1.0 - lit))
        };
        let stroke_c = if picked && !tr_drop.active_drawn {
            accent().with_alpha(0.50)
        } else if picked {
            Color::TRANSPARENT
        } else {
            border_subtle().with_alpha(border_subtle().a * (1.0 - lit))
        };
        let picture = transition_picture::picture(ui, me, *overlap, picked && *key == "crossfade").w_full().h(64.0);
        cards = cards.child(
            col()
                .id(me)
                .grow(1.0)
                .min_w(0.0)
                .p(14.0)
                .gap(10.0)
                .radius(24.0)
                .bg(bg)
                .stroke(1.5, stroke_c)
                .child(picture)
                .child(
                    row()
                        .justify_between()
                        .align_center()
                        .child(text(*label, bold(14.0, text_secondary().lerp(text_color(), lit.max(h * 0.5)))))
                        .child_if(lit > 0.01, || icon("check", 15.0, accent().with_alpha(lit))),
                ),
        );
    }
    let mut block = col().w_full().gap(10.0).child(cards);
    if mode == "crossfade" {
        let (r_len, len_changed) = slider_row(ui, id("pb-xfade"), "Length", format!("{}s", secs.round() as i32), secs, 1.0, 12.0, 1.0);
        if let Some(v) = len_changed {
            set_pref(&mut shell.settings, &["playback", "crossfadeSecs"], json!(v));
            *dirty = true;
        }
        block = block.child(card_group().child(r_len));
    }
    block
}

// now playing

fn render_now_playing<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let size = (shell.settings.lyrics_size as f32).clamp(0.8, 1.35);
    let high_bloom = high_bloom_enabled(&shell.settings);
    let romanize = romanize_enabled(&shell.settings);
    // the switch shows what was picked, and data saver can still keep covers still without flipping it
    let anim_covers = pref_bool(&shell.settings, &["nowPlaying", "animatedCovers"], true);

    let (r_size, size_changed) = slider_row(
        ui,
        id("np-ly-size"),
        "Lyrics text size",
        format!("{}%", (size * 100.0).round() as i32),
        size,
        0.8,
        1.35,
        0.05,
    );
    let offset_s = (shell.settings.lyrics_offset_ms as f32 / 1000.0).clamp(-5.0, 5.0);
    let offset_label = if shell.settings.lyrics_offset_ms == 0 {
        "0.00s".to_string()
    } else {
        format!("{:+.2}s", offset_s)
    };
    let (r_offset, offset_changed) = slider_row(ui, id("np-ly-offset"), "Lyrics timing offset", offset_label, offset_s, -5.0, 5.0, 0.05);
    let (r_rom, f_rom) = bento_toggle_card(ui, id("np-ly-rom"), BentoToggle {
            icon_name: "lyrics",
            title: "Romanise lyrics",
            subtitle: if romanize { "Phonetic readings" } else { "Original script" },
            on: romanize,
            motif: BentoMotif::Pills,
            tint: MOTIF_SAGE,
        });
    let hangul = super::settings_prefs::hangul_readings(&shell.settings);
    let (r_hangul, f_hangul) = toggle_row(ui, id("np-ly-hangul"), Some("lyrics"), "Hangul pronunciation", hangul);
    let (r_blur, f_blur) = bento_toggle_card(ui, id("np-ly-blur"), BentoToggle {
            icon_name: "expand",
            title: "Distance blur",
            subtitle: if shell.settings.lyrics_blur { "Soft focus (<= 2.4px)" } else { "Sharp lyrics" },
            on: shell.settings.lyrics_blur,
            motif: BentoMotif::Arcs,
            tint: MOTIF_SLATE,
        });
    let (r_bloom, f_bloom) = bento_toggle_card(ui, id("np-ly-bloom"), BentoToggle {
            icon_name: "lyrics",
            title: "High quality bloom",
            subtitle: if high_bloom { "Active lyric glow" } else { "Minimal text" },
            on: high_bloom,
            motif: BentoMotif::Blocks,
            tint: MOTIF_ROSE,
        });
    let (r_cov, f_cov) = bento_toggle_card(ui, id("np-anim-cov"), BentoToggle {
            icon_name: "album",
            title: "Animated covers",
            subtitle: if anim_covers { "Apple Music motion" } else { "Static covers" },
            on: anim_covers,
            motif: BentoMotif::Grid,
            tint: MOTIF_AMBER,
        });
    let hq_cov = pref_bool(&shell.settings, &["nowPlaying", "canvasBestQuality"], true);
    let (r_hq, f_hq) = toggle_row(ui, id("np-anim-hq"), Some("expand"), "High quality animated covers", hq_cov);
    let yt_vid = pref_bool(&shell.settings, &["nowPlaying", "ytVideoBackground"], false);
    let (r_yt, f_yt) = toggle_row(ui, id("np-yt-vid"), Some("play"), "YouTube video background", yt_vid);
    let canvas_bg = canvas_background_enabled(&shell.settings);
    let (r_cbg, f_cbg) = toggle_row(ui, id("np-canvas-bg"), Some("expand"), "Show it behind the player too", canvas_bg);
    let vis_on = super::settings_prefs::player_visualizer_enabled(&shell.settings);
    let (r_vis, f_vis) = toggle_row(ui, id("np-vis"), Some("graphicEq"), "Audio-reactive visualizer", vis_on);
    let sync_mv = super::settings_prefs::sync_lyrics_to_video(&shell.settings);
    let (r_mv_sync, f_mv_sync) = toggle_row(ui, id("np-mv-sync"), Some("lyrics"), "Auto-sync MV lyrics", sync_mv);

    let style = player_style_section(shell, ui, dirty);
    if f_mv_sync {
        set_pref(&mut shell.settings, &["nowPlaying", "syncLyricsToVideo"], json!(!sync_mv));
        *dirty = true;
    }
    if f_cbg {
        set_pref(&mut shell.settings, &["nowPlaying", "canvasBackground"], json!(!canvas_bg));
        *dirty = true;
    }
    if f_vis {
        set_pref(&mut shell.settings, &["nowPlaying", "visualizer"], json!(!vis_on));
        *dirty = true;
    }
    if let Some(v) = size_changed {
        shell.settings.lyrics_size = v as f64;
        *dirty = true;
    }
    if let Some(v) = offset_changed {
        shell.settings.lyrics_offset_ms = (v * 1000.0).round() as i32;
        *dirty = true;
    }
    if f_rom {
        set_pref(&mut shell.settings, &["nowPlaying", "romanizeLyrics"], json!(!romanize));
        *dirty = true;
    }
    // the readings are worked out as lyrics load, so the song playing now loads its lyrics again to show the change at once
    if f_hangul {
        set_pref(&mut shell.settings, &["nowPlaying", "hangulReadings"], json!(!hangul));
        super::romanize::HANGUL.store(!hangul, std::sync::atomic::Ordering::Relaxed);
        if let (Some(song), super::LyricsState::Found(_)) = (shell.current.clone(), &shell.lyrics) {
            let pick = crate::backend::LyricsPick::from_source(shell.lyrics_source.as_ref());
            shell.backend.lyrics(song, pick);
        }
        *dirty = true;
    }
    if f_blur {
        shell.settings.lyrics_blur = !shell.settings.lyrics_blur;
        *dirty = true;
    }
    if f_bloom {
        set_pref(&mut shell.settings, &["nowPlaying", "lyricsHighBloom"], json!(!high_bloom));
        shell.settings.lyrics_glow = !high_bloom;
        *dirty = true;
    }
    if f_cov {
        set_pref(&mut shell.settings, &["nowPlaying", "animatedCovers"], json!(!anim_covers));
        *dirty = true;
    }
    if f_hq {
        set_pref(&mut shell.settings, &["nowPlaying", "canvasBestQuality"], json!(!hq_cov));
        *dirty = true;
    }
    if f_yt {
        set_pref(&mut shell.settings, &["nowPlaying", "ytVideoBackground"], json!(!yt_vid));
        *dirty = true;
    }
    if (f_cov || f_hq) && animated_covers_enabled(&shell.settings) {
        let hq = canvas_high_quality(&shell.settings);
        if let Some(song) = shell.current.clone() {
            shell.backend.canvas(song, hq);
        }
        if let Some((aid, url)) = shell.artist.as_ref().and_then(|a| Some((a.id.clone(), a.video()?.to_string()))) {
            shell.backend.artist_clip(&aid, &url, hq);
        }
        if let Some(page) = shell.route.as_ref() {
            if let Some(Ok(col_data)) = &page.loaded {
                let key = format!("{:?}", page.opened.id);
                let is_album = matches!(page.opened.id, crate::backend::CollectionId::Album(_));
                shell.backend.collection_canvas(key, col_data.title.clone(), col_data.subtitle.clone(), is_album, col_data.songs.first().cloned(), hq);
            }
        }
    }
    if (f_yt || f_hq) && yt_video_enabled(&shell.settings) {
        shell.maybe_request_yt_video(true);
    }

    col()
        .w_full()
        .child(page_title("Now playing"))
        .child(section_title("Player style"))
        .child(style)
        .child(section_title("Lyrics & Artwork"))
        .child(
            col()
                .w_full()
                .gap(12.0)
                .child(bento_row(r_blur, r_bloom))
                .child(bento_row(r_rom, r_cov)),
        )
        .child(section_title("Fine-tuning"))
        .child(
            card_group()
                .child(r_size)
                .child(row_divider())
                .child(r_offset)
                .child_if(romanize, row_divider)
                .child_if(romanize, || r_hangul)
                .child_if(anim_covers, row_divider)
                .child_if(anim_covers, || r_hq)
                .child(row_divider())
                .child(r_yt)
                .child_if(anim_covers || yt_vid, row_divider)
                .child_if(anim_covers || yt_vid, || r_cbg)
                .child(row_divider())
                .child(r_vis)
                .child(row_divider())
                .child(r_mv_sync),
        )
}

// square card or edge to edge, each card a tiny full player drawn with the playing song's cover
fn player_style_section<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let square = square_player(&shell.settings);
    let url = shell.current.as_ref().map(|s| s.thumbnail.clone()).unwrap_or_default();
    let cover = shell.images.get(&shell.backend, &url, 96.0, 96.0, 2.0);
    let styles = [
        ("square", "Square", true, BentoMotif::Blocks, MOTIF_SLATE),
        ("edge", "Edge to edge", false, BentoMotif::Arcs, MOTIF_PLUM),
    ];
    let active_style_id = Some(id_at("np-style", if square { 0 } else { 1 }));
    let style_drop = droplet(
        ui,
        id("np-style-drop"),
        active_style_id,
        None,
        DropletStyle { radius: 16.0, fill: pill_active().lerp(surface(), 0.35), stroke: Some(accent().with_alpha(0.50)), gloss: 0.7 },
    );
    let mut cards: Vec<El<'a>> = Vec::with_capacity(2);
    for (i, (key, label, is_square, motif, tint)) in styles.into_iter().enumerate() {
        let me = id_at("np-style", i);
        if ui.clicked(me) && square != is_square {
            set_pref(&mut shell.settings, &["nowPlaying", "squarePlayer"], json!(is_square));
            set_pref(&mut shell.settings, &["nowPlaying", "playerStyle"], json!(key));
            *dirty = true;
        }
        let picked = square == is_square;
        let lit = ui.active_t(me, picked);
        let h = hover(ui, me);
        let bg = if picked && !style_drop.active_drawn {
            pill_active().lerp(surface(), 0.35)
        } else if picked {
            Color::TRANSPARENT
        } else {
            surface().lerp(surface_hover(), h * (1.0 - lit))
        };
        let stroke_c = if picked && !style_drop.active_drawn {
            accent().with_alpha(0.50)
        } else if picked {
            Color::TRANSPARENT
        } else {
            border_subtle().with_alpha(border_subtle().a * (1.0 - lit))
        };
        let picture = paint(move |p: &mut Painter<'_>, r: Rect| style_picture(p, r, is_square, cover)).w_full().h(84.0);
        let body = col()
            .w_full()
            .p(14.0)
            .gap(10.0)
            .child(picture)
            .child(
                row()
                    .justify_between()
                    .align_center()
                    .child(text(label, bold(14.0, text_secondary().lerp(text_color(), lit.max(h * 0.5)))))
                    .child_if(lit > 0.01, || icon("check", 15.0, accent().with_alpha(lit))),
            );
        cards.push(
            div()
                .id(me)
                .radius(16.0)
                .bg(bg)
                .stroke(1.5, stroke_c)
                .clip()
                .child(paint(move |p: &mut Painter<'_>, r: Rect| paint_bento_motif(p, r, motif, tint)).absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)))
                .child(body),
        );
    }
    let mut it = cards.into_iter();
    row()
        .w_full()
        .gap(12.0)
        .child(style_drop.layer)
        .child(it.next().unwrap().grow(1.0).w(0.0).min_w(0.0))
        .child(it.next().unwrap().grow(1.0).w(0.0).min_w(0.0))
}

// the cover on the left either filling its half and fading into the wash or as a small rounded square, and lyric lines on the right
fn style_picture(p: &mut Painter<'_>, r: Rect, square: bool, cover: Option<ImageId>) {
    let wash = Color::hex(0x161616);
    let empty = Color::hex(0x3a3a3a);
    p.scene.fill(r, 12.0, wash);
    let half = r.w * 0.5;
    if square {
        let side = (half * 0.6).min(r.h * 0.6);
        let card = Rect::new(r.x + (half - side) * 0.5, r.y + (r.h - side) * 0.5 - 6.0, side, side);
        match cover {
            Some(c) => p.scene.image(c, card, 4.0, 1.0),
            None => p.scene.fill(card, 4.0, empty),
        }
        p.scene.fill(Rect::new(card.x, card.bottom() + 6.0, side, 2.0), 1.0, Color::WHITE.with_alpha(0.35));
        p.scene.fill(Rect::new(card.x + side * 0.2, card.bottom() + 11.0, side * 0.6, 3.0), 1.5, Color::WHITE.with_alpha(0.6));
    } else {
        let left = Rect::new(r.x, r.y, half, r.h);
        // the middle of the square cover, cropped to the half it fills
        let a = left.w / left.h.max(1.0);
        let uv = if a >= 1.0 { [0.0, 0.5 - 0.5 / a, 1.0, 0.5 + 0.5 / a] } else { [0.5 - 0.5 * a, 0.0, 0.5 + 0.5 * a, 1.0] };
        match cover {
            Some(c) => p.scene.image_uv(c, left, uv, 12.0, 1.0),
            None => p.scene.fill(left, 12.0, empty),
        }
        let from = left.x + half * 0.5;
        p.scene.fill(Rect::new(from, r.y, left.right() - from + 1.0, r.h), 0.0, Fill::Linear { from: (from, 0.0), to: (left.right(), 0.0), start: Color::TRANSPARENT, end: wash });
        p.scene.fill(Rect::new(left.x + 10.0, r.bottom() - 14.0, half * 0.4, 3.0), 1.5, Color::WHITE.with_alpha(0.6));
    }
    // the square look's lyrics fade away down the side, the edge to edge ones rest at one strength
    let alphas = if square { [0.95, 0.45, 0.24, 0.1] } else { [0.95, 0.5, 0.36, 0.36] };
    let widths = [0.8, 0.95, 0.7, 0.85];
    let x = r.x + half + 12.0;
    for (k, alpha) in alphas.into_iter().enumerate() {
        let w = (r.right() - x - 12.0).max(0.0) * widths[k];
        p.scene.fill(Rect::new(x, r.y + r.h * 0.24 + k as f32 * 13.0, w, 5.0), 2.5, Color::WHITE.with_alpha(alpha));
    }
}

// app behaviour

fn render_behavior<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let data_saver = pref_bool(&shell.settings, &["behavior", "dataSaver"], false);
    let bg_restrict = background_restriction_enabled(&shell.settings);
    let ai_filter = super::settings_prefs::ai_filter_enabled(&shell.settings);

    let (r_data, f_data) = toggle_row(ui, id("bh-saver"), Some("download"), "Data saver", data_saver);
    let (r_bg, f_bg) = toggle_row(ui, id("bh-bg-restrict"), Some("clock"), "Background restriction", bg_restrict);
    let (r_exp, f_exp) = toggle_row(ui, id("bh-exp"), Some("close"), "Hide explicit songs on Home", shell.settings.hide_explicit);
    let (r_ai, f_ai) = toggle_row(ui, id("bh-ai"), Some("close"), "Filter AI-generated music", ai_filter);

    if f_data {
        set_pref(&mut shell.settings, &["behavior", "dataSaver"], json!(!data_saver));
        *dirty = true;
    }
    if f_bg {
        set_pref(&mut shell.settings, &["behavior", "backgroundRestriction"], json!(!bg_restrict));
        *dirty = true;
    }
    if f_exp {
        shell.settings.hide_explicit = !shell.settings.hide_explicit;
        *dirty = true;
    }
    if f_ai {
        set_pref(&mut shell.settings, &["behavior", "aiFilter"], json!(!ai_filter));
        *dirty = true;
    }

    let group = card_group()
        .child(language_row(shell, ui, dirty))
        .child(row_divider())
        .child(r_data)
        .child(row_divider())
        .child(r_bg)
        .child(row_divider())
        .child(low_power_row(shell, ui, dirty))
        .child(row_divider())
        .child(r_exp)
        .child(row_divider())
        .child(r_ai);
    #[cfg(any(target_os = "linux", windows))]
    let group = tray_rows(shell, ui, dirty, group);

    let mut marked: Vec<(String, String)> = shell.ai_artists.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    marked.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
    let mut ai_card = None;
    if !marked.is_empty() {
        let mut list = card_group();
        for (i, (key, name)) in marked.iter().enumerate() {
            let rm_id = id_at("bh-ai-rm", i);
            if ui.clicked(rm_id) {
                shell.backend.unmark_ai_artist(key.clone());
            }
            if i > 0 {
                list = list.child(row_divider());
            }
            list = list.child(
                row()
                    .w_full()
                    .min_h(44.0)
                    .px(16.0)
                    .py(8.0)
                    .gap(10.0)
                    .align_center()
                    .justify_between()
                    .child(text(name.clone(), bold(13.0, text_color()).lines(1)).grow(1.0).min_w(0.0))
                    .child(
                        row()
                            .id(rm_id)
                            .px(10.0)
                            .py(4.0)
                            .radius(999.0)
                            .bg(surface_hover())
                            .child(text("Unmark", bold(11.5, text_secondary()))),
                    ),
            );
        }
        ai_card = Some(
            col()
                .w_full()
                .child(section_title("Marked AI artists"))
                .child(list),
        );
    }

    col()
        .w_full()
        .child(page_title("App behaviour"))
        .child(group)
        .child_opt(ai_card)
}

// which graphics card draws the app, locked when there is only one to draw with
fn low_power_row<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let on = super::settings_prefs::low_power_gpu_enabled(&shell.settings);
    let wake = shell.wake.clone();
    // left on it can still be turned off, so a card that went away never traps the setting
    let locked = !on && shell.cards.has_choice(move || wake()) == Some(false);
    let note = if locked {
        "Natki can only use one graphics card here. Another one may be missing its driver."
    } else if on != shell.cards.low_power {
        "Quit Natki and open it again to apply"
    } else {
        "Lets the separate card rest. Motion may be less smooth."
    };
    let (row, flipped) = toggle_row_note(ui, id("bh-low-power"), Some("swap"), "Use the built-in GPU", (note, text_secondary()), on);
    if locked {
        return row.opacity(0.5);
    }
    if flipped {
        super::settings_prefs::set_low_power_gpu(&mut shell.settings, !on);
        *dirty = true;
    }
    row
}

// keep playing in the tray, and the gnome top bar buttons when gnome is the desktop
#[cfg(any(target_os = "linux", windows))]
fn tray_rows<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool, group: El<'a>) -> El<'a> {
    let close_to_tray = crate::shell::settings_prefs::close_to_tray_enabled(&shell.settings);
    let (r_tray, f_tray) = toggle_row(ui, id("bh-tray"), Some("winMin"), "Keep playing in tray when closed", close_to_tray);
    if f_tray {
        set_pref(&mut shell.settings, &["behavior", "closeToTray"], json!(!close_to_tray));
        *dirty = true;
    }
    let group = group.child(row_divider()).child(r_tray);
    #[cfg(windows)]
    {
        return group;
    }
    #[cfg(target_os = "linux")]
    {
    if !crate::gnome_panel::is_gnome_session() {
        return group;
    }
    let top_bar = crate::shell::settings_prefs::top_bar_controls_enabled(&shell.settings);
    let note = if top_bar && shell.top_bar_extension_active() {
        ("Active in your GNOME top bar", GREEN)
    } else if top_bar {
        ("Installed. Log out and back in once so GNOME can load it.", Color::hex(0xfbbf24))
    } else {
        ("Shows Natki, Previous, Play/Pause and Next in the top bar", text_secondary())
    };
    let (r_bar, f_bar) = toggle_row_note(ui, id("bh-topbar"), Some("play"), "Show playback buttons in top bar", note, top_bar);
    if f_bar {
        let next = !top_bar;
        set_pref(&mut shell.settings, &["behavior", "topBarControls"], json!(next));
        shell.set_top_bar_controls(next);
        *dirty = true;
    }
    group.child(row_divider()).child(r_bar)
    }
}

// customisation

fn render_appearance<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let panel_r = super::settings_prefs::panel_radius(&shell.settings);
    let mode = super::settings_prefs::theme_mode(&shell.settings).to_string();
    let cover_accent = super::settings_prefs::follows_cover(&shell.settings);
    let floating_island = super::settings_prefs::floating_island_enabled(&shell.settings);
    let blur = blur_enabled(&shell.settings);
    let el_blur = element_blur_enabled(&shell.settings);
    let anim = animations_enabled(&shell.settings);
    let sq = square_player(&shell.settings);
    let amb = shell.settings.animated_backgrounds;

    let mut theme_opts = vec![("monochrome", "Monochrome"), ("cover", "Cover colors")];
    if shell.offers_native_theme() {
        theme_opts.push(("native", "Native"));
    }
    let active_theme_id = theme_opts.iter().position(|(val, _)| *val == mode).map(|idx| id_at("ap-theme", idx));
    let theme_drop = droplet(ui, id("ap-theme-drop"), active_theme_id, None, DropletStyle::accent(999.0));
    let mut theme_pills = row().gap(6.0).wrap().justify_end().child(theme_drop.layer);
    for (idx, (val, label)) in theme_opts.into_iter().enumerate() {
        let me = id_at("ap-theme", idx);
        if ui.clicked(me) && val != mode {
            set_pref(&mut shell.settings, &["appearance", "themeMode"], json!(val));
            *dirty = true;
        }
        let active = val == mode;
        let act_t = ui.active_t(me, active);
        let h = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.94);
        let bg = if active && !theme_drop.active_drawn {
            accent()
        } else if active {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha((0.75 + 0.25 * h) * (1.0 - act_t))
        };
        theme_pills = theme_pills.child(
            row()
                .id(me)
                .h(30.0)
                .px(12.0)
                .radius(999.0)
                .center()
                .bg(bg)
                .scale(press)
                .child(text(label, bold(12.0, text_color().lerp(accent_ink(), act_t)).lines(1))),
        );
    }
    let theme_note = if mode == "native" {
        if shell.theme.native_loaded {
            "Synced with colors.json"
        } else {
            "colors.json not found, using the usual colors"
        }
    } else if mode == "monochrome" {
        "Pure black and white"
    } else {
        "The whole app takes the color of the song playing"
    };
    let theme_row = row()
        .w_full()
        .pad(12.0, 14.0, 12.0, 14.0)
        .gap(12.0)
        .align_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text("Theme", font(13.5, text_color()).lines(1)))
                .child(text(theme_note, font(11.5, text_tertiary()).lines(1))),
        )
        .child(theme_pills);

    let bar_pos = super::settings_prefs::player_bar_position(&shell.settings).to_string();
    let pos_opts = [("bottom", "Bottom"), ("bottom-left", "Bottom left"), ("bottom-right", "Bottom right"), ("top", "Top")];
    let (pos_pills, picked_pos) = choice_pills(ui, "ap-bar-pos", &pos_opts.map(|(_, label)| label), pos_opts.iter().position(|(val, _)| *val == bar_pos));
    if let Some(i) = picked_pos {
        set_pref(&mut shell.settings, &["appearance", "playerBarPosition"], json!(pos_opts[i].0));
        *dirty = true;
    }
    let bar_pos_row = row()
        .w_full()
        .pad(12.0, 14.0, 12.0, 14.0)
        .gap(12.0)
        .align_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text("Player bar position", font(13.5, text_color()).lines(1)))
                .child(text("Choose where the player bar sits", font(11.5, text_tertiary()).lines(1))),
        )
        .child(pos_pills);
    let rows_now = super::settings_prefs::island_rows(&shell.settings);
    let (rows_pills, picked_rows) = choice_pills(ui, "ap-island-rows", &["2", "3", "4", "5", "6"], ISLAND_ROWS.iter().position(|n| *n == rows_now));
    if let Some(i) = picked_rows {
        set_pref(&mut shell.settings, &["appearance", "islandRows"], json!(ISLAND_ROWS[i]));
        *dirty = true;
    }
    let island_rows_row = row()
        .w_full()
        .pad(12.0, 14.0, 12.0, 14.0)
        .gap(12.0)
        .align_center()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text("Up next songs shown", font(13.5, text_color()).lines(1)))
                .child(text("In the open floating player, scroll for up to 10", font(11.5, text_tertiary()).lines(2))),
        )
        .child(rows_pills.no_shrink());

    // cover colours always follow the song and monochrome never does, so the switch rests in both and keeps its choice.
    // it still answers for the old blue look someone had kept still, and turning it on there picks cover colours
    let tintable = mode == "native" || (mode == "cover" && !cover_accent);
    let (c_ca, f_ca) = bento_toggle_card(ui, id("ap-cover-accent"), BentoToggle {
            icon_name: "album",
            title: "Living cover accent",
            subtitle: if mode == "monochrome" {
                "Not used in Monochrome"
            } else if !tintable {
                "Always on with Cover colors"
            } else if cover_accent {
                "Matches current song"
            } else {
                "Fixed theme accent"
            },
            on: cover_accent,
            motif: BentoMotif::Arcs,
            tint: MOTIF_PLUM,
        });
    let c_ca = if tintable { c_ca } else { c_ca.opacity(0.68) };
    let (c_fi, f_fi) = bento_toggle_card(ui, id("ap-island"), BentoToggle {
            icon_name: "expand",
            title: "Floating player island",
            subtitle: if floating_island { "Floating frosted dock" } else { "Classic full-width bar" },
            on: floating_island,
            motif: BentoMotif::Pills,
            tint: MOTIF_SLATE,
        });
    let (c_sq, f_sq) = bento_toggle_card(ui, id("ap-square"), BentoToggle {
            icon_name: "album",
            title: "Square player",
            subtitle: if sq { "16px cover card" } else { "Edge dissolve" },
            on: sq,
            motif: BentoMotif::Blocks,
            tint: MOTIF_SLATE,
        });
    let (c_blur, f_blur) = bento_toggle_card(ui, id("ap-blur"), BentoToggle {
            icon_name: "expand",
            title: "Blur",
            subtitle: if blur { "Frosted glass (18px)" } else { "Solid matte" },
            on: blur,
            motif: BentoMotif::Arcs,
            tint: MOTIF_SAGE,
        });
    let (c_anim, f_anim) = bento_toggle_card(ui, id("ap-anim"), BentoToggle {
            icon_name: "play",
            title: "Animations",
            subtitle: if anim { "Springs & motion" } else { "Reduced motion" },
            on: anim,
            motif: BentoMotif::Pills,
            tint: MOTIF_PLUM,
        });
    let (c_amb, f_amb) = bento_toggle_card(ui, id("ap-amb"), BentoToggle {
            icon_name: "expand",
            title: "Ambient backdrop",
            subtitle: if amb { "Animated wash" } else { "Static backdrop" },
            on: amb,
            motif: BentoMotif::Grid,
            tint: MOTIF_AMBER,
        });

    let zoom = super::settings_prefs::ui_zoom(&shell.settings);
    const ZOOM_STEPS: [(&str, f32); 6] = [
        ("80%", 0.80),
        ("90%", 0.90),
        ("100%", 1.00),
        ("110%", 1.10),
        ("125%", 1.25),
        ("150%", 1.50),
    ];
    let active_zoom = ZOOM_STEPS
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (a.1 - zoom).abs().total_cmp(&(b.1 - zoom).abs()))
        .map(|(i, _)| i);
    for (i, &(_, val)) in ZOOM_STEPS.iter().enumerate() {
        if ui.clicked(id_at("ap-zoom-opt", i)) {
            super::settings_prefs::set_ui_zoom(&mut shell.settings, val);
            *dirty = true;
        }
    }
    let zoom_drop = droplet(
        ui,
        id("ap-zoom-drop"),
        active_zoom.map(|i| id_at("ap-zoom-opt", i)),
        None,
        DropletStyle::accent(8.0),
    );
    let mut zoom_bar = row()
        .w_full()
        .p(3.0)
        .gap(3.0)
        .radius(10.0)
        .bg(bg().with_alpha(0.55))
        .stroke(1.0, border_subtle())
        .child(zoom_drop.layer);
    for (i, &(label, _)) in ZOOM_STEPS.iter().enumerate() {
        let me = id_at("ap-zoom-opt", i);
        let on = active_zoom == Some(i);
        let h = hover(ui, me);
        let on_t = ui.active_t(me, on);
        let press = bounce(ui, me, 1.0, 0.95);
        let btn_bg = if on && !zoom_drop.active_drawn {
            accent()
        } else if on {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha(h * (1.0 - on_t))
        };
        zoom_bar = zoom_bar.child(
            row()
                .id(me)
                .grow(1.0)
                .h(30.0)
                .radius(8.0)
                .center()
                .bg(btn_bg)
                .scale(press)
                .child(text_raw(label, bold(11.5, text_secondary().lerp(accent_ink(), on_t)).lines(1))),
        );
    }
    let r_zoom = col()
        .w_full()
        .pad(10.0, 14.0, 12.0, 14.0)
        .gap(9.0)
        .child(
            row()
                .w_full()
                .justify_between()
                .align_center()
                .gap(8.0)
                .child(
                    row()
                        .gap(8.0)
                        .align_center()
                        .child(text("Interface zoom", font(13.5, text_color()).lines(1)))
                        .child(text_raw("Ctrl + / - / 0", mono(10.0, text_tertiary()).lines(1))),
                )
                .child(
                    row()
                        .px(8.0)
                        .py(2.0)
                        .radius(999.0)
                        .bg(surface_hover())
                        .stroke(1.0, border_subtle())
                        .child(text_raw(format!("{}%", (zoom * 100.0).round() as i32), mono(10.5, text_secondary()).lines(1))),
                ),
        )
        .child(zoom_bar);
    let (r_prad, prad_changed) = slider_row(ui, id("ap-prad"), "Panel rounding", format!("{} px", panel_r.round() as i32), panel_r, 0.0, 22.0, 2.0);
    let r_rad = coming_soon_row("album", "Cover rounding");
    let r_bq = blur_quality_row(shell, ui, dirty);
    let (r_eb, f_eb) = toggle_row(ui, id("ap-eb"), Some("lyrics"), "Soft blur on lyrics & sections", el_blur);
    let (r_hero, f_hero) = toggle_row(ui, id("ap-hero"), Some("home"), "Auto-advance Home hero", shell.settings.hero_auto_turn);
    let bento_home = super::settings_prefs::home_bento_enabled(&shell.settings);
    let (r_bento, f_bento) = toggle_row(ui, id("ap-bento"), Some("grid"), "Quick Resume Bento", bento_home);

    if f_ca && tintable {
        let (key, value) = if mode == "native" { ("coverAccent", json!(!cover_accent)) } else { ("themeMode", json!("cover")) };
        set_pref(&mut shell.settings, &["appearance", key], value);
        *dirty = true;
    }
    if f_fi {
        set_pref(&mut shell.settings, &["appearance", "floatingIsland"], json!(!floating_island));
        *dirty = true;
    }
    if f_sq {
        let next = !sq;
        set_pref(&mut shell.settings, &["nowPlaying", "squarePlayer"], json!(next));
        set_pref(&mut shell.settings, &["nowPlaying", "playerStyle"], json!(if next { "square" } else { "edge" }));
        *dirty = true;
    }
    if let Some(v) = prad_changed {
        crate::theme::set_panel_radius(v);
        set_pref(&mut shell.settings, &["appearance", "panelRadius"], json!(v));
        *dirty = true;
    }
    if f_hero {
        shell.settings.hero_auto_turn = !shell.settings.hero_auto_turn;
        *dirty = true;
    }
    if f_bento {
        set_pref(&mut shell.settings, &["appearance", "homeBento"], json!(!bento_home));
        *dirty = true;
    }
    if f_amb {
        shell.settings.animated_backgrounds = !shell.settings.animated_backgrounds;
        *dirty = true;
    }
    if f_blur {
        set_pref(&mut shell.settings, &["appearance", "blur"], json!(!blur));
        *dirty = true;
    }
    if f_eb {
        set_pref(&mut shell.settings, &["appearance", "elementBlur"], json!(!el_blur));
        *dirty = true;
    }
    if f_anim {
        set_pref(&mut shell.settings, &["appearance", "animations"], json!(!anim));
        *dirty = true;
    }

    col()
        .w_full()
        .child(page_title("Customisation"))
        .child(card_group().child(theme_row).child(row_divider()).child(bar_pos_row).child(row_divider()).child(island_rows_row))
        .child(section_title("Style"))
        .child(
            col()
                .w_full()
                .gap(12.0)
                .child(bento_row(c_ca, c_fi))
                .child(bento_row(c_sq, c_blur))
                .child(bento_row(c_anim, c_amb)),
        )
        .child(section_title("Fine-tuning"))
        .child(
            card_group()
                .child(r_zoom)
                .child(row_divider())
                .child(r_prad)
                .child(row_divider())
                .child(r_rad)
                .child(row_divider())
                .child(r_bq)
                .child(row_divider())
                .child(r_eb)
                .child(row_divider())
                .child(r_bento)
                .child(row_divider())
                .child(r_hero),
        )
}

// a row of pills where one is picked, and which other one was just clicked
pub(super) fn choice_pills<'a>(ui: &mut Ui, group: &'static str, labels: &[&'static str], active: Option<usize>) -> (El<'a>, Option<usize>) {
    let drop = droplet(ui, id_at(group, usize::MAX), active.map(|i| id_at(group, i)), None, DropletStyle::accent(999.0));
    let mut pills = row().gap(6.0).wrap().justify_end().child(drop.layer);
    let mut picked = None;
    for (i, label) in labels.iter().copied().enumerate() {
        let me = id_at(group, i);
        let on = active == Some(i);
        if ui.clicked(me) && !on {
            picked = Some(i);
        }
        let act_t = ui.active_t(me, on);
        let h = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.94);
        let bg = if on && !drop.active_drawn {
            accent()
        } else if on {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha((0.75 + 0.25 * h) * (1.0 - act_t))
        };
        pills = pills.child(
            row()
                .id(me)
                .h(30.0)
                .px(11.0)
                .radius(999.0)
                .center()
                .bg(bg)
                .scale(press)
                .child(text(label, bold(12.0, text_color().lerp(accent_ink(), act_t)).lines(1))),
        );
    }
    (pills, picked)
}

// switches the app's language and whatever on screen depends on it, saving is left to the caller
pub(super) fn set_language(shell: &mut Shell, value: &str) {
    set_pref(&mut shell.settings, &["behavior", "language"], json!(value));
    crate::i18n::set_choice(value);
    // korean lyrics drop their romanised line in korean, so the song playing now loads its lyrics again
    if let (Some(song), super::LyricsState::Found(_)) = (shell.current.clone(), &shell.lyrics) {
        let pick = crate::backend::LyricsPick::from_source(shell.lyrics_source.as_ref());
        shell.backend.lyrics(song, pick);
    }
}

// the app's language: the computer's own, or one of ours whatever the computer uses
fn language_row<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let opts = crate::i18n::CHOICES;
    let current = super::settings_prefs::language(&shell.settings).to_string();
    let active_id = opts.iter().position(|(value, _)| *value == current).map(|idx| id_at("bh-lang", idx));
    let lang_drop = droplet(ui, id("bh-lang-drop"), active_id, None, DropletStyle::accent(999.0));
    let mut pills = row().gap(6.0).wrap().justify_end().child(lang_drop.layer);
    for (idx, (value, label)) in opts.into_iter().enumerate() {
        let me = id_at("bh-lang", idx);
        if ui.clicked(me) && value != current {
            set_language(shell, value);
            *dirty = true;
        }
        let active = value == current;
        let act_t = ui.active_t(me, active);
        let h = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.94);
        let bg = if active && !lang_drop.active_drawn {
            accent()
        } else if active {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha((0.75 + 0.25 * h) * (1.0 - act_t))
        };
        pills = pills.child(
            row()
                .id(me)
                .h(30.0)
                .px(12.0)
                .radius(999.0)
                .center()
                .bg(bg)
                .scale(press)
                .child(text(label, bold(12.0, text_color().lerp(accent_ink(), act_t)).lines(1))),
        );
    }
    let copy = col().grow(1.0).min_w(80.0).child(text("Language", bold(14.0, text_color())));
    row().w_full().min_h(52.0).px(14.0).py(10.0).gap(13.0).child(light_badge("info")).child(copy).child(pills)
}

// three pills for how sharp blurs are, with a line under saying what the picked one costs
fn blur_quality_row<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let opts = [(BlurQuality::UltraLow, "ultraLow", "Ultra low"), (BlurQuality::Low, "low", "Low"), (BlurQuality::High, "high", "High")];
    let current = blur_quality(&shell.settings);
    let active_id = opts.iter().position(|(quality, _, _)| *quality == current).map(|idx| id_at("ap-bq", idx));
    let bq_drop = droplet(ui, id("ap-bq-drop"), active_id, None, DropletStyle::accent(999.0));
    let mut pills = row().gap(6.0).child(bq_drop.layer);
    for (idx, (quality, value, label)) in opts.into_iter().enumerate() {
        let me = id_at("ap-bq", idx);
        if ui.clicked(me) && quality != current {
            set_pref(&mut shell.settings, &["appearance", "blurQuality"], json!(value));
            *dirty = true;
        }
        let active = quality == current;
        let act_t = ui.active_t(me, active);
        let h = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.94);
        let bg = if active && !bq_drop.active_drawn {
            accent()
        } else if active {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha((0.75 + 0.25 * h) * (1.0 - act_t))
        };
        pills = pills.child(
            row()
                .id(me)
                .h(30.0)
                .px(12.0)
                .radius(999.0)
                .center()
                .bg(bg)
                .scale(press)
                .child(text(label, bold(12.0, text_color().lerp(accent_ink(), act_t)).lines(1))),
        );
    }
    let note = match current {
        BlurQuality::UltraLow => "Lightest, for older computers",
        BlurQuality::Low => "Balanced look and speed",
        BlurQuality::High => "Smoothest, uses more of the GPU",
    };
    let copy = col().grow(1.0).min_w(0.0).gap(3.0).child(text("Blur quality", bold(14.0, text_color()))).child(text(note, font(12.5, text_secondary())));
    row().w_full().min_h(52.0).px(14.0).py(10.0).gap(13.0).child(light_badge("expand")).child(copy).child(pills)
}

// storage

fn render_storage<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    if ui.clicked(id("st-clear")) {
        shell.backend.clear_cache();
    }
    if ui.clicked(id("st-export")) {
        shell.backend.prepare_backup_export();
    }
    if ui.clicked(id("st-import")) {
        shell.backend.pick_backup_import();
    }
    let mut restore_path: Option<String> = None;
    for (idx, entry) in shell.backup_ui.auto_backups.iter().enumerate() {
        if ui.clicked(id_at("st-auto-bk", idx)) {
            restore_path = Some(entry.path.clone());
        }
    }
    if let Some(path) = restore_path {
        shell.backend.preview_backup_path(path);
    }
    if ui.clicked(id("st-dl-all")) {
        shell.offline_clear_armed = false;
        if shell.offline_active.is_empty() {
            shell.backend.download_all_library(high_quality_stream(&shell.settings));
        } else {
            shell.backend.cancel_all_downloads();
        }
    }
    if ui.clicked(id("st-dl-dir")) {
        shell.offline_clear_armed = false;
        shell.backend.pick_downloads_dir();
    }
    if ui.clicked(id("st-dl-verify")) {
        shell.offline_clear_armed = false;
        shell.backend.verify_offline();
    }
    if ui.clicked(id("st-dl-clear")) {
        if shell.offline_clear_armed {
            shell.offline_clear_armed = false;
            shell.backend.clear_offline(true);
        } else {
            shell.offline_clear_armed = true;
        }
    }
    let smart_cfg = natki_core::offline::smart_config_from_settings(&shell.settings);
    let mut smart_changed = None;
    let (smart_row, smart_flag) = toggle_row(ui, id("st-smart-on"), Some("download"), "Smart downloads", smart_cfg.enabled);
    if smart_flag {
        set_pref(&mut shell.settings, &["storage", "smartDownloads", "enabled"], json!(!smart_cfg.enabled));
        smart_changed = Some(!smart_cfg.enabled);
    }
    for &limit in &[50u64, 100, 200, 500] {
        if ui.clicked(id_at("st-smart-songs", limit as usize)) {
            set_pref(&mut shell.settings, &["storage", "smartDownloads", "maxSongs"], json!(limit));
            smart_changed = Some(smart_cfg.enabled);
        }
    }
    for &cap_mb in &[512u64, 1024, 2048, 4096] {
        if ui.clicked(id_at("st-smart-mb", cap_mb as usize)) {
            set_pref(&mut shell.settings, &["storage", "smartDownloads", "maxMb"], json!(cap_mb));
            smart_changed = Some(smart_cfg.enabled);
        }
    }
    for (idx, src) in [
        natki_core::offline::SmartSource::Both,
        natki_core::offline::SmartSource::RecentOnly,
        natki_core::offline::SmartSource::LikedOnly,
    ]
    .into_iter()
    .enumerate()
    {
        if ui.clicked(id_at("st-smart-src", idx)) {
            set_pref(&mut shell.settings, &["storage", "smartDownloads", "source"], json!(src.as_pref()));
            smart_changed = Some(smart_cfg.enabled);
        }
    }
    if smart_changed.is_some() {
        shell.smart_clear_armed = false;
        shell.backend.update_settings(shell.settings.clone());
    }
    if ui.clicked(id("st-smart-run")) {
        shell.smart_clear_armed = false;
        shell.backend.run_smart_downloads_now();
    }
    if ui.clicked(id("st-smart-clear")) {
        if shell.smart_clear_armed {
            shell.smart_clear_armed = false;
            shell.backend.clear_smart_downloads();
        } else {
            shell.smart_clear_armed = true;
        }
    }
    let smart_cfg = natki_core::offline::smart_config_from_settings(&shell.settings);
    let st = shell.storage;
    let stat_box = |label: &'static str, value: String| {
        col()
            .grow(1.0)
            .w(0.0)
            .min_w(132.0)
            .p(14.0)
            .radius(22.0)
            .bg(surface())
            .gap(4.0)
            .child(text(label, font(12.0, text_secondary())))
            .child(text(value, bold(18.0, text_color()).lines(1)))
    };

    let offline_summary = if st.offline_tracks == 1 {
        format!("1 · {}", format_bytes(st.offline_bytes))
    } else {
        format!("{} · {}", st.offline_tracks, format_bytes(st.offline_bytes))
    };

    // as tall as each other, whichever label takes two lines
    let stats_row = div()
        .flex_row()
        .w_full()
        .wrap()
        .gap(10.0)
        .child(stat_box("Library DB", format_bytes(st.library_bytes)))
        .child(stat_box("Local Audio", format_bytes(st.local_bytes)))
        .child(stat_box("Playlist Covers", format_bytes(st.covers_bytes)))
        .child(stat_box("Offline Downloads", offline_summary));

    let dl_dir = if shell.offline_dir.is_empty() {
        "~/Music/Natki/Downloads".to_string()
    } else {
        shell.offline_dir.clone()
    };
    let armed = shell.offline_clear_armed;
    let smart_armed = shell.smart_clear_armed;
    let active_dl = shell.offline_active.len();
    let breakdown = format!(
        "Manual: {} ({}) · Smart: {} ({})",
        st.manual_tracks,
        format_bytes(st.manual_bytes),
        st.smart_tracks,
        format_bytes(st.smart_bytes),
    );
    let breakdown = crate::i18n::tr(breakdown.into()).into_owned();
    let choice_pill = |ui: &mut Ui, me: crate::ui::Id, label: &'static str, on: bool, drop_drawn: bool| {
        let lit = hover(ui, me);
        let on_t = ui.active_t(me, on);
        let press = bounce(ui, me, 1.0, 0.96);
        let bg = if on && !drop_drawn {
            pill_active()
        } else if on {
            Color::TRANSPARENT
        } else {
            surface().lerp(surface_hover(), lit).with_alpha(1.0 - on_t)
        };
        let stroke_c = if on && !drop_drawn {
            border_glass()
        } else if on {
            Color::TRANSPARENT
        } else {
            border_subtle().with_alpha(border_subtle().a * (1.0 - on_t))
        };
        row()
            .id(me)
            .h(30.0)
            .px(12.0)
            .radius(15.0)
            .center()
            .no_shrink()
            .bg(bg)
            .stroke(1.0, stroke_c)
            .scale(press)
            .child(text(label, bold(12.0, text_secondary().lerp(text_color(), on_t.max(lit * 0.5)))))
    };

    let mut smart_card = card_group()
        .pad(14.0, 14.0, 14.0, 14.0)
        .gap(12.0)
        .child(smart_row)
        .child(text(
            "Automatically caches your recent and liked songs in the background and replaces least-played Smart tracks when full. Manual downloads are never removed.",
            font(12.0, text_secondary()).line_height(1.35),
        ))
        .child(text_raw(breakdown, font(12.0, text_tertiary())));

    if smart_cfg.enabled {
        let songs_active = [50, 100, 200, 500].contains(&smart_cfg.max_songs).then(|| id_at("st-smart-songs", smart_cfg.max_songs));
        let songs_drop = droplet(ui, id("st-smart-songs-drop"), songs_active, None, DropletStyle::pill(15.0));
        let song_pills = row()
            .w_full()
            .wrap()
            .gap(8.0)
            .align_center()
            .child(songs_drop.layer)
            .child(choice_pill(ui, id_at("st-smart-songs", 50), "50", smart_cfg.max_songs == 50, songs_drop.active_drawn))
            .child(choice_pill(ui, id_at("st-smart-songs", 100), "100", smart_cfg.max_songs == 100, songs_drop.active_drawn))
            .child(choice_pill(ui, id_at("st-smart-songs", 200), "200", smart_cfg.max_songs == 200, songs_drop.active_drawn))
            .child(choice_pill(ui, id_at("st-smart-songs", 500), "500", smart_cfg.max_songs == 500, songs_drop.active_drawn));
        let mb_active = [512, 1024, 2048, 4096].contains(&smart_cfg.max_mb).then(|| id_at("st-smart-mb", smart_cfg.max_mb as usize));
        let mb_drop = droplet(ui, id("st-smart-mb-drop"), mb_active, None, DropletStyle::pill(15.0));
        let mb_pills = row()
            .w_full()
            .wrap()
            .gap(8.0)
            .align_center()
            .child(mb_drop.layer)
            .child(choice_pill(ui, id_at("st-smart-mb", 512), "512 MB", smart_cfg.max_mb == 512, mb_drop.active_drawn))
            .child(choice_pill(ui, id_at("st-smart-mb", 1024), "1 GB", smart_cfg.max_mb == 1024, mb_drop.active_drawn))
            .child(choice_pill(ui, id_at("st-smart-mb", 2048), "2 GB", smart_cfg.max_mb == 2048, mb_drop.active_drawn))
            .child(choice_pill(ui, id_at("st-smart-mb", 4096), "4 GB", smart_cfg.max_mb == 4096, mb_drop.active_drawn));
        let src_idx = match smart_cfg.source {
            natki_core::offline::SmartSource::Both => 0,
            natki_core::offline::SmartSource::RecentOnly => 1,
            natki_core::offline::SmartSource::LikedOnly => 2,
        };
        let src_drop = droplet(ui, id("st-smart-src-drop"), Some(id_at("st-smart-src", src_idx)), None, DropletStyle::pill(15.0));
        let src_pills = row()
            .w_full()
            .wrap()
            .gap(8.0)
            .align_center()
            .child(src_drop.layer)
            .child(choice_pill(ui, id_at("st-smart-src", 0), "Recent & Liked", src_idx == 0, src_drop.active_drawn))
            .child(choice_pill(ui, id_at("st-smart-src", 1), "Recently played", src_idx == 1, src_drop.active_drawn))
            .child(choice_pill(ui, id_at("st-smart-src", 2), "Liked songs", src_idx == 2, src_drop.active_drawn));
        smart_card = smart_card
            .child(col().gap(6.0).child(text("Song limit", bold(12.5, text_color()))).child(song_pills))
            .child(col().gap(6.0).child(text("Storage cap", bold(12.5, text_color()))).child(mb_pills))
            .child(col().gap(6.0).child(text("Priority source", bold(12.5, text_color()))).child(src_pills));
    }

    smart_card = smart_card.child(
        row()
            .w_full()
            .wrap()
            .gap(10.0)
            .child_if(smart_cfg.enabled, || action_pill(ui, id("st-smart-run"), "Update Smart Cache", false, false))
            .child_if(st.smart_tracks > 0 || smart_cfg.enabled, || {
                action_pill(
                    ui,
                    id("st-smart-clear"),
                    if smart_armed { "Confirm Clear Smart" } else { "Clear Smart Downloads" },
                    smart_armed,
                    false,
                )
            }),
    );

    let mut maintenance_card = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(12.0).child(
        row()
            .w_full()
            .wrap()
            .gap(10.0)
            .child(action_pill(ui, id("st-clear"), "Clear Cache", false, false))
            .child(action_pill(ui, id("st-export"), "Export backup", false, false))
            .child(action_pill(ui, id("st-import"), "Import backup", false, false)),
    );
    if !shell.backup_ui.auto_backups.is_empty() {
        maintenance_card = maintenance_card
            .child(row_divider())
            .child(text("Recent safety snapshots", bold(12.5, text_secondary())));
        for (idx, entry) in shell.backup_ui.auto_backups.iter().take(5).enumerate() {
            let when = super::backup_sheet::format_timestamp_ms(entry.created_at);
            let meta = if when.is_empty() {
                format_bytes(entry.bytes)
            } else {
                format!("{when} · {}", format_bytes(entry.bytes))
            };
            maintenance_card = maintenance_card.child(
                row()
                    .w_full()
                    .align_center()
                    .gap(10.0)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text_raw(entry.reason.clone(), bold(13.0, text_color()).lines(1)))
                            .child(text_raw(meta, font(11.5, text_tertiary()).lines(1))),
                    )
                    .child(action_pill(ui, id_at("st-auto-bk", idx), "Preview", false, false)),
            );
        }
    }

    if ui.clicked(id("st-doctor-scan")) {
        shell.settings_ui.doctor_busy = true;
        shell.backend.diagnose_library();
    }
    if ui.clicked(id("st-doctor-fix")) {
        shell.settings_ui.doctor_busy = true;
        shell.backend.repair_library();
    }
    let doctor_card = {
        let busy = shell.settings_ui.doctor_busy;
        let rep = shell.settings_ui.doctor_report;
        let total = rep.map(|r| r.total_issues()).unwrap_or(0);
        let status_line = if busy {
            crate::i18n::tr_str("Scanning library...").to_string()
        } else if let Some(r) = rep {
            if r.total_issues() == 0 {
                crate::i18n::tr_str("No issues found.").to_string()
            } else {
                let mut parts = Vec::new();
                if r.duplicate_entries > 0 {
                    parts.push(crate::i18n::tr(format!("{} duplicates", r.duplicate_entries).into()).into_owned());
                }
                if r.dangling_song_refs > 0 {
                    parts.push(crate::i18n::tr(format!("{} broken refs", r.dangling_song_refs).into()).into_owned());
                }
                if r.missing_local_files > 0 {
                    parts.push(crate::i18n::tr(format!("{} missing files", r.missing_local_files).into()).into_owned());
                }
                if r.empty_folders > 0 {
                    parts.push(crate::i18n::tr(format!("{} empty folders", r.empty_folders).into()).into_owned());
                }
                parts.join(" · ")
            }
        } else {
            crate::i18n::tr_str("Scan for duplicates, broken links, missing local files, and empty folders.").to_string()
        };
        card_group()
            .pad(14.0, 14.0, 14.0, 14.0)
            .gap(12.0)
            .child(
                col()
                    .gap(3.0)
                    .child(text("Library health", bold(13.5, text_color())))
                    .child(text_raw(status_line, font(12.0, if total > 0 { accent() } else { text_secondary() }).lines(2))),
            )
            .child(
                row()
                    .w_full()
                    .wrap()
                    .gap(10.0)
                    .child(action_pill(ui, id("st-doctor-scan"), "Scan library", false, false))
                    .child_if(total > 0 && !busy, || action_pill(ui, id("st-doctor-fix"), "Fix issues", false, true)),
            )
    };

    col()
        .w_full()
        .child(page_title("Storage"))
        .child(stats_row)
        .child(section_title("Offline Downloads"))
        .child(
            card_group().pad(14.0, 14.0, 14.0, 14.0).gap(12.0)
                .child(
                    col()
                        .gap(3.0)
                        .child(text("Downloads folder", bold(13.5, text_color())))
                        .child(text_raw(dl_dir, font(12.0, text_secondary()).lines(2))),
                )
                .child(
                    row()
                        .w_full()
                        .wrap()
                        .gap(10.0)
                        .child(action_pill(
                            ui,
                            id("st-dl-all"),
                            if active_dl > 0 {
                                crate::i18n::tr(format!("Cancel Downloads ({active_dl})").into()).into_owned()
                            } else {
                                crate::i18n::tr_str("Download All Library").to_string()
                            },
                            active_dl > 0,
                            false,
                        ))
                        .child(action_pill(ui, id("st-dl-dir"), "Change Folder", false, false))
                        .child(action_pill(ui, id("st-dl-verify"), "Verify / Rescan", false, false))
                        .child(action_pill(
                            ui,
                            id("st-dl-clear"),
                            if armed { "Confirm Clear" } else { "Clear Downloads" },
                            true,
                            false,
                        )),
                ),
        )
        .child(section_title("Smart Downloads"))
        .child(smart_card)
        .child(section_title("Library Doctor"))
        .child(doctor_card)
        .child(section_title("Maintenance & Backups"))
        .child(maintenance_card)
}

// local music

fn render_local<'a>(shell: &mut Shell, ui: &mut Ui, _dirty: &mut bool) -> El<'a> {
    if ui.clicked(id("loc-add")) {
        shell.backend.pick_music_folder();
    }
    if ui.clicked(id("loc-files")) {
        shell.backend.pick_local_files();
    }
    if ui.clicked(id("loc-scan-os")) {
        shell.backend.scan_os_local();
    }
    if ui.clicked(id("loc-rescan")) {
        shell.backend.rescan_local();
    }
    let mut remove_folder = None;
    for (idx, folder) in shell.settings.shared_folders.iter().enumerate() {
        if ui.clicked(id_at("loc-rm", idx)) {
            remove_folder = Some(folder.clone());
        }
    }
    if let Some(folder) = remove_folder {
        shell.backend.remove_local_folder(folder);
    }
    let mut remove_file = None;
    for (idx, file) in shell.settings.local_files.iter().enumerate() {
        if ui.clicked(id_at("loc-file-rm", idx)) {
            remove_file = Some(file.clone());
        }
    }
    if let Some(file) = remove_file {
        shell.backend.remove_local_file(file);
    }

    let mut list = card_group();
    if shell.settings.shared_folders.is_empty() {
        list = list.child(text("No folders added — songs are played straight from disk without copying", font(13.0, text_secondary())).p(14.0));
    } else {
        for (idx, folder) in shell.settings.shared_folders.iter().enumerate() {
            if idx > 0 {
                list = list.child(row_divider());
            }
            list = list.child(
                row()
                    .w_full()
                    .px(14.0)
                    .py(10.0)
                    .gap(10.0)
                    .child(light_badge("folder"))
                    .child(text(folder.clone(), font(13.0, text_color()).lines(1)).grow(1.0).min_w(0.0))
                    .child(action_pill(ui, id_at("loc-rm", idx), "Remove", true, false)),
            );
        }
    }

    let mut out = col()
        .w_full()
        .child(page_title("Local music"))
        .child(
            row()
                .w_full()
                .wrap()
                .gap(10.0)
                .margin(0.0, 0.0, 14.0, 0.0)
                .child(action_pill(ui, id("loc-add"), "Add folder", false, true))
                .child(action_pill(ui, id("loc-files"), "Import songs", false, false))
                .child(action_pill(ui, id("loc-scan-os"), "Scan whole OS", false, false))
                .child(action_pill(ui, id("loc-rescan"), "Rescan now", false, false)),
        )
        .child(section_title("Watched folders"))
        .child(list);

    if !shell.settings.local_files.is_empty() {
        let mut files = card_group();
        for (idx, file) in shell.settings.local_files.iter().enumerate() {
            if idx > 0 {
                files = files.child(row_divider());
            }
            let name = std::path::Path::new(file)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(file.as_str())
                .to_string();
            files = files.child(
                row()
                    .w_full()
                    .px(14.0)
                    .py(10.0)
                    .gap(10.0)
                    .child(light_badge("music"))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(name, font(13.0, text_color()).lines(1)))
                            .child(text(file.clone(), font(11.0, text_secondary()).lines(1))),
                    )
                    .child(action_pill(ui, id_at("loc-file-rm", idx), "Remove", true, false)),
            );
        }
        out = out.child(section_title("Imported files")).child(files);
    }
    out
}

// advanced

fn render_advanced<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool, reset_defaults: &mut bool) -> El<'a> {
    let providers = shell.settings.provider_metas();

    // handle provider reorder / enable clicks
    for (idx, p) in providers.iter().enumerate() {
        if ui.clicked(id_at("prov-up", idx)) && idx > 0 {
            let mut order: Vec<String> = providers.iter().map(|m| m.id.clone()).collect();
            order.swap(idx, idx - 1);
            shell.settings.lyrics_provider_order = order;
            *dirty = true;
        }
        if ui.clicked(id_at("prov-dn", idx)) && idx + 1 < providers.len() {
            let mut order: Vec<String> = providers.iter().map(|m| m.id.clone()).collect();
            order.swap(idx, idx + 1);
            shell.settings.lyrics_provider_order = order;
            *dirty = true;
        }
        if ui.clicked(id_at("prov-tog", idx)) {
            if p.enabled {
                if !shell.settings.lyrics_providers_disabled.contains(&p.id) {
                    shell.settings.lyrics_providers_disabled.push(p.id.clone());
                }
            } else {
                shell.settings.lyrics_providers_disabled.retain(|x| x != &p.id);
            }
            *dirty = true;
        }
    }

    let providers = shell.settings.provider_metas();
    let mut prov_group = card_group();
    for (idx, p) in providers.iter().enumerate() {
        if idx > 0 {
            prov_group = prov_group.child(row_divider());
        }
        let btn = |ui: &mut Ui, me: Id, sym: &'static str, disabled: bool| {
            let h = if disabled { 0.0 } else { hover(ui, me) };
            row()
                .id(me)
                .size(28.0, 28.0)
                .radius(8.0)
                .center()
                .bg(if disabled { surface() } else { surface_hover().lerp(pill_active(), h) })
                .child(text(sym, bold(13.0, if disabled { text_tertiary() } else { text_color() })))
        };
        let info = col().grow(1.0).min_w(0.0).child(text(format!("{}. {}", idx + 1, p.display_name), bold(13.5, text_color())));
        let tog_id = id_at("prov-tog", idx);
        prov_group = prov_group.child(
            row()
                .w_full()
                .px(14.0)
                .py(9.0)
                .gap(8.0)
                .child(info)
                .child(btn(ui, id_at("prov-up", idx), "↑", idx == 0))
                .child(btn(ui, id_at("prov-dn", idx), "↓", idx + 1 >= providers.len()))
                .child(div().id(tog_id).child(toggle_switch(ui, tog_id, p.enabled))),
        );
    }

    // the phone's override lyrics sorting, off lets the source with the most features win and on lets this order decide
    let order_first = pref_bool(&shell.settings, &["nowPlaying", "lyricsOrderOverride"], false);
    let (r_order, f_order) = toggle_row(ui, id("adv-lyrics-order"), None, "Use my source order", order_first);
    if f_order {
        set_pref(&mut shell.settings, &["nowPlaying", "lyricsOrderOverride"], json!(!order_first));
        *dirty = true;
    }
    let show_toast = pref_bool(&shell.settings, &["advanced", "showStreamSourceToast"], false);
    let (r_toast, f_toast) = toggle_row(ui, id("adv-toast"), None, "Show where songs play from", show_toast);
    if f_toast {
        set_pref(&mut shell.settings, &["advanced", "showStreamSourceToast"], json!(!show_toast));
        *dirty = true;
    }
    if !shell.settings_ui.proxy_synced {
        shell.settings_ui.proxy_host = network_proxy_host_port(&shell.settings).to_string();
        shell.settings_ui.proxy_user = network_proxy_user(&shell.settings).to_string();
        shell.settings_ui.proxy_pass = network_proxy_pass(&shell.settings).to_string();
        shell.settings_ui.potoken_url = network_potoken_url(&shell.settings).to_string();
        shell.settings_ui.proxy_synced = true;
    }

    let ip_ver = network_ip_version(&shell.settings);
    let ip_idx = match ip_ver {
        "v4" => 1,
        "v6" => 2,
        _ => 0,
    };
    for (i, val) in ["auto", "v4", "v6"].into_iter().enumerate() {
        if ui.clicked(id_at("adv-ip", i)) && i != ip_idx {
            set_pref(&mut shell.settings, &["network", "ipVersion"], json!(val));
            *dirty = true;
        }
    }
    let ip_idx = match network_ip_version(&shell.settings) {
        "v4" => 1,
        "v6" => 2,
        _ => 0,
    };

    let proxy_on = network_proxy_enabled(&shell.settings);
    let (r_proxy_tog, f_proxy_tog) = toggle_row(ui, id("adv-proxy-tog"), None, "Use proxy", proxy_on);
    if f_proxy_tog {
        set_pref(&mut shell.settings, &["network", "proxyEnabled"], json!(!proxy_on));
        shell.settings_ui.proxy_status = None;
        *dirty = true;
    }
    let proxy_on = network_proxy_enabled(&shell.settings);
    let scheme_idx = usize::from(network_proxy_scheme(&shell.settings) == "socks5");
    if proxy_on {
        for (i, val) in ["http", "socks5"].into_iter().enumerate() {
            if ui.clicked(id_at("adv-proxy-scheme", i)) && i != scheme_idx {
                set_pref(&mut shell.settings, &["network", "proxyScheme"], json!(val));
                shell.settings_ui.proxy_status = None;
                *dirty = true;
            }
        }
    }
    let scheme_idx = usize::from(network_proxy_scheme(&shell.settings) == "socks5");

    let mut proxy_fields: Option<El<'a>> = None;
    if proxy_on {
        let (host_el, host_edited, _) = text_field(
            ui,
            id("adv-proxy-host"),
            &mut shell.settings_ui.proxy_host,
            TextFieldOpts { placeholder: "127.0.0.1:7890", max_len: 128, ..TextFieldOpts::default() },
        );
        let (user_el, user_edited, _) = text_field(
            ui,
            id("adv-proxy-user"),
            &mut shell.settings_ui.proxy_user,
            TextFieldOpts { placeholder: "Username", max_len: 128, ..TextFieldOpts::default() },
        );
        let (pass_el, pass_edited, _) = text_field(
            ui,
            id("adv-proxy-pass"),
            &mut shell.settings_ui.proxy_pass,
            TextFieldOpts { placeholder: "Password", max_len: 128, masked: true, ..TextFieldOpts::default() },
        );
        if host_edited {
            set_pref(&mut shell.settings, &["network", "proxyHostPort"], json!(shell.settings_ui.proxy_host.trim()));
            shell.settings_ui.proxy_status = None;
            *dirty = true;
        }
        if user_edited {
            set_pref(&mut shell.settings, &["network", "proxyUser"], json!(shell.settings_ui.proxy_user.trim()));
            shell.settings_ui.proxy_status = None;
            *dirty = true;
        }
        if pass_edited {
            set_pref(&mut shell.settings, &["network", "proxyPass"], json!(shell.settings_ui.proxy_pass));
            shell.settings_ui.proxy_status = None;
            *dirty = true;
        }
        if ui.clicked(id("adv-proxy-test")) && !shell.settings_ui.proxy_testing {
            let cfg = ProxyConfig {
                enabled: true,
                scheme: if scheme_idx == 1 { ProxyScheme::Socks5 } else { ProxyScheme::Http },
                host_port: shell.settings_ui.proxy_host.trim().to_string(),
                username: shell.settings_ui.proxy_user.trim().to_string(),
                password: shell.settings_ui.proxy_pass.clone(),
            };
            shell.settings_ui.proxy_testing = true;
            shell.settings_ui.proxy_status = None;
            shell.backend.test_proxy(cfg);
        }
        let status_el = if shell.settings_ui.proxy_testing {
            Some(text("Testing…", font(12.5, text_secondary())))
        } else {
            shell.settings_ui.proxy_status.as_ref().map(|res| match res {
                Ok(ms) => text(format!("OK · {ms} ms"), bold(12.5, GREEN)),
                Err(e) => text(crate::i18n::tr(e.as_str().into()).into_owned(), font(12.0, DANGER).lines(2)),
            })
        };
        let mut test_row = row()
            .w_full()
            .gap(10.0)
            .align_center()
            .child(action_pill(ui, id("adv-proxy-test"), "Test proxy", false, false));
        if let Some(st) = status_el {
            test_row = test_row.child(st.grow(1.0).min_w(0.0));
        }
        proxy_fields = Some(
            col()
                .w_full()
                .px(14.0)
                .py(10.0)
                .gap(8.0)
                .child(filter_capsule(ui, "adv-proxy-scheme", &["HTTP", "SOCKS5"], scheme_idx))
                .child(host_el)
                .child(row().w_full().gap(8.0).child(user_el.grow(1.0).min_w(0.0)).child(pass_el.grow(1.0).min_w(0.0)))
                .child(test_row),
        );
    }

    let (pot_el, pot_edited, _) = text_field(
        ui,
        id("adv-potoken-url"),
        &mut shell.settings_ui.potoken_url,
        TextFieldOpts { placeholder: "http://127.0.0.1:4416", max_len: 256, ..TextFieldOpts::default() },
    );
    if pot_edited {
        set_pref(&mut shell.settings, &["network", "potokenUrl"], json!(shell.settings_ui.potoken_url.trim()));
        shell.settings_ui.potoken_status = None;
        *dirty = true;
    }
    if ui.clicked(id("adv-potoken-test")) && !shell.settings_ui.potoken_testing {
        let url = shell.settings_ui.potoken_url.trim().to_string();
        shell.settings_ui.potoken_testing = true;
        shell.settings_ui.potoken_status = None;
        shell.backend.test_potoken(url);
    }
    let pot_status = if shell.settings_ui.potoken_testing {
        Some(text("Testing…", font(12.0, text_secondary())))
    } else {
        shell.settings_ui.potoken_status.as_ref().map(|res| match res {
            Ok(ms) => text(format!("OK · {ms} ms"), bold(12.0, GREEN)),
            Err(e) => text(crate::i18n::tr(e.as_str().into()).into_owned(), font(12.0, DANGER).lines(2)),
        })
    };
    let pot_row = row()
        .w_full()
        .gap(8.0)
        .align_center()
        .child(pot_el.grow(1.0).min_w(0.0))
        .child(action_pill(ui, id("adv-potoken-test"), "Test", false, false));
    let mut pot_section = col()
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(8.0)
        .child(
            col()
                .gap(2.0)
                .child(text("PoToken server", bold(13.5, text_color())))
                .child(text("Leave blank for built-in PoToken, or enter a local server URL.", font(12.0, text_secondary()))),
        )
        .child(pot_row);
    if let Some(st) = pot_status {
        pot_section = pot_section.child(st);
    }

    if ui.clicked(id("adv-yt-reset")) {
        shell.backend.reset_youtube_session();
    }

    let mut net_group = card_group()
        .child(
            row()
                .w_full()
                .min_h(52.0)
                .px(14.0)
                .py(10.0)
                .gap(10.0)
                .align_center()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text("IP version", bold(13.5, text_color())))
                        .child(text("Pin IPv4 or IPv6 when YouTube blocks one stack.", font(12.0, text_secondary()))),
                )
                .child(filter_capsule(ui, "adv-ip", &["Auto", "IPv4", "IPv6"], ip_idx)),
        )
        .child(row_divider())
        .child(r_proxy_tog);
    if let Some(fields) = proxy_fields {
        net_group = net_group.child(fields);
    }
    net_group = net_group.child(row_divider()).child(pot_section);
    net_group = net_group.child(row_divider()).child(
        row()
            .w_full()
            .min_h(52.0)
            .px(14.0)
            .py(10.0)
            .gap(10.0)
            .align_center()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text("YouTube session", bold(13.5, text_color())))
                    .child(text("Clears cached visitor ID and stream links.", font(12.0, text_secondary()))),
            )
            .child(action_pill(ui, id("adv-yt-reset"), "Reset session", false, false)),
    );

    if ui.clicked(id("adv-reset")) {
        *reset_defaults = true;
    }

    col()
        .w_full()
        .child(page_title("Advanced"))
        .child(section_title("Network & YouTube Session"))
        .child(net_group)
        .child(section_title("Lyrics sources"))
        .child(card_group().child(r_order))
        .child_if(order_first, || prov_group.margin(10.0, 0.0, 0.0, 0.0))
        .child(section_title("Diagnostics"))
        .child(
            card_group()
                .child(r_toast)
                .child(row_divider())
                .child(row().p(12.0).child(action_pill(ui, id("adv-reset"), "Reset all Settings to Default", true, false))),
        )
}

// experimental

fn render_experimental<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    if ui.clicked(id("exp-onboarding")) {
        shell.settings_ui.close(&shell.backend);
        shell.launch_onboarding();
    }

    let row_el = row()
        .w_full()
        .min_h(56.0)
        .px(14.0)
        .py(10.0)
        .gap(13.0)
        .radius((panel_radius() + 2.0).clamp(4.0, 22.0))
        .align_center()
        .child(logo_badge())
        .child(text("First-user onboarding", bold(14.0, text_color())).grow(1.0).min_w(0.0))
        .child(action_pill(ui, id("exp-onboarding"), "Launch", false, true));

    col()
        .w_full()
        .child(page_title("Experimental"))
        .child(section_title("Onboarding"))
        .child(card_group().child(row_el))
}
