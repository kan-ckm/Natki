// the integrations page in settings, discord's status with a live preview of what friends see, plus last.fm and listenbrainz scrobbling

use super::integrations::{
    accounts, activity, builtin_discord_client_id, is_valid_discord_client_id,
    resolve_discord_client_id, scrobbling_on,
};
use super::settings::{action_pill, back_button, card_group, light_badge, page_title, row_divider, section_title, slider_row, toggle_row};
use super::settings_prefs::{pref_bool, pref_f32, pref_str, set_pref};
use super::Shell;
use crate::backend::Backend;
use crate::gfx::{Color, Rect};
use crate::theme::{accent, accent_ink, bold, border_subtle, font, pill_active, surface, surface_hover, text_color, text_secondary, text_tertiary};
use crate::ui::{col, div, droplet, icon, id, id_at, image, paint, row, text, DropletStyle, El, Painter, Ui};
use crate::widgets::{hover, text_field, TextFieldOpts};
use natki_core::integrations::discord::DiscordStatus;
use natki_core::integrations::spotify::SpotifyTrack;
use natki_core::youtube::models::{AlbumRef, ArtistRef, SongItem};
use serde_json::json;
use std::collections::HashMap;

const GREEN: Color = Color::hex(0x4ade80);
// discord's own dark popout colours, so the preview reads like the real thing
const DC_CARD: Color = Color::hex(0x111214);
const DC_TEXT: Color = Color::hex(0xdbdee1);
const DC_MUTED: Color = Color::hex(0xb5bac1);
const DC_BUTTON: Color = Color::hex(0x4e5058);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SyncService {
    #[default]
    Spotify,
    AppleMusic,
    YouTubeMusic,
}

impl SyncService {
    pub(super) const ALL: [Self; 3] = [Self::Spotify, Self::AppleMusic, Self::YouTubeMusic];

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Spotify => "Spotify",
            Self::AppleMusic => "Apple Music",
            Self::YouTubeMusic => "YouTube Music",
        }
    }

    pub(super) fn icon_name(self) -> &'static str {
        match self {
            Self::Spotify => "spotify",
            Self::AppleMusic => "appleMusic",
            Self::YouTubeMusic => "youtubeMusic",
        }
    }

    pub(super) fn connect_title(self) -> &'static str {
        match self {
            Self::Spotify => "Connect Spotify",
            Self::AppleMusic => "Connect Apple Music",
            Self::YouTubeMusic => "Connect YouTube Music",
        }
    }

    pub(super) fn sign_in_label(self) -> &'static str {
        match self {
            Self::Spotify => "Sign in with Spotify",
            Self::AppleMusic => "Sign in with Apple Music",
            Self::YouTubeMusic => "Sign in with YouTube Music",
        }
    }

    pub(super) fn default_user(self) -> &'static str {
        match self {
            Self::Spotify => "Spotify user",
            Self::AppleMusic => "Apple Music user",
            Self::YouTubeMusic => "YouTube Music user",
        }
    }

    pub(super) fn tab_id(self) -> &'static str {
        match self {
            Self::Spotify => "sync-tab-spotify",
            Self::AppleMusic => "sync-tab-apple",
            Self::YouTubeMusic => "sync-tab-ytm",
        }
    }

    pub(super) fn link_placeholder(self) -> &'static str {
        match self {
            Self::Spotify => "Paste open.spotify.com playlist, album, or track link",
            Self::AppleMusic => "Paste music.apple.com playlist, album, or song link",
            Self::YouTubeMusic => "Paste music.youtube.com playlist link",
        }
    }

    pub(super) fn file_import_label(self) -> Option<&'static str> {
        match self {
            Self::Spotify => Some("Import CSV or JSON"),
            Self::AppleMusic => Some("Import XML or CSV"),
            Self::YouTubeMusic => None,
        }
    }
}

// shared transient UI state for Spotify / Apple Music / YouTube Music sync tabs
#[derive(Default)]
pub(crate) struct SyncPickerUi {
    pub(super)link: String,
    pub connecting: bool,
    pub(super)candidates_for: Option<String>,
    pub(super)candidates: Vec<SongItem>,
    pub(super)candidates_loading: bool,
    pub(super)playlists_loading: bool,
    pub(super)expanded: Option<String>,
    pub(super)remote_tracks: HashMap<String, Vec<SpotifyTrack>>,
    pub(super)tracks_loading: Option<String>,
    pub(super)playlist_search: String,
    pub(super)track_search: String,
    pub(super)unmatched_search: String,
    pub(super)more_open: bool,
    pub(super)importing_artists: bool,
    pub(super)last_banner: Option<(bool, String)>,
}

