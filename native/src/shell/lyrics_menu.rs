// the lyrics source picker in the song menu's style, with per-song timing offset, automatic up top, and every source's sync quality

use super::settings_prefs::blur_enabled;
use super::sheet::{panel, place, scrim};
use super::{LyricsState, Shell};
use crate::backend::{LyricsPick, LyricsSource};
use crate::audio::vocal_sync::AutoSyncResult;
use crate::gfx::{Color, Scene, TextSystem};
use crate::theme::{accent, accent_ink, bold, font, surface, surface_hover, text_color, text_secondary, text_tertiary};
use crate::ui::{col, div, icon, id, id_at, row, text, El, Id, Ui};
use crate::widgets::{bounce, hover, text_field, TextFieldOpts};
use natki_core::lyrics::models::LyricsProvider;
use natki_core::youtube::models::SongItem;

#[derive(Clone, Debug)]
pub(crate) enum AutoSyncState {
    Running,
    Done(AutoSyncResult),
    Error,
}

// where the playing song's lyrics come from, and the menu that picks it
pub(crate) struct LyricsMenu {
    // the source picked for this song, none is automatic
    pub(crate) source: Option<LyricsSource>,
    // the song last scanned, with the sources and modules that have lyrics for it
    pub(super) found: Option<(String, Vec<(LyricsProvider, i32)>, Vec<(String, i32)>)>,
    pub(super) scanning: bool,
    // the button it opened from, kept a little longer while the menu fades out
    pub(super) button: Option<Id>,
    shown_from: Id,
    url_open: bool,
    url_input: String,
    pub(super) url_busy: bool,
    pub(super) auto_sync: Option<(String, AutoSyncState)>,
    // a song's timing before auto-sync moved it
    pub(super) undo_offset: Option<(String, i32)>,
}

impl Default for LyricsMenu {
    fn default() -> Self {
        Self {
            source: None,
            found: None,
            scanning: false,
            button: None,
            shown_from: id("fp-lyrics-src"),
            url_open: false,
            url_input: String::new(),
            url_busy: false,
            auto_sync: None,
            undo_offset: None,
        }
    }
}

impl LyricsMenu {
    pub(super) fn is_open(&self) -> bool {
        self.button.is_some()
    }

    pub(super) fn close(&mut self) {
        self.button = None;
        self.url_open = false;
    }

    // forgets a sync that came to nothing, unless another song's has started since
    pub(super) fn end_auto_sync(&mut self, song_id: &str) {
        self.auto_sync.take_if(|(id, _)| id == song_id);
    }
}

const WIDTH: f32 = 308.0;
const ROW_H: f32 = 42.0;
const OFFSET_H: f32 = 82.0;
const URL_BOX_H: f32 = 48.0;

// opens beside the button it came from and asks every source what it has for this song, once per song
pub(super) fn open(shell: &mut Shell, anchor: Id) {
    let Some(song) = shell.current.clone() else {
        shell.toast("Play a song to pick where its lyrics come from.".into());
        return;
    };
    shell.lyrics_menu.button = Some(anchor);
    if !shell.modules.asked {
        shell.modules.asked = true;
        shell.backend.modules();
    }
    if shell.lyrics_menu.found.as_ref().is_none_or(|(id, _, _)| *id != song.id) {
        shell.lyrics_menu.found = Some((song.id.clone(), Vec::new(), Vec::new()));
        shell.lyrics_menu.scanning = true;
        shell.backend.lyrics_scan(song);
    }
}

fn import_url(shell: &mut Shell, song: SongItem) {
    let url = std::mem::take(&mut shell.lyrics_menu.url_input).trim().to_string();
    if url.is_empty() {
        shell.toast("Enter a lyrics URL first.".into());
        return;
    }
    shell.lyrics_menu.url_busy = true;
    shell.lyrics_menu.close();
    shell.backend.import_lyrics_url(song, url);
}

