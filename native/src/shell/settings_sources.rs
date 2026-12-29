// Settings -> Media servers: configure OpenSubsonic / Jellyfin / Emby / WebDAV / Plex / DLNA / Radio & Podcasts
// Secrets (API key, password, access token) are saved exclusively in RemoteSecrets.json (0600 on unix), never in AppSettings or Backup v2

use super::settings::{card_group, light_badge, page_title, row_divider, section_title};
use super::settings_prefs::{self_hosted_flac_upgrade, set_pref};
use super::Shell;
use crate::gfx::Color;
use crate::theme::{
    accent, accent_ink, bold, border_subtle, font, pill_active, surface, surface_hover, text_color,
    text_secondary, text_tertiary,
};
use crate::ui::{col, droplet, icon, id, id_at, row, text, text_raw, DropletStyle, El, Ui};
use crate::widgets::{bounce, hover, text_field, toggle_switch, TextFieldOpts};
use natki_core::sources::{
    is_lan_or_loopback_url, DiscoveredServer, PlexPinStart, RemoteAccount, RemoteAccountSummary,
    RemoteSecretInput, RemoteTestResult, ServerKind, TranscodePolicy,
};
use serde_json::json;

const SYS_RED: Color = Color::hex(0xff453a);
const SYS_ORANGE: Color = Color::hex(0xff9f0a);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AuthMode {
    #[default]
    ApiKey,
    Password,
}

impl AuthMode {
    const ALL: [Self; 2] = [Self::ApiKey, Self::Password];

    fn label(self, kind: ServerKind) -> &'static str {
        match (kind, self) {
            (ServerKind::WebDav, Self::ApiKey) => "Bearer token",
            (ServerKind::WebDav, Self::Password) => "Basic auth",
            (ServerKind::Plex, Self::ApiKey) => "X-Plex-Token",
            (_, Self::ApiKey) => "API key",
            (_, Self::Password) => "Username & password",
        }
    }
}

pub(crate) struct MediaServersUi {
    pub accounts: Vec<RemoteAccountSummary>,
    pub loaded: bool,
    pub form_open: bool,
    pub editing_id: Option<String>,
    pub kind: ServerKind,
    pub auth_mode: AuthMode,
    pub name: String,
    pub base_url: String,
    pub username: String,
    pub api_key: String,
    pub password: String,
    pub access_token: String,
    pub transcode_policy: TranscodePolicy,
    pub allow_invalid_certs: bool,
    pub enabled: bool,
    pub testing: bool,
    pub saving: bool,
    pub test_result: Option<Result<RemoteTestResult, String>>,
    pub remove_armed: Option<String>,
    pub plex_pin: Option<PlexPinStart>,
    pub plex_signing_in: bool,
    pub plex_servers: Vec<DiscoveredServer>,
    pub plex_error: Option<String>,
    pub dlna_scanning: bool,
    pub dlna_found: Vec<DiscoveredServer>,
    pub dlna_scanned: bool,
}

impl Default for MediaServersUi {
    fn default() -> Self {
        Self {
            accounts: Vec::new(),
            loaded: false,
            form_open: false,
            editing_id: None,
            kind: ServerKind::OpenSubsonic,
            auth_mode: AuthMode::ApiKey,
            name: String::new(),
            base_url: String::new(),
            username: String::new(),
            api_key: String::new(),
            password: String::new(),
            access_token: String::new(),
            transcode_policy: TranscodePolicy::DirectPlay,
            allow_invalid_certs: false,
            enabled: true,
            testing: false,
            saving: false,
            test_result: None,
            remove_armed: None,
            plex_pin: None,
            plex_signing_in: false,
            plex_servers: Vec::new(),
            plex_error: None,
            dlna_scanning: false,
            dlna_found: Vec::new(),
            dlna_scanned: false,
        }
    }
}

impl MediaServersUi {
    pub fn open_new(&mut self) {
        self.form_open = true;
        self.editing_id = None;
        self.kind = ServerKind::OpenSubsonic;
        self.auth_mode = AuthMode::ApiKey;
        self.name.clear();
        self.base_url.clear();
        self.username.clear();
        self.api_key.clear();
        self.password.clear();
        self.access_token.clear();
        self.transcode_policy = TranscodePolicy::DirectPlay;
        self.allow_invalid_certs = false;
        self.enabled = true;
        self.test_result = None;
        self.testing = false;
        self.saving = false;
        self.clear_aux();
    }

