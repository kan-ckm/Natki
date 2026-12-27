// Export / Import Backup Preview & Options modal (5 selectable sections, Merge vs Replace, device safeguard, auto-snapshot notice)

use super::settings_prefs::animations_enabled;
use super::Shell;
use crate::backend::format_bytes;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{
    accent, accent_ink, bold, border_glass, border_subtle, font, panel, pill_active, surface, surface_hover, text_color, text_secondary,
    text_tertiary,
};
use crate::ui::{col, div, droplet, icon, id, row, text, text_raw, DropletStyle, El, Id, Ui};
use crate::widgets::{bounce, hover, toggle_switch};
use natki_core::backup::{AutoBackupEntry, BackupMode, BackupPreview, BackupScope, BackupSummary};

#[derive(Clone)]
pub(crate) enum BackupFlow {
    Export {
        summary: BackupSummary,
        scope: BackupScope,
        busy: bool,
    },
    Import {
        preview: BackupPreview,
        scope: BackupScope,
        mode: BackupMode,
        busy: bool,
    },
}

#[derive(Default)]
pub(crate) struct BackupSheetUi {
    pub flow: Option<BackupFlow>,
    last_flow: Option<BackupFlow>,
    pub auto_backups: Vec<AutoBackupEntry>,
}

impl BackupSheetUi {
    pub fn is_open(&self) -> bool {
        self.flow.is_some()
    }

    pub fn is_busy(&self) -> bool {
        matches!(self.flow, Some(BackupFlow::Export { busy: true, .. } | BackupFlow::Import { busy: true, .. }))
    }

    pub fn close(&mut self) {
        if !self.is_busy() {
            self.flow = None;
        }
    }

    pub fn open_export(&mut self, summary: BackupSummary) {
        let scope = BackupScope {
            modules: summary.modules > 0,
            ..BackupScope::all()
        };
        let flow = BackupFlow::Export { summary, scope, busy: false };
        self.last_flow = Some(flow.clone());
        self.flow = Some(flow);
    }

    pub fn open_import(&mut self, preview: BackupPreview) {
        let scope = preview.available;
        let flow = BackupFlow::Import {
            preview,
            scope,
            mode: BackupMode::Merge,
            busy: false,
        };
        self.last_flow = Some(flow.clone());
        self.flow = Some(flow);
    }

    pub fn set_busy(&mut self, busy: bool) {
        if let Some(ref mut f) = self.flow {
            match f {
                BackupFlow::Export { busy: b, .. } | BackupFlow::Import { busy: b, .. } => *b = busy,
            }
            self.last_flow = Some(f.clone());
        }
    }
}

pub(crate) fn format_timestamp_ms(ms: i64) -> String {
    natki_core::backup::format_local_time(ms)
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32) {
    handle_clicks(shell, ui);

    let anim = animations_enabled(&shell.settings);
    let dur = if !anim {
        0.0
    } else if shell.backup_ui.flow.is_some() {
        0.34
    } else {
        0.24
    };
    let open = ui.flag(id("backup-modal"), shell.backup_ui.flow.is_some(), dur);
    if open <= 0.001 {
        if shell.backup_ui.flow.is_none() {
            shell.backup_ui.last_flow = None;
        }
        return;
    }

    let Some(flow) = shell.backup_ui.flow.clone().or_else(|| shell.backup_ui.last_flow.clone()) else {
        return;
    };

    let full = Rect::new(0.0, 0.0, w, h);
    scene.fill(full, 0.0, Color::BLACK.with_alpha(0.52 * open));
    ui.render(scene, text_system, div().id(id("bk-scrim")).w_full().h_full(), full);

    let card_w = (w - 36.0).min(560.0).max(320.0);
    let card_h = (h - 48.0).min(650.0).max(360.0);
    let card_rect = Rect::new((w - card_w) * 0.5, (h - card_h) * 0.5, card_w, card_h);

    let card = build_card(ui, &flow, open)
        .opacity(open)
        .scale(0.95 + 0.05 * open)
        .offset(0.0, 14.0 * (1.0 - open));

    ui.render(scene, text_system, card, card_rect);
}

