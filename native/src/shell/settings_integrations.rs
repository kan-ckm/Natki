// the integrations page in settings, discord's status with a live preview of what friends see, plus last.fm and listenbrainz scrobbling

use super::integrations::{accounts, activity, scrobbling_on};
use super::settings::{action_pill, back_button, card_group, light_badge, page_title, row_divider, section_title, slider_row, toggle_row};
use super::settings_prefs::{pref_bool, pref_f32, pref_str, set_pref};
use super::Shell;
use crate::backend::{AppleMusicNews, Backend, SpotifyNews};
use crate::gfx::{Color, Rect};
use crate::theme::{bold, font, TEXT, TEXT_SECONDARY, TEXT_TERTIARY};
use crate::ui::{col, div, icon, id, id_at, image, paint, row, text, El, Painter, Ui};
use crate::widgets::{hover, text_field, TextFieldOpts};
use mochy_core::integrations::apple_music::{AppleMusicTrack, LIBRARY_SONGS_COLLECTION_ID};
use mochy_core::integrations::discord::DiscordStatus;
use mochy_core::integrations::spotify::{SpotifyTrack, LIKED_COLLECTION_ID};
use mochy_core::youtube::models::{AlbumRef, ArtistRef, SongItem};
use mochy_core::youtube::search::fold_phrase;
use serde_json::json;
use std::collections::HashMap;

const GREEN: Color = Color::hex(0x4ade80);
const HUB_BG: Color = Color::hex(0x1f1f1f);
// discord's own dark popout colours, so the preview reads like the real thing
const DC_CARD: Color = Color::hex(0x111214);
const DC_TEXT: Color = Color::hex(0xdbdee1);
const DC_MUTED: Color = Color::hex(0xb5bac1);
const DC_BUTTON: Color = Color::hex(0x4e5058);

// the text being typed on these pages, copied from settings when a page opens and written back as it changes
#[derive(Default)]
pub(crate) struct IntegrationsUi {
    pub sub: Option<&'static str>,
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
    spotify_link: String,
    pub spotify_connecting: bool,
    spotify_candidates_for: Option<String>,
    spotify_candidates: Vec<SongItem>,
    spotify_candidates_loading: bool,
    spotify_playlists_loading: bool,
    spotify_expanded: Option<String>,
    spotify_remote_tracks: HashMap<String, Vec<SpotifyTrack>>,
    spotify_tracks_loading: Option<String>,
    spotify_track_search: String,
    apple_link: String,
    apple_token_input: String,
    apple_show_token_box: bool,
    pub apple_connecting: bool,
    apple_candidates_for: Option<String>,
    apple_candidates: Vec<SongItem>,
    apple_candidates_loading: bool,
    apple_playlists_loading: bool,
    apple_expanded: Option<String>,
    apple_remote_tracks: HashMap<String, Vec<AppleMusicTrack>>,
    apple_tracks_loading: Option<String>,
    apple_track_search: String,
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
        ("int-open-discord", "discord"),
        ("int-open-spotify", "spotify"),
        ("int-open-apple-music", "apple_music"),
        ("int-open-lastfm", "lastfm"),
        ("int-open-lb", "listenbrainz"),
        ("int-open-mcp", "mcp"),
    ] {
        if ui.clicked(id(me)) {
            shell.settings_ui.integrations.sub = Some(sub);
        }
    }
    match shell.settings_ui.integrations.sub {
        Some("discord") => discord_page(shell, ui, dirty),
        Some("spotify") => spotify_page(shell, ui),
        Some("apple_music") => apple_music_page(shell, ui),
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
        (false, _) => ("Off".to_string(), false),
        (true, DiscordStatus::Connected) => ("Showing on your profile".to_string(), true),
        (true, _) if discord_client_missing(shell) => ("Needs an application ID".to_string(), false),
        (true, _) => ("Waiting for the Discord app".to_string(), false),
    };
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
        note = Some(text(crate::i18n::tr(format!("{err} didn't take the last scrobble. It'll keep trying with the next song.").into()), font(12.5, TEXT_SECONDARY)).margin(10.0, 0.0, 0.0, 8.0));
    }

    let sp = &shell.spotify;
    let (spotify_line, spotify_live) = if let Some(ref prog) = shell.spotify_progress {
        let count = if prog.total > 0 { format!(" ({}/{})", prog.done, prog.total) } else { String::new() };
        (crate::i18n::tr(format!("Syncing{count}...").into()).into_owned(), false)
    } else if sp.needs_reconnect {
        (crate::i18n::tr_str("Needs reconnect").to_string(), false)
    } else if sp.connected {
        let who = sp.display_name.as_deref().unwrap_or(crate::i18n::tr_str("Spotify user"));
        (crate::i18n::tr(format!("Signed in as {who}").into()).into_owned(), true)
    } else if sp.matched_count > 0 {
        (crate::i18n::tr(format!("{} matched \u{b7} Connect or import", sp.matched_count).into()).into_owned(), false)
    } else {
        (crate::i18n::tr_str("Import or connect").to_string(), false)
    };

    let am = &shell.apple_music;
    let (apple_line, apple_live) = if let Some(ref prog) = shell.apple_music_progress {
        let count = if prog.total > 0 { format!(" ({}/{})", prog.done, prog.total) } else { String::new() };
        (crate::i18n::tr(format!("Syncing{count}...").into()).into_owned(), false)
    } else if am.needs_reconnect {
        (crate::i18n::tr_str("Needs reconnect").to_string(), false)
    } else if am.connected {
        let who = am.display_name.as_deref().unwrap_or(crate::i18n::tr_str("Apple Music user"));
        (crate::i18n::tr(format!("Signed in as {who}").into()).into_owned(), true)
    } else if am.matched_count > 0 {
        (crate::i18n::tr(format!("{} matched \u{b7} Connect or import", am.matched_count).into()).into_owned(), false)
    } else {
        (crate::i18n::tr_str("Import or connect").to_string(), false)
    };

    col()
        .w_full()
        .gap(12.0)
        .child(page_title("Integrations"))
        .child(hub_card(ui, "int-open-discord", "share", "Discord", discord_line, discord_live))
        .child(hub_card(ui, "int-open-spotify", "music", "Spotify", spotify_line, spotify_live))
        .child(hub_card(ui, "int-open-apple-music", "album", "Apple Music", apple_line, apple_live))
        .child(hub_card(ui, "int-open-lastfm", "chart", "Last.fm", signed(&lfm_user), !lfm_user.is_empty()))
        .child(hub_card(ui, "int-open-lb", "music", "ListenBrainz", signed(&lb_user), !lb_user.is_empty()))
        .child_if(!cfg!(target_os = "android"), || hub_card(ui, "int-open-mcp", "link", "Local MCP server", mcp_line, mcp_live))
        .child(section_title("Scrobbling"))
        .child(card_group().child(r_scrob).child(row_divider()).child(r_at))
        .child_opt(note)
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
        .bg(HUB_BG.lerp(Color::hex(0x2a2a2a), h))
        .child(light_badge(glyph))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(row().gap(7.0).align_center().child(text(title, bold(15.5, TEXT))).child_if(live, || div().size(7.0, 7.0).radius(3.5).bg(GREEN)))
                .child(text(line, font(12.5, TEXT_SECONDARY).lines(1))),
        )
        .child(icon("chevron", 15.0, TEXT_SECONDARY))
}