pub(super) fn clicks(shell: &mut Shell, ui: &Ui) {
    for me in ["fp-lyrics-src", "pane-lyrics-src"] {
        if ui.clicked(id(me)) {
            if shell.lyrics_menu.is_open() {
                shell.lyrics_menu.button = None;
            } else {
                open(shell, id(me));
            }
        }
    }
    if !shell.lyrics_menu.is_open() {
        return;
    }
    if ui.clicked(id("lm-scrim")) {
        shell.lyrics_menu.close();
        return;
    }
    let Some(song) = shell.current.clone() else { return };
    if ui.clicked(id("lm-off-m500")) {
        shell.adjust_lyrics_offset(Some(-500));
        return;
    }
    if ui.clicked(id("lm-off-m100")) {
        shell.adjust_lyrics_offset(Some(-100));
        return;
    }
    if ui.clicked(id("lm-off-reset")) {
        shell.adjust_lyrics_offset(None);
        return;
    }
    if ui.clicked(id("lm-off-p100")) {
        shell.adjust_lyrics_offset(Some(100));
        return;
    }
    if ui.clicked(id("lm-off-p500")) {
        shell.adjust_lyrics_offset(Some(500));
        return;
    }
    if ui.clicked(id("lm-off-undo")) {
        if let Some((_, prev_off)) = shell.lyrics_menu.undo_offset.take_if(|(sid, _)| sid == &song.id) {
            shell.notes.set_lyrics_offset(&song.id, prev_off);
            shell.backend.set_lyrics_offset(song.id, prev_off);
        }
        return;
    }
    if ui.clicked(id("lm-autosync")) {
        if let (Some(src), LyricsState::Found(l)) = (shell.player.current_source(), &shell.lyrics) {
            if l.is_synced {
                shell.lyrics_menu.auto_sync = Some((song.id.clone(), AutoSyncState::Running));
                shell.backend.auto_sync_lyrics(song.id.clone(), src, l.lines.clone(), true);
            } else {
                shell.toast("Auto-sync requires timed lyrics.".into());
            }
        } else {
            shell.toast("Play a song with timed lyrics to auto-sync.".into());
        }
        return;
    }
    if ui.clicked(id("lm-auto")) {
        shell.lyrics_menu.button = None;
        shell.lyrics = LyricsState::Finding;
        shell.lyrics_menu.source = None;
        shell.backend.lyrics(song, LyricsPick::Auto);
        return;
    }
    if ui.clicked(id("lm-import")) {
        shell.lyrics_menu.close();
        shell.backend.import_lyrics(song);
        return;
    }
    if ui.clicked(id("lm-import-paste")) {
        match crate::system::paste_text() {
            Some(raw) if !raw.trim().is_empty() => {
                shell.lyrics_menu.close();
                shell.backend.import_lyrics_text(song, raw);
            }
            _ => {
                shell.toast("Clipboard is empty. Copy lyrics text first.".into());
            }
        }
        return;
    }
    if ui.clicked(id("lm-import-url")) {
        shell.lyrics_menu.url_open = !shell.lyrics_menu.url_open;
        return;
    }
    if shell.lyrics_menu.url_open && ui.clicked(id("lm-url-go")) {
        import_url(shell, song);
        return;
    }
    if ui.clicked(id("lm-remove-import")) {
        shell.lyrics_menu.close();
        shell.lyrics = LyricsState::Finding;
        shell.lyrics_menu.source = None;
        shell.backend.remove_imported_lyrics(song);
        return;
    }
    if ui.clicked(id("lm-order")) {
        shell.lyrics_menu.close();
        shell.open_settings(Some("advanced"), None);
        return;
    }
    let lyric_mods: Vec<String> = shell
        .modules
        .list
        .iter()
        .filter(|m| m.enabled && m.has_lyrics())
        .map(|m| m.id.clone())
        .collect();
    if let Some(mid) = lyric_mods.iter().enumerate().find(|(i, _)| ui.clicked(id_at("lm-mod", *i))).map(|(_, id)| id.clone()) {
        shell.lyrics_menu.button = None;
        shell.lyrics = LyricsState::Finding;
        shell.lyrics_menu.source = Some(LyricsSource::Module(mid.clone()));
        shell.backend.lyrics(song, LyricsPick::Module(mid));
        return;
    }
    let order = shell.settings.ordered_enabled_providers();
    if let Some(p) = order.iter().enumerate().find(|(i, _)| ui.clicked(id_at("lm-src", *i))).map(|(_, p)| *p) {
        shell.lyrics_menu.button = None;
        shell.lyrics = LyricsState::Finding;
        shell.lyrics_menu.source = Some(LyricsSource::Provider(p));
        shell.backend.lyrics(song, LyricsPick::Provider(p));
    }
}