    pub fn open_edit(&mut self, summary: &RemoteAccountSummary) {
        let a = &summary.account;
        self.form_open = true;
        self.editing_id = Some(a.id.clone());
        self.kind = a.kind;
        self.auth_mode = match a.kind {
            ServerKind::WebDav => {
                if summary.has_api_key || summary.has_token {
                    AuthMode::ApiKey
                } else {
                    AuthMode::Password
                }
            }
            ServerKind::Plex => AuthMode::ApiKey,
            _ => {
                if summary.has_api_key || (a.username.is_empty() && !summary.has_token) {
                    AuthMode::ApiKey
                } else {
                    AuthMode::Password
                }
            }
        };
        self.name = a.name.clone();
        self.base_url = a.base_url.clone();
        self.username = a.username.clone();
        // never repopulate saved secrets into editable fields; leaving blank keeps existing secret
        self.api_key.clear();
        self.password.clear();
        self.access_token.clear();
        self.transcode_policy = a.transcode_policy;
        self.allow_invalid_certs = a.allow_invalid_certs;
        self.enabled = a.enabled;
        self.test_result = None;
        self.testing = false;
        self.saving = false;
        self.clear_aux();
    }

    pub fn close_form(&mut self) {
        self.form_open = false;
        self.editing_id = None;
        self.api_key.clear();
        self.password.clear();
        self.access_token.clear();
        self.test_result = None;
        self.testing = false;
        self.saving = false;
        self.clear_aux();
    }

    fn clear_aux(&mut self) {
        self.plex_pin = None;
        self.plex_signing_in = false;
        self.plex_servers.clear();
        self.plex_error = None;
        self.dlna_scanning = false;
    }

    fn draft_account(&self) -> RemoteAccount {
        let (server_version, extensions, created_at) = self
            .editing_id
            .as_ref()
            .and_then(|eid| self.accounts.iter().find(|s| &s.account.id == eid))
            .map(|s| {
                (
                    s.account.server_version.clone(),
                    s.account.extensions.clone(),
                    s.account.created_at,
                )
            })
            .unwrap_or_default();
        let (ver, exts) = match &self.test_result {
            Some(Ok(r)) => (r.server_version.clone(), r.extensions.clone()),
            _ => (server_version, extensions),
        };
        let keep_user = self.kind.supports_auth()
            && self.kind != ServerKind::Plex
            && self.auth_mode == AuthMode::Password;
        RemoteAccount {
            id: self.editing_id.clone().unwrap_or_default(),
            kind: self.kind,
            name: self.name.trim().to_string(),
            base_url: self.base_url.trim().to_string(),
            username: if keep_user {
                self.username.trim().to_string()
            } else {
                String::new()
            },
            enabled: self.enabled,
            allow_insecure_http: self.base_url.trim().starts_with("http://"),
            allow_invalid_certs: self.allow_invalid_certs,
            transcode_policy: if self.kind.supports_transcode() {
                self.transcode_policy
            } else {
                TranscodePolicy::DirectPlay
            },
            server_version: ver,
            extensions: exts,
            created_at,
        }
    }

    fn draft_secret(&self) -> RemoteSecretInput {
        let mut s = RemoteSecretInput::default();
        if !self.kind.supports_auth() {
            return s;
        }
        if self.kind == ServerKind::Plex {
            if !self.access_token.trim().is_empty() {
                s.access_token = self.access_token.trim().to_string();
            } else {
                s.api_key = self.api_key.trim().to_string();
            }
        } else {
            match self.auth_mode {
                AuthMode::ApiKey => s.api_key = self.api_key.trim().to_string(),
                AuthMode::Password => s.password = self.password.clone(),
            }
        }
        if let Some(Ok(res)) = &self.test_result {
            if let Some(tok) = &res.access_token {
                s.access_token = tok.clone();
            }
            if let Some(uid) = &res.user_id {
                s.user_id = uid.clone();
            }
        }
        s
    }
}

fn url_placeholder(kind: ServerKind) -> &'static str {
    match kind {
        ServerKind::OpenSubsonic => "https://navidrome.example.com",
        ServerKind::Jellyfin | ServerKind::Emby => "https://jellyfin.example.com",
        ServerKind::WebDav => "https://nas.local/music",
        ServerKind::Plex => "http://192.168.1.10:32400",
        ServerKind::Dlna => "http://192.168.1.10:8200/rootDesc.xml",
        ServerKind::RadioRss => "https://example.com/feed.xml",
    }
}

fn kind_glyph(kind: ServerKind) -> &'static str {
    match kind {
        ServerKind::RadioRss => "radio",
        _ => "link",
    }
}

