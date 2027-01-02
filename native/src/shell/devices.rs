// the devices page in settings, a hero card, paired devices with a control pill, pairing by qr code, digits or nearby peers, and each device's permissions

use super::settings::{action_pill, back_button, card_group, light_badge, page_title, row_divider, section_title, toggle_row};
use super::settings_prefs::animations_enabled;
use super::Shell;
use crate::gfx::{Color, Rect};
use crate::theme::{accent, accent_ink, bold, font, text_color, text_secondary};
use crate::ui::{col, div, icon, id, id_at, paint, row, text, El, Painter, Ui};
use crate::widgets::{hover, text_field, TextFieldOpts};
use natki_core::link::DeviceView;
use qrcodegen::{QrCode, QrCodeEcc};
use serde_json::json;
use std::collections::HashMap;
use std::rc::Rc;

const FIELD_BG: Color = Color::rgba(1.0, 1.0, 1.0, 0.08);
const GREEN: Color = Color::hex(0x4ade80);
const RED: Color = Color::hex(0xff8a80);
// the same in every theme, cameras want a qr code dark on light
const QR_PAPER: Color = Color::WHITE;
const QR_INK: Color = Color::BLACK;

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum DevicesSub {
    Main,
    Add,
    Detail(String),
}

pub(crate) struct DevicesUi {
    pub sub: DevicesSub,
    pub device_name_draft: String,
    pub device_name_synced: bool,
    pub peer_codes: HashMap<String, String>,
    pub show_address_form: bool,
    pub manual_addr: String,
    pub manual_code: String,
    pub pair_note: Option<(String, bool)>,
    pub confirm_unlink: Option<String>,
    // the last invitation drawn, working out its squares is too much for every frame
    qr: Option<(String, Rc<QrCode>)>,
}

impl Default for DevicesUi {
    fn default() -> Self {
        Self {
            sub: DevicesSub::Main,
            device_name_draft: String::new(),
            device_name_synced: false,
            peer_codes: HashMap::new(),
            show_address_form: false,
            manual_addr: String::new(),
            manual_code: String::new(),
            pair_note: None,
            confirm_unlink: None,
            qr: None,
        }
    }
}

impl DevicesUi {
    pub(crate) fn is_pairing(&self) -> bool {
        matches!(self.sub, DevicesSub::Add)
    }

    fn invite_qr(&mut self, invite: &str) -> Option<Rc<QrCode>> {
        if self.qr.as_ref().is_none_or(|(drawn, _)| drawn != invite) {
            self.qr = QrCode::encode_text(invite, QrCodeEcc::Medium).ok().map(|squares| (invite.to_string(), Rc::new(squares)));
        }
        self.qr.as_ref().map(|(_, squares)| squares.clone())
    }

    pub(super) fn qr_tile<'a>(&mut self, invite: &str, side: f32) -> Option<El<'a>> {
        let squares = self.invite_qr(invite)?;
        let code = paint(move |painter: &mut Painter<'_>, r: Rect| draw_qr(painter, r, &squares)).w(side).h(side);
        Some(div().no_shrink().p(12.0).radius(18.0).bg(QR_PAPER).child(code))
    }

    pub(crate) fn reset_sub(&mut self) {
        self.sub = DevicesSub::Main;
        self.pair_note = None;
        self.confirm_unlink = None;
        self.show_address_form = false;
    }

    pub(crate) fn on_paired(&mut self, name: String) {
        self.sub = DevicesSub::Main;
        self.pair_note = Some((format!("Paired with {name}."), false));
        self.manual_code.clear();
        self.peer_codes.clear();
    }
}

pub(super) fn render<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    if !shell.settings_ui.devices.device_name_synced {
        shell.settings_ui.devices.device_name_draft = shell.settings.device_name.clone();
        shell.settings_ui.devices.device_name_synced = true;
    }

    if ui.clicked(id("dev-back")) {
        if shell.settings_ui.devices.is_pairing() {
            shell.backend.link_close_pairing();
        }
        shell.settings_ui.devices.reset_sub();
    }

