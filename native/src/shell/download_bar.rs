// floating glass progress card showing active offline downloads, per-track progress, queue preview, and cancel controls

use super::settings_prefs::{animations_enabled, blur_enabled};
use super::Shell;
use crate::backend::format_bytes;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{
    bold, font, accent, accent_ink, border_glass, GLASS_BLUR, GLASS_SATURATION, glass_tint, panel, panel_radius, surface_hover, text_color,
    text_secondary, text_tertiary,
};
use crate::ui::{col, div, icon, id, id_at, row, text, text_raw, Curve, El, Ui};
use crate::widgets::{hover, icon_button};
use std::collections::HashMap;

const HOLD_SECS: f32 = 3.5;
const MAX_COMPACT_ITEMS: usize = 2;
const MAX_EXPANDED_ITEMS: usize = 6;
const DONE_GREEN: Color = Color::hex(0x4ade80);
const FAIL_RED: Color = Color::hex(0xff453a);
const WARN_AMBER: Color = Color::hex(0xf59e0b);

#[derive(Clone, Debug)]
pub(crate) struct DownloadItem {
    pub song_id: String,
    pub title: String,
    pub artist: String,
    pub fraction: f32,
    pub started: bool,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub order: u64,
}

#[derive(Default)]
pub(crate) struct DownloadBarState {
    pub items: HashMap<String, DownloadItem>,
    pub batch_total: usize,
    pub completed: usize,
    pub failed: usize,
    pub last_title: Option<String>,
    // outer Some while holding the finished summary; inner Some(t) once the first frame starts the auto-hide timer
    pub done_at: Option<Option<f32>>,
    pub expanded: bool,
    next_order: u64,
}

impl DownloadBarState {
    pub fn on_queued(&mut self, song_id: String, title: String, artist: String) {
        if self.items.is_empty() {
            self.batch_total = 0;
            self.completed = 0;
            self.failed = 0;
            self.last_title = None;
            self.done_at = None;
        }
        if !self.items.contains_key(&song_id) {
            let order = self.next_order;
            self.next_order = self.next_order.wrapping_add(1);
            self.items.insert(
                song_id.clone(),
                DownloadItem {
                    song_id,
                    title,
                    artist,
                    fraction: 0.0,
                    started: false,
                    downloaded_bytes: 0,
                    total_bytes: None,
                    order,
                },
            );
            self.batch_total += 1;
        }
    }

    pub fn on_progress(&mut self, song_id: &str, fraction: f32, downloaded_bytes: u64, total_bytes: Option<u64>) {
        if let Some(item) = self.items.get_mut(song_id) {
            item.started = true;
            item.fraction = fraction.clamp(0.0, 1.0);
            item.downloaded_bytes = downloaded_bytes;
            if total_bytes.is_some() {
                item.total_bytes = total_bytes;
            }
        }
    }

    pub fn on_finished(&mut self, song_id: &str, ok: bool) {
        if let Some(item) = self.items.remove(song_id) {
            self.last_title = Some(item.title);
            if ok {
                self.completed += 1;
            } else {
                self.failed += 1;
            }
        } else if self.batch_total > 0 {
            if ok {
                self.completed += 1;
            } else {
                self.failed += 1;
            }
        }
        if self.items.is_empty() && self.batch_total > 0 {
            self.done_at = Some(None);
            self.expanded = false;
        }
    }