fn discord_client_missing(shell: &Shell) -> bool {
    option_env!("DISCORD_CLIENT_ID").is_none() && pref_str(&shell.settings, &["integrations", "discord", "clientId"], "").trim().is_empty()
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
            *dirty = true;
        }
    }
    for (i, kind) in ["listening", "playing"].iter().enumerate() {
        if ui.clicked(id_at("dc-kind", i)) {
            set_pref(&mut shell.settings, &["integrations", "discord", "kind"], json!(kind));
            *dirty = true;
        }
    }
    let kinds = ["Listening", "Playing"].iter().enumerate().fold(row().gap(7.0), |r, (i, label)| r.child(chip(ui, id_at("dc-kind", i), label, (i == 0) == listening)));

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
        lines = lines.child(col().gap(6.0).child(text(label, bold(12.5, TEXT_SECONDARY)).margin(0.0, 0.0, 0.0, 4.0)).child(field));
    }
    let tokens = ["{name}", "{artist}", "{album}", "{app}"].iter().fold(row().gap(6.0).wrap(), |r, t| {
        r.child(row().px(9.0).py(4.0).radius(999.0).bg(Color::WHITE.with_alpha(0.08)).child(text(*t, font(11.5, TEXT_SECONDARY))))
    });
    lines = lines.child(tokens);

    let (id_field, id_changed, _) = text_field(
        ui,
        id("dc-client"),
        &mut shell.settings_ui.integrations.client_id,
        TextFieldOpts { placeholder: if option_env!("DISCORD_CLIENT_ID").is_some() { "Built in" } else { "Application ID" }, max_len: 24, digits_only: true, ..TextFieldOpts::default() },
    );
    if id_changed {
        let v = shell.settings_ui.integrations.client_id.clone();
        set_pref(&mut shell.settings, &["integrations", "discord", "clientId"], json!(v));
        *dirty = true;
    }

    let preview = discord_preview(shell, ui);
    col()
        .w_full()
        .child(back_button(ui, id("int-back"), "Integrations"))
        .child(page_title("Discord"))
        .child(preview)
        .child(card_group().margin(14.0, 0.0, 0.0, 0.0).child(r_on).child(row_divider()).child(r_hide).child(row_divider()).child(r_btn))
        .child(section_title("Activity"))
        .child(kinds.margin(0.0, 0.0, 0.0, 4.0))
        .child(section_title("Lines"))
        .child(lines)
        .child(section_title("Discord app"))
        .child(card_group().pad(14.0, 14.0, 14.0, 14.0).child(id_field))
}

fn chip<'a>(ui: &mut Ui, me: crate::ui::Id, label: &'static str, active: bool) -> El<'a> {
    let h = hover(ui, me);
    row()
        .id(me)
        .px(14.0)
        .py(8.0)
        .radius(999.0)
        .bg(if active { Color::WHITE } else { Color::WHITE.with_alpha(0.09 + 0.07 * h) })
        .child(text(label, bold(13.0, if active { Color::BLACK } else { TEXT })))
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
    let heading = if a.kind == 2 { "LISTENING TO MOCHY" } else { "PLAYING MOCHY" };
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
    col().w_full().gap(8.0).child(card).child(text(caption, font(12.0, TEXT_TERTIARY)).margin(0.0, 0.0, 0.0, 6.0))
}