pub(super) fn render<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    if !shell.settings_ui.media_servers.loaded {
        shell.settings_ui.media_servers.loaded = true;
        shell.backend.remote_list();
    }

    let add_id = id("ms-add-btn");
    if ui.clicked(add_id) {
        if shell.settings_ui.media_servers.form_open && shell.settings_ui.media_servers.editing_id.is_none() {
            shell.backend.remote_plex_pin_cancel();
            shell.settings_ui.media_servers.close_form();
        } else {
            shell.backend.remote_plex_pin_cancel();
            shell.settings_ui.media_servers.open_new();
        }
    }
    let add_h = hover(ui, add_id);
    let add_p = bounce(ui, add_id, 1.0, 0.95);
    let show_add_as_primary =
        shell.settings_ui.media_servers.accounts.is_empty() && !shell.settings_ui.media_servers.form_open;
    let add_btn = row()
        .id(add_id)
        .h(32.0)
        .px(14.0)
        .gap(6.0)
        .radius(999.0)
        .center()
        .no_shrink()
        .bg(if show_add_as_primary {
            accent()
        } else {
            surface().lerp(surface_hover(), add_h)
        })
        .stroke(1.0, border_subtle())
        .scale(add_p)
        .child(icon(
            "plus",
            12.5,
            if show_add_as_primary { accent_ink() } else { text_color() },
        ))
        .child(text(
            "Add server",
            bold(12.5, if show_add_as_primary { accent_ink() } else { text_color() }).lines(1),
        ));

    let header = row()
        .w_full()
        .align_center()
        .justify_between()
        .gap(12.0)
        .child(page_title("Media servers"))
        .child(add_btn);

    let intro = text(
        "Stream from OpenSubsonic, Jellyfin, Emby, WebDAV, Plex, DLNA, or Radio & Podcasts. Credentials stay isolated from settings and backups.",
        font(13.0, text_secondary()).line_height(1.45),
    )
    .margin(0.0, 0.0, 14.0, 4.0);

    let mut page = col().w_full().child(header).child(intro);

    if !shell.settings_ui.media_servers.accounts.is_empty() {
        let mut cards = col().w_full().gap(8.0);
        let accounts_snap = shell.settings_ui.media_servers.accounts.clone();
        for (idx, summary) in accounts_snap.iter().enumerate() {
            let a = &summary.account;
            let browse_id = id_at("ms-browse", idx);
            let edit_id = id_at("ms-edit", idx);
            let del_id = id_at("ms-del", idx);
            let armed = shell.settings_ui.media_servers.remove_armed.as_deref() == Some(a.id.as_str());

            if ui.clicked(browse_id) {
                shell.settings_ui.close(&shell.backend);
                shell.tab = super::Tab::Library;
                shell.close_route();
                shell.close_artist();
                shell.library.open_remote_server(&a.id, &shell.backend);
            }
            if ui.clicked(edit_id) {
                shell.backend.remote_plex_pin_cancel();
                shell.settings_ui.media_servers.open_edit(summary);
                shell.settings_ui.media_servers.remove_armed = None;
            }
            if ui.clicked(del_id) {
                if armed {
                    shell.settings_ui.media_servers.remove_armed = None;
                    shell.backend.remote_delete(a.id.clone());
                } else {
                    shell.settings_ui.media_servers.remove_armed = Some(a.id.clone());
                }
            }

            let bh = hover(ui, browse_id);
            let eh = hover(ui, edit_id);
            let dh = hover(ui, del_id);
            let meta_line = if a.server_version.is_empty() {
                format!("{} · {}", a.kind.label(), a.base_url)
            } else {
                format!("{} {} · {}", a.kind.label(), a.server_version, a.base_url)
            };
            let btn_pill = |bid, label: &'static str, h: f32, danger: bool| {
                row()
                    .id(bid)
                    .h(28.0)
                    .px(11.0)
                    .radius(999.0)
                    .center()
                    .no_shrink()
                    .bg(if danger {
                        SYS_RED.with_alpha(0.16 + 0.12 * h)
                    } else {
                        surface_hover().with_alpha(0.55 + 0.45 * h)
                    })
                    .stroke(
                        1.0,
                        if danger {
                            SYS_RED.with_alpha(0.45)
                        } else {
                            border_subtle()
                        },
                    )
                    .child(text(label, bold(11.5, if danger { SYS_RED } else { text_color() }).lines(1)))
            };

            cards = cards.child(
                row()
                    .w_full()
                    .min_h(60.0)
                    .px(14.0)
                    .py(10.0)
                    .gap(12.0)
                    .radius(14.0)
                    .align_center()
                    .bg(surface())
                    .stroke(1.0, border_subtle())
                    .child(light_badge(kind_glyph(a.kind)))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text_raw(a.name.clone(), bold(14.0, text_color()).lines(1)))
                            .child(text_raw(meta_line, font(12.0, text_tertiary()).lines(1))),
                    )
                    .child(
                        row()
                            .gap(6.0)
                            .align_center()
                            .no_shrink()
                            .child(btn_pill(browse_id, "Browse", bh, false))
                            .child(btn_pill(edit_id, "Edit", eh, false))
                            .child(btn_pill(del_id, if armed { "Confirm" } else { "Remove" }, dh, armed)),
                    ),
            );
        }
        page = page.child(section_title("Connected servers")).child(cards);
    } else if !shell.settings_ui.media_servers.form_open {
        page = page.child(
            col()
                .w_full()
                .pad(24.0, 20.0, 24.0, 20.0)
                .gap(8.0)
                .radius(16.0)
                .bg(surface())
                .stroke(1.0, border_subtle())
                .align_center()
                .child(light_badge("link"))
                .child(text("No media servers connected", bold(15.0, text_color())))
                .child(text(
                    "Connect OpenSubsonic, Jellyfin, Emby, WebDAV, Plex, DLNA, or Radio & Podcasts in Settings.",
                    font(12.5, text_secondary()),
                )),
        );
    }

    // Quality Auto-Upgrade toggle for self-hosted FLAC HotSwap
    let upgrade_id = id("ms-auto-upgrade-flac");
    let upgrade_on = self_hosted_flac_upgrade(&shell.settings);
    if ui.clicked(upgrade_id) {
        set_pref(&mut shell.settings, &["mediaServers", "autoUpgradeFlac"], json!(!upgrade_on));
        shell.backend.update_settings(shell.settings.clone());
    }
    page = page.child(section_title("Playback")).child(
        card_group().child(
            row()
                .id(upgrade_id)
                .w_full()
                .min_h(54.0)
                .px(14.0)
                .py(10.0)
                .align_center()
                .justify_between()
                .gap(12.0)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text("Lossless auto-upgrade", bold(13.5, text_color())))
                        .child(text(
                            "Switch seamlessly to matching FLAC tracks on your connected servers mid-song.",
                            font(11.5, text_tertiary()).line_height(1.35),
                        )),
                )
                .child(toggle_switch(ui, upgrade_id, upgrade_on)),
        ),
    );

    if shell.settings_ui.media_servers.form_open {
        page = page.child(render_form(shell, ui));
    }

    page
}