    match shell.settings_ui.devices.sub.clone() {
        DevicesSub::Main => render_main(shell, ui, dirty),
        DevicesSub::Add => render_add(shell, ui),
        DevicesSub::Detail(dev_id) => render_detail(shell, ui, &dev_id),
    }
}

fn render_main<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    if ui.clicked(id("dev-open-add")) {
        shell.settings_ui.devices.sub = DevicesSub::Add;
        shell.settings_ui.devices.pair_note = None;
        shell.backend.link_open_pairing();
    }

    let state = shell.link_state.clone();
    let remote_id = state.as_ref().and_then(|s| s.remote.as_ref().map(|r| r.id.clone()));
    let devices = state.as_ref().map(|s| s.devices.clone()).unwrap_or_default();
    let computer_name = state.as_ref().map(|s| s.name.clone()).unwrap_or_else(|| "This computer".into());

    // handle per-device button clicks
    for (idx, dev) in devices.iter().enumerate() {
        if ui.clicked(id_at("dev-ctrl", idx)) {
            if remote_id.as_deref() == Some(dev.id.as_str()) {
                shell.backend.link_remote_stop();
            } else {
                shell.backend.link_remote_start(dev.id.clone());
            }
        }
        if ui.clicked(id_at("dev-detail", idx)) {
            shell.settings_ui.devices.sub = DevicesSub::Detail(dev.id.clone());
            shell.settings_ui.devices.confirm_unlink = None;
        }
    }

    // the hero card at the top
    let hero_graphic = paint(draw_hero_graphic).w(150.0).h(58.0);
    let hero = col()
        .w_full()
        .align_center()
        .pad(24.0, 24.0, 22.0, 24.0)
        .gap(8.0)
        .radius(28.0)
        .bg(FIELD_BG)
        .child(hero_graphic)
        .child(text("Connect your phone", bold(16.5, text_color()).align(crate::gfx::Align::Center)));

    let mut list_section = col().w_full();
    if !devices.is_empty() {
        let mut group = card_group();
        for (idx, dev) in devices.iter().enumerate() {
            if idx > 0 {
                group = group.child(row_divider());
            }
            let steering = remote_id.as_deref() == Some(dev.id.as_str());
            let ctrl_id = id_at("dev-ctrl", idx);
            let det_id = id_at("dev-detail", idx);
            let ch = hover(ui, ctrl_id);
            let dh = hover(ui, det_id);
            let status_txt = if dev.live {
                if dev.file_count > 0 {
                    format!("Live · {} files", dev.file_count)
                } else {
                    "Live on Wi-Fi".to_string()
                }
            } else {
                away_label(dev).to_string()
            };
            let dot = div()
                .size(7.0, 7.0)
                .radius(3.5)
                .no_shrink()
                .bg(if dev.live { GREEN } else { Color::WHITE.with_alpha(0.28) });
            let ctrl_btn = row()
                .id(ctrl_id)
                .px(13.0)
                .py(7.0)
                .radius(999.0)
                .bg(if steering {
                    accent()
                } else if dev.live && dev.remote_control {
                    Color::WHITE.with_alpha(0.12 + 0.08 * ch)
                } else {
                    Color::WHITE.with_alpha(0.05)
                })
                .child(text(
                    if steering { "Controlling" } else { "Control" },
                    bold(12.0, if steering { accent_ink() } else if dev.live && dev.remote_control { text_color() } else { text_secondary() }),
                ));
            let row_el = row()
                .w_full()
                .px(14.0)
                .py(11.0)
                .gap(12.0)
                .radius(20.0)
                .bg(Color::WHITE.with_alpha(0.04 * dh))
                .child(light_badge(match dev.kind.as_str() {
                    "desktop" => "expand",
                    _ if dev.only_calls() => "phone",
                    _ => "swap",
                }))
                .child(
                    col()
                        .id(det_id)
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(text(dev.name.clone(), bold(14.0, text_color()).lines(1)))
                        .child(row().gap(6.0).align_center().child(dot).child(text(crate::i18n::tr(status_txt.into()), font(12.0, text_secondary()).lines(1)))),
                )
                .child_opt((!dev.only_calls()).then_some(ctrl_btn))
                .child(
                    row()
                        .id(det_id)
                        .size(30.0, 30.0)
                        .radius(15.0)
                        .center()
                        .bg(Color::WHITE.with_alpha(0.06 * dh))
                        .child(icon("chevron", 14.0, text_secondary())),
                );
            group = group.child(row_el);
        }
        list_section = list_section.child(section_title("my cool device")).child(group);
    }
    // once a phone has handed over its backup cloud, a line says the two keep in step through it while apart
    if let Some(cloud) = state.as_ref().and_then(|s| s.cloud.clone()) {
        list_section = list_section.child(text(cloud, font(13.0, text_secondary()).line_height(1.4)).margin(10.0, 0.0, 0.0, 8.0));
    }

    let add_id = id("dev-open-add");
    let ah = hover(ui, add_id);
    let add_btn = row()
        .id(add_id)
        .w_full()
        .h(56.0)
        .radius(22.0)
        .center()
        .gap(9.0)
        .margin(12.0, 0.0, 0.0, 0.0)
        .bg(Color::WHITE.with_alpha(0.04 + 0.06 * ah))
        .stroke(1.25, Color::WHITE.with_alpha(0.18 + 0.14 * ah))
        .child(icon("plus", 16.0, text_color()))
        .child(text("Add more devices here", bold(14.0, text_color())));

    // the device's name and whether it shares local files
    let (name_field, _, name_submitted) = text_field(
        ui,
        id("dev-name-input"),
        &mut shell.settings_ui.devices.device_name_draft,
        TextFieldOpts {
            placeholder: &computer_name,
            max_len: 40,
            height: 36.0,
            radius: 18.0,
            font_size: 13.0,
            ..TextFieldOpts::default()
        },
    );
    let name_changed = shell.settings_ui.devices.device_name_draft.trim() != shell.settings.device_name.trim();
    if (name_submitted || ui.clicked(id("dev-name-save"))) && name_changed {
        shell.settings.device_name = shell.settings_ui.devices.device_name_draft.trim().to_string();
        *dirty = true;
        shell.toast("Updated device name.".into());
    }
    let name_row = row()
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(10.0)
        .align_center()
        .child(text("This computer", bold(13.5, text_color())).w(110.0).no_shrink())
        .child(div().grow(1.0).min_w(0.0).child(name_field))
        .child_if(name_changed, || action_pill(ui, id("dev-name-save"), "Save", false, true));

    let (share_row, flip_share) = toggle_row(ui, id("dev-share-local"), Some("music"), "Share local files", shell.settings.share_local_files);
    if flip_share {
        shell.settings.share_local_files = !shell.settings.share_local_files;
        *dirty = true;
    }

    // "paired with" says nothing true any more once that device unpaired
    let note_el = shell.settings_ui.devices.pair_note.as_ref().filter(|(_, err)| *err || !devices.is_empty()).map(|(msg, err)| {
        text(crate::i18n::tr(msg.clone().into()), font(12.5, if *err { RED } else { GREEN })).margin(8.0, 0.0, 0.0, 8.0)
    });

    col()
        .w_full()
        .child(page_title("Device integration"))
        .child(hero)
        .child(list_section)
        .child(add_btn)
        .child_opt(note_el)
        .child(section_title("Options"))
        .child(card_group().child(name_row).child(row_divider()).child(share_row))
}