fn format_offset(ms: i32) -> String {
    if ms == 0 {
        "0.0s".into()
    } else {
        format!("{:+.1}s", ms as f32 / 1000.0)
    }
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32) {
    let open = ui.flag(id("lyrics-menu"), shell.lyrics_menu.is_open(), if shell.lyrics_menu.is_open() { 0.32 } else { 0.22 });
    if open < 0.001 {
        return;
    }
    if let Some(a) = shell.lyrics_menu.button {
        shell.lyrics_menu.shown_from = a;
    }
    scrim(ui, scene, text_system, id("lm-scrim"), open, w, h);

    let order = shell.settings.ordered_enabled_providers();
    let lyric_mods: Vec<(String, String)> = shell
        .modules
        .list
        .iter()
        .filter(|m| m.enabled && m.has_lyrics())
        .map(|m| (m.id.clone(), m.name.clone()))
        .collect();
    let (found, module_found): (Vec<(LyricsProvider, i32)>, Vec<(String, i32)>) = shell
        .lyrics_menu.found
        .as_ref()
        .filter(|(sid, _, _)| shell.current.as_ref().is_some_and(|c| c.id == *sid))
        .map(|(_, f, mf)| (f.clone(), mf.clone()))
        .unwrap_or_default();
    let scanning = shell.lyrics_menu.scanning;
    let current_name = match &shell.lyrics {
        LyricsState::Found(l) => l.provider_name.clone(),
        LyricsState::Finding => "Looking...".into(),
        _ => "None found".into(),
    };
    let song_offset = shell.song_lyrics_offset_ms();
    let total_offset = shell.lyrics_offset_ms();

    let imported = matches!(&shell.lyrics, LyricsState::Found(l) if l.is_imported());
    let extra_rows = 4.0 + if imported { 1.0 } else { 0.0 };
    let url_extra = if shell.lyrics_menu.url_open { URL_BOX_H } else { 0.0 };
    let list_h = ((lyric_mods.len() + order.len()) as f32 * ROW_H).min((h * 0.40).max(140.0));
    let ph = 12.0 * 2.0 + 52.0 + 8.0 + OFFSET_H + 8.0 + 58.0 + 8.0 + list_h + 8.0 + extra_rows * ROW_H + url_extra;
    let (rect, rise) = place(ui, shell.lyrics_menu.shown_from, None, w, h, WIDTH, ph);

    let header = row()
        .h(52.0)
        .px(6.0)
        .gap(12.0)
        .align_center()
        .child(row().size(36.0, 36.0).radius(18.0).center().bg(accent()).child(icon("lyrics", 16.0, accent_ink())))
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(text("Lyrics", bold(15.0, text_color()))).child(text(current_name, font(12.5, text_secondary()).lines(1))));

    let step_btn = |ui: &mut Ui, btn_id: Id, label: &'static str, active: bool| -> El<'static> {
        let lit = hover(ui, btn_id);
        let act_t = ui.active_t(btn_id, active);
        let press = bounce(ui, btn_id, 1.03, 0.94);
        row()
            .id(btn_id)
            .grow(1.0)
            .h(32.0)
            .radius(999.0)
            .center()
            .bg(surface_hover().with_alpha(0.55 + 0.45 * lit).lerp(accent(), act_t))
            .scale(press)
            .child(text(label, bold(11.5, text_color().lerp(accent_ink(), act_t))))
    };

    let reset_id = id("lm-off-reset");
    let reset_lit = hover(ui, reset_id);
    let reset_t = ui.active_t(reset_id, song_offset != 0);
    let reset_press = bounce(ui, reset_id, 1.03, 0.94);
    let value_label = if shell.settings.lyrics_offset_ms != 0 && song_offset != 0 {
        format!("{} ({})", format_offset(song_offset), format_offset(total_offset))
    } else {
        format_offset(song_offset)
    };
    let sync_state = shell
        .lyrics_menu.auto_sync
        .as_ref()
        .filter(|(sid, _)| shell.current.as_ref().is_some_and(|c| &c.id == sid))
        .map(|(_, st)| st);
    let sync_busy = matches!(sync_state, Some(AutoSyncState::Running));
    let sync_label = match sync_state {
        Some(AutoSyncState::Running) => crate::i18n::tr_str("Listening...").to_string(),
        Some(AutoSyncState::Done(r)) => format!("{}%", (r.confidence * 100.0).round() as i32),
        Some(AutoSyncState::Error) => crate::i18n::tr_str("Retry sync").to_string(),
        None => crate::i18n::tr_str("Auto-sync").to_string(),
    };
    let sync_btn_id = id("lm-autosync");
    let sync_lit = hover(ui, sync_btn_id);
    let can_undo = shell.lyrics_menu.undo_offset.as_ref().is_some_and(|(sid, _)| shell.current.as_ref().is_some_and(|c| &c.id == sid));
    let undo_btn_id = id("lm-off-undo");
    let undo_lit = hover(ui, undo_btn_id);
    let offset_card = col()
        .h(OFFSET_H)
        .px(12.0)
        .py(10.0)
        .gap(8.0)
        .radius(16.0)
        .bg(surface())
        .child(
            row()
                .w_full()
                .align_center()
                .justify_between()
                .gap(6.0)
                .child(text("Timing offset", bold(13.0, text_color())).grow(1.0).min_w(0.0))
                .child_if(can_undo, || {
                    row()
                        .id(undo_btn_id)
                        .px(8.0)
                        .py(3.0)
                        .radius(999.0)
                        .no_shrink()
                        .bg(surface_hover().with_alpha(0.55 + 0.45 * undo_lit))
                        .scale(bounce(ui, undo_btn_id, 1.03, 0.94))
                        .child(text("Undo", bold(11.0, text_secondary().lerp(text_color(), undo_lit))))
                })
                .child(
                    row()
                        .id(sync_btn_id)
                        .px(9.0)
                        .py(3.0)
                        .radius(999.0)
                        .no_shrink()
                        .bg(surface_hover().with_alpha(0.65 + 0.35 * sync_lit))
                        .opacity(if sync_busy { 0.65 } else { 1.0 })
                        .scale(bounce(ui, sync_btn_id, 1.03, 0.94))
                        .child(text(sync_label, bold(11.0, accent()))),
                )
                .child(
                    row()
                        .id(reset_id)
                        .px(9.0)
                        .py(3.0)
                        .radius(999.0)
                        .no_shrink()
                        .bg(surface_hover().with_alpha(0.55 + 0.45 * reset_lit).lerp(accent(), reset_t))
                        .scale(reset_press)
                        .child(text(value_label, bold(11.5, text_secondary().lerp(accent_ink(), reset_t)))),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(6.0)
                .child(step_btn(ui, id("lm-off-m500"), "-0.5s", false))
                .child(step_btn(ui, id("lm-off-m100"), "-0.1s", false))
                .child(step_btn(ui, id("lm-off-p100"), "+0.1s", false))
                .child(step_btn(ui, id("lm-off-p500"), "+0.5s", false)),
        );

    let auto_me = id("lm-auto");
    let auto_lit = hover(ui, auto_me);
    let auto_press = bounce(ui, auto_me, 1.0, 0.96);
    let auto_on = shell.lyrics_menu.source.is_none();
    let auto_t = ui.active_t(auto_me, auto_on);
    let auto_fg = text_color().lerp(accent_ink(), auto_t);
    let auto = row()
        .id(auto_me)
        .h(58.0)
        .px(14.0)
        .gap(12.0)
        .radius(16.0)
        .align_center()
        .bg(surface().lerp(surface_hover(), auto_lit).lerp(accent(), auto_t))
        .scale(auto_press)
        .child(icon("lyrics", 17.0, auto_fg))
        .child(text("Automatic", bold(14.0, auto_fg)).grow(1.0))
        .child_if(auto_on, || icon("check", 15.0, auto_fg));

    let picked = shell.lyrics_menu.source.clone();
    let mut list = col().scroll_y(id("lm-list")).h(list_h).radius(16.0).bg(surface()).clip();
    for (i, (mid, mname)) in lyric_mods.iter().enumerate() {
        let me = id_at("lm-mod", i);
        let lit = hover(ui, me);
        let sync = module_found.iter().find(|(id, _)| id == mid).map(|(_, s)| *s);
        let (badge, strong) = match sync {
            Some(3) => ("Word", true),
            Some(2) => ("Line", true),
            Some(_) => ("Plain", false),
            None if scanning => ("...", false),
            None => ("None", false),
        };
        let on = matches!(&picked, Some(LyricsSource::Module(id)) if id == mid);
        list = list.child(
            row()
                .id(me)
                .h(ROW_H)
                .px(14.0)
                .gap(8.0)
                .align_center()
                .bg(surface_hover().with_alpha(lit))
                .child(text(mname.clone(), font(13.5, if sync.is_some() || scanning { text_color() } else { text_tertiary() }).lines(1)).grow(1.0).min_w(0.0))
                .child(row().px(6.0).py(2.0).radius(999.0).no_shrink().bg(Color::WHITE.with_alpha(0.06)).child(text("Module", font(10.0, text_tertiary()).lines(1))))
                .child(row().px(8.0).py(3.0).radius(999.0).no_shrink().bg(Color::WHITE.with_alpha(if strong { 0.16 } else { 0.06 })).child(text(badge, bold(11.0, if strong { text_color() } else { text_secondary() }).lines(1))))
                .child(div().size(16.0, 16.0).no_shrink().center().child_if(on, || icon("check", 14.0, text_color()))),
        );
    }
    for (i, p) in order.iter().enumerate() {
        let me = id_at("lm-src", i);
        let lit = hover(ui, me);
        let sync = found.iter().find(|(fp, _)| fp == p).map(|(_, s)| *s);
        let (badge, strong) = match sync {
            Some(3) => ("Word", true),
            Some(2) => ("Line", true),
            Some(_) => ("Plain", false),
            None if scanning => ("...", false),
            None => ("None", false),
        };
        let on = matches!(&picked, Some(LyricsSource::Provider(sp)) if sp == p);
        list = list.child(
            row()
                .id(me)
                .h(ROW_H)
                .px(14.0)
                .gap(10.0)
                .align_center()
                .bg(surface_hover().with_alpha(lit))
                .child(text(p.display_name(), font(13.5, if sync.is_some() || scanning { text_color() } else { text_tertiary() }).lines(1)).grow(1.0).min_w(0.0))
                .child(row().px(8.0).py(3.0).radius(999.0).no_shrink().bg(Color::WHITE.with_alpha(if strong { 0.16 } else { 0.06 })).child(text(badge, bold(11.0, if strong { text_color() } else { text_secondary() }).lines(1))))
                .child(div().size(16.0, 16.0).no_shrink().center().child_if(on, || icon("check", 14.0, text_color()))),
        );
    }

    let import_me = id("lm-import");
    let import_lit = hover(ui, import_me);
    let paste_me = id("lm-import-paste");
    let paste_lit = hover(ui, paste_me);
    let import_url_me = id("lm-import-url");
    let import_url_lit = hover(ui, import_url_me);
    let url_row = shell.lyrics_menu.url_open.then(|| {
        let (field, _, submitted) = text_field(
            ui,
            id("lm-url-input"),
            &mut shell.lyrics_menu.url_input,
            TextFieldOpts {
                placeholder: "Paste .lrc or .txt URL",
                height: 32.0,
                radius: 10.0,
                font_size: 12.5,
                max_len: 1024,
                ..Default::default()
            },
        );
        if submitted {
            if let Some(song) = shell.current.clone() {
                import_url(shell, song);
            }
        }
        let go_id = id("lm-url-go");
        let go_lit = hover(ui, go_id);
        let go_press = bounce(ui, go_id, 1.03, 0.94);
        row()
            .h(URL_BOX_H)
            .px(12.0)
            .gap(8.0)
            .align_center()
            .child(div().grow(1.0).min_w(0.0).child(field))
            .child(
                row()
                    .id(go_id)
                    .h(32.0)
                    .px(12.0)
                    .radius(10.0)
                    .center()
                    .no_shrink()
                    .bg(accent().with_alpha(0.90 + 0.10 * go_lit))
                    .scale(go_press)
                    .child(text(if shell.lyrics_menu.url_busy { "Loading..." } else { "Import" }, bold(12.0, accent_ink()))),
            )
    });
    let remove_me = id("lm-remove-import");
    let remove_lit = hover(ui, remove_me);
    let order_me = id("lm-order");
    let order_lit = hover(ui, order_me);
    let footer = col()
        .radius(16.0)
        .bg(surface())
        .clip()
        .child(
            row()
                .id(import_me)
                .h(ROW_H)
                .px(14.0)
                .gap(12.0)
                .align_center()
                .bg(surface_hover().with_alpha(import_lit))
                .child(icon("plus", 15.0, text_color().with_alpha(0.85)))
                .child(text("Import .lrc / .txt", font(13.5, text_color())).grow(1.0)),
        )
        .child(
            row()
                .id(paste_me)
                .h(ROW_H)
                .px(14.0)
                .gap(12.0)
                .align_center()
                .bg(surface_hover().with_alpha(paste_lit))
                .child(icon("lyrics", 15.0, text_color().with_alpha(0.85)))
                .child(text("Paste lyrics", font(13.5, text_color())).grow(1.0)),
        )
        .child(
            row()
                .id(import_url_me)
                .h(ROW_H)
                .px(14.0)
                .gap(12.0)
                .align_center()
                .bg(surface_hover().with_alpha(import_url_lit))
                .child(icon("link", 15.0, text_color().with_alpha(0.85)))
                .child(text("Import from URL", font(13.5, text_color())).grow(1.0)),
        )
        .child_opt(url_row)
        .child_if(imported, || {
            row()
                .id(remove_me)
                .h(ROW_H)
                .px(14.0)
                .gap(12.0)
                .align_center()
                .bg(surface_hover().with_alpha(remove_lit))
                .child(icon("close", 14.0, text_secondary()))
                .child(text("Remove imported lyrics", font(13.5, text_secondary())).grow(1.0))
        })
        .child(
            row()
                .id(order_me)
                .h(ROW_H)
                .px(14.0)
                .gap(12.0)
                .align_center()
                .bg(surface_hover().with_alpha(order_lit))
                .child(icon("list", 15.0, text_color().with_alpha(0.85)))
                .child(text("Source order", font(13.5, text_color())).grow(1.0))
                .child(icon("chevron", 13.0, text_secondary())),
        );

    let panel = panel(id("lm-panel"), open, rise, WIDTH, ph, 12.0, blur_enabled(&shell.settings))
        .child(header)
        .child(offset_card)
        .child(auto)
        .child(list)
        .child(footer);
    ui.render(scene, text_system, panel, rect);
}

// the small source chip shown over the lyrics, with the source's name
pub(super) fn chip<'a>(ui: &mut Ui, me: Id, label: String) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.03, 0.95);
    row()
        .id(me)
        .gap(6.0)
        .px(10.0)
        .py(5.0)
        .radius(999.0)
        .align_center()
        .bg(Color::WHITE.with_alpha(0.08 + 0.08 * lit))
        .scale(press)
        .child(text(label, bold(12.0, Color::WHITE.with_alpha(0.8 + 0.2 * lit)).lines(1)).max_w(140.0))
        .child(icon("chevron", 10.0, Color::WHITE.with_alpha(0.6)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_sync_only_ends_its_own() {
        let mut menu = LyricsMenu { auto_sync: Some(("new".into(), AutoSyncState::Running)), ..LyricsMenu::default() };
        menu.end_auto_sync("old");
        assert!(menu.auto_sync.is_some());
        menu.end_auto_sync("new");
        assert!(menu.auto_sync.is_none());
    }
}
