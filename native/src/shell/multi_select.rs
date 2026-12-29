// cross-page multi-select state (Ctrl/Cmd+Click toggle, Shift+Click range) and floating frosted batch action bar

use super::settings_prefs::{animations_enabled, blur_enabled};
use super::Shell;
use crate::backend::PlaylistEdit;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{
    accent, accent_ink, bold, border_glass, border_subtle, font, glass_tint, panel, surface,
    surface_hover, text_color, text_secondary, DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION,
};
use crate::ui::{div, icon, id, row, text, text_raw, El, Ui};
use crate::widgets::{bounce, hover};
use natki_core::youtube::models::SongItem;
use std::collections::{HashMap, HashSet};

const BAR_H: f32 = 46.0;
const DANGER: Color = Color::hex(0xff8a80);

#[derive(Default)]
pub(crate) struct MultiSelect {
    context: Option<String>,
    playlist_id: Option<String>,
    order: Vec<String>,
    songs: HashMap<String, SongItem>,
    anchor: Option<usize>,
}

impl MultiSelect {
    pub fn clear(&mut self) {
        self.context = None;
        self.playlist_id = None;
        self.order.clear();
        self.songs.clear();
        self.anchor = None;
    }

    pub fn sync_context(&mut self, ctx: Option<&str>) {
        if self.context.as_deref() != ctx && !self.order.is_empty() {
            self.clear();
        }
    }

    pub fn is_active(&self) -> bool {
        !self.order.is_empty()
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    pub fn contains(&self, song_id: &str) -> bool {
        self.songs.contains_key(song_id)
    }

    pub fn ids_set(&self) -> HashSet<String> {
        self.songs.keys().cloned().collect()
    }

    pub fn selected_songs(&self) -> Vec<SongItem> {
        self.order
            .iter()
            .filter_map(|id| self.songs.get(id).cloned())
            .collect()
    }

    pub fn can_remove(&self) -> bool {
        self.playlist_id.is_some()
    }

    pub fn handle_click(
        &mut self,
        ctx: &str,
        playlist_id: Option<String>,
        visible: &[SongItem],
        idx: usize,
        cmd: bool,
        shift: bool,
    ) -> bool {
        let Some(clicked) = visible.get(idx) else {
            return false;
        };
        if self.context.as_deref() != Some(ctx) {
            self.clear();
            self.context = Some(ctx.to_string());
        }
        self.playlist_id = playlist_id;

        if shift {
            let anchor = self.anchor.unwrap_or(idx).min(visible.len().saturating_sub(1));
            let (from, to) = if anchor <= idx { (anchor, idx) } else { (idx, anchor) };
            for song in &visible[from..=to] {
                if !self.songs.contains_key(&song.id) {
                    self.order.push(song.id.clone());
                }
                self.songs.insert(song.id.clone(), song.clone());
            }
            if self.anchor.is_none() {
                self.anchor = Some(idx);
            }
            return true;
        }

        if cmd {
            if self.songs.remove(&clicked.id).is_some() {
                self.order.retain(|id| id != &clicked.id);
                if self.order.is_empty() {
                    self.clear();
                }
            } else {
                self.order.push(clicked.id.clone());
                self.songs.insert(clicked.id.clone(), clicked.clone());
            }
            self.anchor = Some(idx);
            return true;
        }

        false
    }
}

pub(crate) fn handle_clicks(shell: &mut Shell, ui: &Ui) -> bool {
    if !shell.multi_select.is_active() {
        return false;
    }
    let can_remove = shell.multi_select.can_remove();
    if ui.clicked(id("ms-clear")) {
        shell.multi_select.clear();
        return true;
    }
    if ui.clicked(id("ms-queue")) {
        let songs = shell.multi_select.selected_songs();
        let n = songs.len();
        for s in songs {
            shell.add_to_queue(s);
        }
        shell.multi_select.clear();
        shell.toast(if n == 1 {
            "Added to the end of the queue.".into()
        } else {
            format!("Added {n} songs to the queue.")
        });
        return true;
    }
    if ui.clicked(id("ms-playlist")) {
        let songs = shell.multi_select.selected_songs();
        if !songs.is_empty() {
            super::sheet::open_batch_playlists(shell, songs, id("ms-playlist"));
        }
        return true;
    }
    if ui.clicked(id("ms-download")) {
        let songs: Vec<SongItem> = shell
            .multi_select
            .selected_songs()
            .into_iter()
            .filter(|s| s.source.as_deref() != Some("local"))
            .collect();
        let n = songs.len();
        if n > 0 {
            let hq = super::settings_prefs::high_quality_stream(&shell.settings);
            shell.backend.download_batch(songs, hq);
            shell.toast(format!("Queued {n} downloads."));
        } else {
            shell.toast("Selected songs are already local.".into());
        }
        shell.multi_select.clear();
        return true;
    }
    if can_remove && ui.clicked(id("ms-remove")) {
        if let Some(pid) = shell.multi_select.playlist_id.clone() {
            let songs = shell.multi_select.selected_songs();
            let n = songs.len();
            for s in songs {
                shell.backend.playlist(PlaylistEdit::Remove {
                    song_id: s.id,
                    playlist_id: pid.clone(),
                });
            }
            shell.multi_select.clear();
            shell.toast(if n == 1 {
                "Taken out of the playlist.".into()
            } else {
                format!("Removed {n} songs from playlist.")
            });
            return true;
        }
    }
    false
}

pub(crate) fn batch_controls<'a>(ui: &mut Ui, count: usize, can_remove: bool) -> El<'a> {
    let badge_label = crate::i18n::tr(format!("{count} selected").into()).into_owned();
    row()
        .gap(6.0)
        .align_center()
        .no_shrink()
        .child(
            row()
                .h(28.0)
                .px(10.0)
                .radius(14.0)
                .center()
                .bg(accent())
                .child(text_raw(badge_label, bold(11.5, accent_ink()).tabular().lines(1))),
        )
        .child(div().w(1.0).h(20.0).bg(border_subtle()).margin(0.0, 2.0, 0.0, 2.0))
        .child(bar_btn(ui, id("ms-queue"), "queueMusic", "Queue", false, false))
        .child(bar_btn(ui, id("ms-playlist"), "playlistAdd", "Add to playlist", false, false))
        .child(bar_btn(ui, id("ms-download"), "download", "Download", false, false))
        .child_if(can_remove, || bar_btn(ui, id("ms-remove"), "close", "Remove", true, false))
        .child(bar_btn(ui, id("ms-clear"), "close", "", false, true))
}

pub(super) fn draw_bar(
    shell: &mut Shell,
    ui: &mut Ui,
    scene: &mut Scene,
    text_system: &mut TextSystem,
    width: f32,
    height: f32,
    bottom_clearance: f32,
) {
    let active = shell.multi_select.is_active();
    let anim = animations_enabled(&shell.settings);
    let t = ui.flag(
        id("multi-sel-bar"),
        active,
        if !anim { 0.0 } else if active { 0.24 } else { 0.18 },
    );
    if t < 0.005 {
        return;
    }

    let count = shell.multi_select.len();
    let can_remove = shell.multi_select.can_remove();

    if handle_clicks(shell, ui) {
        return;
    }

    let glass_on = blur_enabled(&shell.settings);
    let mut bar = row()
        .h(BAR_H)
        .px(10.0)
        .radius(BAR_H * 0.5)
        .align_center()
        .no_shrink()
        .bg(if glass_on { glass_tint() } else { panel() })
        .stroke(1.0, border_glass())
        .shadow(12.0, 28.0, Color::BLACK.with_alpha(0.45 * t * t))
        .opacity(t)
        .offset(0.0, 14.0 * (1.0 - t))
        .child(batch_controls(ui, count, can_remove));

    if glass_on {
        bar = bar.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.85);
    }