impl SyncPickerUi {
    pub(super) fn clear_remote(&mut self) {
        self.playlists_loading = false;
        self.expanded = None;
        self.remote_tracks.clear();
        self.tracks_loading = None;
        self.playlist_search.clear();
        self.track_search.clear();
        self.unmatched_search.clear();
        self.more_open = false;
        self.importing_artists = false;
    }

    pub(super) fn clear_candidates(&mut self) {
        self.candidates_for = None;
        self.candidates.clear();
        self.candidates_loading = false;
    }
}

// the text being typed on these pages, copied from settings when a page opens and written back as it changes
#[derive(Default)]
pub(crate) struct IntegrationsUi {
    pub sub: Option<&'static str>,
    pub sync_service: SyncService,
    loaded: bool,
    details: String,
    state: String,
    large_text: String,
    client_id: String,
    lb_token: String,
    lfm_key: String,
    lfm_secret: String,
    pub lastfm_waiting: bool,
    pub lb_checking: bool,
    pub spotify: SyncPickerUi,
    pub apple: SyncPickerUi,
    pub(super)apple_token_input: String,
    pub(super)apple_show_token_box: bool,
    pub ytmusic: SyncPickerUi,
    pub(super)ytmusic_cookie_input: String,
    pub(super)ytmusic_show_cookie_box: bool,
}

impl IntegrationsUi {
    pub fn reset(&mut self) {
        self.sub = None;
        self.loaded = false;
    }
}

pub(super) fn render<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    if !shell.settings_ui.integrations.loaded {
        load_fields(shell);
    }
    if ui.clicked(id("int-back")) {
        shell.settings_ui.integrations.sub = None;
    }
    for (me, sub) in [
        ("int-open-sync", "sync"),
        ("int-open-discord", "discord"),
        ("int-open-lb", "listenbrainz"),
        ("int-open-mcp", "mcp"),
    ] {
        if ui.clicked(id(me)) {
            shell.settings_ui.integrations.sub = Some(sub);
        }
    }
    if lastfm_available(shell) && ui.clicked(id("int-open-lastfm")) {
        shell.settings_ui.integrations.sub = Some("lastfm");
    }
    match shell.settings_ui.integrations.sub {
        Some("discord") => discord_page(shell, ui, dirty),
        Some("sync") => super::music_sync::sync_page(shell, ui),
        Some("spotify") => {
            shell.settings_ui.integrations.sync_service = SyncService::Spotify;
            shell.settings_ui.integrations.sub = Some("sync");
            super::music_sync::sync_page(shell, ui)
        }
        Some("apple_music") => {
            shell.settings_ui.integrations.sync_service = SyncService::AppleMusic;
            shell.settings_ui.integrations.sub = Some("sync");
            super::music_sync::sync_page(shell, ui)
        }
        Some("youtube_music") => {
            shell.settings_ui.integrations.sync_service = SyncService::YouTubeMusic;
            shell.settings_ui.integrations.sub = Some("sync");
            super::music_sync::sync_page(shell, ui)
        }
        Some("lastfm") => lastfm_page(shell, ui, dirty),
        Some("listenbrainz") => listenbrainz_page(shell, ui, dirty),
        Some("mcp") => mcp_page(shell, ui, dirty),
        _ => hub(shell, ui, dirty),
    }
}

fn load_fields(shell: &mut Shell) {
    let s = &shell.settings;
    let f = &mut shell.settings_ui.integrations;
    f.details = pref_str(s, &["integrations", "discord", "details"], "{name}").to_string();
    f.state = pref_str(s, &["integrations", "discord", "state"], "{artist}").to_string();
    f.large_text = pref_str(s, &["integrations", "discord", "largeText"], "{album}").to_string();
    f.client_id = pref_str(s, &["integrations", "discord", "clientId"], "").to_string();
    f.lb_token = pref_str(s, &["integrations", "listenbrainz", "token"], "").to_string();
    f.lfm_key = pref_str(s, &["integrations", "lastfm", "key"], "").to_string();
    f.lfm_secret = pref_str(s, &["integrations", "lastfm", "secret"], "").to_string();
    f.loaded = true;
}