fn clock(seconds: f64) -> String {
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
            .child(text(crate::i18n::tr(format!("Signed in as {user}").into()), bold(14.0, TEXT)).grow(1.0).min_w(0.0))
            .child(action_pill(ui, id("lfm-disconnect"), "Disconnect", true, false))
    };
    let mut keys = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(10.0);
    let built_in = mochy_core::integrations::scrobble::LASTFM_KEY.is_some();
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
                .child(text(crate::i18n::tr(format!("Signed in as {user}").into()), bold(14.0, TEXT)).grow(1.0).min_w(0.0))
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
            if crate::system::copy_text(mochy_core::mcp::mcp_setup_prompt(p)) {
                shell.toast("Setup prompt copied.".into());
            }
        }
    }
    if ui.clicked(id("mcp-json")) {
        if let Some(ref p) = exe {
            if crate::system::copy_text(mochy_core::mcp::mcp_config_json(p)) {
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
                font(13.0, TEXT_SECONDARY).line_height(1.45),
            )
            .margin(0.0, 0.0, 6.0, 4.0),
        )
        .child(card_group().child(r_on));

    if on {
        let st = &shell.mcp_status;
        let status_line = if !st.failure.is_empty() {
            format!("Could not listen for MCP clients: {}", st.failure)
        } else if st.listening {
            let noun = if st.clients == 1 { "client" } else { "clients" };
            crate::i18n::tr(format!("Listening \u{b7} {} connected {}", st.clients, noun).into()).into_owned()
        } else {
            crate::i18n::tr_str("Starting local MCP listener...").to_string()
        };
        let mut status_card = card_group()
            .pad(14.0, 14.0, 14.0, 14.0)
            .gap(8.0)
            .child(text(status_line, bold(13.5, TEXT)));

        if !st.failure.is_empty() {
            status_card = status_card.child(row().child(action_pill(ui, id("mcp-retry"), "Retry", false, false)));
        }
        if !st.last_tool.is_empty() {
            let suffix = if st.last_failed { " (failed)" } else { "" };
            status_card = status_card.child(text(
                format!("Last agent action \u{b7} {}{} \u{b7} {}", st.last_tool, suffix, st.last_at_hms),
                font(12.5, TEXT_SECONDARY),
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
                "All requests stay local on your machine. Paste the setup prompt into your AI assistant and keep Mochy Desktop open while connected.",
                font(12.5, TEXT_SECONDARY).line_height(1.4),
            ))
            .child(buttons);

        if shell.mcp_advanced {
            let cfg = exe
                .as_deref()
                .map(mochy_core::mcp::mcp_config_json)
                .unwrap_or_else(|| "Could not find Mochy Desktop's executable path.".into());
            setup_card = setup_card
                .child(text(cfg, font(12.0, TEXT).line_height(1.35)))
                .child(row().child(action_pill(ui, id("mcp-json"), "Copy JSON config", false, false)));
        }

        page = page.child(status_card).child(setup_card);
    }

    page
}

fn spotify_page<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    // top-level button clicks
    if ui.clicked(id("sp-connect")) && !shell.settings_ui.integrations.spotify_connecting {
        shell.settings_ui.integrations.spotify_connecting = true;
        shell.backend.spotify_connect();
    }
    if ui.clicked(id("sp-disconnect")) {
        shell.backend.spotify_disconnect();
    }
    if ui.clicked(id("sp-cancel")) {
        shell.backend.spotify_cancel();
    }
    if ui.clicked(id("sp-sync")) && shell.spotify_progress.is_none() {
        shell.backend.spotify_sync(false);
    }
    if ui.clicked(id("sp-full-resync")) && shell.spotify_progress.is_none() {
        shell.backend.spotify_sync(true);
    }
    if ui.clicked(id("sp-import-file")) && shell.spotify_progress.is_none() {
        shell.backend.spotify_import_file();
    }
    if ui.clicked(id("sp-undo")) {
        shell.backend.spotify_undo();
    }
    if ui.clicked(id("sp-clear-unmatched")) {
        shell.settings_ui.integrations.spotify_candidates_for = None;
        shell.settings_ui.integrations.spotify_candidates.clear();
        shell.backend.spotify_clear_unmatched();
    }

    let snap = shell.spotify.clone();
    let busy = shell.spotify_progress.is_some();

    // 1-click embedded sign-in card (child WebView exits right after capture so idle RAM stays 0 MB)
    let status_text = if snap.needs_reconnect {
        crate::i18n::tr_str("Session expired — sign in again").to_string()
    } else if snap.connected {
        crate::i18n::tr(format!("Signed in as {}", snap.display_name.as_deref().unwrap_or(crate::i18n::tr_str("Spotify user"))).into()).into_owned()
    } else {
        crate::i18n::tr_str("Not connected").to_string()
    };
    let stats_text = crate::i18n::tr(format!("{} songs cached \u{b7} {} playlists synced", snap.matched_count, snap.playlist_count).into()).into_owned();
    let mut account_card = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(10.0).child(
        row()
            .w_full()
            .gap(12.0)
            .align_center()
            .child(light_badge(if snap.connected { "check" } else { "music" }))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text(status_text, bold(14.0, TEXT)))
                    .child(text(stats_text, font(12.0, TEXT_SECONDARY))),
            )
            .child_if(snap.connected, || action_pill(ui, id("sp-disconnect"), "Disconnect", true, false)),
    );

    if !snap.connected {
        let connect_row = if shell.settings_ui.integrations.spotify_connecting {
            row()
                .gap(8.0)
                .wrap()
                .child(action_pill(ui, id("sp-connect"), "Waiting for sign-in...", false, true))
                .child(action_pill(ui, id("sp-cancel"), "Cancel", true, false))
        } else {
            row().gap(8.0).child(action_pill(ui, id("sp-connect"), "Sign in with Spotify", false, true))
        };
        account_card = account_card
            .child(text(
                "Sign in directly with Spotify — no API key needed. The sign-in window closes right after and uses no background memory.",
                font(12.0, TEXT_SECONDARY).line_height(1.4),
            ))
            .child(connect_row);
    }

    // 4 sync preference toggles
    let cfg = snap.config.clone();
    let (r_liked, f_liked) = toggle_row(ui, id("sp-sync-liked"), Some("heart"), "Sync liked songs", cfg.sync_liked);
    let (r_pl, f_pl) = toggle_row(ui, id("sp-sync-pl"), Some("music"), "Sync playlists", cfg.sync_playlists);
    let (r_auto, f_auto) = toggle_row(ui, id("sp-auto-sync"), Some("update"), "Auto-sync on startup", cfg.auto_sync_on_start);
    let (r_dl, f_dl) = toggle_row(ui, id("sp-auto-dl"), Some("download"), "Auto-download synced songs", cfg.auto_download_synced);
    if f_liked || f_pl || f_auto || f_dl {
        if f_liked {
            shell.spotify.config.sync_liked = !cfg.sync_liked;
        }
        if f_pl {
            shell.spotify.config.sync_playlists = !cfg.sync_playlists;
        }
        if f_auto {
            shell.spotify.config.auto_sync_on_start = !cfg.auto_sync_on_start;
        }
        if f_dl {
            shell.spotify.config.auto_download_synced = !cfg.auto_download_synced;
        }
        shell.backend.spotify_save_config(shell.spotify.config.clone());
    }
    let prefs_card = card_group()
        .child(r_liked)
        .child(row_divider())
        .child(r_pl)
        .child(row_divider())
        .child(r_auto)
        .child(row_divider())
        .child(r_dl);

    // actions + live progress card
    let mut actions_card = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(10.0);
    if let Some(ref prog) = shell.spotify_progress {
        let frac = if prog.total > 0 { (prog.done as f32 / prog.total as f32).clamp(0.0, 1.0) } else { 0.0 };
        let detail = if prog.total > 0 {
            crate::i18n::tr(format!("{}/{} \u{b7} {} matched \u{b7} {} unmatched", prog.done, prog.total, prog.matched, prog.unmatched).into()).into_owned()
        } else {
            crate::i18n::tr_str("Working...").to_string()
        };
        actions_card = actions_card
            .child(row().justify_between().align_center().child(text(prog.stage.clone(), bold(13.5, TEXT))).child(text(detail, font(12.0, TEXT_SECONDARY))))
            .child(
                paint(move |p: &mut Painter<'_>, r: Rect| {
                    p.scene.fill(Rect::new(r.x, r.y, r.w, 4.0), 2.0, Color::WHITE.with_alpha(0.14));
                    p.scene.fill(Rect::new(r.x, r.y, r.w * frac, 4.0), 2.0, GREEN);
                })
                .w_full()
                .h(4.0),
            )
            .child(row().child(action_pill(ui, id("sp-cancel"), "Cancel", true, false)));
    } else {
        actions_card = actions_card.child(
            row()
                .gap(8.0)
                .wrap()
                .child_if(snap.connected, || action_pill(ui, id("sp-sync"), "Sync now", false, true))
                .child_if(snap.connected, || action_pill(ui, id("sp-full-resync"), "Full resync", false, false))
                .child(action_pill(ui, id("sp-import-file"), "Import CSV / JSON", false, !snap.connected))
                .child_if(snap.has_undo, || action_pill(ui, id("sp-undo"), "Undo last sync", true, false)),
        );
    }

    // quick public link import (0 login / 0 API key)
    let (link_field, _, link_submitted) = text_field(
        ui,
        id("sp-link"),
        &mut shell.settings_ui.integrations.spotify_link,
        TextFieldOpts { placeholder: "Paste open.spotify.com playlist, album, or track link", max_len: 300, ..TextFieldOpts::default() },
    );
    if (ui.clicked(id("sp-import-link")) || link_submitted) && !busy {
        let link = shell.settings_ui.integrations.spotify_link.trim().to_string();
        if link.is_empty() {
            shell.toast("Paste a Spotify link first.".into());
        } else {
            shell.backend.spotify_import_link(link);
            shell.settings_ui.integrations.spotify_link.clear();
        }
    }
    let link_card = card_group()
        .pad(14.0, 14.0, 14.0, 14.0)
        .gap(10.0)
        .child(text("No login or API key needed for public links, Exportify CSV, or Spotify Data Export JSON.", font(12.5, TEXT_SECONDARY).line_height(1.4)))
        .child(link_field)
        .child(row().child(action_pill(ui, id("sp-import-link"), "Import link", false, false)));

    let mut page = col()
        .w_full()
        .gap(10.0)
        .child(back_button(ui, id("int-back"), "Integrations"))
        .child(page_title("Spotify"))
        .child(account_card)
        .child(section_title("Sync"))
        .child(actions_card);

    if snap.connected {
        let picker = spotify_picker_card(shell, ui);
        page = page.child(section_title("What to sync")).child(picker);
    }

    page = page
        .child(section_title("Quick import"))
        .child(link_card)
        .child(section_title("Preferences"))
        .child(prefs_card);

    // unmatched tracks review (up to 8 entries with Choose version & Pin)
    if !snap.unmatched.is_empty() {
        let shown: Vec<_> = snap.unmatched.iter().take(8).cloned().collect();
        let mut list = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(10.0).child(
            row()
                .justify_between()
                .align_center()
                .child(text(crate::i18n::tr(format!("Unmatched ({})", snap.unmatched.len()).into()), bold(13.5, TEXT)))
                .child(action_pill(ui, id("sp-clear-unmatched"), "Clear", false, false)),
        );
        for (i, tr) in shown.iter().enumerate() {
            if ui.clicked(id_at("sp-pick", i)) {
                shell.settings_ui.integrations.spotify_candidates_for = Some(tr.source_id.clone());
                shell.settings_ui.integrations.spotify_candidates.clear();
                shell.settings_ui.integrations.spotify_candidates_loading = true;
                shell.backend.spotify_candidates(tr.clone());
            }
            let expanded = shell.settings_ui.integrations.spotify_candidates_for.as_deref() == Some(tr.source_id.as_str());
            let mut item = col().w_full().gap(6.0).child(
                row()
                    .w_full()
                    .gap(10.0)
                    .align_center()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(tr.title.clone(), bold(13.0, TEXT).lines(1)))
                            .child(text(format!("{} \u{b7} {}", tr.artist, tr.reason), font(11.5, TEXT_SECONDARY).lines(1))),
                    )
                    .child(action_pill(ui, id_at("sp-pick", i), "Choose version", false, false)),
            );
            if expanded {
                if shell.settings_ui.integrations.spotify_candidates_loading {
                    item = item.child(text("Searching YouTube Music...", font(11.5, TEXT_TERTIARY)));
                } else {
                    let cands: Vec<SongItem> = shell.settings_ui.integrations.spotify_candidates.iter().take(4).cloned().collect();
                    if cands.is_empty() {
                        item = item.child(text("No candidates found.", font(11.5, TEXT_TERTIARY)));
                    } else {
                        for (j, song) in cands.iter().enumerate() {
                            if ui.clicked(id_at("sp-pin", j)) {
                                shell.backend.spotify_pin_match(tr.clone(), song.clone());
                                shell.settings_ui.integrations.spotify_candidates_for = None;
                                shell.settings_ui.integrations.spotify_candidates.clear();
                            }
                            let dur = song.duration.map(|d| clock(d as f64)).unwrap_or_default();
                            item = item.child(
                                row()
                                    .w_full()
                                    .px(10.0)
                                    .py(6.0)
                                    .radius(10.0)
                                    .bg(Color::WHITE.with_alpha(0.06))
                                    .gap(10.0)
                                    .align_center()
                                    .child(
                                        col()
                                            .grow(1.0)
                                            .min_w(0.0)
                                            .child(text(song.title.clone(), font(12.5, TEXT).lines(1)))
                                            .child(text(format!("{} \u{b7} {dur}", song.artist_names()), font(11.0, TEXT_SECONDARY).lines(1))),
                                    )
                                    .child(action_pill(ui, id_at("sp-pin", j), "Pin", false, true)),
                            );
                        }
                    }
                }
            }
            list = list.child(row_divider()).child(item);
        }
        page = page.child(section_title("Needs review")).child(list);
    }

    page
}

fn check_box<'a>(ui: &mut Ui, me: crate::ui::Id, checked: bool) -> El<'a> {
    let h = hover(ui, me);
    row()
        .id(me)
        .size(22.0, 22.0)
        .no_shrink()
        .radius(6.0)
        .center()
        .bg(if checked { GREEN } else { Color::WHITE.with_alpha(0.08 + 0.08 * h) })
        .stroke(1.0, if checked { GREEN } else { Color::WHITE.with_alpha(0.22) })
        .child_if(checked, || icon("check", 13.0, Color::BLACK))
}