fn handle_clicks(shell: &mut Shell, ui: &Ui) {
    let Some(flow) = shell.backup_ui.flow.as_mut() else {
        return;
    };
    let busy = matches!(flow, BackupFlow::Export { busy: true, .. } | BackupFlow::Import { busy: true, .. });
    if busy {
        return;
    }
    if ui.clicked(id("bk-scrim")) || ui.clicked(id("bk-close")) || ui.clicked(id("bk-cancel")) {
        shell.backup_ui.flow = None;
        return;
    }

    let mut action_export: Option<BackupScope> = None;
    let mut action_import: Option<(String, BackupScope, BackupMode)> = None;

    match flow {
        BackupFlow::Export { summary, scope, busy } => {
            if ui.clicked(id("bk-sel-all")) {
                *scope = BackupScope {
                    modules: summary.modules > 0,
                    ..BackupScope::all()
                };
            }
            if ui.clicked(id("bk-sel-none")) {
                *scope = BackupScope::none();
            }
            if ui.clicked(id("bk-sec-lib")) {
                scope.library = !scope.library;
            }
            if ui.clicked(id("bk-sec-hist")) {
                scope.history = !scope.history;
            }
            if ui.clicked(id("bk-sec-song")) {
                scope.per_song = !scope.per_song;
            }
            if ui.clicked(id("bk-sec-set")) {
                scope.settings = !scope.settings;
            }
            if ui.clicked(id("bk-sec-mod")) && summary.modules > 0 {
                scope.modules = !scope.modules;
            }
            if ui.clicked(id("bk-confirm")) && scope.any_selected() {
                *busy = true;
                action_export = Some(*scope);
            }
        }
        BackupFlow::Import { preview, scope, mode, busy } => {
            let avail = preview.available;
            if ui.clicked(id("bk-mode-merge")) {
                *mode = BackupMode::Merge;
            }
            if ui.clicked(id("bk-mode-replace")) {
                *mode = BackupMode::Replace;
            }
            if ui.clicked(id("bk-sel-all")) {
                *scope = avail;
                scope.keep_machine_prefs = true;
            }
            if ui.clicked(id("bk-sel-none")) {
                *scope = BackupScope {
                    keep_machine_prefs: scope.keep_machine_prefs,
                    ..BackupScope::none()
                };
            }
            if ui.clicked(id("bk-sec-lib")) && avail.library {
                scope.library = !scope.library;
            }
            if ui.clicked(id("bk-sec-hist")) && avail.history {
                scope.history = !scope.history;
            }
            if ui.clicked(id("bk-sec-song")) && avail.per_song {
                scope.per_song = !scope.per_song;
            }
            if ui.clicked(id("bk-sec-set")) && avail.settings {
                scope.settings = !scope.settings;
            }
            if ui.clicked(id("bk-sec-mod")) && avail.modules {
                scope.modules = !scope.modules;
            }
            if ui.clicked(id("bk-keep-machine")) && scope.settings {
                scope.keep_machine_prefs = !scope.keep_machine_prefs;
            }
            if ui.clicked(id("bk-confirm")) && scope.any_selected() {
                *busy = true;
                action_import = Some((preview.file_path.clone(), *scope, *mode));
            }
        }
    }

    shell.backup_ui.last_flow = shell.backup_ui.flow.clone();
    if let Some(scope) = action_export {
        shell.backend.run_backup_export(scope);
    } else if let Some((path, scope, mode)) = action_import {
        shell.backend.run_backup_import(path, scope, mode);
    }
}