fn hub<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let s = &shell.settings;
    let discord_on = pref_bool(s, &["integrations", "discord", "enabled"], true);
    let (discord_line, discord_live) = match (discord_on, shell.backend.discord_status()) {
        (false, _) => ("Off", false),
        (true, DiscordStatus::Connected) => ("Showing on your profile", true),
        (true, _) if discord_client_missing(shell) => ("Needs an application ID", false),
        (true, _) => ("Waiting for the Discord app", false),
    };
    let discord_line = crate::i18n::tr_str(discord_line).to_string();
    let lfm_user = pref_str(s, &["integrations", "lastfm", "user"], "").to_string();
    let lb_user = pref_str(s, &["integrations", "listenbrainz", "user"], "").to_string();
    let signed = |user: &str| {
        if user.is_empty() {
            crate::i18n::tr_str("Not connected").to_string()
        } else {
            crate::i18n::tr(format!("Signed in as {user}").into()).into_owned()
        }
    };
    let mcp_on = pref_bool(s, &["integrations", "mcp", "enabled"], false);
    let (mcp_line, mcp_live) = if !mcp_on {
        (crate::i18n::tr_str("Off").to_string(), false)
    } else if !shell.mcp_status.failure.is_empty() {
        (crate::i18n::tr_str("Listener error").to_string(), false)
    } else if shell.mcp_status.listening {
        let n = shell.mcp_status.clients;
        let noun = if n == 1 { "client" } else { "clients" };
        (crate::i18n::tr(format!("Listening \u{b7} {n} connected {noun}").into()).into_owned(), true)
    } else {
        (crate::i18n::tr_str("Starting...").to_string(), false)
    };

    let scrobble = scrobbling_on(s);
    let at = pref_f32(s, &["integrations", "scrobbleAt"], 0.5).clamp(0.3, 1.0);
    let (r_scrob, f_scrob) = toggle_row(ui, id("int-scrobble"), Some("chart"), "Scrobble", scrobble);
    let (r_at, at_changed) = slider_row(ui, id("int-scrobble-at"), "Scrobble after", format!("{}%", (at * 100.0).round() as i32), at, 0.3, 1.0, 0.05);
    if f_scrob {
        set_pref(&mut shell.settings, &["integrations", "scrobble"], json!(!scrobble));
        *dirty = true;
    }
    if let Some(v) = at_changed {
        set_pref(&mut shell.settings, &["integrations", "scrobbleAt"], json!(v));
        *dirty = true;
    }
    let mut note = None;
    if let Some(err) = shell.integrations.last_error.clone() {
        note = Some(text(crate::i18n::tr(format!("{err} didn't take the last scrobble. It'll keep trying with the next song.").into()), font(12.5, text_secondary())).margin(10.0, 0.0, 0.0, 8.0));
    }

    let connected_names: Vec<&str> = [
        shell.spotify.connected.then_some("Spotify"),
        shell.apple_music.connected.then_some("Apple Music"),
        shell.ytmusic.connected.then_some("YouTube Music"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let sync_live = !connected_names.is_empty() || shell.any_sync_active();
    let sync_line = if shell.any_sync_active() {
        crate::i18n::tr_str("Syncing...").to_string()
    } else if !connected_names.is_empty() {
        crate::i18n::tr(format!("{} connected", connected_names.join(" \u{b7} ")).into()).into_owned()
    } else {
        crate::i18n::tr_str("Spotify, Apple Music, YouTube Music").to_string()
    };

    let lastfm_ok = lastfm_available(shell);
    col()
        .w_full()
        .gap(12.0)
        .child(page_title("Integrations"))
        .child(hub_card(ui, "int-open-sync", "update", "Music Sync", sync_line, sync_live))
        .child(hub_card(ui, "int-open-discord", "share", "Discord", discord_line, discord_live))
        .child(if lastfm_ok {
            hub_card(ui, "int-open-lastfm", "chart", "Last.fm", signed(&lfm_user), !lfm_user.is_empty())
        } else {
            coming_soon_hub_card("chart", "Last.fm")
        })
        .child(hub_card(ui, "int-open-lb", "music", "ListenBrainz", signed(&lb_user), !lb_user.is_empty()))
        .child(hub_card(ui, "int-open-mcp", "link", "Local MCP server", mcp_line, mcp_live))
        .child(section_title("Scrobbling"))
        .child(card_group().child(r_scrob).child(row_divider()).child(r_at))
        .child_opt(note)
}

fn coming_soon_hub_card<'a>(glyph: &'static str, title: &'static str) -> El<'a> {
    row()
        .w_full()
        .pad(16.0, 18.0, 16.0, 18.0)
        .gap(14.0)
        .radius(26.0)
        .align_center()
        .opacity(0.68)
        .bg(surface())
        .stroke(1.0, border_subtle())
        .child(light_badge(glyph))
        .child(text(title, bold(15.5, text_secondary())).grow(1.0).min_w(0.0))
        .child(
            row()
                .px(9.0)
                .py(3.0)
                .radius(999.0)
                .bg(pill_active())
                .stroke(1.0, border_subtle())
                .no_shrink()
                .child(text("Coming soon", bold(11.0, text_tertiary()))),
        )
}

fn lastfm_available(shell: &Shell) -> bool {
    natki_core::integrations::scrobble::LASTFM_KEY.is_some()
        || !pref_str(&shell.settings, &["integrations", "lastfm", "key"], "").trim().is_empty()
        || !pref_str(&shell.settings, &["integrations", "lastfm", "user"], "").trim().is_empty()
}

fn hub_card<'a>(ui: &mut Ui, me: &'static str, glyph: &'static str, title: &'static str, line: String, live: bool) -> El<'a> {
    let me = id(me);
    let h = hover(ui, me);
    row()
        .id(me)
        .w_full()
        .pad(16.0, 18.0, 16.0, 18.0)
        .gap(14.0)
        .radius(26.0)
        .bg(surface().lerp(surface_hover(), h))
        .stroke(1.0, border_subtle())
        .child(light_badge(glyph))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(row().gap(7.0).align_center().child(text(title, bold(15.5, text_color()))).child_if(live, || div().size(7.0, 7.0).radius(3.5).bg(GREEN)))
                .child(text(line, font(12.5, text_secondary()).lines(1))),
        )
        .child(icon("chevron", 15.0, text_secondary()))
}