fn toggle_spotify_track_excluded(shell: &mut Shell, source_id: &str) {
    let cfg = &mut shell.spotify.config;
    if let Some(pos) = cfg.excluded_tracks.iter().position(|x| x == source_id) {
        cfg.excluded_tracks.remove(pos);
    } else {
        cfg.excluded_tracks.push(source_id.to_string());
    }
    shell.backend.spotify_save_config(cfg.clone());
}

fn toggle_spotify_playlist_selected(shell: &mut Shell, pl_id: &str, all_ids: &[String]) {
    let cfg = &mut shell.spotify.config;
    match &mut cfg.selected_playlists {
        None => {
            cfg.selected_playlists = Some(all_ids.iter().filter(|id| id.as_str() != pl_id).cloned().collect());
        }
        Some(list) => {
            if let Some(pos) = list.iter().position(|id| id == pl_id) {
                list.remove(pos);
            } else {
                list.push(pl_id.to_string());
            }
        }
    }
    shell.backend.spotify_save_config(cfg.clone());
}

fn spotify_picker_card<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    // never auto-fetch on page/app open — load from cache and only hit Spotify on explicit Refresh
    if ui.clicked(id("sp-pl-refresh")) && !shell.settings_ui.integrations.spotify_playlists_loading {
        shell.settings_ui.integrations.spotify_playlists_loading = true;
        shell.backend.spotify_fetch_remote_playlists();
    }
    if ui.clicked(id("sp-pl-all")) {
        shell.spotify.config.sync_liked = true;
        shell.spotify.config.selected_playlists = None;
        shell.backend.spotify_save_config(shell.spotify.config.clone());
    }
    if ui.clicked(id("sp-pl-none")) {
        shell.spotify.config.sync_liked = false;
        shell.spotify.config.selected_playlists = Some(Vec::new());
        shell.backend.spotify_save_config(shell.spotify.config.clone());
    }
    if ui.clicked(id("sp-sel-liked")) {
        shell.spotify.config.sync_liked = !shell.spotify.config.sync_liked;
        shell.backend.spotify_save_config(shell.spotify.config.clone());
    }
    if ui.clicked(id("sp-exp-liked")) {
        let was_open = shell.settings_ui.integrations.spotify_expanded.as_deref() == Some(LIKED_COLLECTION_ID);
        shell.settings_ui.integrations.spotify_track_search.clear();
        if was_open {
            shell.settings_ui.integrations.spotify_expanded = None;
        } else {
            shell.settings_ui.integrations.spotify_expanded = Some(LIKED_COLLECTION_ID.to_string());
            if !shell.settings_ui.integrations.spotify_remote_tracks.contains_key(LIKED_COLLECTION_ID) {
                shell.settings_ui.integrations.spotify_tracks_loading = Some(LIKED_COLLECTION_ID.to_string());
                shell.backend.spotify_fetch_remote_tracks(LIKED_COLLECTION_ID.to_string());
            }
        }
    }

    let pls = shell.spotify.cached_playlists.clone();
    let all_ids: Vec<String> = pls.iter().map(|p| p.id.clone()).collect();
    let selected_count = (if shell.spotify.config.sync_liked { 1 } else { 0 })
        + pls.iter().filter(|p| shell.spotify.config.is_playlist_selected(&p.id)).count();

    let header = row()
        .w_full()
        .justify_between()
        .align_center()
        .gap(8.0)
        .wrap()
        .child(text(crate::i18n::tr(format!("{selected_count} selected").into()), bold(13.5, TEXT)))
        .child(
            row()
                .gap(6.0)
                .child(action_pill(ui, id("sp-pl-all"), "All", false, false))
                .child(action_pill(ui, id("sp-pl-none"), "None", false, false))
                .child(action_pill(ui, id("sp-pl-refresh"), if shell.settings_ui.integrations.spotify_playlists_loading { "Loading..." } else { "Refresh" }, false, false)),
        );

    let mut card = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(8.0).child(header);

    // Liked Songs row + optional expanded track drawer
    let liked_open = shell.settings_ui.integrations.spotify_expanded.as_deref() == Some(LIKED_COLLECTION_ID);
    let liked_excl = shell
        .settings_ui
        .integrations
        .spotify_remote_tracks
        .get(LIKED_COLLECTION_ID)
        .map(|ts| ts.iter().filter(|t| shell.spotify.config.is_track_excluded(&t.source_id)).count())
        .unwrap_or(0);
    let liked_sub = if liked_excl > 0 {
        crate::i18n::tr(format!("Saved library \u{b7} {liked_excl} skipped").into()).into_owned()
    } else {
        crate::i18n::tr_str("Saved library").to_string()
    };
    let liked_art = row()
        .size(38.0, 38.0)
        .no_shrink()
        .radius(8.0)
        .center()
        .bg(GREEN.with_alpha(0.18))
        .child(icon("heart", 16.0, GREEN));
    card = card.child(row_divider()).child(
        row()
            .w_full()
            .gap(10.0)
            .align_center()
            .child(check_box(ui, id("sp-sel-liked"), shell.spotify.config.sync_liked))
            .child(liked_art)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(1.0)
                    .child(text("Liked Songs", bold(13.5, TEXT)))
                    .child(text(liked_sub, font(11.5, TEXT_SECONDARY))),
            )
            .child(action_pill(ui, id("sp-exp-liked"), if liked_open { "Hide" } else { "Tracks" }, false, false)),
    );
    if liked_open {
        card = card.child(spotify_track_drawer(shell, ui, LIKED_COLLECTION_ID));
    }

    if shell.settings_ui.integrations.spotify_playlists_loading && pls.is_empty() {
        card = card.child(text("Loading Spotify playlists...", font(12.0, TEXT_TERTIARY)));
    } else if pls.is_empty() {
        card = card.child(text("No playlists cached yet. Click Refresh to load your Spotify library.", font(12.0, TEXT_TERTIARY)));
    } else {
        for (i, pl) in pls.iter().enumerate() {
            if ui.clicked(id_at("sp-sel-pl", i)) {
                toggle_spotify_playlist_selected(shell, &pl.id, &all_ids);
            }
            if ui.clicked(id_at("sp-exp-pl", i)) {
                let was_open = shell.settings_ui.integrations.spotify_expanded.as_deref() == Some(pl.id.as_str());
                shell.settings_ui.integrations.spotify_track_search.clear();
                if was_open {
                    shell.settings_ui.integrations.spotify_expanded = None;
                } else {
                    shell.settings_ui.integrations.spotify_expanded = Some(pl.id.clone());
                    if !shell.settings_ui.integrations.spotify_remote_tracks.contains_key(&pl.id) {
                        shell.settings_ui.integrations.spotify_tracks_loading = Some(pl.id.clone());
                        shell.backend.spotify_fetch_remote_tracks(pl.id.clone());
                    }
                }
            }
            let selected = shell.spotify.config.is_playlist_selected(&pl.id);
            let is_open = shell.settings_ui.integrations.spotify_expanded.as_deref() == Some(pl.id.as_str());
            let excl = shell
                .settings_ui
                .integrations
                .spotify_remote_tracks
                .get(&pl.id)
                .map(|ts| ts.iter().filter(|t| shell.spotify.config.is_track_excluded(&t.source_id)).count())
                .unwrap_or(0);
            let meta = if excl > 0 {
                crate::i18n::tr(format!("{} songs \u{b7} {excl} skipped", pl.tracks_total).into()).into_owned()
            } else {
                crate::i18n::tr(format!("{} songs", pl.tracks_total).into()).into_owned()
            };
            let cover = pl.cover_url.as_deref().and_then(|url| shell.images.get(&shell.backend, url, 38.0, 38.0, 2.0));
            let art = match cover {
                Some(img) => image(img).size(38.0, 38.0).no_shrink().radius(8.0).clip(),
                None => row()
                    .size(38.0, 38.0)
                    .no_shrink()
                    .radius(8.0)
                    .center()
                    .bg(Color::WHITE.with_alpha(0.08))
                    .child(icon("music", 16.0, TEXT_TERTIARY)),
            };
            card = card.child(row_divider()).child(
                row()
                    .w_full()
                    .gap(10.0)
                    .align_center()
                    .child(check_box(ui, id_at("sp-sel-pl", i), selected))
                    .child(art)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(1.0)
                            .child(text(pl.name.clone(), bold(13.0, TEXT).lines(1)))
                            .child(text(meta, font(11.5, TEXT_SECONDARY).lines(1))),
                    )
                    .child(action_pill(ui, id_at("sp-exp-pl", i), if is_open { "Hide" } else { "Tracks" }, false, false)),
            );
            if is_open {
                card = card.child(spotify_track_drawer(shell, ui, &pl.id));
            }
        }
    }

    card
}

