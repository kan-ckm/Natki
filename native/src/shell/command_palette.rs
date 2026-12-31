// Ctrl+K Command Palette for quick navigation, playback, theme switching, and playlist jumping

use super::settings_prefs::{animations_enabled, blur_enabled, cover_accent_enabled, floating_island_enabled, set_pref};
use super::{PaneTab, Shell, Tab};
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::pages::Opened;
use crate::theme::{
    accent, accent_ink, bold, border_glass, font, glass_tint, panel, panel_radius, pill_active, surface_hover, text_color, text_secondary,
    text_tertiary, DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION,
};
use crate::ui::{col, div, icon, id, id_at, row, text, text_raw, El, Ui};
use crate::widgets::{bounce, hover, text_field, TextFieldOpts};
use serde_json::json;

const MAX_VISIBLE_ROWS: usize = 8;
const PALETTE_W: f32 = 520.0;
const ROW_H: f32 = 40.0;

#[derive(Default)]
pub(crate) struct CommandPaletteUi {
    pub open: bool,
    query: String,
    selected: usize,
    focus_next: bool,
}

impl CommandPaletteUi {
    pub fn open(&mut self) {
        self.open = true;
        self.query.clear();
        self.selected = 0;
        self.focus_next = true;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.focus_next = false;
    }

    pub fn toggle(&mut self) {
        if self.open {
            self.close();
        } else {
            self.open();
        }
    }

    pub fn move_selection(&mut self, delta: i32) {
        if delta < 0 {
            self.selected = self.selected.saturating_sub((-delta) as usize);
        } else {
            self.selected = self.selected.saturating_add(delta as usize);
        }
    }
}

#[derive(Clone)]
enum PaletteAction {
    GoTab(Tab),
    OpenSettings(Option<&'static str>, Option<&'static str>),
    OpenWhatsNew,
    TogglePlay,
    Next,
    Prev,
    ToggleShuffle,
    CycleRepeat,
    ToggleMini,
    ToggleFullPlayer,
    ToggleInsights,
    ToggleFocusPlayer,
    ToggleVisualizer,
    TogglePane(PaneTab),
    SaveQueueAsPlaylist,
    SetTheme(&'static str),
    ToggleCoverAccent,
    ToggleFloatingIsland,
    Zoom(i8),
    OpenPlaylist(Opened),
    OpenArtist { id: String, name: String },
    SearchYouTube(String),
}

#[derive(Clone)]
struct PaletteEntry {
    title: String,
    subtitle: &'static str,
    icon: &'static str,
    keywords: String,
    action: PaletteAction,
}

fn static_entries() -> Vec<PaletteEntry> {
    let mut v = Vec::new();
    let mut push = |title: &'static str, subtitle: &'static str, icon_name: &'static str, keywords: &str, action: PaletteAction| {
        v.push(PaletteEntry {
            title: crate::i18n::tr_str(title).to_string(),
            subtitle,
            icon: icon_name,
            keywords: format!("{} {}", title.to_lowercase(), keywords.to_lowercase()),
            action,
        });
    };
    push("Home", "Navigation", "home", "trang chu home", PaletteAction::GoTab(Tab::Home));
    push("Search", "Navigation", "search", "tim kiem search", PaletteAction::GoTab(Tab::Search));
    push("Library", "Navigation", "library", "thu vien library playlists", PaletteAction::GoTab(Tab::Library));
    push("Local", "Navigation", "folder", "local flac mp3 offline files nhac may", PaletteAction::GoTab(Tab::Local));
    push("Settings", "Navigation", "settings", "cai dat preferences settings", PaletteAction::OpenSettings(None, None));
    push("Audio Lab & Equalizer", "Navigation", "graphicEq", "eq equalizer audio lab bass", PaletteAction::OpenSettings(Some("audiolab"), Some("eq")));
    push("Music Sync", "Navigation", "update", "sync spotify apple youtube music dong bo", PaletteAction::OpenSettings(Some("integrations"), Some("sync")));
    push("Media servers", "Navigation", "link", "opensubsonic navidrome jellyfin emby server self hosted", PaletteAction::OpenSettings(Some("media_servers"), None));
    push("What's new", "Navigation", "info", "whats new tour changelog co gi moi", PaletteAction::OpenWhatsNew);