fn discord_client_missing(shell: &Shell) -> bool {
    resolve_discord_client_id(&shell.settings).is_empty()
}

fn discord_page<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let s = &shell.settings;
    let on = pref_bool(s, &["integrations", "discord", "enabled"], true);
    let hide = pref_bool(s, &["integrations", "discord", "clearOnPause"], false);
    let buttons = pref_bool(s, &["integrations", "discord", "buttons"], true);
    let listening = pref_str(s, &["integrations", "discord", "kind"], "listening") != "playing";
    let (r_on, f_on) = toggle_row(ui, id("dc-on"), Some("share"), "Show on my profile", on);
    let (r_hide, f_hide) = toggle_row(ui, id("dc-hide"), Some("pause"), "Hide while paused", hide);
    let (r_btn, f_btn) = toggle_row(ui, id("dc-buttons"), Some("link"), "Buttons", buttons);
    for (flip, key, was) in [(f_on, "enabled", on), (f_hide, "clearOnPause", hide), (f_btn, "buttons", buttons)] {
        if flip {
            set_pref(&mut shell.settings, &["integrations", "discord", key], json!(!was));
            if key == "enabled" {
                shell.backend.discord_set_enabled(!was);
                shell.backend.discord_client(resolve_discord_client_id(&shell.settings));
            }
            *dirty = true;
        }
    }
    if ui.clicked(id("dc-reconnect")) {
        shell.backend.discord_client(resolve_discord_client_id(&shell.settings));
        shell.backend.discord_set_enabled(pref_bool(&shell.settings, &["integrations", "discord", "enabled"], true));
        shell.backend.discord_reconnect();
        shell.toast("Reconnecting to Discord...".into());
    }
    if ui.clicked(id("dc-portal")) {
        let _ = natki_core::integrations::open_in_browser("https://discord.com/developers/applications");
    }
    let (dc_status_line, dc_live) = match (on, shell.backend.discord_status()) {
        (false, _) => ("Off", false),
        (true, DiscordStatus::Connected) => ("Connected to Discord", true),
        (true, _) if discord_client_missing(shell) => ("Needs an application ID", false),
        (true, _) => ("Waiting for the Discord app", false),
    };
    let dc_err = shell.backend.discord_last_error();
    let status_bar = card_group()
        .pad(12.0, 14.0, 12.0, 14.0)
        .margin(0.0, 0.0, 12.0, 0.0)
        .child(
            row()
                .w_full()
                .align_center()
                .justify_between()
                .gap(12.0)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(
                            row()
                                .gap(7.0)
                                .align_center()
                                .child(div().size(8.0, 8.0).radius(4.0).bg(if dc_live { GREEN } else { text_tertiary() }))
                                .child(text(dc_status_line, bold(13.5, text_color()))),
                        )
                        .child_opt(dc_err.map(|e| text(e, font(11.5, Color::hex(0xff8a80)).lines(2)))),
                )
                .child(action_pill(ui, id("dc-reconnect"), "Reconnect", false, false)),
        );

    for (i, kind) in ["listening", "playing"].iter().enumerate() {
        if ui.clicked(id_at("dc-kind", i)) {
            set_pref(&mut shell.settings, &["integrations", "discord", "kind"], json!(kind));
            *dirty = true;
        }
    }
    let active_kind_id = Some(id_at("dc-kind", if listening { 0 } else { 1 }));
    let kind_drop = droplet(ui, id("dc-kind-drop"), active_kind_id, None, DropletStyle::accent(999.0));
    let kinds = ["Listening", "Playing"]
        .iter()
        .enumerate()
        .fold(row().gap(7.0).child(kind_drop.layer), |r, (i, label)| {
            r.child(chip(ui, id_at("dc-kind", i), label, (i == 0) == listening, kind_drop.active_drawn))
        });

    let fields = [
        ("dc-details", "Top line", "details", 0usize),
        ("dc-state", "Second line", "state", 1),
        ("dc-large", "Cover hover text", "largeText", 2),
    ];
    let mut lines = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(12.0);
    for (me, label, key, slot) in fields {
        let value = match slot {
            0 => &mut shell.settings_ui.integrations.details,
            1 => &mut shell.settings_ui.integrations.state,
            _ => &mut shell.settings_ui.integrations.large_text,
        };
        let (field, changed, _) = text_field(ui, id(me), value, TextFieldOpts { placeholder: "Leave empty to hide this line", max_len: 120, ..TextFieldOpts::default() });
        if changed {
            let v = value.clone();
            set_pref(&mut shell.settings, &["integrations", "discord", key], json!(v));
            *dirty = true;
        }
        lines = lines.child(col().gap(6.0).child(text(label, bold(12.5, text_secondary())).margin(0.0, 0.0, 0.0, 4.0)).child(field));
    }
    let tokens = ["{name}", "{artist}", "{album}", "{app}"].iter().fold(row().gap(6.0).wrap(), |r, t| {
        r.child(row().px(9.0).py(4.0).radius(999.0).bg(Color::WHITE.with_alpha(0.08)).child(text(*t, font(11.5, text_secondary()))))
    });
    lines = lines.child(tokens);

    let (id_field, id_changed, _) = text_field(
        ui,
        id("dc-client"),
        &mut shell.settings_ui.integrations.client_id,
        TextFieldOpts {
            placeholder: if builtin_discord_client_id().is_some() { "Built in" } else { "Application ID" },
            max_len: 22,
            digits_only: true,
            ..TextFieldOpts::default()
        },
    );
    if id_changed {
        let v = shell.settings_ui.integrations.client_id.clone();
        set_pref(&mut shell.settings, &["integrations", "discord", "clientId"], json!(v));
        shell.backend.discord_client(resolve_discord_client_id(&shell.settings));
        *dirty = true;
    }
    let id_invalid = {
        let v = shell.settings_ui.integrations.client_id.trim();
        !v.is_empty() && !is_valid_discord_client_id(v)
    };

    let preview = discord_preview(shell, ui);
    col()
        .w_full()
        .child(back_button(ui, id("int-back"), "Integrations"))
        .child(page_title("Discord"))
        .child(status_bar)
        .child(preview)
        .child(card_group().margin(14.0, 0.0, 0.0, 0.0).child(r_on).child(row_divider()).child(r_hide).child(row_divider()).child(r_btn))
        .child(section_title("Activity"))
        .child(kinds.margin(0.0, 0.0, 0.0, 4.0))
        .child(section_title("Lines"))
        .child(lines)
        .child(section_title("Discord app"))
        .child(
            card_group()
                .pad(14.0, 14.0, 14.0, 14.0)
                .gap(10.0)
                .child(id_field)
                .child_if(id_invalid, || text("Application IDs are 17–22 digits.", font(11.5, Color::hex(0xff8a80))))
                .child(
                    row()
                        .w_full()
                        .align_center()
                        .justify_between()
                        .gap(10.0)
                        .wrap()
                        .child(
                            text(
                                "Create an app in the Discord Developer Portal and copy its Application ID here, or set DISCORD_CLIENT_ID.",
                                font(11.5, text_tertiary()).line_height(1.35),
                            )
                            .grow(1.0)
                            .min_w(160.0),
                        )
                        .child(action_pill(ui, id("dc-portal"), "Open Discord Developer Portal", false, false)),
                ),
        )
}