fn build_card<'a>(ui: &mut Ui, flow: &BackupFlow, open: f32) -> El<'a> {
    let (is_import, summary, scope, avail, mode, busy, title, subtitle) = match flow {
        BackupFlow::Export { summary, scope, busy } => {
            let av = BackupScope {
                modules: summary.modules > 0,
                ..BackupScope::all()
            };
            (
                false,
                summary,
                *scope,
                av,
                BackupMode::Merge,
                *busy,
                "Export backup",
                "Choose what to include in your backup".to_string(),
            )
        }
        BackupFlow::Import { preview, scope, mode, busy } => {
            let mut parts = vec![preview.file_name.clone(), format!("v{}", preview.schema_version)];
            if let Some(ts) = preview.exported_at {
                let formatted = format_timestamp_ms(ts);
                if !formatted.is_empty() {
                    parts.push(formatted);
                }
            }
            if let Some(dev) = &preview.device_name {
                parts.push(dev.clone());
            }
            (
                true,
                &preview.summary,
                *scope,
                preview.available,
                *mode,
                *busy,
                "Import backup",
                parts.join(" · "),
            )
        }
    };

    let close_id = id("bk-close");
    let ch = hover(ui, close_id);
    let header = row()
        .w_full()
        .h(62.0)
        .px(18.0)
        .gap(12.0)
        .align_center()
        .no_shrink()
        .child(
            row()
                .size(36.0, 36.0)
                .radius(12.0)
                .center()
                .no_shrink()
                .bg(accent())
                .child(icon(if is_import { "download" } else { "share" }, 16.0, accent_ink())),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(title, bold(15.5, text_color()).lines(1)))
                .child(text_raw(subtitle, font(11.5, text_secondary()).lines(1))),
        )
        .child(
            row()
                .id(close_id)
                .size(30.0, 30.0)
                .radius(10.0)
                .center()
                .no_shrink()
                .bg(surface_hover().with_alpha(0.6 + 0.4 * ch))
                .scale(bounce(ui, close_id, 1.0, 0.92))
                .child(icon("close", 13.0, text_color())),
        );

    let tiles = row()
        .w_full()
        .gap(8.0)
        .child(stat_tile(summary.liked_songs.to_string(), "Liked"))
        .child(stat_tile(summary.playlists.to_string(), "Playlists"))
        .child(stat_tile(summary.play_events.to_string(), "Plays"))
        .child(stat_tile(format_bytes(summary.estimated_bytes as u64), "Size"));

    let mut body = col().w_full().px(18.0).py(14.0).gap(12.0).child(tiles);

    if is_import {
        let active_id = match mode {
            BackupMode::Merge => Some(id("bk-mode-merge")),
            BackupMode::Replace => Some(id("bk-mode-replace")),
        };
        let drop = droplet(ui, id("bk-mode-drop"), active_id, None, DropletStyle::pill(12.0));
        let seg = row()
            .w_full()
            .p(3.0)
            .gap(4.0)
            .radius(14.0)
            .bg(surface())
            .stroke(1.0, border_subtle())
            .child(drop.layer)
            .child(mode_pill(ui, id("bk-mode-merge"), "Merge (Recommended)", mode == BackupMode::Merge, drop.active_drawn))
            .child(mode_pill(ui, id("bk-mode-replace"), "Replace", mode == BackupMode::Replace, drop.active_drawn));
        let hint = match mode {
            BackupMode::Merge => "Adds missing items and combines playlists without deleting existing data.",
            BackupMode::Replace => "Overwrites the selected sections with the contents of this backup file.",
        };
        body = body.child(
            col()
                .w_full()
                .gap(6.0)
                .child(text("Import mode", bold(12.0, text_secondary())))
                .child(seg)
                .child(text(hint, font(11.5, text_tertiary()).line_height(1.35))),
        );
    }

    let sel_header = row()
        .w_full()
        .align_center()
        .justify_between()
        .child(text("Included sections", bold(12.0, text_secondary())))
        .child(
            row()
                .gap(8.0)
                .child(tiny_link(ui, id("bk-sel-all"), "Select all"))
                .child(tiny_link(ui, id("bk-sel-none"), "None")),
        );

    let lib_sub = match (summary.followed_artists > 0, summary.custom_covers > 0) {
        (true, true) => crate::i18n::tr(
            format!(
                "{} liked · {} playlists · {} saved · {} artists · {} covers",
                summary.liked_songs,
                summary.playlists,
                summary.saved_collections,
                summary.followed_artists,
                summary.custom_covers
            )
            .into(),
        )
        .into_owned(),
        (true, false) => crate::i18n::tr(
            format!(
                "{} liked · {} playlists · {} saved · {} artists",
                summary.liked_songs, summary.playlists, summary.saved_collections, summary.followed_artists
            )
            .into(),
        )
        .into_owned(),
        (false, true) => crate::i18n::tr(
            format!(
                "{} liked · {} playlists · {} saved · {} covers",
                summary.liked_songs, summary.playlists, summary.saved_collections, summary.custom_covers
            )
            .into(),
        )
        .into_owned(),
        (false, false) => crate::i18n::tr(
            format!(
                "{} liked · {} playlists · {} saved",
                summary.liked_songs, summary.playlists, summary.saved_collections
            )
            .into(),
        )
        .into_owned(),
    };
    let hist_sub = format!("{} plays · {} min listened", summary.play_events, summary.listening_minutes);
    let song_sub = format!(
        "{} tunings · {} edits · {} offsets · {} lyrics",
        summary.song_tunings, summary.song_edits, summary.lyrics_offsets, summary.imported_lyrics
    );
    let set_sub = if summary.has_settings {
        "Audio Lab, EQ, FX presets, theme & playback".into()
    } else {
        "Not included in this file".into()
    };
    let mod_sub = if summary.modules > 0 {
        format!("{} installed modules (no tokens)", summary.modules)
    } else {
        "No modules included".into()
    };

    let sections_card = col()
        .w_full()
        .radius(16.0)
        .bg(surface())
        .stroke(1.0, border_subtle())
        .clip()
        .child(section_row(ui, id("bk-sec-lib"), "heart", "Library", lib_sub, scope.library, !is_import || avail.library))
        .child(div().w_full().h(1.0).bg(border_subtle()))
        .child(section_row(ui, id("bk-sec-hist"), "chart", "History & Recap", hist_sub, scope.history, !is_import || avail.history))
        .child(div().w_full().h(1.0).bg(border_subtle()))
        .child(section_row(ui, id("bk-sec-song"), "lyrics", "Per-song customizations", song_sub, scope.per_song, !is_import || avail.per_song))
        .child(div().w_full().h(1.0).bg(border_subtle()))
        .child(section_row(ui, id("bk-sec-set"), "settings", "Settings & Audio Lab", set_sub, scope.settings, !is_import || avail.settings))
        .child(div().w_full().h(1.0).bg(border_subtle()))
        .child(section_row(ui, id("bk-sec-mod"), "flask", "Modules", mod_sub, scope.modules, avail.modules));

    body = body.child(col().w_full().gap(6.0).child(sel_header).child(sections_card));

    if is_import && scope.settings {
        let keep_card = col()
            .w_full()
            .radius(14.0)
            .bg(surface())
            .stroke(1.0, border_subtle())
            .clip()
            .child(section_row(
                ui,
                id("bk-keep-machine"),
                "link",
                "Keep this device's hardware & paths",
                "Preserves audio output, local folders, theme path & proxy".into(),
                scope.keep_machine_prefs,
                true,
            ));
        body = body.child(keep_card);
    }

    if is_import {
        body = body.child(
            row()
                .w_full()
                .px(12.0)
                .py(9.0)
                .gap(8.0)
                .radius(12.0)
                .bg(surface_hover().with_alpha(0.5))
                .stroke(1.0, border_subtle())
                .align_center()
                .child(icon("info", 14.0, text_secondary()))
                .child(text("An automatic safety snapshot is saved locally before importing.", font(11.5, text_secondary()).line_height(1.3)).grow(1.0).min_w(0.0)),
        );
    }

    let can_confirm = scope.any_selected() && !busy;
    let cancel_id = id("bk-cancel");
    let cancel_h = hover(ui, cancel_id);
    let confirm_id = id("bk-confirm");
    let confirm_h = hover(ui, confirm_id);
    let confirm_label = if busy {
        "Working..."
    } else if is_import {
        "Import backup"
    } else {
        "Export backup"
    };
    let foot_summary = format!("{} sections · ~{}", scope.selected_count(), format_bytes(summary.estimated_bytes as u64));

    let footer = row()
        .w_full()
        .h(62.0)
        .px(18.0)
        .gap(10.0)
        .align_center()
        .justify_between()
        .no_shrink()
        .child(text_raw(foot_summary, font(12.0, text_secondary()).lines(1)).grow(1.0).min_w(0.0))
        .child(
            row()
                .gap(8.0)
                .no_shrink()
                .child(
                    row()
                        .id(cancel_id)
                        .h(36.0)
                        .px(14.0)
                        .radius(999.0)
                        .center()
                        .bg(surface_hover().with_alpha(0.55 + 0.45 * cancel_h))
                        .scale(bounce(ui, cancel_id, 1.02, 0.96))
                        .child(text("Cancel", bold(12.5, text_color()))),
                )
                .child(
                    row()
                        .id(confirm_id)
                        .h(36.0)
                        .px(16.0)
                        .radius(999.0)
                        .center()
                        .bg(accent().with_alpha(if can_confirm { 0.9 + 0.1 * confirm_h } else { 0.35 }))
                        .scale(bounce(ui, confirm_id, 1.02, 0.96))
                        .child(text(confirm_label, bold(12.5, accent_ink().with_alpha(if can_confirm { 1.0 } else { 0.55 })))),
                ),
        );

    col()
        .id(id("bk-card"))
        .w_full()
        .h_full()
        .radius(20.0)
        .bg(panel())
        .stroke(1.0, border_glass())
        .shadow(24.0, 72.0, Color::BLACK.with_alpha(0.58 * open * open))
        .clip()
        .child(header)
        .child(div().w_full().h(1.0).no_shrink().bg(border_subtle()))
        .child(col().w_full().grow(1.0).h(0.0).min_h(0.0).scroll_y(id("bk-scroll")).child(body))
        .child(div().w_full().h(1.0).no_shrink().bg(border_subtle()))
        .child(footer)
}

