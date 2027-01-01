// song details, about song, about source and stream info pages rendered inside the shared anchored sheet panel

use super::settings_prefs::{pref_str, set_pref};
use super::sheet::{head, Page};
use super::Shell;
use crate::audio::analyzer::AudioAnalysisReport;
use crate::audio::AudioStats;
use crate::backend::{format_bytes, CollectionId, StreamMeta};
use crate::gfx::{Align, Color, Rect};
use crate::pages::{Covers, Opened};
use crate::theme::{accent, accent_ink, bold, border_subtle, font, surface, surface_hover, text_color, text_secondary, text_tertiary};
use crate::ui::{col, div, icon, id, id_at, image, paint, row, text, El, Id, Painter, Ui};

#[derive(Clone, Debug)]
pub(crate) enum AnalysisState {
    Running,
    Done(AudioAnalysisReport),
    Error(String),
}
use crate::widgets::{bounce, hover};
use natki_core::song_about::{readable_date, AboutSource, SongAbout, StoreKind};
use natki_core::youtube::models::SongItem;
use serde_json::json;

const MUTED: Color = Color::WHITE.with_alpha(0.56);
const LINE: Color = Color::WHITE.with_alpha(0.10);
const ROW_H: f32 = 42.0;

// caches the latest song about payload so reopening the menu shows it right away
#[derive(Default)]
pub(crate) struct SongAboutCache {
    song_id: Option<String>,
    about: Option<SongAbout>,
}

impl SongAboutCache {
    pub fn prepare(&mut self, song: &SongItem) {
        if self.song_id.as_deref() != Some(song.id.as_str()) {
            self.song_id = Some(song.id.clone());
            self.about = Some(SongAbout::initial(song));
        }
    }

    pub fn accept(&mut self, song_id: &str, about: SongAbout) {
        if self.song_id.as_deref() == Some(song_id) {
            self.about = Some(about);
        }
    }

    pub fn get(&self, song: &SongItem) -> SongAbout {
        if self.song_id.as_deref() == Some(song.id.as_str()) {
            if let Some(about) = &self.about {
                return about.clone();
            }
        }
        SongAbout::initial(song)
    }
}

fn picked_source(shell: &Shell) -> AboutSource {
    AboutSource::from_id(pref_str(&shell.settings, &["nowPlaying", "aboutSongSource"], "genius"))
}

fn set_picked_source(shell: &mut Shell, source: AboutSource) {
    set_pref(&mut shell.settings, &["nowPlaying", "aboutSongSource"], json!(source.id()));
    shell.backend.update_settings(shell.settings.clone());
}

// handles clicks for song details, about song, source picker and stream info inside the shared sheet
pub(super) fn clicks(shell: &mut Shell, ui: &Ui, page: Page, song: &SongItem) {
    if ui.clicked(id("sheet-back")) {
        shell.sheet.step_back();
        return;
    }
    let about = shell.song_about.get(song);
    match page {
        Page::SongDetails => {
            if ui.clicked(id("sd-about-preview")) || ui.clicked(id("sd-about-row")) {
                shell.sheet.set_page(Page::AboutSong);
                return;
            }
            if ui.clicked(id("sd-stream-row")) && has_stream(shell.steered().is_some(), &steered_stream(shell, song), &shell.stream_meta) {
                shell.sheet.set_page(Page::StreamInfo);
                return;
            }
            if ui.clicked(id("sd-album-row")) {
                if let Some(album) = song.album.clone() {
                    shell.sheet.close();
                    shell.full_open = false;
                    shell.open(Opened { id: CollectionId::Album(album.id), title: album.name, cover: Some(song.thumbnail.clone()) }, ui.clicked_rect());
                }
                return;
            }
            let artists: Vec<_> = song.artists.iter().filter(|a| a.id.as_deref().is_some_and(|i| !i.is_empty())).cloned().collect();
            for (i, artist) in artists.into_iter().enumerate() {
                if ui.clicked(id_at("sd-artist", i)) {
                    shell.sheet.close();
                    shell.full_open = false;
                    shell.open_artist(artist.id.unwrap_or_default(), artist.name, ui.clicked_rect());
                    return;
                }
            }
        }
        Page::AboutSong => {
            if ui.clicked(id("sd-source-chip")) {
                shell.sheet.set_page(Page::AboutSource);
                return;
            }
            let source = picked_source(shell);
            if ui.clicked(id("sd-about-switch")) {
                if let Some(other) = about.first_other_with_text(source) {
                    set_picked_source(shell, other);
                }
                return;
            }
            if ui.clicked(id("sd-about-credit")) {
                if let Some(url) = about.url_for(source) {
                    let _ = natki_core::integrations::open_in_browser(url);
                }
                return;
            }
            for (i, artist) in about.artists.iter().enumerate() {
                if ui.clicked(id_at("sd-by-artist", i)) {
                    if let Some(aid) = artist.id.clone().filter(|s| !s.is_empty()) {
                        shell.sheet.close();
                        shell.full_open = false;
                        shell.open_artist(aid, artist.name.clone(), ui.clicked_rect());
                    }
                    return;
                }
            }
            for (i, link) in about.links.iter().enumerate() {
                if ui.clicked(id_at("sd-store", i)) {
                    let _ = natki_core::integrations::open_in_browser(&link.url);
                    return;
                }
            }
        }
        Page::AboutSource => {
            for (i, src) in AboutSource::ALL.into_iter().enumerate() {
                if ui.clicked(id_at("sd-src-opt", i)) {
                    set_picked_source(shell, src);
                    shell.sheet.set_page(Page::AboutSong);
                    return;
                }
            }
        }
        Page::StreamInfo => {
            if ui.clicked(id("sd-analyze-btn")) {
                if let Some(src) = shell.player.current_source() {
                    let codec = shell
                        .stream_meta
                        .as_ref()
                        .map(|m| m.codec.clone())
                        .or_else(|| shell.player.stats().and_then(|s| s.decoded.codec))
                        .unwrap_or_default();
                    let sr = shell.player.stats().and_then(|s| s.decoded.sample_rate);
                    shell.audio_analysis = Some((song.id.clone(), AnalysisState::Running));
                    shell.backend.analyze_audio(song.id.clone(), src, codec, sr);
                } else {
                    shell.toast("Play a song first to analyze its audio.".into());
                }
            }
        }
        _ => {}
    }
}