fn spotify_track_drawer<'a>(shell: &mut Shell, ui: &mut Ui, collection_id: &str) -> El<'a> {
    let mut drawer = col()
        .w_full()
        .p(10.0)
        .gap(8.0)
        .radius(12.0)
        .bg(Color::WHITE.with_alpha(0.04));

    if shell.settings_ui.integrations.spotify_tracks_loading.as_deref() == Some(collection_id) {
        return drawer.child(text("Loading tracks...", font(12.0, TEXT_TERTIARY)));
    }
    let Some(all_tracks) = shell.settings_ui.integrations.spotify_remote_tracks.get(collection_id).cloned() else {
        return drawer.child(text("No tracks found.", font(12.0, TEXT_TERTIARY)));
    };

    let (search_el, _, _) = text_field(
        ui,
        id("sp-track-search"),
        &mut shell.settings_ui.integrations.spotify_track_search,
        TextFieldOpts { placeholder: "Search songs in this playlist...", max_len: 80, ..TextFieldOpts::default() },
    );
    let q = fold_phrase(&shell.settings_ui.integrations.spotify_track_search);
    let filtered: Vec<SpotifyTrack> = if q.is_empty() {
        all_tracks.clone()
    } else {
        all_tracks
            .iter()
            .filter(|t| fold_phrase(&t.title).contains(&q) || fold_phrase(&t.artist).contains(&q))
            .cloned()
            .collect()
    };

    if ui.clicked(id("sp-tracks-all")) {
        let ids: std::collections::HashSet<&str> = filtered.iter().map(|t| t.source_id.as_str()).collect();
        shell.spotify.config.excluded_tracks.retain(|id| !ids.contains(id.as_str()));
        shell.backend.spotify_save_config(shell.spotify.config.clone());
    }
    if ui.clicked(id("sp-tracks-none")) {
        let mut changed = false;
        for t in &filtered {
            if !shell.spotify.config.is_track_excluded(&t.source_id) {
                shell.spotify.config.excluded_tracks.push(t.source_id.clone());
                changed = true;
            }
        }
        if changed {
            shell.backend.spotify_save_config(shell.spotify.config.clone());
        }
    }

    drawer = drawer.child(
        row()
            .w_full()
            .gap(8.0)
            .align_center()
            .wrap()
            .child(search_el.grow(1.0).min_w(180.0))
            .child(action_pill(ui, id("sp-tracks-all"), "Check all", false, false))
            .child(action_pill(ui, id("sp-tracks-none"), "Uncheck all", false, false)),
    );

    if filtered.is_empty() {
        return drawer.child(text("No songs match your search.", font(12.0, TEXT_TERTIARY)));
    }

    let limit = 40usize;
    for (j, tr) in filtered.iter().take(limit).enumerate() {
        if ui.clicked(id_at("sp-trk", j)) {
            toggle_spotify_track_excluded(shell, &tr.source_id);
        }
        let checked = !shell.spotify.config.is_track_excluded(&tr.source_id);
        let dur = if tr.duration_ms > 0 { clock(tr.duration_ms as f64 / 1000.0) } else { String::new() };
        drawer = drawer.child(
            row()
                .w_full()
                .gap(8.0)
                .align_center()
                .child(check_box(ui, id_at("sp-trk", j), checked))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text(tr.title.clone(), font(12.5, if checked { TEXT } else { TEXT_TERTIARY }).lines(1)))
                        .child(text(tr.artist.clone(), font(11.0, TEXT_SECONDARY).lines(1))),
                )
                .child_if(!dur.is_empty(), || text(dur, font(11.0, TEXT_TERTIARY))),
        );
    }
    if filtered.len() > limit {
        drawer = drawer.child(text(
            crate::i18n::tr(format!("Showing {limit} of {} songs — search above to filter.", filtered.len()).into()),
            font(11.0, TEXT_TERTIARY),
        ));
    }
    drawer
}

pub(super) fn accept_spotify(shell: &mut Shell, news: SpotifyNews) {
    match news {
        SpotifyNews::Snapshot(snap) => {
            if !snap.connected {
                let ui = &mut shell.settings_ui.integrations;
                ui.spotify_playlists_loading = false;
                ui.spotify_expanded = None;
                ui.spotify_remote_tracks.clear();
                ui.spotify_tracks_loading = None;
                ui.spotify_track_search.clear();
            }
            shell.spotify = snap;
        }
        SpotifyNews::Connecting(waiting) => {
            shell.settings_ui.integrations.spotify_connecting = waiting;
        }
        SpotifyNews::Progress { stage, done, total, matched, unmatched } => {
            shell.spotify_progress = Some(super::SpotifyProgress { stage, done, total, matched, unmatched });
        }
        SpotifyNews::Finished { ok, message } => {
            shell.spotify_progress = None;
            if !ok {
                crate::diag::log(&format!("spotify sync finished with error: {message}"));
            }
            shell.toast(message);
        }
        SpotifyNews::Candidates { source_id, candidates } => {
            if shell.settings_ui.integrations.spotify_candidates_for.as_deref() == Some(source_id.as_str()) {
                shell.settings_ui.integrations.spotify_candidates = candidates;
                shell.settings_ui.integrations.spotify_candidates_loading = false;
            }
        }
        SpotifyNews::RemotePlaylists(res) => {
            shell.settings_ui.integrations.spotify_playlists_loading = false;
            match res {
                Ok(list) => shell.spotify.cached_playlists = list,
                Err(msg) => shell.toast(msg),
            }
        }
        SpotifyNews::RemoteTracks { collection_id, result } => {
            if shell.settings_ui.integrations.spotify_tracks_loading.as_deref() == Some(collection_id.as_str()) {
                shell.settings_ui.integrations.spotify_tracks_loading = None;
            }
            match result {
                Ok(tracks) => {
                    shell.settings_ui.integrations.spotify_remote_tracks.insert(collection_id, tracks);
                }
                Err(msg) => shell.toast(msg),
            }
        }
    }
}