fn chip<'a>(ui: &mut Ui, me: crate::ui::Id, label: &'static str, active: bool, drop_drawn: bool) -> El<'a> {
    let h = hover(ui, me);
    let act_t = ui.active_t(me, active);
    let bg = if active && !drop_drawn {
        accent()
    } else if active {
        Color::TRANSPARENT
    } else {
        surface_hover().with_alpha((0.75 + 0.25 * h) * (1.0 - act_t))
    };
    row()
        .id(me)
        .px(14.0)
        .py(8.0)
        .radius(999.0)
        .bg(bg)
        .child(text(label, bold(13.0, text_color().lerp(accent_ink(), act_t))))
}

// what friends see in discord, the playing song or a stand-in, built from the same activity discord is sent
fn discord_preview<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    let sample = SongItem {
        id: "dQw4w9WgXcQ".into(),
        title: "Song name".into(),
        artists: vec![ArtistRef { name: "Artist".into(), id: None }],
        album: Some(AlbumRef { id: String::new(), name: "Album".into() }),
        duration: Some(214),
        thumbnail: String::new(),
        explicit: false,
        music_video_type: None,
        source: None,
    };
    let playing = shell.playing();
    let song = shell.current.clone().unwrap_or(sample);
    let (position, duration) = if shell.current.is_some() { (shell.player.position(), shell.player.duration()) } else { (72.0, 214.0) };
    let a = activity(&shell.settings, &song, position, duration, playing || shell.current.is_none());
    let scale = 2.0;
    let cover = a.large_image.as_deref().and_then(|url| shell.images.get(&shell.backend, url, 80.0, 80.0, scale));
    let heading = if a.kind == 2 { "LISTENING TO NATKI" } else { "PLAYING NATKI" };
    let art = match cover {
        Some(img) => image(img).size(80.0, 80.0).radius(10.0).clip(),
        None => row().size(80.0, 80.0).radius(10.0).center().bg(Color::hex(0x2b2d31)).child(icon("music", 26.0, DC_MUTED)),
    };
    let mut words = col().grow(1.0).min_w(0.0).gap(3.0).justify_center();
    if let Some(d) = a.details.clone() {
        words = words.child(text(d, bold(14.0, DC_TEXT).lines(1)));
    }
    if let Some(s) = a.state.clone() {
        words = words.child(text(s, font(13.0, DC_MUTED).lines(1)));
    }
    if let Some(t) = a.large_text.clone() {
        words = words.child(text(t, font(12.0, DC_MUTED).lines(1)));
    }
    let progress = if a.end_ms.is_some() && duration > 0.0 { (position / duration).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let bar = if a.end_ms.is_some() {
        Some(
            col()
                .w_full()
                .gap(4.0)
                .margin(10.0, 0.0, 0.0, 0.0)
                .child(paint(move |p: &mut Painter<'_>, r: Rect| {
                    p.scene.fill(Rect::new(r.x, r.y, r.w, 4.0), 2.0, DC_BUTTON);
                    p.scene.fill(Rect::new(r.x, r.y, r.w * progress, 4.0), 2.0, Color::WHITE);
                }).w_full().h(4.0))
                .child(row().justify_between().child(text(clock(position), font(11.0, DC_MUTED))).child(text(clock(duration), font(11.0, DC_MUTED)))),
        )
    } else if a.start_ms.is_some() {
        Some(text(crate::i18n::tr(format!("{} elapsed", clock(position)).into()), font(12.0, DC_MUTED)).margin(8.0, 0.0, 0.0, 0.0))
    } else {
        None
    };
    let mut card = col()
        .w_full()
        .max_w(420.0)
        .p(16.0)
        .radius(18.0)
        .bg(DC_CARD)
        .stroke(1.0, Color::WHITE.with_alpha(0.06))
        .child(text(heading, bold(11.5, DC_TEXT).tracking(0.04)).margin(0.0, 0.0, 10.0, 0.0))
        .child(row().w_full().gap(12.0).child(art).child(words))
        .child_opt(bar);
    for (i, (label, _)) in a.buttons.iter().enumerate() {
        let me = id_at("dc-preview-btn", i);
        let h = hover(ui, me);
        card = card.child(
            row().id(me).w_full().h(32.0).radius(6.0).center().margin(8.0, 0.0, 0.0, 0.0).bg(DC_BUTTON.lerp(Color::hex(0x6d6f78), h)).child(text(label.clone(), bold(13.0, Color::WHITE))),
        );
    }
    let caption = if shell.current.is_some() { "Live preview" } else { "Preview, with a stand-in song" };
    col().w_full().gap(8.0).child(card).child(text(caption, font(12.0, text_tertiary())).margin(0.0, 0.0, 0.0, 6.0))
}