pub(super) fn build<'a>(shell: &mut Shell, ui: &mut Ui, page: Page, song: &SongItem, show_back: bool, scale: f32) -> (Vec<El<'a>>, f32) {
    let about = shell.song_about.get(song);
    let source = picked_source(shell);
    let stream_meta = shell.stream_meta.clone();
    let audio_stats = shell.player.stats();
    let analysis = shell.audio_analysis.as_ref().filter(|(sid, _)| sid == &song.id).map(|(_, st)| st.clone());
    let has_source = shell.player.current_source().is_some();
    let normalize = shell.settings.normalize_volume;
    let rg_mode = crate::shell::settings_prefs::replay_gain_mode(&shell.settings);
    let transport_fx = crate::shell::settings_prefs::transport_fade_enabled(&shell.settings)
        .then(|| crate::shell::settings_prefs::transport_effect(&shell.settings))
        .filter(|e| *e != crate::audio::transport_fx::TransportEffect::Off);
    let steered = steered_stream(shell, song);
    let shell_steering = shell.steered().is_some();
    let mut covers = shell.covers(scale);
    match page {
        Page::SongDetails => build_details(ui, &mut covers, song, &about, source, has_stream(shell_steering, &steered, &stream_meta), show_back),
        Page::AboutSong => build_about(ui, &mut covers, song, &about, source),
        Page::AboutSource => build_about_source(ui, &about, source),
        Page::StreamInfo => match &steered {
            Some((phone, stream)) => build_remote_stream(ui, &mut covers, song, phone, stream),
            None => build_stream(ui, &mut covers, song, stream_meta.as_ref(), audio_stats.as_ref(), normalize, rg_mode, transport_fx, analysis.as_ref(), has_source),
        },
        _ => (Vec::new(), 120.0),
    }
}

// this computer's own stream info is about its paused song while a phone is steered, so only the phone's counts then
fn has_stream(steering: bool, steered: &Option<(String, serde_json::Value)>, own: &Option<StreamMeta>) -> bool {
    if steering {
        steered.is_some()
    } else {
        own.is_some()
    }
}

// while a phone is steered the song plays there, so its stream info is the one the phone sent for this song
fn steered_stream(shell: &Shell, song: &SongItem) -> Option<(String, serde_json::Value)> {
    let remote = shell.steered()?;
    let stream = remote.stream.as_ref().filter(|s| s.get("songId").and_then(|v| v.as_str()) == Some(song.id.as_str()))?;
    Some((remote.name.clone(), stream.clone()))
}

fn song_header<'a>(covers: &mut Covers<'_>, song: &SongItem) -> El<'a> {
    let cover_el = match covers.get(&song.thumbnail, 88.0, 88.0) {
        Some(img) => image(img).size(42.0, 42.0).radius(10.0),
        None => row().size(42.0, 42.0).radius(10.0).center().bg(surface()).child(icon("music", 18.0, MUTED)),
    };
    let artists = song.artist_names();
    let mut info = col().grow(1.0).min_w(0.0).gap(2.0).child(text(song.title.clone(), bold(14.5, text_color()).lines(1)));
    if !artists.is_empty() {
        info = info.child(text(artists, font(12.0, text_secondary()).lines(1)));
    }
    row().w_full().px(4.0).py(2.0).gap(11.0).align_center().child(cover_el).child(info)
}