    let full = Rect::new(0.0, 0.0, width, height);
    let bottom = bottom_clearance.max(16.0);
    ui.render(
        scene,
        text_system,
        row()
            .w_full()
            .h_full()
            .justify_center()
            .align_end()
            .pad(0.0, 16.0, bottom, 16.0)
            .child(bar),
        full,
    );
}

fn bar_btn<'a>(ui: &mut Ui, me: crate::ui::Id, glyph: &'static str, label: &'static str, danger: bool, icon_only: bool) -> El<'a> {
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.94);
    let fg = if danger {
        DANGER
    } else if icon_only {
        text_secondary().lerp(text_color(), h)
    } else {
        text_color()
    };
    let bg = if danger {
        Color::rgba(1.0, 0.35, 0.35, 0.12 + 0.08 * h)
    } else {
        surface().lerp(surface_hover(), h)
    };
    row()
        .id(me)
        .h(32.0)
        .px(if icon_only { 8.0 } else { 11.0 })
        .gap(5.0)
        .radius(16.0)
        .align_center()
        .justify_center()
        .no_shrink()
        .bg(bg)
        .stroke(1.0, border_subtle())
        .scale(press)
        .child(icon(glyph, 13.5, fg))
        .child_if(!label.is_empty(), || text(label, font(12.0, fg).lines(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(id: &str) -> SongItem {
        SongItem {
            id: id.into(),
            title: format!("Song {id}"),
            artists: Vec::new(),
            album: None,
            duration: Some(180),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        }
    }

    #[test]
    fn ctrl_toggle_shift_range_and_context_reset() {
        let items = vec![mk("a"), mk("b"), mk("c"), mk("d")];
        let mut ms = MultiSelect::default();

        assert!(ms.handle_click("pl:1", Some("1".into()), &items, 1, true, false));
        assert_eq!(ms.len(), 1);
        assert!(ms.contains("b"));

        // Shift+Click forward range b..=d
        assert!(ms.handle_click("pl:1", Some("1".into()), &items, 3, false, true));
        assert_eq!(ms.len(), 3);
        assert!(ms.contains("b") && ms.contains("c") && ms.contains("d"));

        // Ctrl+Click toggles c off
        assert!(ms.handle_click("pl:1", Some("1".into()), &items, 2, true, false));
        assert_eq!(ms.len(), 2);
        assert!(!ms.contains("c"));

        // Switching context clears selection automatically
        ms.sync_context(Some("pl:2"));
        assert!(!ms.is_active());
    }
}