pub(super) fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

fn lastfm_page<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let user = pref_str(&shell.settings, &["integrations", "lastfm", "user"], "").to_string();
    if ui.clicked(id("lfm-connect")) && !shell.settings_ui.integrations.lastfm_waiting {
        let acc = accounts(&shell.settings);
        shell.settings_ui.integrations.lastfm_waiting = true;
        shell.backend.lastfm_connect(acc.lastfm_key, acc.lastfm_secret);
    }
    if ui.clicked(id("lfm-disconnect")) {
        set_pref(&mut shell.settings, &["integrations", "lastfm", "session"], json!(""));
        set_pref(&mut shell.settings, &["integrations", "lastfm", "user"], json!(""));
        *dirty = true;
    }
    let account = if user.is_empty() {
        let label = if shell.settings_ui.integrations.lastfm_waiting { "Waiting for you in the browser..." } else { "Connect Last.fm" };
        row().p(12.0).child(action_pill(ui, id("lfm-connect"), label, false, true))
    } else {
        row()
            .w_full()
            .px(14.0)
            .py(12.0)
            .gap(12.0)
            .align_center()
            .child(light_badge("check"))
            .child(text(crate::i18n::tr(format!("Signed in as {user}").into()), bold(14.0, text_color())).grow(1.0).min_w(0.0))
            .child(action_pill(ui, id("lfm-disconnect"), "Disconnect", true, false))
    };
    let mut keys = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(10.0);
    let built_in = natki_core::integrations::scrobble::LASTFM_KEY.is_some();
    for (me, slot, key, hint) in [("lfm-key", 0, "key", "API key"), ("lfm-secret", 1, "secret", "Shared secret")] {
        let value = if slot == 0 { &mut shell.settings_ui.integrations.lfm_key } else { &mut shell.settings_ui.integrations.lfm_secret };
        let placeholder = if built_in { "Built in" } else { hint };
        let (field, changed, _) = text_field(ui, id(me), value, TextFieldOpts { placeholder, max_len: 64, ..TextFieldOpts::default() });
        if changed {
            let v = value.clone();
            set_pref(&mut shell.settings, &["integrations", "lastfm", key], json!(v));
            *dirty = true;
        }
        keys = keys.child(field);
    }
    col()
        .w_full()
        .child(back_button(ui, id("int-back"), "Integrations"))
        .child(page_title("Last.fm"))
        .child(card_group().child(account))
        .child(section_title("Your own API key"))
        .child(keys)
}