fn build_details<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    song: &SongItem,
    about: &SongAbout,
    picked: AboutSource,
    has_stream: bool,
    show_back: bool,
) -> (Vec<El<'a>>, f32) {
    let preview_src = about.preview_source(picked);
    let preview_done = about.done_for(preview_src);
    let preview_text = about.text_for(preview_src);

    let p_id = id("sd-about-preview");
    let p_lit = hover(ui, p_id);
    let mut preview_body = col().w_full().min_h(56.0).gap(7.0);
    if !preview_done {
        preview_body = preview_body.child(loading_bar(210.0, 10.0)).child(loading_bar(168.0, 10.0)).child(loading_bar(188.0, 10.0));
    } else if let Some(words) = preview_text {
        preview_body = preview_body.child(text(words.to_string(), font(13.0, text_color()).line_height(1.38).lines(4)));
    } else {
        preview_body = preview_body.child(text(crate::i18n::tr(format!("{} doesn't have anything about this song yet.", preview_src.label()).into()), font(12.5, MUTED).line_height(1.38).lines(3)));
    }
    let preview_card = col()
        .id(p_id)
        .w_full()
        .pad(11.0, 13.0, 10.0, 13.0)
        .gap(6.0)
        .radius(16.0)
        .bg(surface().lerp(surface_hover(), p_lit))
        .child(preview_body)
        .child(text(crate::i18n::tr(format!("provided by {}", preview_src.label().to_lowercase()).into()), font(11.0, MUTED).align(Align::Right)).w_full());

    // artists and album grouped in one tile list like the rest of the player menu
    let mut nav_group = col().w_full().radius(16.0).bg(surface()).clip();
    let mut nav_rows = 0usize;
    let credited: Vec<_> = song.artists.iter().filter(|a| a.id.as_deref().is_some_and(|i| !i.is_empty())).collect();
    for (i, artist) in credited.iter().enumerate() {
        let avatar_url = about
            .artists
            .iter()
            .find(|a| a.id == artist.id || a.name.eq_ignore_ascii_case(&artist.name))
            .and_then(|a| a.image_url.as_deref());
        let badge = detail_image(covers, avatar_url, 13.0, "artist");
        nav_group = nav_group.child(menu_detail_row(ui, id_at("sd-artist", i), crate::i18n::tr(format!("View {}", artist.name).into()).into_owned(), true, badge, false));
        nav_rows += 1;
    }
    if let Some(album) = &song.album {
        let badge = detail_image(covers, Some(&song.thumbnail), 6.0, "album");
        nav_group = nav_group.child(menu_detail_row(ui, id("sd-album-row"), format!("View {}", album.name), true, badge, false));
        nav_rows += 1;
    }

    let info_group = col()
        .w_full()
        .radius(16.0)
        .bg(surface())
        .clip()
        .child(menu_detail_row(ui, id("sd-about-row"), "About song".into(), true, icon("info", 16.0, text_color().with_alpha(0.88)), true))
        .child(menu_detail_row(ui, id("sd-stream-row"), "Stream info".into(), has_stream, icon("graphicEq", 16.0, text_color().with_alpha(0.88)), true));

    let mut body = Vec::new();
    let mut est = 20.0;
    if show_back {
        body.push(head(ui, "Song details"));
        est += 40.0 + 8.0;
    }
    body.push(song_header(covers, song));
    est += 48.0 + 8.0;
    body.push(preview_card);
    est += 108.0 + 8.0;
    if nav_rows > 0 {
        body.push(nav_group);
        est += nav_rows as f32 * ROW_H + 8.0;
    }
    body.push(info_group);
    est += 2.0 * ROW_H;
    (body, est)
}

fn menu_detail_row<'a>(ui: &mut Ui, me: Id, label: String, enabled: bool, leading: El<'a>, chevron: bool) -> El<'a> {
    let lit = if enabled { hover(ui, me) } else { 0.0 };
    row()
        .id(me)
        .w_full()
        .h(ROW_H)
        .px(13.0)
        .gap(11.0)
        .align_center()
        .bg(surface_hover().with_alpha(lit))
        .opacity(if enabled { 1.0 } else { 0.4 })
        .child(div().size(26.0, 26.0).center().no_shrink().child(leading))
        .child(text(label, font(13.5, text_color()).lines(1)).grow(1.0).min_w(0.0))
        .child_if(chevron, || icon("chevron", 12.0, text_secondary()))
}

fn detail_image<'a>(covers: &mut Covers<'_>, url: Option<&str>, radius: f32, placeholder: &'static str) -> El<'a> {
    let loaded = url.filter(|u| !u.is_empty()).and_then(|u| covers.get(u, 52.0, 52.0));
    match loaded {
        Some(img) => image(img).size(26.0, 26.0).radius(radius),
        None => row()
            .size(26.0, 26.0)
            .radius(radius)
            .center()
            .no_shrink()
            .bg(Color::WHITE.with_alpha(0.12))
            .child(icon(placeholder, 14.0, text_color().with_alpha(0.8))),
    }
}

fn loading_bar<'a>(w: f32, h: f32) -> El<'a> {
    div().size(w, h).radius(h * 0.5).bg(Color::WHITE.with_alpha(0.12))
}

fn info_bullet<'a>(label: &'static str, value: &str) -> El<'a> {
    row()
        .w_full()
        .gap(8.0)
        .py(2.0)
        .align_start()
        .child(div().size(6.0, 6.0).radius(3.0).margin(6.0, 0.0, 0.0, 0.0).no_shrink().bg(MUTED))
        .child(text(label, font(12.5, MUTED)).no_shrink())
        .child(text(value.to_string(), font(12.5, text_color()).line_height(1.32)).grow(1.0).min_w(0.0))
}

fn loading_bullet<'a>(label: &'static str) -> El<'a> {
    row()
        .w_full()
        .gap(8.0)
        .py(2.0)
        .align_center()
        .child(div().size(6.0, 6.0).radius(3.0).no_shrink().bg(MUTED))
        .child(text(label, font(12.5, MUTED)).no_shrink())
        .child(loading_bar(64.0, 9.0))
}