    push("Play / Pause", "Playback", "play", "play pause phat tam dung", PaletteAction::TogglePlay);
    push("Next Track", "Playback", "next", "next skip tiep", PaletteAction::Next);
    push("Previous Track", "Playback", "prev", "prev back truoc", PaletteAction::Prev);
    push("Toggle Shuffle", "Playback", "shuffle", "shuffle tron ngau nhien", PaletteAction::ToggleShuffle);
    push("Cycle Repeat Mode", "Playback", "repeat", "repeat loop lap", PaletteAction::CycleRepeat);
    push("Toggle Miniplayer", "Window", "miniPlayer", "mini miniplayer pip thu nho", PaletteAction::ToggleMini);
    push("Toggle Full Player", "Window", "expand", "full player screen toan man hinh", PaletteAction::ToggleFullPlayer);
    push("Toggle Lyrics Pane", "View", "lyrics", "lyrics loi bai hat", PaletteAction::TogglePane(PaneTab::Lyrics));
    push("Toggle Queue Pane", "View", "queue", "queue hang doi", PaletteAction::TogglePane(PaneTab::Queue));
    push("Save queue as playlist", "Queue", "playlistAdd", "save queue playlist luu hang cho danh sach phat", PaletteAction::SaveQueueAsPlaylist);

    push("Theme: Cover colors", "Appearance", "album", "theme cover colors obsidian mau anh bia", PaletteAction::SetTheme("cover"));
    push("Theme: Native", "Appearance", "grid", "theme native matugen dotfiles quickshell hyprland", PaletteAction::SetTheme("native"));
    push("Theme: Monochrome", "Appearance", "grid", "theme monochrome classic black white trang den", PaletteAction::SetTheme("monochrome"));
    push("Toggle Living Cover Accent", "Appearance", "album", "accent cover color dynamic", PaletteAction::ToggleCoverAccent);
    push("Toggle Floating Player Island", "Appearance", "expand", "island dock floating bottom bar", PaletteAction::ToggleFloatingIsland);
    push("Zoom in", "Appearance", "plus", "zoom in bigger scale dpi ctrl plus phong to", PaletteAction::Zoom(1));
    push("Zoom out", "Appearance", "expand", "zoom out smaller scale dpi ctrl minus thu nho", PaletteAction::Zoom(-1));
    push("Reset zoom", "Appearance", "expand", "zoom reset 100 default ctrl 0", PaletteAction::Zoom(0));
    push("Listening Insights / Recap", "Library", "chart", "recap insights stats thong ke top", PaletteAction::ToggleInsights);
    push("Focus / Study Player", "Playback", "clock", "focus study pomodoro timer clock", PaletteAction::ToggleFocusPlayer);
    push("Toggle Visualizer", "Playback", "graphicEq", "visualizer spectrum eq bars glow", PaletteAction::ToggleVisualizer);
    for kind in natki_core::library::SmartPlaylistKind::ALL {
        push(
            kind.title(),
            "Smart playlist",
            kind.icon(),
            "smart playlist auto tu dong",
            PaletteAction::OpenPlaylist(Opened {
                id: crate::backend::CollectionId::Playlist(kind.id().to_string()),
                title: crate::i18n::tr_str(kind.title()).to_string(),
                cover: None,
            }),
        );
    }
    v
}

fn filter_entries(entries: Vec<PaletteEntry>, query: &str) -> Vec<PaletteEntry> {
    let q = query.trim().to_lowercase();
    let q_folded = natki_core::youtube::search::fold_phrase(query.trim());
    if q.is_empty() {
        return entries;
    }
    let mut matched: Vec<PaletteEntry> = entries
        .into_iter()
        .filter(|e| {
            let title_l = e.title.to_lowercase();
            let sub_l = e.subtitle.to_lowercase();
            title_l.contains(&q)
                || e.keywords.contains(&q)
                || sub_l.contains(&q)
                || (!q_folded.is_empty()
                    && (natki_core::youtube::search::fold_phrase(&e.title).contains(&q_folded)
                        || e.keywords.contains(&q_folded)))
        })
        .collect();
    matched.push(PaletteEntry {
        title: crate::i18n::tr(format!("Search YouTube Music for \"{}\"", query.trim()).into()).into_owned(),
        subtitle: "Search",
        icon: "search",
        keywords: q,
        action: PaletteAction::SearchYouTube(query.trim().to_string()),
    });
    matched
}