fn listenbrainz_page<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let user = pref_str(&shell.settings, &["integrations", "listenbrainz", "user"], "").to_string();
    if ui.clicked(id("lb-connect")) && !shell.settings_ui.integrations.lb_checking {
        let token = shell.settings_ui.integrations.lb_token.trim().to_string();
        if token.is_empty() {
            shell.toast("Paste your ListenBrainz token first.".into());
        } else {
            shell.settings_ui.integrations.lb_checking = true;
            shell.backend.listenbrainz_check(token);
        }
    }
    if ui.clicked(id("lb-disconnect")) {
        set_pref(&mut shell.settings, &["integrations", "listenbrainz", "token"], json!(""));
        set_pref(&mut shell.settings, &["integrations", "listenbrainz", "user"], json!(""));
        shell.settings_ui.integrations.lb_token.clear();
        *dirty = true;
    }
    let body = if user.is_empty() {
        let (field, _, submitted) = text_field(ui, id("lb-token"), &mut shell.settings_ui.integrations.lb_token, TextFieldOpts { placeholder: "User token", max_len: 64, ..TextFieldOpts::default() });
        if submitted && !shell.settings_ui.integrations.lb_checking && !shell.settings_ui.integrations.lb_token.trim().is_empty() {
            shell.settings_ui.integrations.lb_checking = true;
            shell.backend.listenbrainz_check(shell.settings_ui.integrations.lb_token.trim().to_string());
        }
        let label = if shell.settings_ui.integrations.lb_checking { "Checking..." } else { "Connect" };
        card_group().pad(14.0, 14.0, 14.0, 14.0).gap(10.0).child(field).child(row().child(action_pill(ui, id("lb-connect"), label, false, true)))
    } else {
        card_group().child(
            row()
                .w_full()
                .px(14.0)
                .py(12.0)
                .gap(12.0)
                .align_center()
                .child(light_badge("check"))
                .child(text(crate::i18n::tr(format!("Signed in as {user}").into()), bold(14.0, text_color())).grow(1.0).min_w(0.0))
                .child(action_pill(ui, id("lb-disconnect"), "Disconnect", true, false)),
        )
    };
    col().w_full().child(back_button(ui, id("int-back"), "Integrations")).child(page_title("ListenBrainz")).child(body)
}