fn build_about<'a>(ui: &mut Ui, covers: &mut Covers<'_>, song: &SongItem, about: &SongAbout, source: AboutSource) -> (Vec<El<'a>>, f32) {
    let waiting = !about.facts_done();
    let mut facts = col().w_full().pad(12.0, 14.0, 12.0, 14.0).gap(2.0).radius(16.0).bg(surface()).child(text("General Information", bold(13.5, text_color())).margin(0.0, 0.0, 6.0, 0.0));
    if let Some(g) = &about.genre {
        facts = facts.child(info_bullet("Genre", g));
    } else if waiting {
        facts = facts.child(loading_bullet("Genre"));
    }
    if let Some(r) = about.released.as_deref().and_then(readable_date) {
        facts = facts.child(info_bullet("Date released", &r));
    } else if waiting {
        facts = facts.child(loading_bullet("Date released"));
    }
    if let Some(al) = &about.album {
        facts = facts.child(info_bullet("Album", al));
    }
    if let Some(ar) = &about.artist {
        facts = facts.child(info_bullet("Artist", ar));
    }
    if let Some(w) = &about.written_by {
        facts = facts.child(info_bullet("Written by", w));
    }
    if let Some(p) = &about.produced_by {
        facts = facts.child(info_bullet("Produced by", p));
    }
    if let Some(l) = &about.label {
        facts = facts.child(info_bullet("Label", l));
    }
    if let Some(secs) = about.length_secs {
        let len = format!("{}:{:02}", secs / 60, secs % 60);
        facts = facts.child(info_bullet("Length", &len));
    }

    let chip_id = id("sd-source-chip");
    let chip_lit = hover(ui, chip_id);
    let source_chip = row()
        .id(chip_id)
        .h(24.0)
        .px(10.0)
        .gap(5.0)
        .radius(12.0)
        .align_center()
        .bg(Color::WHITE.with_alpha(0.08 + 0.08 * chip_lit))
        .child(text(source.label(), font(11.5, text_color())))
        .child(icon("swap", 11.0, text_secondary()));

    let done = about.done_for(source);
    let body_text = about.text_for(source);
    let mut card_inner = col()
        .w_full()
        .gap(8.0)
        .child(row().w_full().justify_between().align_center().child(text("About", bold(13.5, text_color()))).child(source_chip));
    if !done {
        card_inner = card_inner.child(loading_bar(240.0, 10.0)).child(loading_bar(190.0, 10.0)).child(loading_bar(210.0, 10.0));
    } else if let Some(words) = body_text {
        card_inner = card_inner.child(text(words.to_string(), font(13.0, text_color()).line_height(1.42)));
    } else {
        card_inner = card_inner.child(text(crate::i18n::tr(format!("{} doesn't have anything about this song yet.", source.label()).into()), font(12.5, MUTED).line_height(1.38)));
        if let Some(other) = about.first_other_with_text(source) {
            let sw = id("sd-about-switch");
            let sw_lit = hover(ui, sw);
            card_inner = card_inner.child(
                row()
                    .id(sw)
                    .self_start()
                    .h(28.0)
                    .px(12.0)
                    .radius(14.0)
                    .center()
                    .bg(Color::WHITE.with_alpha(0.18 + 0.1 * sw_lit))
                    .child(text(crate::i18n::tr(format!("Read it on {}", other.label()).into()), bold(11.5, text_color()))),
            );
        }
    }
    let credit_id = id("sd-about-credit");
    let credit_lit = if about.url_for(source).is_some() { hover(ui, credit_id) } else { 0.0 };
    let credit = text(crate::i18n::tr(format!("provided by {}", source.label().to_lowercase()).into()), font(11.5, MUTED.lerp(text_color(), credit_lit * 0.6)).align(Align::Right))
        .id(credit_id)
        .w_full()
        .margin(6.0, 0.0, 0.0, 0.0);

    let about_card = col().w_full().pad(12.0, 14.0, 11.0, 14.0).radius(16.0).bg(surface()).child(card_inner).child(credit);

    let mut body = vec![head(ui, "About song"), song_header(covers, song), facts, about_card];

    if !about.artists.is_empty() {
        let mut strip = row().w_full().gap(12.0).wrap();
        for (i, artist) in about.artists.iter().enumerate() {
            let me = id_at("sd-by-artist", i);
            let clickable = artist.id.as_deref().is_some_and(|s| !s.is_empty());
            let lit = if clickable { hover(ui, me) } else { 0.0 };
            let avatar = match artist.image_url.as_deref().and_then(|u| covers.get(u, 112.0, 112.0)) {
                Some(img) => image(img).size(56.0, 56.0).radius(28.0),
                None => row().size(56.0, 56.0).radius(28.0).center().bg(surface_hover().with_alpha(0.7 + 0.3 * lit)).child(icon("artist", 22.0, MUTED)),
            };
            strip = strip.child(
                col()
                    .id(me)
                    .w(66.0)
                    .gap(6.0)
                    .align_center()
                    .scale(1.0 + 0.03 * lit)
                    .child(avatar)
                    .child(text(artist.name.clone(), font(11.5, text_color()).align(Align::Center).lines(2)).w_full()),
            );
        }
        body.push(col().w_full().pad(12.0, 14.0, 12.0, 14.0).gap(10.0).radius(16.0).bg(surface()).child(text("By", bold(13.5, text_color()))).child(strip));
    }

    if !about.links.is_empty() {
        let mut stores = row().w_full().gap(8.0);
        for (i, link) in about.links.iter().enumerate() {
            let me = id_at("sd-store", i);
            let lit = hover(ui, me);
            let press = bounce(ui, me, 1.03, 0.96);
            let (bg, fg, mark) = store_style(link.kind);
            stores = stores.child(
                col()
                    .id(me)
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(5.0)
                    .align_center()
                    .scale(press)
                    .child(row().w_full().h(44.0).radius(12.0).center().bg(bg.lerp(Color::WHITE, 0.08 * lit)).child(text(mark, bold(15.0, fg))))
                    .child(text(link.kind.label(), font(10.5, text_secondary()).align(Align::Center).lines(1)).w_full()),
            );
        }
        body.push(col().w_full().pad(12.0, 14.0, 11.0, 14.0).gap(10.0).radius(16.0).bg(surface()).child(text("Also available on", bold(13.5, text_color()))).child(stores));
    }

    (body, 540.0)
}

fn store_style(kind: StoreKind) -> (Color, Color, &'static str) {
    match kind {
        StoreKind::Spotify => (Color::hex(0x1db954), Color::BLACK, "S"),
        StoreKind::YouTubeMusic => (Color::hex(0xff0033), Color::WHITE, "YT"),
        StoreKind::AppleMusic => (Color::hex(0xfa233b), Color::WHITE, "AM"),
        StoreKind::Tidal => (Color::hex(0x1c1c22), Color::WHITE, "TD"),
    }
}