fn clamp_selected(selected: usize, len: usize) -> usize {
    if len == 0 { 0 } else { selected.min(len - 1) }
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32) {
    let scrim_id = id("cmd-palette-scrim");
    if shell.palette_ui.open && ui.clicked(scrim_id) {
        shell.palette_ui.close();
    }
    let anim = animations_enabled(&shell.settings);
    let dur = if !anim { 0.0 } else if shell.palette_ui.open { 0.22 } else { 0.16 };
    let t = ui.flag(id("cmd-palette-open"), shell.palette_ui.open, dur);
    if t <= 0.01 {
        return;
    }

    let mut all = static_entries();
    let native = shell.offers_native_theme();
    // the other two looks settle this by themselves, one always takes the cover's colour and one never does
    let tintable = super::settings_prefs::theme_mode(&shell.settings) == "native";
    all.retain(|e| match e.action {
        PaletteAction::SetTheme("native") => native,
        PaletteAction::ToggleCoverAccent => tintable,
        _ => true,
    });
    for pl in super::rail::rail_playlists(shell) {
        let name = pl.name.clone();
        all.push(PaletteEntry {
            title: name.clone(),
            subtitle: "Playlist",
            icon: "playlistPlay",
            keywords: format!("playlist {} {}", name.to_lowercase(), natki_core::youtube::search::fold_phrase(&name)),
            action: PaletteAction::OpenPlaylist(Opened {
                id: pl.collection_id,
                title: pl.name,
                cover: pl.art,
            }),
        });
    }
    if let Some(snap) = shell.library.snapshot() {
        for artist in &snap.followed_artists {
            let name = artist.name.clone();
            all.push(PaletteEntry {
                title: name.clone(),
                subtitle: "Artist",
                icon: "artist",
                keywords: format!("artist ca si nghe si {} {}", name.to_lowercase(), natki_core::youtube::search::fold_phrase(&name)),
                action: PaletteAction::OpenArtist {
                    id: artist.id.clone(),
                    name,
                },
            });
        }
    }

    let field_id = id("cmd-palette-input");
    if shell.palette_ui.open && shell.palette_ui.focus_next {
        ui.focus(field_id);
        shell.palette_ui.focus_next = false;
    }

    let (input_el, edited, submitted) = text_field(
        ui,
        field_id,
        &mut shell.palette_ui.query,
        TextFieldOpts {
            placeholder: "Type a command or playlist...",
            height: 42.0,
            radius: 0.0,
            font_size: 14.5,
            border: false,
            clearable: true,
            bg: Some(Color::TRANSPARENT),
            ..TextFieldOpts::default()
        },
    );
    if edited {
        shell.palette_ui.selected = 0;
    }

    let filtered = filter_entries(all, &shell.palette_ui.query);
    let total = filtered.len();
    shell.palette_ui.selected = clamp_selected(shell.palette_ui.selected, total);
    let selected = shell.palette_ui.selected;

    let mut run_action: Option<PaletteAction> = None;
    if shell.palette_ui.open && submitted {
        if let Some(entry) = filtered.get(selected) {
            run_action = Some(entry.action.clone());
        }
    }

    let start = selected.saturating_sub(MAX_VISIBLE_ROWS - 1);
    let visible: Vec<(usize, PaletteEntry)> = filtered.into_iter().enumerate().skip(start).take(MAX_VISIBLE_ROWS).collect();

    let mut rows = col().w_full().pad(6.0, 6.0, 6.0, 6.0).gap(2.0);
    if visible.is_empty() {
        rows = rows.child(row().w_full().h(ROW_H).center().child(text("No matching commands", font(13.0, text_tertiary()))));
    } else {
        for (idx, entry) in visible {
            let me = id_at("cmd-palette-row", idx);
            if shell.palette_ui.open && ui.clicked(me) {
                run_action = Some(entry.action.clone());
            }
            let lit = hover(ui, me);
            let is_sel = idx == selected;
            let press = bounce(ui, me, 1.0, 0.99);
            let bg = if is_sel {
                pill_active().lerp(accent(), 0.14)
            } else {
                surface_hover().with_alpha(lit)
            };
            let fg = if is_sel { text_color() } else { text_secondary().lerp(text_color(), lit) };
            rows = rows.child(
                row()
                    .id(me)
                    .w_full()
                    .h(ROW_H)
                    .px(12.0)
                    .gap(10.0)
                    .radius(10.0)
                    .align_center()
                    .bg(bg)
                    .scale(press)
                    .child(icon(entry.icon, 15.0, if is_sel { accent() } else { fg }))
                    .child(text_raw(entry.title, font(13.5, fg).lines(1)).grow(1.0).min_w(0.0))
                    .child(
                        row()
                            .px(8.0)
                            .h(22.0)
                            .radius(6.0)
                            .center()
                            .bg(if is_sel { accent().with_alpha(0.18) } else { surface_hover().with_alpha(0.55) })
                            .child(text(entry.subtitle, bold(10.5, if is_sel { accent() } else { text_tertiary() }).lines(1))),
                    ),
            );
        }
    }

    let box_w = PALETTE_W.min(w - 32.0).max(280.0);
    let glass_on = blur_enabled(&shell.settings);
    let card_r = (panel_radius() + 4.0).clamp(12.0, 22.0);
    let header = row()
        .w_full()
        .px(12.0)
        .gap(8.0)
        .align_center()
        .child(icon("search", 16.0, accent()))
        .child(input_el.grow(1.0).min_w(0.0))
        .child(
            row()
                .px(7.0)
                .h(22.0)
                .radius(6.0)
                .center()
                .bg(surface_hover().with_alpha(0.7))
                .child(text_raw("Esc", bold(10.5, text_tertiary()))),
        );

    let mut card: El<'_> = col()
        .w(box_w)
        .radius(card_r)
        .bg(if glass_on { glass_tint() } else { panel() })
        .stroke(1.0, border_glass())
        .shadow(16.0, 42.0, Color::BLACK.with_alpha(0.55 * t * t))
        .clip()
        .opacity(t)
        .scale(0.95 + 0.05 * t)
        .child(header)
        .child(div().w_full().h(1.0).bg(border_glass()))
        .child(rows)
        .child(
            row()
                .w_full()
                .h(28.0)
                .px(12.0)
                .gap(12.0)
                .align_center()
                .bg(accent().with_alpha(0.04))
                .child(text_raw("↑↓", bold(10.5, accent())))
                .child(text("Navigate", font(11.0, text_tertiary())))
                .child(text_raw("Enter", bold(10.5, accent())))
                .child(text("Run", font(11.0, text_tertiary())))
                .child(div().grow(1.0))
                .child(
                    row()
                        .px(6.0)
                        .h(18.0)
                        .radius(5.0)
                        .center()
                        .bg(accent())
                        .child(text_raw("Ctrl+K", bold(10.0, accent_ink()))),
                ),
        );
    if glass_on {
        card = card.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.85);
    }

    let full = Rect::new(0.0, 0.0, w, h);
    scene.fill(full, 0.0, Color::BLACK.with_alpha(0.45 * t));
    ui.render(scene, text_system, div().id(scrim_id).w_full().h_full(), full);
    let top_y = (h * 0.16).max(52.0);
    ui.render(scene, text_system, row().w_full().justify_center().pad(top_y, 16.0, 0.0, 16.0).child(card), full);

    if let Some(action) = run_action {
        shell.palette_ui.close();
        ui.blur();
        apply_action(shell, action);
    }
}