fn apple_music_page<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    if ui.clicked(id("am-connect")) && !shell.settings_ui.integrations.apple_connecting {
        shell.settings_ui.integrations.apple_connecting = true;
        shell.backend.apple_music_connect();
    }
    if ui.clicked(id("am-toggle-token")) {
        shell.settings_ui.integrations.apple_show_token_box = !shell.settings_ui.integrations.apple_show_token_box;
    }
    if ui.clicked(id("am-disconnect")) {
        shell.backend.apple_music_disconnect();
    }
    if ui.clicked(id("am-cancel")) {
        shell.backend.apple_music_cancel();
    }
    if ui.clicked(id("am-sync")) && shell.apple_music_progress.is_none() {
        shell.backend.apple_music_sync(false);
    }
    if ui.clicked(id("am-full-resync")) && shell.apple_music_progress.is_none() {
        shell.backend.apple_music_sync(true);
    }
    if ui.clicked(id("am-import-file")) && shell.apple_music_progress.is_none() {
        shell.backend.apple_music_import_file();
    }
    if ui.clicked(id("am-undo")) {
        shell.backend.apple_music_undo();
    }
    if ui.clicked(id("am-clear-unmatched")) {
        shell.settings_ui.integrations.apple_candidates_for = None;
        shell.settings_ui.integrations.apple_candidates.clear();
        shell.backend.apple_music_clear_unmatched();
    }

    let snap = shell.apple_music.clone();
    let busy = shell.apple_music_progress.is_some();

    let status_text = if snap.needs_reconnect {
        crate::i18n::tr_str("Session expired — sign in again").to_string()
    } else if snap.connected {
        let who = snap.display_name.as_deref().unwrap_or(crate::i18n::tr_str("Apple Music user"));
        crate::i18n::tr(format!("Signed in as {who}").into()).into_owned()
    } else {
        crate::i18n::tr_str("Not connected").to_string()
    };
    let stats_text = crate::i18n::tr(format!("{} songs cached \u{b7} {} playlists synced", snap.matched_count, snap.playlist_count).into()).into_owned();
    let mut account_card = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(10.0).child(
        row()
            .w_full()
            .gap(12.0)
            .align_center()
            .child(light_badge(if snap.connected { "check" } else { "album" }))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text(status_text, bold(14.0, TEXT)))
                    .child(text(stats_text, font(12.0, TEXT_SECONDARY))),
            )
            .child_if(snap.connected, || action_pill(ui, id("am-disconnect"), "Disconnect", true, false)),
    );

    if !snap.connected {
        let token_btn_label = if shell.settings_ui.integrations.apple_show_token_box {
            "Hide token input"
        } else {
            "Use browser token"
        };
        let connect_row = if shell.settings_ui.integrations.apple_connecting {
            row()
                .gap(8.0)
                .wrap()
                .child(action_pill(ui, id("am-connect"), "Waiting for sign-in...", false, true))
                .child(action_pill(ui, id("am-cancel"), "Cancel", true, false))
        } else {
            row()
                .gap(8.0)
                .wrap()
                .child(action_pill(ui, id("am-connect"), "Sign in with Apple Music", false, true))
                .child(action_pill(ui, id("am-toggle-token"), token_btn_label, false, false))
        };
        account_card = account_card
            .child(text(
                "Sign in directly with Apple Music — no developer account needed. The sign-in window closes right after and uses no background memory.",
                font(12.0, TEXT_SECONDARY).line_height(1.4),
            ))
            .child(connect_row);

        if shell.settings_ui.integrations.apple_show_token_box {
            let (tok_field, _, tok_submitted) = text_field(
                ui,
                id("am-token"),
                &mut shell.settings_ui.integrations.apple_token_input,
                TextFieldOpts { placeholder: "Paste media-user-token cookie", max_len: 512, ..TextFieldOpts::default() },
            );
            if (ui.clicked(id("am-token-save")) || tok_submitted) && !shell.settings_ui.integrations.apple_connecting {
                let tok = shell.settings_ui.integrations.apple_token_input.trim().to_string();
                if tok.is_empty() {
                    shell.toast("Paste your Apple Music media-user-token first.".into());
                } else {
                    shell.backend.apple_music_connect_token(tok);
                    shell.settings_ui.integrations.apple_token_input.clear();
                }
            }
            account_card = account_card
                .child(tok_field)
                .child(row().child(action_pill(ui, id("am-token-save"), "Connect token", false, false)));
        }
    }

    // 4 sync preference toggles
    let cfg = snap.config.clone();
    let (r_lib, f_lib) = toggle_row(ui, id("am-sync-lib"), Some("heart"), "Sync library songs", cfg.sync_library_songs);
    let (r_pl, f_pl) = toggle_row(ui, id("am-sync-pl"), Some("music"), "Sync playlists", cfg.sync_playlists);
    let (r_auto, f_auto) = toggle_row(ui, id("am-auto-sync"), Some("update"), "Auto-sync on startup", cfg.auto_sync_on_start);
    let (r_dl, f_dl) = toggle_row(ui, id("am-auto-dl"), Some("download"), "Auto-download synced songs", cfg.auto_download_synced);
    if f_lib || f_pl || f_auto || f_dl {
        if f_lib {
            shell.apple_music.config.sync_library_songs = !cfg.sync_library_songs;
        }
        if f_pl {
            shell.apple_music.config.sync_playlists = !cfg.sync_playlists;
        }
        if f_auto {
            shell.apple_music.config.auto_sync_on_start = !cfg.auto_sync_on_start;
        }
        if f_dl {
            shell.apple_music.config.auto_download_synced = !cfg.auto_download_synced;
        }
        shell.backend.apple_music_save_config(shell.apple_music.config.clone());
    }
    let prefs_card = card_group()
        .child(r_lib)
        .child(row_divider())
        .child(r_pl)
        .child(row_divider())
        .child(r_auto)
        .child(row_divider())
        .child(r_dl);

    // actions + live progress card
    let mut actions_card = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(10.0);
    if let Some(ref prog) = shell.apple_music_progress {
        let frac = if prog.total > 0 { (prog.done as f32 / prog.total as f32).clamp(0.0, 1.0) } else { 0.0 };
        let detail = if prog.total > 0 {
            crate::i18n::tr(format!("{}/{} \u{b7} {} matched \u{b7} {} unmatched", prog.done, prog.total, prog.matched, prog.unmatched).into()).into_owned()
        } else {
            crate::i18n::tr_str("Working...").to_string()
        };
        actions_card = actions_card
            .child(row().justify_between().align_center().child(text(prog.stage.clone(), bold(13.5, TEXT))).child(text(detail, font(12.0, TEXT_SECONDARY))))
            .child(
                paint(move |p: &mut Painter<'_>, r: Rect| {
                    p.scene.fill(Rect::new(r.x, r.y, r.w, 4.0), 2.0, Color::WHITE.with_alpha(0.14));
                    p.scene.fill(Rect::new(r.x, r.y, r.w * frac, 4.0), 2.0, Color::WHITE);
                })
                .w_full()
                .h(4.0),
            )
            .child(row().child(action_pill(ui, id("am-cancel"), "Cancel", true, false)));
    } else {
        actions_card = actions_card.child(
            row()
                .gap(8.0)
                .wrap()
                .child_if(snap.connected, || action_pill(ui, id("am-sync"), "Sync now", false, true))
                .child_if(snap.connected, || action_pill(ui, id("am-full-resync"), "Full resync", false, false))
                .child(action_pill(ui, id("am-import-file"), "Import XML / CSV", false, !snap.connected))
                .child_if(snap.has_undo, || action_pill(ui, id("am-undo"), "Undo last sync", true, false)),
        );
    }

    // quick public link import (0 login needed)
    let (link_field, _, link_submitted) = text_field(
        ui,
        id("am-link"),
        &mut shell.settings_ui.integrations.apple_link,
        TextFieldOpts { placeholder: "Paste music.apple.com playlist, album, or song link", max_len: 300, ..TextFieldOpts::default() },
    );
    if (ui.clicked(id("am-import-link")) || link_submitted) && !busy {
        let link = shell.settings_ui.integrations.apple_link.trim().to_string();
        if link.is_empty() {
            shell.toast("Paste an Apple Music link first.".into());
        } else {
            shell.backend.apple_music_import_link(link);
            shell.settings_ui.integrations.apple_link.clear();
        }
    }
    let link_card = card_group()
        .pad(14.0, 14.0, 14.0, 14.0)
        .gap(10.0)
        .child(text("No login needed for public links, Apple Music/iTunes XML exports, CSV, or JSON.", font(12.5, TEXT_SECONDARY).line_height(1.4)))
        .child(link_field)
        .child(row().child(action_pill(ui, id("am-import-link"), "Import link", false, false)));

    let mut page = col()
        .w_full()
        .gap(10.0)
        .child(back_button(ui, id("int-back"), "Integrations"))
        .child(page_title("Apple Music"))
        .child(account_card)
        .child(section_title("Sync"))
        .child(actions_card);

    if snap.connected {
        let picker = apple_picker_card(shell, ui);
        page = page.child(section_title("What to sync")).child(picker);
    }

    page = page
        .child(section_title("Quick import"))
        .child(link_card)
        .child(section_title("Preferences"))
        .child(prefs_card);

    if !snap.unmatched.is_empty() {
        let shown: Vec<_> = snap.unmatched.iter().take(8).cloned().collect();
        let mut list = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(10.0).child(
            row()
                .justify_between()
                .align_center()
                .child(text(crate::i18n::tr(format!("Unmatched ({})", snap.unmatched.len()).into()), bold(13.5, TEXT)))
                .child(action_pill(ui, id("am-clear-unmatched"), "Clear", false, false)),
        );
        for (i, tr) in shown.iter().enumerate() {
            if ui.clicked(id_at("am-pick", i)) {
                shell.settings_ui.integrations.apple_candidates_for = Some(tr.source_id.clone());
                shell.settings_ui.integrations.apple_candidates.clear();
                shell.settings_ui.integrations.apple_candidates_loading = true;
                shell.backend.apple_music_candidates(tr.clone());
            }
            let expanded = shell.settings_ui.integrations.apple_candidates_for.as_deref() == Some(tr.source_id.as_str());
            let mut item = col().w_full().gap(6.0).child(
                row()
                    .w_full()
                    .gap(10.0)
                    .align_center()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(tr.title.clone(), bold(13.0, TEXT).lines(1)))
                            .child(text(format!("{} \u{b7} {}", tr.artist, tr.reason), font(11.5, TEXT_SECONDARY).lines(1))),
                    )
                    .child(action_pill(ui, id_at("am-pick", i), "Choose version", false, false)),
            );
            if expanded {
                if shell.settings_ui.integrations.apple_candidates_loading {
                    item = item.child(text("Searching YouTube Music...", font(11.5, TEXT_TERTIARY)));
                } else {
                    let cands: Vec<SongItem> = shell.settings_ui.integrations.apple_candidates.iter().take(4).cloned().collect();
                    if cands.is_empty() {
                        item = item.child(text("No candidates found.", font(11.5, TEXT_TERTIARY)));
                    } else {
                        for (j, song) in cands.iter().enumerate() {
                            if ui.clicked(id_at("am-pin", j)) {
                                shell.backend.apple_music_pin_match(tr.clone(), song.clone());
                                shell.settings_ui.integrations.apple_candidates_for = None;
                                shell.settings_ui.integrations.apple_candidates.clear();
                            }
                            let dur = song.duration.map(|d| clock(d as f64)).unwrap_or_default();
                            item = item.child(
                                row()
                                    .w_full()
                                    .px(10.0)
                                    .py(6.0)
                                    .radius(10.0)
                                    .bg(Color::WHITE.with_alpha(0.06))
                                    .gap(10.0)
                                    .align_center()
                                    .child(
                                        col()
                                            .grow(1.0)
                                            .min_w(0.0)
                                            .child(text(song.title.clone(), font(12.5, TEXT).lines(1)))
                                            .child(text(format!("{} \u{b7} {dur}", song.artist_names()), font(11.0, TEXT_SECONDARY).lines(1))),
                                    )
                                    .child(action_pill(ui, id_at("am-pin", j), "Pin", false, true)),
                            );
                        }
                    }
                }
            }
            list = list.child(row_divider()).child(item);
        }
        page = page.child(section_title("Needs review")).child(list);
    }

    page
}