fn build_about_source<'a>(ui: &mut Ui, about: &SongAbout, selected: AboutSource) -> (Vec<El<'a>>, f32) {
    let mut list = col().w_full().radius(16.0).bg(surface()).clip();
    for (i, src) in AboutSource::ALL.into_iter().enumerate() {
        let me = id_at("sd-src-opt", i);
        let lit = hover(ui, me);
        let picked = src == selected;
        let preview = if !about.done_for(src) {
            "Looking...".to_string()
        } else {
            about
                .text_for(src)
                .and_then(|t| t.lines().find(|l| !l.trim().is_empty()).map(str::trim))
                .unwrap_or("Nothing about this song yet")
                .to_string()
        };
        let (mark, bg, fg) = match src {
            AboutSource::Genius => ("G", Color::hex(0xffff64), Color::BLACK),
            AboutSource::Wikipedia => ("W", Color::WHITE, Color::BLACK),
            AboutSource::Musixmatch => ("M", Color::hex(0xff6050), Color::WHITE),
            AboutSource::YouTube => ("YT", Color::hex(0xff0033), Color::WHITE),
        };
        let act_t = ui.active_t(me, picked);
        list = list.child(
            row()
                .id(me)
                .w_full()
                .pad(10.0, 13.0, 10.0, 13.0)
                .gap(11.0)
                .align_center()
                .bg(surface_hover().with_alpha(lit))
                .child(row().size(32.0, 32.0).radius(9.0).center().no_shrink().bg(bg).child(text(mark, bold(13.0, fg))))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(src.label(), bold(13.5, text_color())))
                        .child(text(preview, font(11.5, MUTED).line_height(1.28).lines(2))),
                )
                .child(
                    div()
                        .size(18.0, 18.0)
                        .radius(9.0)
                        .center()
                        .no_shrink()
                        .bg(accent().with_alpha(act_t))
                        .stroke(1.0, border_subtle().lerp(accent(), act_t))
                        .child_if(act_t > 0.01, || icon("check", 11.0, accent_ink().with_alpha(act_t))),
                ),
        );
    }
    (vec![head(ui, "About from"), list], 20.0 + 40.0 + 8.0 + 4.0 * 64.0)
}

fn build_stream<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    song: &SongItem,
    meta: Option<&StreamMeta>,
    stats: Option<&AudioStats>,
    normalize: bool,
    rg_mode: natki_core::replaygain::ReplayGainMode,
    transport_fx: Option<crate::audio::transport_fx::TransportEffect>,
    analysis: Option<&AnalysisState>,
    has_source: bool,
) -> (Vec<El<'a>>, f32) {
    let provider_name = meta.map(|m| m.provider.as_str()).unwrap_or("YouTube Music");
    let codec = meta
        .map(|m| m.codec.clone())
        .filter(|c| !c.is_empty())
        .or_else(|| stats.and_then(|s| s.decoded.codec.clone()))
        .unwrap_or_else(|| "AAC".into());
    let src_rate = stats
        .and_then(|s| s.decoded.sample_rate)
        .or_else(|| meta.and_then(|m| m.sample_rate).and_then(|r| u32::try_from(r).ok()));
    let quality_sub = match src_rate {
        Some(r) => format!("{codec} · {}", khz(r)),
        None => codec.clone(),
    };
    // a song streaming from a paired phone says which one
    let quality_sub = match meta.and_then(|m| m.device.as_deref()) {
        Some(device) => crate::i18n::tr(format!("From {device} · {quality_sub}").into()).into_owned(),
        None => quality_sub,
    };

    let prov_mark = match provider_name {
        "YouTube Music" => ("YT", Color::hex(0xff0033), Color::WHITE),
        "Local file" => ("FL", Color::hex(0x2d6cdf), Color::WHITE),
        "Natki Link" => ("NL", Color::hex(0x8e5cf6), Color::WHITE),
        _ => ("MD", Color::hex(0x3a3a44), Color::WHITE),
    };
    let provider_card = row()
        .w_full()
        .pad(11.0, 13.0, 11.0, 13.0)
        .gap(12.0)
        .radius(16.0)
        .bg(surface())
        .align_center()
        .child(row().size(42.0, 42.0).radius(12.0).center().no_shrink().bg(prov_mark.1).child(text(prov_mark.0, bold(15.0, prov_mark.2))))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(provider_name.to_string(), bold(14.5, text_color())))
                .child(text(quality_sub, font(12.0, MUTED))),
        );

    let cards = build_stat_cards(song, meta, stats, normalize, rg_mode, transport_fx).into_iter().map(|(title, lines)| (title, lines.into_iter().map(|(l, v)| (l.to_string(), v)).collect())).collect();
    let analyzer_card = build_analyzer_card(ui, analysis, has_source);
    let est_h = if matches!(analysis, Some(AnalysisState::Done(_))) { 840.0 } else { 610.0 };
    let body = vec![head(ui, "Stream info"), song_header(covers, song), provider_card, analyzer_card, nerds_divider(), card_stack(cards)];
    (body, est_h)
}