fn apply_action(shell: &mut Shell, action: PaletteAction) {
    match action {
        PaletteAction::GoTab(tab) => {
            shell.tab = tab;
            shell.close_route();
            shell.close_artist();
            if tab == Tab::Search {
                shell.focus_search = true;
            }
            if tab == Tab::Local {
                shell.backend.local_tracks();
            }
        }
        PaletteAction::OpenSettings(cat, sub) => shell.open_settings(cat, sub),
        PaletteAction::OpenWhatsNew => {
            shell.settings_ui.close(&shell.backend);
            shell.open_tour();
        }
        PaletteAction::TogglePlay => shell.toggle_play(),
        PaletteAction::Next => shell.next(),
        PaletteAction::Prev => shell.previous(),
        PaletteAction::ToggleShuffle => shell.set_shuffle(!shell.shuffle),
        PaletteAction::CycleRepeat => shell.toggle_repeat(),
        PaletteAction::SaveQueueAsPlaylist => {
            if shell.queue.is_empty() {
                shell.toast("Queue is empty.".into());
            } else {
                super::playlist_form::open_new(shell, shell.queue.clone());
            }
        }
        PaletteAction::ToggleMini => shell.toggle_mini_player(false),
        PaletteAction::ToggleFullPlayer => shell.full_open = !shell.full_open && shell.current.is_some(),
        PaletteAction::ToggleInsights => shell.insights_ui.open = !shell.insights_ui.open,
        PaletteAction::ToggleFocusPlayer => {
            if shell.current.is_none() {
                shell.full_open = true;
                shell.fp_focus_mode = true;
            } else if shell.full_open && shell.fp_focus_mode {
                shell.fp_focus_mode = false;
            } else {
                shell.full_open = true;
                shell.fp_focus_mode = true;
            }
        }
        PaletteAction::ToggleVisualizer => {
            let next = !super::settings_prefs::player_visualizer_enabled(&shell.settings);
            set_pref(&mut shell.settings, &["nowPlaying", "visualizer"], json!(next));
            shell.backend.update_settings(shell.settings.clone());
        }
        PaletteAction::TogglePane(pane) => shell.toggle_pane(pane),
        PaletteAction::SetTheme(mode) => {
            set_pref(&mut shell.settings, &["appearance", "themeMode"], json!(mode));
            shell.backend.update_settings(shell.settings.clone());
        }
        PaletteAction::ToggleCoverAccent => {
            let next = !cover_accent_enabled(&shell.settings);
            set_pref(&mut shell.settings, &["appearance", "coverAccent"], json!(next));
            shell.backend.update_settings(shell.settings.clone());
        }
        PaletteAction::ToggleFloatingIsland => {
            let next = !floating_island_enabled(&shell.settings);
            set_pref(&mut shell.settings, &["appearance", "floatingIsland"], json!(next));
            shell.backend.update_settings(shell.settings.clone());
        }
        PaletteAction::Zoom(dir) => {
            if dir == 0 {
                shell.reset_ui_zoom();
            } else {
                let step = if dir > 0 { super::settings_prefs::UI_ZOOM_STEP } else { -super::settings_prefs::UI_ZOOM_STEP };
                shell.step_ui_zoom(step);
            }
        }
        PaletteAction::OpenPlaylist(opened) => shell.open(opened, None),
        PaletteAction::OpenArtist { id, name } => shell.open_artist(id, name, None),
        PaletteAction::SearchYouTube(query) => {
            shell.tab = Tab::Search;
            shell.close_route();
            shell.close_artist();
            shell.search.query = query.clone();
            shell.backend.search(&query, None, shell.settings.hide_explicit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_entries_matches_keywords_and_adds_youtube_fallback() {
        let all = static_entries();
        let none_query = filter_entries(all.clone(), "");
        assert_eq!(none_query.len(), all.len());

        let matugen = filter_entries(all, "matugen");
        assert!(matugen.iter().any(|e| matches!(e.action, PaletteAction::SetTheme("native"))));
        assert!(matugen.iter().any(|e| matches!(e.action, PaletteAction::SearchYouTube(_))));
    }

    #[test]
    fn clamp_selected_handles_empty_and_overflow() {
        assert_eq!(clamp_selected(5, 0), 0);
        assert_eq!(clamp_selected(99, 4), 3);
        assert_eq!(clamp_selected(2, 4), 2);
    }
}