fn render_add<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    let state = shell.link_state.clone();
    let pairing = state.as_ref().and_then(|s| s.pairing.clone());
    let nearby = state.as_ref().map(|s| s.nearby.clone()).unwrap_or_default();
    let anim = animations_enabled(&shell.settings);

    // the same invitation twice: a picture for a phone's camera, and digits to type
    let code_block = if let Some(p) = &pairing {
        let spaced = spaced_code(&p.code);
        let addr_caption = match &p.address {
            Some(ip) => format!("{}  ·  {}:{}", p.name, ip, p.port),
            None => format!("{}  ·  port {}", p.name, p.port),
        };
        let qr = p.invite.as_deref().and_then(|invite| shell.settings_ui.devices.qr_tile(invite, 148.0));
        row()
            .w_full()
            .p(18.0)
            .gap(22.0)
            .radius(26.0)
            .align_center()
            .bg(FIELD_BG)
            .child_opt(qr)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(8.0)
                    .child(text("Scan with Natki on your phone, or enter the code", font(12.5, text_secondary()).lines(2)))
                    .child(text(spaced, bold(38.0, text_color()).tracking(0.18)))
                    .child(text(addr_caption, font(11.0, Color::WHITE.with_alpha(0.55)))),
            )
    } else {
        col()
            .w_full()
            .p(20.0)
            .radius(26.0)
            .bg(FIELD_BG)
            .child(text("Opening pairing window...", font(13.5, text_secondary())))
    };

    let firewall = pairing.as_ref().and_then(|p| p.firewall.clone()).map(|command| firewall_hint(shell, ui, &command).margin(10.0, 0.0, 0.0, 0.0));

    // looking-for-devices banner with 3 pulsing dots matching .dev-looking & .dev-dots
    let t = ui.time();
    let dots = row().gap(5.0).children((0..3).map(|k| {
        let alpha = if !anim {
            0.6
        } else {
            let phase = ((t / 1.2) + k as f32 * 0.333).fract();
            if phase < 0.33 { 0.92 } else { 0.25 }
        };
        div().size(6.0, 6.0).radius(3.0).bg(Color::WHITE.with_alpha(alpha))
    }));
    if anim {
        ui.keep_moving();
    }

    let looking = row()
        .w_full()
        .pad(15.0, 18.0, 15.0, 18.0)
        .gap(12.0)
        .radius(22.0)
        .bg(FIELD_BG)
        .margin(14.0, 0.0, 10.0, 0.0)
        .child(text("Looking for devices on your Wi-Fi", bold(13.5, text_color())).grow(1.0).min_w(0.0))
        .child(dots);

    // discovered nearby peers in pairing mode
    let mut peers_col = col().w_full().gap(8.0);
    for (idx, peer) in nearby.iter().enumerate() {
        let code_entry = shell.settings_ui.devices.peer_codes.entry(peer.id.clone()).or_default();
        let (code_el, _, sub) = text_field(
            ui,
            id_at("dev-peer-code", idx),
            code_entry,
            TextFieldOpts {
                placeholder: "6-digit code",
                max_len: 6,
                digits_only: true,
                height: 36.0,
                radius: 18.0,
                font_size: 14.0,
                tracking: 0.12,
                ..TextFieldOpts::default()
            },
        );
        let pair_btn_id = id_at("dev-peer-pair", idx);
        let code_now = code_entry.clone();
        if (sub || ui.clicked(pair_btn_id)) && code_now.len() == 6 {
            shell.settings_ui.devices.pair_note = Some((format!("Pairing with {}...", peer.name), false));
            shell.backend.link_pair(Some(peer.id.clone()), None, code_now);
        }
        peers_col = peers_col.child(
            row()
                .w_full()
                .pad(12.0, 14.0, 12.0, 14.0)
                .gap(10.0)
                .radius(22.0)
                .bg(Color::hex(0x1f1f1f))
                .child(light_badge(if peer.kind == "phone" { "phone" } else { "swap" }))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(peer.name.clone(), bold(14.0, text_color()).lines(1)))
                        .child(text(format!("{}:{}", peer.host, peer.port), font(11.5, text_secondary()))),
                )
                .child(div().w(122.0).no_shrink().child(code_el))
                .child(action_pill(ui, pair_btn_id, "Pair", false, true)),
        );
    }

    // manual link-by-address toggle and form (pre-filled with Wi-Fi / hotspot gateway if found)
    if ui.clicked(id("dev-toggle-addr")) {
        shell.settings_ui.devices.show_address_form = !shell.settings_ui.devices.show_address_form;
        if shell.settings_ui.devices.show_address_form && shell.settings_ui.devices.manual_addr.trim().is_empty() {
            if let Some(gw) = state.as_ref().and_then(|s| s.gateway.as_ref()) {
                shell.settings_ui.devices.manual_addr = format!("{gw}:{}", natki_core::link::PAIR_PORT);
            }
        }
    }
    let addr_btn_id = id("dev-toggle-addr");
    let th = hover(ui, addr_btn_id);
    let addr_toggle = row()
        .id(addr_btn_id)
        .self_start()
        .py(8.0)
        .px(4.0)
        .margin(6.0, 0.0, 0.0, 0.0)
        .child(text(
            if shell.settings_ui.devices.show_address_form { "Hide manual address" } else { "Link by IP address instead" },
            bold(13.0, Color::WHITE.with_alpha(0.62 + 0.35 * th)),
        ));

    let addr_form = if shell.settings_ui.devices.show_address_form {
        let (addr_el, _, sub1) = text_field(
            ui,
            id("dev-manual-addr"),
            &mut shell.settings_ui.devices.manual_addr,
            TextFieldOpts {
                placeholder: "192.168.1.42:47802",
                max_len: 64,
                height: 40.0,
                radius: 20.0,
                font_size: 13.5,
                ..TextFieldOpts::default()
            },
        );
        let (code_el, _, sub2) = text_field(
            ui,
            id("dev-manual-code"),
            &mut shell.settings_ui.devices.manual_code,
            TextFieldOpts {
                placeholder: "Code",
                max_len: 6,
                digits_only: true,
                height: 40.0,
                radius: 20.0,
                font_size: 14.0,
                tracking: 0.1,
                ..TextFieldOpts::default()
            },
        );
        if sub1 || sub2 || ui.clicked(id("dev-manual-go")) {
            let addr = shell.settings_ui.devices.manual_addr.trim().to_string();
            let code = shell.settings_ui.devices.manual_code.trim().to_string();
            if addr.is_empty() || code.len() != 6 {
                shell.settings_ui.devices.pair_note = Some(("Enter both the device's address and 6-digit code.".into(), true));
            } else {
                shell.settings_ui.devices.pair_note = Some((format!("Connecting to {addr}..."), false));
                shell.backend.link_pair(None, Some(addr), code);
            }
        }
        Some(
            row()
                .w_full()
                .gap(8.0)
                .margin(6.0, 0.0, 0.0, 0.0)
                .child(div().grow(1.0).min_w(0.0).child(addr_el))
                .child(div().w(108.0).no_shrink().child(code_el))
                .child(action_pill(ui, id("dev-manual-go"), "Link", false, true)),
        )
    } else {
        None
    };

    let note_el = shell.settings_ui.devices.pair_note.as_ref().map(|(msg, err)| {
        text(crate::i18n::tr(msg.clone().into()), font(12.5, if *err { RED } else { text_secondary() })).margin(10.0, 0.0, 0.0, 4.0)
    });

    col()
        .w_full()
        .child(back_button(ui, id("dev-back"), "Device integration"))
        .child(page_title("Add a device"))
        .child(code_block)
        .child_opt(firewall)
        .child(looking)
        .child(peers_col)
        .child(addr_toggle)
        .child_opt(addr_form)
        .child_opt(note_el)
}