fn stat_tile<'a>(value: String, label: &'static str) -> El<'a> {
    col()
        .grow(1.0)
        .min_w(0.0)
        .px(10.0)
        .py(9.0)
        .gap(2.0)
        .radius(12.0)
        .bg(surface())
        .stroke(1.0, border_subtle())
        .child(text_raw(value, bold(15.0, text_color()).lines(1)))
        .child(text(label, font(11.0, text_secondary()).lines(1)))
}

fn mode_pill<'a>(ui: &mut Ui, pid: Id, label: &'static str, active: bool, drop_drawn: bool) -> El<'a> {
    let act_t = ui.active_t(pid, active);
    let h = hover(ui, pid);
    let bg = if active && !drop_drawn {
        pill_active()
    } else if active {
        Color::TRANSPARENT
    } else {
        surface_hover().with_alpha(0.5 * h * (1.0 - act_t))
    };
    row()
        .id(pid)
        .grow(1.0)
        .h(34.0)
        .px(10.0)
        .radius(11.0)
        .center()
        .bg(bg)
        .child(text(label, bold(12.0, text_secondary().lerp(text_color(), act_t.max(h * 0.5))).lines(1)))
}

fn tiny_link<'a>(ui: &mut Ui, lid: Id, label: &'static str) -> El<'a> {
    let h = hover(ui, lid);
    row()
        .id(lid)
        .px(6.0)
        .py(2.0)
        .radius(6.0)
        .bg(surface_hover().with_alpha(0.6 * h))
        .child(text(label, bold(11.5, accent().with_alpha(0.85 + 0.15 * h))))
}

fn section_row<'a>(
    ui: &mut Ui,
    rid: Id,
    glyph: &'static str,
    title: &'static str,
    subtitle: String,
    on: bool,
    enabled: bool,
) -> El<'a> {
    let h = if enabled { hover(ui, rid) } else { 0.0 };
    row()
        .id(rid)
        .w_full()
        .min_h(54.0)
        .px(13.0)
        .py(9.0)
        .gap(11.0)
        .align_center()
        .bg(surface_hover().with_alpha(0.45 * h))
        .opacity(if enabled { 1.0 } else { 0.45 })
        .child(
            row()
                .size(30.0, 30.0)
                .radius(9.0)
                .center()
                .no_shrink()
                .bg(pill_active())
                .child(icon(glyph, 14.0, if on && enabled { accent() } else { text_secondary() })),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(title, bold(13.0, text_color()).lines(1)))
                .child(text_raw(subtitle, font(11.0, text_tertiary()).lines(1))),
        )
        .child(toggle_switch(ui, crate::ui::sub(rid, 1), on && enabled))
}