fn check_box_mono<'a>(ui: &mut Ui, me: crate::ui::Id, checked: bool) -> El<'a> {
    let h = hover(ui, me);
    row()
        .id(me)
        .size(22.0, 22.0)
        .no_shrink()
        .radius(6.0)
        .center()
        .bg(if checked { Color::WHITE } else { Color::WHITE.with_alpha(0.08 + 0.08 * h) })
        .stroke(1.0, if checked { Color::WHITE } else { Color::WHITE.with_alpha(0.22) })
        .child_if(checked, || icon("check", 13.0, Color::BLACK))
}

fn toggle_apple_track_excluded(shell: &mut Shell, source_id: &str) {
    let cfg = &mut shell.apple_music.config;
    if let Some(pos) = cfg.excluded_tracks.iter().position(|x| x == source_id) {
        cfg.excluded_tracks.remove(pos);
    } else {
        cfg.excluded_tracks.push(source_id.to_string());
    }
    shell.backend.apple_music_save_config(cfg.clone());
}

fn toggle_apple_playlist_selected(shell: &mut Shell, pl_id: &str, all_ids: &[String]) {
    let cfg = &mut shell.apple_music.config;
    match &mut cfg.selected_playlists {
        None => {
            cfg.selected_playlists = Some(all_ids.iter().filter(|id| id.as_str() != pl_id).cloned().collect());
        }
        Some(list) => {
            if let Some(pos) = list.iter().position(|id| id == pl_id) {
                list.remove(pos);
            } else {
                list.push(pl_id.to_string());
            }
        }
    }
    shell.backend.apple_music_save_config(cfg.clone());
}

fn apple_picker_card<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    // never auto-fetch on page/app open — load from cache and only hit Apple Music on explicit Refresh
    if ui.clicked(id("am-pl-refresh")) && !shell.settings_ui.integrations.apple_playlists_loading {
        shell.settings_ui.integrations.apple_playlists_loading = true;
        shell.backend.apple_music_fetch_remote_playlists();
    }
    if ui.clicked(id("am-pl-all")) {
        shell.apple_music.config.sync_library_songs = true;
        shell.apple_music.config.selected_playlists = None;
        shell.backend.apple_music_save_config(shell.apple_music.config.clone());
    }
    if ui.clicked(id("am-pl-none")) {
        shell.apple_music.config.sync_library_songs = false;
        shell.apple_music.config.selected_playlists = Some(Vec::new());
        shell.backend.apple_music_save_config(shell.apple_music.config.clone());
    }
    if ui.clicked(id("am-sel-lib")) {
        shell.apple_music.config.sync_library_songs = !shell.apple_music.config.sync_library_songs;
        shell.backend.apple_music_save_config(shell.apple_music.config.clone());
    }
    if ui.clicked(id("am-exp-lib")) {
        let was_open = shell.settings_ui.integrations.apple_expanded.as_deref() == Some(LIBRARY_SONGS_COLLECTION_ID);
        shell.settings_ui.integrations.apple_track_search.clear();
        if was_open {
            shell.settings_ui.integrations.apple_expanded = None;
        } else {
            shell.settings_ui.integrations.apple_expanded = Some(LIBRARY_SONGS_COLLECTION_ID.to_string());
            if !shell.settings_ui.integrations.apple_remote_tracks.contains_key(LIBRARY_SONGS_COLLECTION_ID) {
                shell.settings_ui.integrations.apple_tracks_loading = Some(LIBRARY_SONGS_COLLECTION_ID.to_string());
                shell.backend.apple_music_fetch_remote_tracks(LIBRARY_SONGS_COLLECTION_ID.to_string());
            }
        }
    }

    let pls = shell.apple_music.cached_playlists.clone();
    let all_ids: Vec<String> = pls.iter().map(|p| p.id.clone()).collect();
    let selected_count = (if shell.apple_music.config.sync_library_songs { 1 } else { 0 })
        + pls.iter().filter(|p| shell.apple_music.config.is_playlist_selected(&p.id)).count();

    let header = row()
        .w_full()
        .justify_between()
        .align_center()
        .gap(8.0)
        .wrap()
        .child(text(crate::i18n::tr(format!("{selected_count} selected").into()), bold(13.5, TEXT)))
        .child(
            row()
                .gap(6.0)
                .child(action_pill(ui, id("am-pl-all"), "All", false, false))
                .child(action_pill(ui, id("am-pl-none"), "None", false, false))
                .child(action_pill(ui, id("am-pl-refresh"), if shell.settings_ui.integrations.apple_playlists_loading { "Loading..." } else { "Refresh" }, false, false)),
        );

    let mut card = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(8.0).child(header);

    // Library Songs row + optional expanded track drawer
    let lib_open = shell.settings_ui.integrations.apple_expanded.as_deref() == Some(LIBRARY_SONGS_COLLECTION_ID);
    let lib_excl = shell
        .settings_ui
        .integrations
        .apple_remote_tracks
        .get(LIBRARY_SONGS_COLLECTION_ID)
        .map(|ts| ts.iter().filter(|t| shell.apple_music.config.is_track_excluded(&t.source_id)).count())
        .unwrap_or(0);
    let lib_sub = if lib_excl > 0 {
        crate::i18n::tr(format!("Saved library \u{b7} {lib_excl} skipped").into()).into_owned()
    } else {
        crate::i18n::tr_str("Saved library").to_string()
    };
    let lib_art = row()
        .size(38.0, 38.0)
        .no_shrink()
        .radius(8.0)
        .center()
        .bg(Color::WHITE.with_alpha(0.10))
        .child(icon("heart", 16.0, TEXT));
    card = card.child(row_divider()).child(
        row()
            .w_full()
            .gap(10.0)
            .align_center()
            .child(check_box_mono(ui, id("am-sel-lib"), shell.apple_music.config.sync_library_songs))
            .child(lib_art)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(1.0)
                    .child(text("Library Songs", bold(13.5, TEXT)))
                    .child(text(lib_sub, font(11.5, TEXT_SECONDARY))),
            )
            .child(action_pill(ui, id("am-exp-lib"), if lib_open { "Hide" } else { "Tracks" }, false, false)),
    );
    if lib_open {
        card = card.child(apple_track_drawer(shell, ui, LIBRARY_SONGS_COLLECTION_ID));
    }

    if shell.settings_ui.integrations.apple_playlists_loading && pls.is_empty() {
        card = card.child(text("Loading Apple Music playlists...", font(12.0, TEXT_TERTIARY)));
    } else if pls.is_empty() {
        card = card.child(text("No playlists cached yet. Click Refresh to load your Apple Music library.", font(12.0, TEXT_TERTIARY)));
    } else {
        for (i, pl) in pls.iter().enumerate() {
            if ui.clicked(id_at("am-sel-pl", i)) {
                toggle_apple_playlist_selected(shell, &pl.id, &all_ids);
            }
            if ui.clicked(id_at("am-exp-pl", i)) {
                let was_open = shell.settings_ui.integrations.apple_expanded.as_deref() == Some(pl.id.as_str());
                shell.settings_ui.integrations.apple_track_search.clear();
                if was_open {
                    shell.settings_ui.integrations.apple_expanded = None;
                } else {
                    shell.settings_ui.integrations.apple_expanded = Some(pl.id.clone());
                    if !shell.settings_ui.integrations.apple_remote_tracks.contains_key(&pl.id) {
                        shell.settings_ui.integrations.apple_tracks_loading = Some(pl.id.clone());
                        shell.backend.apple_music_fetch_remote_tracks(pl.id.clone());
                    }
                }
            }
            let selected = shell.apple_music.config.is_playlist_selected(&pl.id);
            let is_open = shell.settings_ui.integrations.apple_expanded.as_deref() == Some(pl.id.as_str());
            let excl = shell
                .settings_ui
                .integrations
                .apple_remote_tracks
                .get(&pl.id)
                .map(|ts| ts.iter().filter(|t| shell.apple_music.config.is_track_excluded(&t.source_id)).count())
                .unwrap_or(0);
            let meta = if excl > 0 {
                crate::i18n::tr(format!("{} songs \u{b7} {excl} skipped", pl.tracks_total).into()).into_owned()
            } else {
                crate::i18n::tr(format!("{} songs", pl.tracks_total).into()).into_owned()
            };
            let cover = pl.cover_url.as_deref().and_then(|url| shell.images.get(&shell.backend, url, 38.0, 38.0, 2.0));
            let art = match cover {
                Some(img) => image(img).size(38.0, 38.0).no_shrink().radius(8.0).clip(),
                None => row()
                    .size(38.0, 38.0)
                    .no_shrink()
                    .radius(8.0)
                    .center()
                    .bg(Color::WHITE.with_alpha(0.08))
                    .child(icon("album", 16.0, TEXT_TERTIARY)),
            };
            card = card.child(row_divider()).child(
                row()
                    .w_full()
                    .gap(10.0)
                    .align_center()
                    .child(check_box_mono(ui, id_at("am-sel-pl", i), selected))
                    .child(art)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(1.0)
                            .child(text(pl.name.clone(), bold(13.0, TEXT).lines(1)))
                            .child(text(meta, font(11.5, TEXT_SECONDARY).lines(1))),
                    )
                    .child(action_pill(ui, id_at("am-exp-pl", i), if is_open { "Hide" } else { "Tracks" }, false, false)),
            );
            if is_open {
                card = card.child(apple_track_drawer(shell, ui, &pl.id));
            }
        }
    }

    card
}