fn render_form<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    let mut cancel_pin = false;
    let mut start_pin: Option<Option<String>> = None;
    let mut scan_dlna = false;
    let mut trigger_test = false;
    let mut trigger_save = false;
    let mut close_form = false;

    let form_el = {
        let ms = &mut shell.settings_ui.media_servers;
        let is_edit = ms.editing_id.is_some();

        // Server kind selector with Liquid Droplet
        let kind_active = ServerKind::ALL
            .iter()
            .position(|&k| k == ms.kind)
            .map(|i| id_at("ms-kind", i));
        let kind_drop = droplet(ui, id("ms-kind-drop"), kind_active, None, DropletStyle::accent(999.0));
        let mut kind_pills = row().gap(6.0).wrap().child(kind_drop.layer);
        for (i, &kind) in ServerKind::ALL.iter().enumerate() {
            let me = id_at("ms-kind", i);
            if ui.clicked(me) && ms.kind != kind {
                ms.kind = kind;
                ms.auth_mode = match kind {
                    ServerKind::WebDav => AuthMode::Password,
                    _ => AuthMode::ApiKey,
                };
                ms.test_result = None;
                ms.clear_aux();
                cancel_pin = true;
            }
            let active = ms.kind == kind;
            let act_t = ui.active_t(me, active);
            let h = hover(ui, me);
            let bg = if active && !kind_drop.active_drawn {
                accent()
            } else if active {
                Color::TRANSPARENT
            } else {
                surface_hover().with_alpha(0.65 + 0.35 * h)
            };
            kind_pills = kind_pills.child(
                row()
                    .id(me)
                    .h(30.0)
                    .px(12.0)
                    .radius(999.0)
                    .center()
                    .bg(bg)
                    .child(text(
                        kind.label(),
                        bold(12.0, text_color().lerp(accent_ink(), act_t)).lines(1),
                    )),
            );
        }

        // Optional DLNA LAN discovery helper
        let dlna_el = (ms.kind == ServerKind::Dlna).then(|| {
            let scan_id = id("ms-dlna-scan");
            if !ms.dlna_scanning && ui.clicked(scan_id) {
                ms.dlna_scanning = true;
                scan_dlna = true;
            }
            let sh = hover(ui, scan_id);
            let mut block = col().w_full().gap(8.0).child(
                row()
                    .w_full()
                    .align_center()
                    .justify_between()
                    .gap(8.0)
                    .child(text("Local network discovery", font(12.0, text_secondary())))
                    .child(
                        row()
                            .id(scan_id)
                            .h(30.0)
                            .px(12.0)
                            .gap(6.0)
                            .radius(999.0)
                            .center()
                            .bg(surface_hover().with_alpha(0.6 + 0.4 * sh))
                            .stroke(1.0, border_subtle())
                            .child(icon("search", 11.5, text_color()))
                            .child(text(
                                if ms.dlna_scanning { "Scanning..." } else { "Scan LAN" },
                                bold(12.0, text_color()).lines(1),
                            )),
                    ),
            );
            if !ms.dlna_found.is_empty() {
                let mut list = col().w_full().gap(6.0);
                for (i, srv) in ms.dlna_found.clone().iter().enumerate() {
                    let pick_id = id_at("ms-dlna-pick", i);
                    if ui.clicked(pick_id) {
                        ms.name = srv.name.clone();
                        ms.base_url = srv.base_url.clone();
                        ms.test_result = None;
                    }
                    let ph = hover(ui, pick_id);
                    let meta = format!("{} · {}", srv.detail, srv.base_url);
                    list = list.child(
                        row()
                            .id(pick_id)
                            .w_full()
                            .px(12.0)
                            .py(8.0)
                            .radius(10.0)
                            .align_center()
                            .justify_between()
                            .gap(8.0)
                            .bg(surface_hover().with_alpha(0.45 + 0.4 * ph))
                            .stroke(1.0, border_subtle())
                            .child(
                                col()
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .gap(1.0)
                                    .child(text_raw(srv.name.clone(), bold(12.5, text_color()).lines(1)))
                                    .child(text_raw(meta, font(11.0, text_tertiary()).lines(1))),
                            )
                            .child(text("Use", bold(11.5, accent()))),
                    );
                }
                block = block.child(list);
            } else if ms.dlna_scanned && !ms.dlna_scanning {
                block = block.child(text("No DLNA servers found on this network.", font(11.5, text_tertiary())));
            }
            block
        });

        let (name_el, _, _) = text_field(
            ui,
            id("ms-name"),
            &mut ms.name,
            TextFieldOpts {
                placeholder: "Display name",
                max_len: 48,
                height: 36.0,
                radius: 10.0,
                font_size: 13.0,
                ..TextFieldOpts::default()
            },
        );
        let (url_el, _, _) = text_field(
            ui,
            id("ms-url"),
            &mut ms.base_url,
            TextFieldOpts {
                placeholder: url_placeholder(ms.kind),
                max_len: 240,
                height: 36.0,
                radius: 10.0,
                font_size: 13.0,
                ..TextFieldOpts::default()
            },
        );

        let show_http_warn =
            ms.base_url.trim().starts_with("http://") && !is_lan_or_loopback_url(ms.base_url.trim());

        // Plex OAuth PIN section
        let plex_el = (ms.kind == ServerKind::Plex).then(|| {
            let sign_id = id("ms-plex-pin-btn");
            let abort_id = id("ms-plex-pin-cancel");
            if !ms.plex_signing_in && ui.clicked(sign_id) {
                ms.plex_error = None;
                start_pin = Some(ms.editing_id.clone());
            } else if ms.plex_signing_in && ui.clicked(abort_id) {
                ms.plex_signing_in = false;
                ms.plex_pin = None;
                cancel_pin = true;
            }
            let sh = hover(ui, sign_id);
            let mut block = col().w_full().gap(8.0);
            if let Some(pin) = &ms.plex_pin {
                let code_line = format!("Waiting for Plex approval · Code {}", pin.code);
                block = block.child(
                    row()
                        .w_full()
                        .px(12.0)
                        .py(9.0)
                        .radius(10.0)
                        .align_center()
                        .justify_between()
                        .gap(8.0)
                        .bg(pill_active())
                        .stroke(1.0, border_subtle())
                        .child(text_raw(code_line, font(12.0, text_color()).lines(2)).grow(1.0).min_w(0.0))
                        .child(
                            row()
                                .id(abort_id)
                                .h(26.0)
                                .px(10.0)
                                .radius(999.0)
                                .center()
                                .bg(surface_hover())
                                .child(text("Cancel", bold(11.5, text_secondary()))),
                        ),
                );
            } else {
                let connected = !ms.access_token.is_empty();
                block = block.child(
                    row()
                        .w_full()
                        .align_center()
                        .justify_between()
                        .gap(8.0)
                        .child(
                            row()
                                .id(sign_id)
                                .h(32.0)
                                .px(14.0)
                                .gap(6.0)
                                .radius(999.0)
                                .center()
                                .bg(surface_hover().with_alpha(0.65 + 0.35 * sh))
                                .stroke(1.0, border_subtle())
                                .child(icon(if connected { "check" } else { "link" }, 12.0, if connected { accent() } else { text_color() }))
                                .child(text(
                                    if connected { "Plex signed in" } else { "Sign in with Plex" },
                                    bold(12.0, text_color()).lines(1),
                                )),
                        )
                        .child(text("Or paste an X-Plex-Token below", font(11.5, text_tertiary()))),
                );
            }
            if let Some(err) = &ms.plex_error {
                block = block.child(text_raw(err.clone(), font(11.5, SYS_RED)));
            }
            if !ms.plex_servers.is_empty() {
                let mut list = col().w_full().gap(6.0);
                for (i, srv) in ms.plex_servers.clone().iter().enumerate() {
                    let pick_id = id_at("ms-plex-pick", i);
                    if ui.clicked(pick_id) {
                        ms.name = srv.name.clone();
                        ms.base_url = srv.base_url.clone();
                        ms.test_result = None;
                    }
                    let ph = hover(ui, pick_id);
                    let meta = format!("{} · {}", srv.detail, srv.base_url);
                    list = list.child(
                        row()
                            .id(pick_id)
                            .w_full()
                            .px(12.0)
                            .py(8.0)
                            .radius(10.0)
                            .align_center()
                            .justify_between()
                            .gap(8.0)
                            .bg(surface_hover().with_alpha(0.45 + 0.4 * ph))
                            .stroke(1.0, border_subtle())
                            .child(
                                col()
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .gap(1.0)
                                    .child(text_raw(srv.name.clone(), bold(12.5, text_color()).lines(1)))
                                    .child(text_raw(meta, font(11.0, text_tertiary()).lines(1))),
                            )
                            .child(text("Use", bold(11.5, accent()))),
                    );
                }
                block = block.child(list);
            }
            block
        });

        let auth_el = ms.kind.supports_auth().then(|| {
            let show_switcher = ms.kind != ServerKind::Plex;
            let mut wrap = col().w_full().gap(8.0);
            if show_switcher {
                let auth_active = AuthMode::ALL
                    .iter()
                    .position(|&m| m == ms.auth_mode)
                    .map(|i| id_at("ms-auth", i));
                let auth_drop = droplet(ui, id("ms-auth-drop"), auth_active, None, DropletStyle::pill(999.0));
                let mut auth_pills = row().gap(6.0).wrap().child(auth_drop.layer);
                for (i, &mode) in AuthMode::ALL.iter().enumerate() {
                    let me = id_at("ms-auth", i);
                    if ui.clicked(me) && ms.auth_mode != mode {
                        ms.auth_mode = mode;
                        ms.test_result = None;
                    }
                    let active = ms.auth_mode == mode;
                    let act_t = ui.active_t(me, active);
                    let h = hover(ui, me);
                    let bg = if active && !auth_drop.active_drawn {
                        pill_active()
                    } else if active {
                        Color::TRANSPARENT
                    } else {
                        surface_hover().with_alpha(0.55 + 0.35 * h)
                    };
                    auth_pills = auth_pills.child(
                        row()
                            .id(me)
                            .h(28.0)
                            .px(11.0)
                            .radius(999.0)
                            .center()
                            .bg(bg)
                            .child(text(
                                mode.label(ms.kind),
                                bold(12.0, text_secondary().lerp(text_color(), act_t.max(h * 0.6))).lines(1),
                            )),
                    );
                }
                wrap = wrap.child(
                    col()
                        .w_full()
                        .gap(6.0)
                        .child(text("Authentication", font(12.0, text_secondary())))
                        .child(auth_pills),
                );
            }

            let creds_el = match ms.auth_mode {
                AuthMode::ApiKey => {
                    let key_label = if ms.kind == ServerKind::Plex {
                        "X-Plex-Token"
                    } else if ms.kind == ServerKind::WebDav {
                        "Bearer token"
                    } else {
                        "API key"
                    };
                    let (key_el, _, _) = text_field(
                        ui,
                        id("ms-apikey"),
                        &mut ms.api_key,
                        TextFieldOpts {
                            placeholder: if is_edit {
                                "Leave blank to keep saved key"
                            } else {
                                key_label
                            },
                            max_len: 200,
                            height: 36.0,
                            radius: 10.0,
                            font_size: 13.0,
                            masked: true,
                            ..TextFieldOpts::default()
                        },
                    );
                    col()
                        .w_full()
                        .gap(4.0)
                        .child(text(key_label, font(12.0, text_secondary())))
                        .child(key_el)
                }
                AuthMode::Password => {
                    let (user_el, _, _) = text_field(
                        ui,
                        id("ms-user"),
                        &mut ms.username,
                        TextFieldOpts {
                            placeholder: if ms.kind == ServerKind::WebDav {
                                "Username (optional for LAN)"
                            } else {
                                "Username"
                            },
                            max_len: 80,
                            height: 36.0,
                            radius: 10.0,
                            font_size: 13.0,
                            ..TextFieldOpts::default()
                        },
                    );
                    let (pw_el, _, _) = text_field(
                        ui,
                        id("ms-pass"),
                        &mut ms.password,
                        TextFieldOpts {
                            placeholder: if is_edit {
                                "Leave blank to keep saved password"
                            } else {
                                "Password"
                            },
                            max_len: 160,
                            height: 36.0,
                            radius: 10.0,
                            font_size: 13.0,
                            masked: true,
                            ..TextFieldOpts::default()
                        },
                    );
                    col()
                        .w_full()
                        .gap(8.0)
                        .child(
                            col()
                                .w_full()
                                .gap(4.0)
                                .child(text("Username", font(12.0, text_secondary())))
                                .child(user_el),
                        )
                        .child(
                            col()
                                .w_full()
                                .gap(4.0)
                                .child(text("Password", font(12.0, text_secondary())))
                                .child(pw_el),
                        )
                }
            };
            wrap.child(creds_el)
        });

        let tr_el = ms.kind.supports_transcode().then(|| {
            let tr_active = TranscodePolicy::ALL
                .iter()
                .position(|&p| p == ms.transcode_policy)
                .map(|i| id_at("ms-tr", i));
            let tr_drop = droplet(ui, id("ms-tr-drop"), tr_active, None, DropletStyle::pill(999.0));
            let mut tr_pills = row().gap(6.0).wrap().child(tr_drop.layer);
            for (i, &policy) in TranscodePolicy::ALL.iter().enumerate() {
                let me = id_at("ms-tr", i);
                if ui.clicked(me) {
                    ms.transcode_policy = policy;
                }
                let active = ms.transcode_policy == policy;
                let act_t = ui.active_t(me, active);
                let h = hover(ui, me);
                let bg = if active && !tr_drop.active_drawn {
                    pill_active()
                } else if active {
                    Color::TRANSPARENT
                } else {
                    surface_hover().with_alpha(0.55 + 0.35 * h)
                };
                tr_pills = tr_pills.child(
                    row()
                        .id(me)
                        .h(28.0)
                        .px(11.0)
                        .radius(999.0)
                        .center()
                        .bg(bg)
                        .child(text(
                            policy.label(),
                            bold(12.0, text_secondary().lerp(text_color(), act_t.max(h * 0.6))).lines(1),
                        )),
                );
            }
            col()
                .w_full()
                .gap(6.0)
                .child(text("Streaming quality", font(12.0, text_secondary())))
                .child(tr_pills)
        });

        let cert_id = id("ms-self-signed");
        if ui.clicked(cert_id) {
            ms.allow_invalid_certs = !ms.allow_invalid_certs;
        }
        let cert_row = row()
            .id(cert_id)
            .w_full()
            .min_h(44.0)
            .align_center()
            .justify_between()
            .gap(12.0)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text("Allow self-signed HTTPS", bold(13.0, text_color())))
                    .child(text("Applies only to this server", font(11.5, text_tertiary()))),
            )
            .child(toggle_switch(ui, cert_id, ms.allow_invalid_certs));

        let status_banner = ms.test_result.as_ref().map(|res| match res {
            Ok(ok) => {
                let line = format!(
                    "Connected to {} {} · {} · {} ms",
                    ok.server_name, ok.server_version, ok.auth_mode, ok.latency_ms
                );
                row()
                    .w_full()
                    .px(12.0)
                    .py(8.0)
                    .radius(10.0)
                    .gap(8.0)
                    .align_center()
                    .bg(pill_active())
                    .stroke(1.0, border_subtle())
                    .child(icon("check", 13.0, accent()))
                    .child(text_raw(line, font(12.0, text_color()).lines(2)).grow(1.0).min_w(0.0))
            }
            Err(err) => row()
                .w_full()
                .px(12.0)
                .py(8.0)
                .radius(10.0)
                .gap(8.0)
                .align_center()
                .bg(SYS_RED.with_alpha(0.12))
                .stroke(1.0, SYS_RED.with_alpha(0.35))
                .child(icon("info", 13.0, SYS_RED))
                .child(text_raw(err.clone(), font(12.0, text_color()).lines(2)).grow(1.0).min_w(0.0)),
        });

        let test_id = id("ms-test-btn");
        let save_id = id("ms-save-btn");
        let cancel_id = id("ms-cancel-btn");
        let testing = ms.testing;
        let saving = ms.saving;

        if !testing && ui.clicked(test_id) {
            trigger_test = true;
        } else if !saving && ui.clicked(save_id) {
            trigger_save = true;
        } else if ui.clicked(cancel_id) {
            close_form = true;
        }

        let th = hover(ui, test_id);
        let sh = hover(ui, save_id);
        let ch = hover(ui, cancel_id);
        let sp = bounce(ui, save_id, 1.0, 0.95);

        let actions = row()
            .w_full()
            .gap(8.0)
            .align_center()
            .justify_between()
            .child(
                row()
                    .id(test_id)
                    .h(34.0)
                    .px(14.0)
                    .radius(999.0)
                    .center()
                    .bg(surface_hover().with_alpha(0.6 + 0.4 * th))
                    .stroke(1.0, border_subtle())
                    .child(text(
                        if testing { "Testing..." } else { "Test connection" },
                        bold(12.5, text_color()).lines(1),
                    )),
            )
            .child(
                row()
                    .gap(8.0)
                    .align_center()
                    .child(
                        row()
                            .id(cancel_id)
                            .h(34.0)
                            .px(14.0)
                            .radius(999.0)
                            .center()
                            .bg(surface_hover().with_alpha(0.45 * ch))
                            .child(text(
                                "Cancel",
                                bold(12.5, text_secondary().lerp(text_color(), ch)).lines(1),
                            )),
                    )
                    .child(
                        row()
                            .id(save_id)
                            .h(34.0)
                            .px(16.0)
                            .radius(999.0)
                            .center()
                            .bg(accent().with_alpha(if saving { 0.7 } else { 0.92 + 0.08 * sh }))
                            .scale(sp)
                            .child(text(
                                if saving { "Saving..." } else { "Save server" },
                                bold(12.5, accent_ink()).lines(1),
                            )),
                    ),
            );

        col()
            .w_full()
            .child(section_title(if is_edit { "Edit server" } else { "Add server" }))
            .child(
                card_group().child(
                    col()
                        .w_full()
                        .pad(10.0, 12.0, 12.0, 12.0)
                        .gap(12.0)
                        .child(
                            col()
                                .w_full()
                                .gap(6.0)
                                .child(text("Server type", font(12.0, text_secondary())))
                                .child(kind_pills),
                        )
                        .child_opt(dlna_el)
                        .child(
                            col()
                                .w_full()
                                .gap(4.0)
                                .child(text("Display name", font(12.0, text_secondary())))
                                .child(name_el),
                        )
                        .child(
                            col()
                                .w_full()
                                .gap(4.0)
                                .child(text("Server URL", font(12.0, text_secondary())))
                                .child(url_el)
                                .child_if(show_http_warn, || {
                                    text(
                                        "Plain HTTP outside your local network sends traffic unencrypted.",
                                        font(11.5, SYS_ORANGE),
                                    )
                                }),
                        )
                        .child_opt(plex_el)
                        .child_opt(auth_el)
                        .child_opt(tr_el)
                        .child(row_divider())
                        .child(cert_row)
                        .child_opt(status_banner)
                        .child(actions),
                ),
            )
    };

    if cancel_pin {
        shell.backend.remote_plex_pin_cancel();
    }
    if let Some(eid) = start_pin {
        shell.backend.remote_plex_pin_start(eid);
    }
    if scan_dlna {
        shell.backend.remote_discover_dlna();
    }
    if trigger_test {
        let account = shell.settings_ui.media_servers.draft_account();
        let secret = shell.settings_ui.media_servers.draft_secret();
        shell.settings_ui.media_servers.testing = true;
        shell.settings_ui.media_servers.test_result = None;
        shell.backend.remote_test(account, secret);
    } else if trigger_save {
        let account = shell.settings_ui.media_servers.draft_account();
        let secret = shell.settings_ui.media_servers.draft_secret();
        shell.settings_ui.media_servers.saving = true;
        shell.backend.remote_save(account, (!secret.is_empty()).then_some(secret));
    } else if close_form {
        shell.backend.remote_plex_pin_cancel();
        shell.settings_ui.media_servers.close_form();
    }

    form_el
}