fn mcp_page<'a>(shell: &mut Shell, ui: &mut Ui, dirty: &mut bool) -> El<'a> {
    let on = pref_bool(&shell.settings, &["integrations", "mcp", "enabled"], false);
    let (r_on, flipped) = toggle_row(ui, id("mcp-on"), Some("link"), "Allow AI control", on);
    if flipped {
        set_pref(&mut shell.settings, &["integrations", "mcp", "enabled"], json!(!on));
        *dirty = true;
    }
    if ui.clicked(id("mcp-retry")) {
        shell.backend.mcp_restart();
    }
    if ui.clicked(id("mcp-advanced")) {
        shell.mcp_advanced = !shell.mcp_advanced;
    }

    let exe = std::env::current_exe().ok();
    if ui.clicked(id("mcp-prompt")) {
        if let Some(ref p) = exe {
            if crate::system::copy_text(natki_core::mcp::mcp_setup_prompt(p)) {
                shell.toast("Setup prompt copied.".into());
            }
        }
    }
    if ui.clicked(id("mcp-json")) {
        if let Some(ref p) = exe {
            if crate::system::copy_text(natki_core::mcp::mcp_config_json(p)) {
                shell.toast("JSON config copied.".into());
            }
        }
    }

    let mut page = col()
        .w_full()
        .gap(10.0)
        .child(back_button(ui, id("int-back"), "Integrations"))
        .child(page_title("Local MCP server"))
        .child(
            text(
                "Expose a local Model Context Protocol (MCP) endpoint so AI assistants like Claude, Cursor, or Antigravity can search, manage your queue, and control playback.",
                font(13.0, text_secondary()).line_height(1.45),
            )
            .margin(0.0, 0.0, 6.0, 4.0),
        )
        .child(card_group().child(r_on));

    if on {
        let st = &shell.mcp_status;
        let status_line = if !st.failure.is_empty() {
            crate::i18n::tr(format!("Could not listen for MCP clients: {}", st.failure).into()).into_owned()
        } else if st.listening {
            let noun = if st.clients == 1 { "client" } else { "clients" };
            crate::i18n::tr(format!("Listening \u{b7} {} connected {}", st.clients, noun).into()).into_owned()
        } else {
            crate::i18n::tr_str("Starting local MCP listener...").to_string()
        };
        let mut status_card = card_group()
            .pad(14.0, 14.0, 14.0, 14.0)
            .gap(8.0)
            .child(text(status_line, bold(13.5, text_color())));

        if !st.failure.is_empty() {
            status_card = status_card.child(row().child(action_pill(ui, id("mcp-retry"), "Retry", false, false)));
        }
        if !st.last_tool.is_empty() {
            let suffix = if st.last_failed { " (failed)" } else { "" };
            status_card = status_card.child(text(
                crate::i18n::tr(format!("Last agent action \u{b7} {}{} \u{b7} {}", st.last_tool, suffix, st.last_at_hms).into()),
                font(12.5, text_secondary()),
            ));
        }

        let adv_label = if shell.mcp_advanced { "Hide advanced" } else { "Advanced" };
        let buttons = row()
            .gap(8.0)
            .child(action_pill(ui, id("mcp-prompt"), "Copy setup prompt", false, true))
            .child(action_pill(ui, id("mcp-advanced"), adv_label, false, false));

        let mut setup_card = card_group()
            .pad(14.0, 14.0, 14.0, 14.0)
            .gap(10.0)
            .child(text(
                "All requests stay local on your machine. Paste the setup prompt into your AI assistant and keep Natki open while connected.",
                font(12.5, text_secondary()).line_height(1.4),
            ))
            .child(buttons);

        if shell.mcp_advanced {
            let cfg = exe
                .as_deref()
                .map(natki_core::mcp::mcp_config_json)
                .unwrap_or_else(|| "Could not find Natki's executable path.".into());
            setup_card = setup_card
                .child(text(cfg, font(12.0, text_color()).line_height(1.35)))
                .child(row().child(action_pill(ui, id("mcp-json"), "Copy JSON config", false, false)));
        }

        page = page.child(status_card).child(setup_card);
    }

    page
}

pub(super) use super::music_sync::{accept_apple_music, accept_spotify, accept_ytmusic};

pub(super) fn accept(shell: &mut Shell, news: crate::backend::IntegrationNews) {
    use crate::backend::IntegrationNews;
    match news {
        IntegrationNews::LastfmSignedIn { user, session } => {
            shell.settings_ui.integrations.lastfm_waiting = false;
            set_pref(&mut shell.settings, &["integrations", "lastfm", "session"], json!(session));
            set_pref(&mut shell.settings, &["integrations", "lastfm", "user"], json!(user.clone()));
            shell.backend.update_settings(shell.settings.clone());
            shell.toast(format!("Last.fm connected as {user}."));
        }
        IntegrationNews::LastfmFailed(message) => {
            shell.settings_ui.integrations.lastfm_waiting = false;
            shell.toast(message);
        }
        IntegrationNews::ListenbrainzChecked(result) => {
            shell.settings_ui.integrations.lb_checking = false;
            match result {
                Ok(user) => {
                    let token = shell.settings_ui.integrations.lb_token.trim().to_string();
                    set_pref(&mut shell.settings, &["integrations", "listenbrainz", "token"], json!(token));
                    set_pref(&mut shell.settings, &["integrations", "listenbrainz", "user"], json!(user.clone()));
                    shell.backend.update_settings(shell.settings.clone());
                    shell.toast(format!("ListenBrainz connected as {user}."));
                }
                Err(message) => shell.toast(message),
            }
        }
        IntegrationNews::ScrobbleFailed(site) => shell.integrations.last_error = Some(site),
    }
}

fn _uses(_: &Backend) {}