fn apple_track_drawer<'a>(shell: &mut Shell, ui: &mut Ui, collection_id: &str) -> El<'a> {
    let mut drawer = col()
        .w_full()
        .p(10.0)
        .gap(8.0)
        .radius(12.0)
        .bg(Color::WHITE.with_alpha(0.04));

    if shell.settings_ui.integrations.apple_tracks_loading.as_deref() == Some(collection_id) {
        return drawer.child(text("Loading tracks...", font(12.0, TEXT_TERTIARY)));
    }
    let Some(all_tracks) = shell.settings_ui.integrations.apple_remote_tracks.get(collection_id).cloned() else {
        return drawer.child(text("No tracks found.", font(12.0, TEXT_TERTIARY)));
    };

    let (search_el, _, _) = text_field(
        ui,
        id("am-track-search"),
        &mut shell.settings_ui.integrations.apple_track_search,
        TextFieldOpts { placeholder: "Search songs in this playlist...", max_len: 80, ..TextFieldOpts::default() },
    );
    let q = fold_phrase(&shell.settings_ui.integrations.apple_track_search);
    let filtered: Vec<AppleMusicTrack> = if q.is_empty() {
        all_tracks.clone()
    } else {
        all_tracks
            .iter()
            .filter(|t| fold_phrase(&t.title).contains(&q) || fold_phrase(&t.artist).contains(&q))
            .cloned()
            .collect()
    };

    if ui.clicked(id("am-tracks-all")) {
        let ids: std::collections::HashSet<&str> = filtered.iter().map(|t| t.source_id.as_str()).collect();
        shell.apple_music.config.excluded_tracks.retain(|id| !ids.contains(id.as_str()));
        shell.backend.apple_music_save_config(shell.apple_music.config.clone());
    }
    if ui.clicked(id("am-tracks-none")) {
        let mut changed = false;
        for t in &filtered {
            if !shell.apple_music.config.is_track_excluded(&t.source_id) {
                shell.apple_music.config.excluded_tracks.push(t.source_id.clone());
                changed = true;
            }
        }
        if changed {
            shell.backend.apple_music_save_config(shell.apple_music.config.clone());
        }
    }

    drawer = drawer.child(
        row()
            .w_full()
            .gap(8.0)
            .align_center()
            .wrap()
            .child(search_el.grow(1.0).min_w(180.0))
            .child(action_pill(ui, id("am-tracks-all"), "Check all", false, false))
            .child(action_pill(ui, id("am-tracks-none"), "Uncheck all", false, false)),
    );

    if filtered.is_empty() {
        return drawer.child(text("No songs match your search.", font(12.0, TEXT_TERTIARY)));
    }

    let limit = 40usize;
    for (j, tr) in filtered.iter().take(limit).enumerate() {
        if ui.clicked(id_at("am-trk", j)) {
            toggle_apple_track_excluded(shell, &tr.source_id);
        }
        let checked = !shell.apple_music.config.is_track_excluded(&tr.source_id);
        let dur = if tr.duration_ms > 0 { clock(tr.duration_ms as f64 / 1000.0) } else { String::new() };
        drawer = drawer.child(
            row()
                .w_full()
                .gap(8.0)
                .align_center()
                .child(check_box_mono(ui, id_at("am-trk", j), checked))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text(tr.title.clone(), font(12.5, if checked { TEXT } else { TEXT_TERTIARY }).lines(1)))
                        .child(text(tr.artist.clone(), font(11.0, TEXT_SECONDARY).lines(1))),
                )
                .child_if(!dur.is_empty(), || text(dur, font(11.0, TEXT_TERTIARY))),
        );
    }
    if filtered.len() > limit {
        drawer = drawer.child(text(
            crate::i18n::tr(format!("Showing {limit} of {} songs — search above to filter.", filtered.len()).into()),
            font(11.0, TEXT_TERTIARY),
        ));
    }
    drawer
}

pub(super) fn accept_apple_music(shell: &mut Shell, news: AppleMusicNews) {
    match news {
        AppleMusicNews::Snapshot(snap) => {
            if !snap.connected {
                let ui = &mut shell.settings_ui.integrations;
                ui.apple_playlists_loading = false;
                ui.apple_expanded = None;
                ui.apple_remote_tracks.clear();
                ui.apple_tracks_loading = None;
                ui.apple_track_search.clear();
            }
            shell.apple_music = snap;
        }
        AppleMusicNews::Connecting(waiting) => {
            shell.settings_ui.integrations.apple_connecting = waiting;
        }
        AppleMusicNews::Progress { stage, done, total, matched, unmatched } => {
            shell.apple_music_progress = Some(super::SpotifyProgress { stage, done, total, matched, unmatched });
        }
        AppleMusicNews::Finished { ok, message } => {
            shell.apple_music_progress = None;
            if !ok {
                crate::diag::log(&format!("apple music sync finished with error: {message}"));
            }
            shell.toast(message);
        }
        AppleMusicNews::Candidates { source_id, candidates } => {
            if shell.settings_ui.integrations.apple_candidates_for.as_deref() == Some(source_id.as_str()) {
                shell.settings_ui.integrations.apple_candidates = candidates;
                shell.settings_ui.integrations.apple_candidates_loading = false;
            }
        }
        AppleMusicNews::RemotePlaylists(res) => {
            shell.settings_ui.integrations.apple_playlists_loading = false;
            match res {
                Ok(list) => shell.apple_music.cached_playlists = list,
                Err(msg) => shell.toast(msg),
            }
        }
        AppleMusicNews::RemoteTracks { collection_id, result } => {
            if shell.settings_ui.integrations.apple_tracks_loading.as_deref() == Some(collection_id.as_str()) {
                shell.settings_ui.integrations.apple_tracks_loading = None;
            }
            match result {
                Ok(tracks) => {
                    shell.settings_ui.integrations.apple_remote_tracks.insert(collection_id, tracks);
                }
                Err(msg) => shell.toast(msg),
            }
        }
    }
}

// what the sign-ins answered, saved into settings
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

#[allow(dead_code)]
fn _uses(_: &Backend) {}