fn build_analyzer_card<'a>(ui: &mut Ui, analysis: Option<&AnalysisState>, has_source: bool) -> El<'a> {
    let btn_id = id("sd-analyze-btn");
    let lit = hover(ui, btn_id);
    let press = bounce(ui, btn_id, 1.02, 0.96);
    let running = matches!(analysis, Some(AnalysisState::Running));

    let btn_label = match analysis {
        Some(AnalysisState::Running) => "Analyzing...",
        Some(AnalysisState::Done(_)) => "Re-analyze",
        _ => "Analyze audio",
    };

    let header = row()
        .w_full()
        .justify_between()
        .align_center()
        .gap(8.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text("Audio Analyzer", bold(13.5, text_color())))
                .child(text("LUFS · True Peak · Fidelity", font(11.0, text_tertiary()))),
        )
        .child(
            row()
                .id(btn_id)
                .h(28.0)
                .px(11.0)
                .radius(999.0)
                .center()
                .no_shrink()
                .bg(accent().with_alpha(if has_source && !running { 0.88 + 0.12 * lit } else { 0.35 }))
                .scale(press)
                .child(text(btn_label, bold(11.5, accent_ink()))),
        );

    let mut card = col()
        .w_full()
        .pad(12.0, 14.0, 12.0, 14.0)
        .gap(10.0)
        .radius(16.0)
        .bg(surface())
        .child(header);

    match analysis {
        Some(AnalysisState::Error(msg)) => {
            card = card.child(text(msg.clone(), font(11.5, Color::hex(0xff9f0a))));
        }
        Some(AnalysisState::Done(report)) => {
            let v_col = if report.verdict.is_warn() {
                Color::hex(0xff9f0a)
            } else if matches!(report.verdict, crate::audio::analyzer::FidelityVerdict::AuthenticLossless) {
                Color::hex(0x34d399)
            } else {
                text_secondary()
            };
            let cutoff_txt = report
                .verdict
                .cutoff_khz()
                .map(|khz| format!(" · ~{khz:.1} kHz"))
                .unwrap_or_default();
            card = card.child(
                row()
                    .w_full()
                    .px(10.0)
                    .py(6.0)
                    .radius(10.0)
                    .justify_between()
                    .align_center()
                    .bg(v_col.with_alpha(0.14))
                    .stroke(1.0, v_col.with_alpha(0.32))
                    .child(text(format!("{}{cutoff_txt}", report.verdict.label()), bold(11.5, v_col).lines(1)))
                    .child(text(report.dynamic_label, font(11.0, text_color())).no_shrink()),
            );

            // static painted spectrogram heatmap (0 FPS)
            let spec_data = report.spectrogram.clone();
            let cutoff_frac = report.cutoff_row_frac;
            let spec_canvas = paint(move |p: &mut Painter<'_>, r: Rect| {
                let cols = crate::audio::analyzer::SPEC_COLS;
                let rows = crate::audio::analyzer::SPEC_ROWS;
                let cw = r.w / cols as f32;
                let rh = r.h / rows as f32;
                p.scene.fill(r, 8.0, Color::hex(0x0b0b0f));
                let ac = accent();
                for c in 0..cols {
                    let x = r.x + c as f32 * cw;
                    for rr in (0..rows).step_by(2) {
                        let v0 = spec_data[c * rows + rr] as f32 / 255.0;
                        let v1 = spec_data[c * rows + (rr + 1).min(rows - 1)] as f32 / 255.0;
                        let v = (v0 + v1) * 0.5;
                        if v < 0.08 {
                            continue;
                        }
                        let col = if v < 0.5 {
                            Color::hex(0x1f2240).lerp(ac, (v - 0.08) / 0.42)
                        } else {
                            ac.lerp(Color::hex(0xfff1d6), (v - 0.5) / 0.5)
                        };
                        let y = r.bottom() - (rr as f32 + 2.0) * rh;
                        p.scene.fill(Rect::new(x, y, cw + 0.5, rh * 2.0 + 0.4), 0.0, col.with_alpha(0.35 + 0.65 * v));
                    }
                }
                if let Some(frac) = cutoff_frac {
                    let ly = r.bottom() - frac * r.h;
                    let mut dx = r.x + 4.0;
                    while dx < r.right() - 4.0 {
                        p.scene.fill(Rect::new(dx, ly, 5.0, 1.2), 0.0, Color::hex(0xff9f0a).with_alpha(0.85));
                        dx += 9.0;
                    }
                }
            })
            .w_full()
            .h(74.0)
            .radius(8.0)
            .clip();
            card = card.child(spec_canvas);

            let stat = |label: &'static str, val: String| -> El<'static> {
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(1.0)
                    .child(text(val, bold(12.5, text_color()).tabular().lines(1)))
                    .child(text(label, font(10.0, text_tertiary()).lines(1)))
            };
            card = card.child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(stat("LUFS", format!("{:.1}", report.integrated_lufs)))
                    .child(stat("True Peak", format!("{:+.1} dBTP", report.true_peak_dbtp)))
                    .child(stat("LRA", format!("{:.1} LU", report.loudness_range_lu)))
                    .child(stat("Crest", format!("{:.1} dB", report.crest_db))),
            );
            card = card.child(
                row()
                    .w_full()
                    .justify_between()
                    .child(text(format!("{} · {} ch · {:.0}s", khz(report.sample_rate), report.channels, report.duration_secs), font(10.0, text_tertiary()).tabular()))
                    .child(text(format!("{} overs", report.overs), font(10.0, if report.overs > 0 { Color::hex(0xff9f0a) } else { text_tertiary() }).tabular())),
            );

            let bands = ["Bass", "Low-mid", "Mid", "Presence", "Air"];
            let mut tone = row().w_full().gap(6.0).h(34.0).align_end();
            for (i, label) in bands.iter().enumerate() {
                let frac = report.tone_bands[i].clamp(0.08, 1.0);
                tone = tone.child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .align_center()
                        .child(div().w_full().h(20.0 * frac).radius(3.0).bg(accent().with_alpha(0.35 + 0.55 * frac)))
                        .child(text(*label, font(9.0, text_tertiary()).lines(1))),
                );
            }
            card = card.child(tone);
        }
        _ => {}
    }
    card
}