pub(super) fn spaced_code(code: &str) -> String {
    match code.split_at_checked(3) {
        Some((first, rest)) if code.len() == 6 => format!("{first} {rest}"),
        _ => code.to_string(),
    }
}

// a firewall lets the phone see this computer and not reach it, which looks like a fault in natki from either side
pub(super) fn firewall_hint<'a>(shell: &mut Shell, ui: &mut Ui, command: &str) -> El<'a> {
    let copy = id("dev-firewall-copy");
    if ui.clicked(copy) {
        let note = if crate::system::copy_text(command.to_string()) { "Copied. Paste it into a terminal." } else { "Couldn't copy that." };
        shell.toast(note.into());
    }
    row()
        .w_full()
        .pad(12.0, 14.0, 12.0, 18.0)
        .gap(12.0)
        .radius(22.0)
        .align_center()
        .bg(FIELD_BG)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(text("Phone can't connect? Open your firewall for it", bold(13.0, text_color()).lines(1)))
                .child(crate::ui::text_raw(command.to_string(), font(11.0, text_secondary()).lines(2))),
        )
        .child(action_pill(ui, copy, "Copy", false, false))
}

// a phone that isn't calling right now isn't missing, it calls when natki is open on it
fn away_label(dev: &DeviceView) -> &'static str {
    if dev.only_calls() {
        "Paired"
    } else {
        "Offline"
    }
}