    pub fn on_halted(&mut self, cancelled_ids: &[String]) {
        for id in cancelled_ids {
            self.items.remove(id);
        }
        if self.items.is_empty() && self.batch_total > 0 {
            self.done_at = Some(None);
            self.expanded = false;
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.batch_total = 0;
        self.completed = 0;
        self.failed = 0;
        self.last_title = None;
        self.done_at = None;
        self.expanded = false;
    }

    pub fn is_visible(&self) -> bool {
        !self.items.is_empty() || self.done_at.is_some()
    }

    pub fn overall_fraction(&self) -> f32 {
        if self.batch_total == 0 {
            return 0.0;
        }
        let in_flight: f32 = self.items.values().map(|i| i.fraction).sum();
        ((self.completed as f32 + in_flight) / self.batch_total as f32).clamp(0.0, 1.0)
    }

    // actively downloading tracks always sit above queued tracks, preserving enqueue order inside each group
    pub fn sorted_items(&self) -> Vec<DownloadItem> {
        let mut out: Vec<DownloadItem> = self.items.values().cloned().collect();
        out.sort_by_key(|i| (!i.started, i.order));
        out
    }
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, bounds: Rect, now: f32) {
    if ui.clicked(id("dl-bar-toggle")) {
        shell.downloads.bar.expanded = !shell.downloads.bar.expanded;
    }
    if ui.clicked(id("dl-bar-cancel")) {
        if !shell.downloads.bar.items.is_empty() {
            shell.backend.cancel_all_downloads();
            shell.downloads.active.clear();
        }
        shell.downloads.bar.clear();
    }

    let sorted_for_clicks = shell.downloads.bar.sorted_items();
    if shell.downloads.bar.expanded {
        for (idx, item) in sorted_for_clicks.iter().take(MAX_EXPANDED_ITEMS).enumerate() {
            if ui.clicked(id_at("dl-bar-x", idx)) {
                shell.backend.cancel_download(item.song_id.clone());
                shell.downloads.active.remove(&item.song_id);
                shell.downloads.bar.items.remove(&item.song_id);
                if shell.downloads.bar.items.is_empty() {
                    if shell.downloads.bar.completed == 0 {
                        shell.downloads.bar.clear();
                    } else {
                        shell.downloads.bar.done_at = Some(None);
                        shell.downloads.bar.expanded = false;
                    }
                }
                break;
            }
        }
    }

    if let Some(slot) = &mut shell.downloads.bar.done_at {
        let since = *slot.get_or_insert(now);
        if now - since > HOLD_SECS {
            shell.downloads.bar.clear();
        }
    }

    let anim_on = animations_enabled(&shell.settings);
    let visible = shell.downloads.bar.is_visible();
    let open_dur = if !anim_on {
        0.0
    } else if visible {
        0.32
    } else {
        0.24
    };
    let open = ui.flag(id("dl-bar"), visible, open_dur);
    if open < 0.001 || bounds.w < 200.0 || bounds.h < 90.0 {
        return;
    }

    let glass_on = blur_enabled(&shell.settings);
    let is_active = !shell.downloads.bar.items.is_empty();
    let target_overall = if is_active { shell.downloads.bar.overall_fraction() } else { 1.0 };
    let smooth_overall = ui.anim(id("dl-bar-overall"), target_overall, if anim_on { 0.16 } else { 0.0 }, Curve::Ease);
    let sorted = shell.downloads.bar.sorted_items();
    let expanded = shell.downloads.bar.expanded && sorted.len() > 1;
    let batch_total = shell.downloads.bar.batch_total;
    let completed = shell.downloads.bar.completed;
    let failed = shell.downloads.bar.failed;
    let last_title = shell.downloads.bar.last_title.clone();

    let shown: Vec<DownloadItem> = if !is_active {
        Vec::new()
    } else if expanded {
        sorted.iter().take(MAX_EXPANDED_ITEMS).cloned().collect()
    } else {
        let active_only: Vec<DownloadItem> = sorted.iter().filter(|i| i.started).take(MAX_COMPACT_ITEMS).cloned().collect();
        if active_only.is_empty() {
            sorted.iter().take(1).cloned().collect()
        } else {
            active_only
        }
    };
    let remaining = sorted.len().saturating_sub(shown.len());

    let card_w = (bounds.w - 28.0).clamp(240.0, 344.0);
    let inner_w = (card_w - 24.0).max(160.0);

    let badge = if is_active {
        row()
            .size(20.0, 20.0)
            .radius(10.0)
            .center()
            .no_shrink()
            .bg(accent())
            .child(icon("download", 11.0, accent_ink()))
    } else if completed == 0 && failed > 0 {
        row()
            .size(20.0, 20.0)
            .radius(10.0)
            .center()
            .no_shrink()
            .bg(FAIL_RED)
            .child(icon("close", 11.0, text_color()))
    } else if failed > 0 {
        row()
            .size(20.0, 20.0)
            .radius(10.0)
            .center()
            .no_shrink()
            .bg(WARN_AMBER)
            .child(icon("info", 11.0, accent_ink()))
    } else {
        row()
            .size(20.0, 20.0)
            .radius(10.0)
            .center()
            .no_shrink()
            .bg(DONE_GREEN)
            .child(icon("check", 11.0, accent_ink()))
    };

    let heading = crate::i18n::tr(
        if is_active {
            if batch_total <= 1 {
                "Downloading".to_string()
            } else if failed > 0 {
                format!("Downloading {completed}/{batch_total} · {failed} failed")
            } else {
                format!("Downloading {completed}/{batch_total}")
            }
        } else if batch_total <= 1 {
            if failed > 0 {
                "Download failed".to_string()
            } else {
                "Downloaded".to_string()
            }
        } else if completed == 0 && failed > 0 {
            "Download paused".to_string()
        } else if failed > 0 {
            format!("Downloaded {completed}/{batch_total} · {failed} failed")
        } else {
            format!("Downloaded {completed}/{batch_total}")
        }
        .into(),
    )
    .into_owned();

    let mut header = row()
        .w_full()
        .gap(8.0)
        .align_center()
        .child(badge)
        .child(text(heading, bold(12.5, text_color()).lines(1)).grow(1.0).min_w(0.0));

    if is_active {
        let pct = (smooth_overall * 100.0).round() as i32;
        header = header.child(text(format!("{pct}%"), bold(11.5, text_secondary())).no_shrink());
    }
    if is_active && sorted.len() > 1 {
        let toggle_id = id("dl-bar-toggle");
        let t_lit = hover(ui, toggle_id);
        header = header.child(
            row()
                .id(toggle_id)
                .size(24.0, 24.0)
                .radius(12.0)
                .center()
                .no_shrink()
                .bg(surface_hover().with_alpha(t_lit))
                .child(icon("chevron", 11.0, text_secondary().lerp(text_color(), t_lit))),
        );
    }
    header = header.child(icon_button(ui, id("dl-bar-cancel"), "close", (11.0, 11.0), 24.0, 0.75));

    let mut card = col()
        .w(card_w)
        .pad(10.0, 12.0, 12.0, 12.0)
        .gap(8.0)
        .radius(panel_radius())
        .bg(if glass_on { glass_tint() } else { panel() })
        .stroke(1.0, border_glass())
        .shadow(12.0, 32.0, Color::BLACK.with_alpha(0.45))
        .opacity(open)
        .offset(0.0, 14.0 * (1.0 - open))
        .child(header);

    if glass_on {
        card = card.glass(GLASS_BLUR, GLASS_SATURATION);
    }

    if is_active {
        for (idx, item) in shown.iter().enumerate() {
            let smooth_item = ui.anim(id_at("dl-bar-item", idx), item.fraction, if anim_on { 0.16 } else { 0.0 }, Curve::Ease);
            let status_label = if item.started {
                let pct = (smooth_item * 100.0).round() as i32;
                if let Some(tot) = item.total_bytes.filter(|&t| t > 0) {
                    format!("{} / {} · {pct}%", format_bytes(item.downloaded_bytes), format_bytes(tot))
                } else {
                    format!("{pct}%")
                }
            } else {
                crate::i18n::tr_str("Queued").to_string()
            };
            let mut top = row()
                .w_full()
                .gap(8.0)
                .align_center()
                .child(text_raw(item.title.clone(), bold(12.0, text_color()).lines(1)).grow(1.0).min_w(0.0))
                .child(text(status_label, font(10.5, if item.started { text_secondary() } else { text_tertiary() }).lines(1)).no_shrink());
            if expanded {
                top = top.child(icon_button(ui, id_at("dl-bar-x", idx), "close", (10.0, 10.0), 20.0, 0.65));
            }
            let bar_fill = (inner_w * smooth_item).clamp(0.0, inner_w);
            let track = div()
                .w(inner_w)
                .h(3.5)
                .radius(2.0)
                .bg(surface_hover())
                .clip()
                .child(div().w(bar_fill).h(3.5).radius(2.0).bg(if item.started { accent() } else { text_tertiary().with_alpha(0.35) }));
            let item_col = col()
                .w_full()
                .gap(3.0)
                .child(top)
                .child_if(!item.artist.is_empty(), || text_raw(item.artist.clone(), font(11.0, text_secondary()).lines(1)))
                .child(track);
            card = card.child(item_col);
        }
        if remaining > 0 {
            card = card.child(text(crate::i18n::tr(format!("+{remaining} more in queue").into()), font(11.0, text_tertiary()).lines(1)));
        }
        if batch_total > 1 {
            let overall_fill = (inner_w * smooth_overall).clamp(0.0, inner_w);
            let overall_track = div()
                .w(inner_w)
                .h(3.0)
                .radius(1.5)
                .bg(surface_hover())
                .clip()
                .child(div().w(overall_fill).h(3.0).radius(1.5).bg(accent().with_alpha(0.85)));
            card = card.child(overall_track);
        }
    } else {
        let subtitle = if failed > 0 && completed == 0 {
            crate::i18n::tr(format!("{failed} failed — try again later").into()).into_owned()
        } else if batch_total <= 1 {
            last_title.unwrap_or_else(|| crate::i18n::tr_str("Ready for offline playback").to_string())
        } else {
            crate::i18n::tr_str("Ready for offline playback").to_string()
        };
        card = card.child(text_raw(subtitle, font(12.0, text_secondary()).lines(1)));
    }

    let extra = (if remaining > 0 { 22.0 } else { 0.0 }) + (if batch_total > 1 && is_active { 12.0 } else { 0.0 });
    let est_h = if is_active { 68.0 + shown.len() as f32 * 48.0 + extra } else { 80.0 };
    let area_h = est_h.min((bounds.h - 28.0).max(76.0));
    let rect = Rect::new(bounds.right() - card_w - 14.0, bounds.bottom() - area_h - 14.0, card_w, area_h);
    let container: El<'_> = col().w_full().h_full().justify_end().child(card);
    ui.render(scene, text_system, container, rect);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_and_batch_progress_lifecycle() {
        let mut st = DownloadBarState::default();
        assert!(!st.is_visible());

        st.on_queued("a".into(), "Song A".into(), "Art A".into());
        st.on_queued("b".into(), "Song B".into(), "Art B".into());
        assert!(st.is_visible());
        assert_eq!(st.batch_total, 2);
        assert_eq!(st.overall_fraction(), 0.0);

        st.on_progress("a", 0.5, 512, Some(1024));
        assert!((st.overall_fraction() - 0.25).abs() < 1e-4);

        st.on_finished("a", true);
        assert_eq!(st.completed, 1);
        assert!(st.done_at.is_none());
        assert!((st.overall_fraction() - 0.5).abs() < 1e-4);

        st.on_finished("b", false);
        assert_eq!(st.completed, 1);
        assert_eq!(st.failed, 1);
        assert!((st.overall_fraction() - 0.5).abs() < 1e-4);
        assert_eq!(st.done_at, Some(None));
        assert!(st.is_visible());
        assert_eq!(st.last_title.as_deref(), Some("Song B"));

        st.clear();
        assert!(!st.is_visible());
        assert_eq!(st.batch_total, 0);
        assert_eq!(st.completed, 0);
        assert_eq!(st.failed, 0);
        assert!(st.last_title.is_none());
    }

    #[test]
    fn halted_batch_removes_cancelled_without_counting_failed() {
        let mut st = DownloadBarState::default();
        for id in ["a", "b", "c", "d"] {
            st.on_queued(id.into(), id.into(), "Art".into());
        }
        st.on_finished("a", false);
        st.on_finished("b", false);
        st.on_finished("c", false);
        st.on_halted(&["d".to_string()]);
        assert_eq!(st.completed, 0);
        assert_eq!(st.failed, 3);
        assert_eq!(st.overall_fraction(), 0.0);
        assert_eq!(st.done_at, Some(None));
        assert!(st.items.is_empty());
    }

    #[test]
    fn sorted_items_puts_started_before_queued_in_order() {
        let mut st = DownloadBarState::default();
        st.on_queued("q1".into(), "First".into(), "A".into());
        st.on_queued("q2".into(), "Second".into(), "B".into());
        st.on_queued("q3".into(), "Third".into(), "C".into());
        st.on_progress("q3", 0.2, 100, Some(500));
        st.on_progress("q2", 0.6, 300, Some(500));

        let order: Vec<String> = st.sorted_items().into_iter().map(|i| i.song_id).collect();
        assert_eq!(order, vec!["q2", "q3", "q1"]);
    }
}