// a steered phone's stream info, the cards it worked out itself shown as they came
fn build_remote_stream<'a>(ui: &mut Ui, covers: &mut Covers<'_>, song: &SongItem, phone: &str, stream: &serde_json::Value) -> (Vec<El<'a>>, f32) {
    let provider = stream.get("provider").and_then(|v| v.as_str()).unwrap_or("its own player");
    let from = format!("Playing on {phone} from {provider}");
    let cards = stream
        .get("cards")
        .and_then(|c| c.as_array())
        .map(|list| {
            list.iter()
                .map(|card| {
                    let title = card.get("title").and_then(|v| v.as_str()).unwrap_or_default().to_string();
                    let lines = card.get("lines").and_then(|l| l.as_array()).map(|lines| {
                        lines.iter().filter_map(|line| Some((line.get(0)?.as_str()?.to_string(), line.get(1)?.as_str()?.to_string()))).collect()
                    });
                    (title, lines.unwrap_or_default())
                })
                .collect()
        })
        .unwrap_or_default();
    let body = vec![head(ui, "Stream info"), song_header(covers, song), text(from, font(12.5, MUTED)).px(4.0), nerds_divider(), card_stack(cards)];
    (body, 540.0)
}

fn nerds_divider<'a>() -> El<'a> {
    row()
        .w_full()
        .gap(10.0)
        .py(4.0)
        .align_center()
        .child(div().grow(1.0).h(1.0).bg(LINE))
        .child(text("STATS FOR NERDS", bold(9.5, MUTED).tracking(0.28)))
        .child(div().grow(1.0).h(1.0).bg(LINE))
}

// the cards one under the other with a short joint between them, each a title and its label and value lines
fn card_stack<'a>(cards: Vec<(String, Vec<(String, String)>)>) -> El<'a> {
    let mut stack = col().w_full();
    for (idx, (title, lines)) in cards.into_iter().enumerate() {
        if idx > 0 {
            stack = stack.child(row().w_full().justify_center().child(div().size(3.0, 12.0).bg(surface())));
        }
        let mut card = col()
            .w_full()
            .pad(12.0, 14.0, 12.0, 14.0)
            .gap(3.0)
            .radius(16.0)
            .bg(surface())
            .child(text(title, bold(15.5, text_color())).margin(0.0, 0.0, 4.0, 0.0));
        for (label, val) in lines {
            card = card.child(
                row()
                    .w_full()
                    .gap(8.0)
                    .py(1.5)
                    .align_start()
                    .child(text(label, font(12.0, MUTED)).w_pct(0.40).no_shrink())
                    .child(text(val, font(12.0, text_color()).line_height(1.3)).grow(1.0).min_w(0.0)),
            );
        }
        stack = stack.child(card);
    }
    stack
}

// the stream info for the song playing here as plain cards, so a steering phone shows the same thing this computer's sheet does
pub(super) fn stream_wire(shell: &Shell) -> Option<serde_json::Value> {
    let song = shell.current.as_ref()?;
    let meta = shell.stream_meta.as_ref()?;
    let stats = shell.player.stats();
    let transport_fx = crate::shell::settings_prefs::transport_fade_enabled(&shell.settings)
        .then(|| crate::shell::settings_prefs::transport_effect(&shell.settings))
        .filter(|e| *e != crate::audio::transport_fx::TransportEffect::Off);
    let cards: Vec<serde_json::Value> = build_stat_cards(
        song,
        Some(meta),
        stats.as_ref(),
        shell.settings.normalize_volume,
        crate::shell::settings_prefs::replay_gain_mode(&shell.settings),
        transport_fx,
    )
        .into_iter()
        .map(|(title, lines)| json!({ "title": title, "lines": lines.into_iter().map(|(label, value)| json!([label, value])).collect::<Vec<_>>() }))
        .collect();
    Some(json!({ "songId": song.id, "provider": meta.provider, "from": meta.device, "cards": cards }))
}