fn render_detail<'a>(shell: &mut Shell, ui: &mut Ui, dev_id: &str) -> El<'a> {
    let state = shell.link_state.clone();
    let Some(dev): Option<DeviceView> = state.as_ref().and_then(|s| s.devices.iter().find(|d| d.id == dev_id).cloned()) else {
        shell.settings_ui.devices.reset_sub();
        return col().child(text("Device not found.", font(13.0, text_secondary())));
    };
    let steering = state.as_ref().and_then(|s| s.remote.as_ref()).is_some_and(|r| r.id == dev.id);

    if ui.clicked(id("devd-ctrl")) {
        if steering {
            shell.backend.link_remote_stop();
        } else {
            shell.backend.link_remote_start(dev.id.clone());
        }
    }
    if ui.clicked(id("devd-sync")) {
        shell.backend.link_sync(dev.id.clone());
        shell.toast(format!("Syncing library with {}...", dev.name));
    }
    if ui.clicked(id("devd-sync-profile")) {
        shell.backend.link_sync_profile(dev.id.clone());
        shell.toast(format!("Syncing profile from {}...", dev.name));
    }
    if ui.clicked(id("devd-unlink-ask")) {
        shell.settings_ui.devices.confirm_unlink = Some(dev.id.clone());
    }
    if ui.clicked(id("devd-unlink-cancel")) {
        shell.settings_ui.devices.confirm_unlink = None;
    }
    if ui.clicked(id("devd-unlink-yes")) {
        shell.backend.link_unlink(dev.id.clone());
        shell.settings_ui.devices.reset_sub();
        shell.toast(format!("Unlinked {}.", dev.name));
    }

    let (r_rc, f_rc) = toggle_row(ui, id("devd-rc"), Some("play"), "Remote control", dev.remote_control);
    let (r_ac, f_ac) = toggle_row(ui, id("devd-ac"), Some("swap"), "Auto-control when nearby", dev.auto_control);
    let (r_ml, f_ml) = toggle_row(ui, id("devd-ml"), Some("library"), "Mirror library & playlists", dev.mirror_library);
    let (r_sl, f_sl) = toggle_row(ui, id("devd-sl"), Some("music"), "Stream local audio files", dev.stream_local);

    if f_rc {
        shell.backend.link_update_device(dev.id.clone(), json!({ "remoteControl": !dev.remote_control }));
    }
    if f_ac {
        shell.backend.link_update_device(dev.id.clone(), json!({ "autoControl": !dev.auto_control }));
    }
    if f_ml {
        shell.backend.link_update_device(dev.id.clone(), json!({ "mirrorLibrary": !dev.mirror_library }));
    }
    let (r_sa, f_sa) = toggle_row(ui, id("devd-sa"), Some("profile"), "Share music accounts", dev.share_accounts);
    if f_sa {
        shell.backend.link_update_device(dev.id.clone(), json!({ "shareAccounts": !dev.share_accounts }));
    }
    if f_sl {
        shell.backend.link_update_device(dev.id.clone(), json!({ "streamLocal": !dev.stream_local }));
    }

    let status_line = match (&dev.live, &dev.host) {
        (true, Some(h)) => format!("Live · {h}"),
        (true, None) => "Live on Wi-Fi".into(),
        (false, _) => away_label(&dev).into(),
    };
    let sync_line = dev.sync.as_ref().map(|s| {
        s.message.clone().unwrap_or_else(|| match s.phase.as_str() {
            "syncing" => "Syncing...".into(),
            _ => format!("Library synced at {}", s.clock()),
        })
    });

    let unlink_block = if shell.settings_ui.devices.confirm_unlink.as_deref() == Some(dev.id.as_str()) {
        row()
            .w_full()
            .p(14.0)
            .gap(10.0)
            .align_center()
            .child(text(crate::i18n::tr(format!("Unlink {}?", dev.name).into()), bold(13.5, text_color())).grow(1.0))
            .child(action_pill(ui, id("devd-unlink-cancel"), "Cancel", false, false))
            .child(action_pill(ui, id("devd-unlink-yes"), "Unlink", true, false))
    } else {
        row().w_full().p(10.0).child(action_pill(ui, id("devd-unlink-ask"), "Unlink device", true, false))
    };

    let (actions, permissions) = if dev.only_calls() {
        (None, card_group().child(r_ml).child(row_divider()).child(r_sa))
    } else {
        let actions = row()
            .w_full()
            .gap(10.0)
            .margin(0.0, 0.0, 14.0, 0.0)
            .child(action_pill(ui, id("devd-ctrl"), if steering { "Stop controlling" } else { "Control playback" }, false, !steering))
            .child(action_pill(ui, id("devd-sync"), "Sync library", false, false))
            .child(action_pill(ui, id("devd-sync-profile"), "Sync profile", false, false));
        let permissions = card_group().child(r_rc).child(row_divider()).child(r_ac).child(row_divider()).child(r_ml).child(row_divider()).child(r_sl);
        (Some(actions), permissions)
    };

    col()
        .w_full()
        .child(back_button(ui, id("dev-back"), "Device integration"))
        .child(
            col()
                .w_full()
                .align_center()
                .gap(6.0)
                .margin(4.0, 0.0, 18.0, 0.0)
                .child(row().size(56.0, 56.0).radius(28.0).center().bg(FIELD_BG).child(icon(if dev.only_calls() { "phone" } else { "swap" }, 24.0, text_color())))
                .child(text(dev.name.clone(), bold(20.0, text_color())))
                .child(text(crate::i18n::tr(status_line.into()), font(13.0, if dev.live { GREEN } else { text_secondary() }))),
        )
        .child_opt(actions)
        .child_opt(sync_line.map(|s| text(crate::i18n::tr(s.into()), font(12.0, text_secondary())).margin(0.0, 0.0, 10.0, 6.0)))
        .child(section_title("Permissions"))
        .child(permissions)
        .child(section_title("Danger zone"))
        .child(card_group().child(unlink_block))
}