fn build_stat_cards(
    song: &SongItem,
    meta: Option<&StreamMeta>,
    stats: Option<&AudioStats>,
    normalize: bool,
    rg_mode: natki_core::replaygain::ReplayGainMode,
    transport_fx: Option<crate::audio::transport_fx::TransportEffect>,
) -> Vec<(String, Vec<(&'static str, String)>)> {
    let mut out = Vec::new();
    let codec = meta
        .map(|m| m.codec.clone())
        .filter(|c| !c.is_empty())
        .or_else(|| stats.and_then(|s| s.decoded.codec.clone()))
        .unwrap_or_else(|| "Format".into());
    let fmt_title = format_title(&codec);

    let mut fmt_lines = Vec::new();
    if let Some(bits) = stats.and_then(|s| s.decoded.bit_depth) {
        fmt_lines.push(("Bit depth", format!("{bits}-bit")));
    }
    if let Some(sr) = stats.and_then(|s| s.decoded.sample_rate).or_else(|| meta.and_then(|m| m.sample_rate).and_then(|r| u32::try_from(r).ok())) {
        fmt_lines.push(("Sample rate", khz(sr)));
    }
    if let Some(br) = meta.and_then(|m| m.bitrate).filter(|&b| b > 0) {
        fmt_lines.push(("Bitrate", format!("{} kbps", (br + 500) / 1000)));
    }
    if let Some(ch) = stats.and_then(|s| s.decoded.channels) {
        fmt_lines.push(("Channels", channel_name(ch)));
    }
    if let Some(c) = meta.and_then(|m| m.mime.as_deref()).and_then(container_name) {
        fmt_lines.push(("Container", c.to_string()));
    }
    fmt_lines.push(("Media ID", meta.map(|m| m.media_id.clone()).unwrap_or_else(|| song.id.clone())));
    if let Some(st) = stats {
        fmt_lines.push(("Volume", format!("{}%", (st.volume * 100.0).round() as i32)));
    }
    if let Some(db) = meta.and_then(|m| m.loudness_db) {
        fmt_lines.push(("Loudness", format!("{db:+.1} dB")));
    }
    if let Some((db, used_mode)) = meta.and_then(|m| m.replay_gain).and_then(|rg| rg.selected_gain_db(rg_mode)) {
        let label = match used_mode {
            natki_core::replaygain::ReplayGainMode::Track => "Track",
            natki_core::replaygain::ReplayGainMode::Album => "Album",
        };
        fmt_lines.push(("ReplayGain", format!("{db:+.1} dB ({label})")));
    }
    if let Some(bytes) = meta.and_then(|m| m.file_size).filter(|&b| b > 0) {
        fmt_lines.push(("File size", format_bytes(bytes)));
    }
    out.push((fmt_title, fmt_lines));

    if let Some(st) = stats {
        let mut dec = vec![("Decoder", "Symphonia".to_string()), ("Runs on", "CPU · Rust".to_string())];
        if let Some(c) = &st.decoded.codec {
            dec.push(("Codec", c.clone()));
        }
        dec.push(("Output", "32-bit float PCM".into()));
        if let Some(r) = st.decoded.sample_rate {
            dec.push(("Decoded rate", khz(r)));
        }
        if let Some(ch) = st.decoded.channels {
            dec.push(("Channels", channel_name(ch)));
        }
        out.push(("Decoder".into(), dec));

        let mut rs = Vec::new();
        if let (Some(from), Some(to)) = (st.decoded.resampled_from, st.decoded.resampled_to) {
            rs.push(("Type", "Rubato FFT".into()));
            rs.push(("Rate", format!("{} -> {}", khz(from), khz(to))));
            rs.push(("Cutoff", format!("~{}", khz(from.min(to) / 2))));
        } else {
            let rate = st.decoded.sample_rate.unwrap_or(st.output_rate);
            rs.push(("Type", "None".into()));
            rs.push(("Rate", format!("{} (in & out)", khz(rate))));
            rs.push(("Quality", "Untouched".into()));
        }
        out.push(("Resampler".into(), rs));

        let mut chain = Vec::new();
        if let Some(bands) = st.eq_bands {
            chain.push(format!("Equalizer ({bands} bands)"));
        }
        if st.spatial.crossfeed_enabled {
            chain.push("Crossfeed".into());
        }
        if st.spatial.mono {
            chain.push("Mono".into());
        } else if (st.spatial.width - 1.0).abs() > 0.02 {
            chain.push(format!("Stereo width {}%", (st.spatial.width * 100.0).round() as i32));
        }
        if st.spatial.mono_bass_hz >= 40.0 {
            chain.push(format!("Mono bass {} Hz", st.spatial.mono_bass_hz.round() as i32));
        }
        if st.reverb_enabled {
            chain.push("Reverb".into());
        }
        if st.eight_d_enabled {
            chain.push("8D Audio".into());
        }
        if let Some(eff) = st.transport_effect.or(transport_fx) {
            chain.push(format!("Transport {}", eff.label()));
        }
        if (st.speed - 1.0).abs() >= 0.01 {
            chain.push(format!("Speed {:.2}x", st.speed));
        }
        if st.pitch_semitones.abs() >= 0.05 {
            chain.push(format!("Pitch {:+.1} st", st.pitch_semitones));
        }
        if st.loudness_compressor {
            chain.push("Loudness compressor".into());
        }
        if st.peak_limiter {
            chain.push("Peak limiter".into());
        }
        if st.skip_silence {
            chain.push("Skip silence".into());
        }
        if st.crossfade_secs > 0.05 {
            chain.push(format!("Crossfade ({:.0}s)", st.crossfade_secs));
        }
        let dsp = vec![
            ("PCM format", "32-bit float".into()),
            ("Sample rate", khz(st.output_rate)),
            ("Effects", if chain.is_empty() { "None".into() } else { chain.join(", ") }),
            ("Normalization", if normalize { "On".into() } else { "Off".into() }),
        ];
        out.push(("DSP".into(), dsp));

        let mut out_lines = Vec::new();
        if let Some(dev) = &st.output_device {
            out_lines.push(("Device", dev.clone()));
        }
        out_lines.push(("Stream", format!("32-bit float · {} · {}", khz(st.output_rate), channel_name(st.output_channels))));
        out_lines.push(("Buffer", "~500 ms".into()));
        out.push(("Output".into(), out_lines));
    }
    out
}

fn format_title(codec: &str) -> String {
    let upper = codec.to_uppercase();
    match upper.as_str() {
        "FLAC" => ".Flac".into(),
        "OPUS" => ".Opus".into(),
        "VORBIS" => ".Vorbis".into(),
        "ALAC" => ".Alac".into(),
        other if other == "FORMAT" => "Format".into(),
        other => format!(".{other}"),
    }
}

fn khz(rate: u32) -> String {
    if rate % 1000 == 0 {
        format!("{} kHz", rate / 1000)
    } else if rate % 100 == 0 {
        format!("{:.1} kHz", rate as f64 / 1000.0)
    } else {
        format!("{:.2} kHz", rate as f64 / 1000.0)
    }
}

fn channel_name(ch: usize) -> String {
    match ch {
        1 => "Mono".into(),
        2 => "Stereo".into(),
        6 => "5.1 Surround".into(),
        8 => "7.1 Surround".into(),
        n => format!("{n} channels"),
    }
}

fn container_name(mime: &str) -> Option<&'static str> {
    let base = mime.split(';').next().unwrap_or(mime).trim().to_lowercase();
    match base.as_str() {
        "audio/mp4" | "video/mp4" => Some("MP4"),
        "audio/webm" | "video/webm" => Some("WebM"),
        "audio/flac" => Some("FLAC"),
        "audio/ogg" => Some("Ogg"),
        "audio/mpeg" => Some("MP3"),
        "audio/wav" | "audio/x-wav" => Some("WAV"),
        _ => None,
    }
}