// the laptop, wave and phone drawing in the hero card
fn draw_hero_graphic(p: &mut Painter<'_>, r: Rect) {
    let cy = r.y + r.h * 0.5;
    let lx = r.x + 12.0;
    // laptop screen + base
    p.scene.stroke(Rect::new(lx, cy - 18.0, 48.0, 30.0), 5.0, 2.0, Color::WHITE.with_alpha(0.88));
    p.scene.fill(Rect::new(lx - 6.0, cy + 14.0, 60.0, 3.5), 1.75, Color::WHITE.with_alpha(0.88));
    // link dots between devices
    for k in 0..3 {
        let dx = lx + 64.0 + k as f32 * 10.0;
        p.scene.fill(Rect::new(dx, cy - 2.0, 4.0, 4.0), 2.0, Color::WHITE.with_alpha(0.45 + 0.2 * k as f32));
    }
    // phone silhouette
    let px = lx + 104.0;
    p.scene.stroke(Rect::new(px, cy - 21.0, 26.0, 42.0), 6.0, 2.0, Color::WHITE.with_alpha(0.92));
    p.scene.fill(Rect::new(px + 9.0, cy + 15.0, 8.0, 2.0), 1.0, Color::WHITE.with_alpha(0.6));
}

// dark squares on the white around it, each row in as few pieces as it has
fn draw_qr(p: &mut Painter<'_>, r: Rect, squares: &QrCode) {
    let side = squares.size();
    let step = r.w / side as f32;
    for y in 0..side {
        let mut x = 0;
        while x < side {
            let from = x;
            while x < side && squares.get_module(x, y) {
                x += 1;
            }
            if x > from {
                // a little over the edge, or light shows between two rows
                let piece = Rect::new(r.x + from as f32 * step, r.y + y as f32 * step, (x - from) as f32 * step + 0.3, step + 0.3);
                p.scene.fill(piece, 0.0, QR_INK);
            }
            x += 1;
        }
    }
}
