// the pages that fill the main area, one file each, and what they need to ask for covers while they build

pub mod artist;
pub mod artwork;
pub mod collection;
pub mod filter_bar;
pub mod hero;
pub mod home;
pub mod insights;
pub mod library;
pub mod local;
pub mod search;
pub mod sections;
pub mod shelves;

use crate::backend::{Backend, CollectionId};
use crate::gfx::ImageId;
use crate::images::Images;
use crate::theme::{bold, accent, accent_ink, border_glass, border_subtle, glass_tint, panel, pill_active, surface, surface_hover, text_color, GLASS_BLUR, GLASS_SATURATION};
use crate::transport::play_glyph;
use crate::ui::{div, icon, row, text, El, Id, Ui};
use crate::widgets::{bounce, hover};
use natki_core::youtube::models::{SongItem, YTItem};

// playback state handed to detail/list pages so header Play/Pause and Shuffle reflect the live queue
#[derive(Clone, Copy, Default)]
pub struct PagePlayback<'a> {
    pub playing_id: Option<&'a str>,
    pub sounding: bool,
    pub shuffle: bool,
}

// shared monochrome Play/Pause pill across collection, local, artist, and library headers
pub fn play_pause_pill<'a>(ui: &mut Ui, me: Id, sounding: bool, idle_label: &'static str, height: f32) -> El<'a> {
    play_pause_pill_interactive(ui, Some(me), sounding, idle_label, height)
}

// same pill, optionally non-interactive while fading in so early scroll frames never steal clicks from the hero
pub fn play_pause_pill_interactive<'a>(ui: &mut Ui, me: Option<Id>, sounding: bool, idle_label: &'static str, height: f32) -> El<'a> {
    let lit = me.map_or(0.0, |id| hover(ui, id));
    let press = me.map_or(1.0, |id| bounce(ui, id, 1.0, 0.95));
    let px = if height <= 30.0 { 12.0 } else { 16.0 };
    let mut el = row()
        .h(height)
        .px(px)
        .gap(6.0)
        .no_shrink()
        .align_center()
        .radius(height * 0.5)
        .bg(accent().with_alpha(0.92 + 0.08 * lit))
        .scale(press);
    if let Some(id) = me {
        el = el.id(id).child(play_glyph(ui, id, sounding, (12.0, 14.0), accent_ink()));
    } else {
        el = el.child(icon(if sounding { "pause" } else { "play" }, 11.0, accent_ink()));
    }
    el.child(text(if sounding { "Pause" } else { idle_label }, bold(if height <= 30.0 { 12.5 } else { 13.0 }, accent_ink())))
}

// shared monochrome Shuffle pill with a crisp white dot when shuffle is active for this list
pub fn shuffle_pill<'a>(ui: &mut Ui, me: Id, active: bool, height: f32) -> El<'a> {
    shuffle_pill_interactive(ui, Some(me), active, height)
}

pub fn shuffle_pill_interactive<'a>(ui: &mut Ui, me: Option<Id>, active: bool, height: f32) -> El<'a> {
    let lit = me.map_or(0.0, |id| hover(ui, id));
    let act_t = me.map_or(if active { 1.0 } else { 0.0 }, |id| ui.active_t(id, active));
    let press = me.map_or(1.0, |id| bounce(ui, id, 1.0, 0.94));
    let px = if height <= 30.0 { 11.0 } else { 14.0 };
    let mut el = row()
        .h(height)
        .px(px)
        .gap(6.0)
        .no_shrink()
        .radius(height * 0.5)
        .align_center()
        .bg(surface().lerp(surface_hover(), lit).lerp(pill_active(), act_t))
        .stroke(1.0, border_subtle().lerp(border_glass(), act_t))
        .scale(press)
        .child(icon("shuffle", if height <= 30.0 { 13.0 } else { 14.0 }, text_color()))
        .child(text("Shuffle", bold(if height <= 30.0 { 12.5 } else { 13.0 }, text_color())))
        .child_if(act_t > 0.01, || div().size(4.0, 4.0).no_shrink().radius(2.0).bg(accent().with_alpha(act_t)));
    if let Some(id) = me {
        el = el.id(id);
    }
    el
}

// monochrome heart emblem for Liked songs so its header never borrows track #1's unrelated cover art
pub fn liked_heart_cover<'a>(size: f32, radius: f32) -> El<'a> {
    row()
        .size(size, size)
        .no_shrink()
        .radius(radius)
        .center()
        .bg_vertical(surface_hover().lerp(surface(), 0.45), surface())
        .stroke(1.0, border_subtle())
        .child(icon("heartFilled", (size * 0.38).clamp(13.0, 64.0), text_color()))
}

pub const STICKY_HEADER_H: f32 = 52.0;
pub const STICKY_COMPACT_H: f32 = 44.0;
pub const STICKY_TAB_PAD_TOP: f32 = 6.0;
pub const STICKY_TAB_PAD_BOTTOM: f32 = 10.0;
pub const STICKY_SUB_PAD_TOP: f32 = 0.0;
pub const STICKY_SUB_PAD_BOTTOM: f32 = 10.0;

// computes visible [start, end) slice and exact top/bottom spacer heights for a fixed-row-height list inside a scroll view
pub fn virtual_row_range(
    scroll_rect: Option<crate::gfx::Rect>,
    list_rect: Option<crate::gfx::Rect>,
    total: usize,
    row_h: f32,
    gap: f32,
    overscan: usize,
) -> (usize, usize, f32, f32) {
    if total == 0 {
        return (0, 0, 0.0, 0.0);
    }
    let stride = row_h + gap;
    let (start, end) = match (scroll_rect, list_rect) {
        (Some(sr), Some(lr)) if sr.h > 1.0 => {
            let vis_top = sr.y - lr.y;
            let vis_bot = sr.bottom() - lr.y;
            let s = ((vis_top / stride).floor() as isize - overscan as isize).clamp(0, total as isize) as usize;
            let e = ((vis_bot / stride).ceil() as isize + overscan as isize).clamp(s as isize, total as isize) as usize;
            (s, e)
        }
        _ => (0, total.min(32)),
    };
    let top = if start > 0 { (start as f32 * stride - gap).max(0.0) } else { 0.0 };
    let bot = if end < total { ((total - end) as f32 * stride - gap).max(0.0) } else { 0.0 };
    (start, end, top, bot)
}

// scroll offsets where (1) the tab bar docks below compact header + top pad and (2) the secondary toolbar docks cleanly with 0px jump regardless of wrapping
pub fn tab_sticky_thresholds(frame_top: f32) -> (f32, f32) {
    let tab = (frame_top + STICKY_HEADER_H + 16.0 - (STICKY_COMPACT_H + STICKY_TAB_PAD_TOP)).max(16.0);
    let sub = (tab + 14.0 - (STICKY_TAB_PAD_BOTTOM + STICKY_SUB_PAD_TOP)).max(tab);
    (tab, sub)
}

// returns Some(animated_height) while any docked sticky section is still expanding, or None once settled to full height
pub fn sticky_expanding_height(base_h: f32, sections: &[(bool, f32, f32)]) -> Option<f32> {
    let mut animating = false;
    let mut h = base_h;
    for &(active, sec_h, t) in sections {
        if active {
            if t < 0.999 {
                animating = true;
            }
            h += sec_h * t.clamp(0.0, 1.0);
        }
    }
    animating.then_some(h)
}

// single unified frosted-glass backdrop and bottom hairline for multi-row sticky headers (prevents horizontal blur seams)
pub fn sticky_glass_layers<'a>(glass: bool, opacity: f32, expanding_h: Option<f32>) -> (El<'a>, El<'a>) {
    let (mut bg, line) = match expanding_h {
        Some(h) => {
            let h = h.max(1.0);
            (
                div().absolute(Some(0.0), Some(0.0), None, Some(0.0)).h(h),
                div().absolute(Some((h - 1.0).max(0.0)), Some(0.0), None, Some(0.0)).h(1.0),
            )
        }
        None => (
            div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
            div().absolute(None, Some(0.0), Some(0.0), Some(0.0)).h(1.0),
        ),
    };
    bg = bg.bg(if glass { glass_tint() } else { panel() }).opacity(opacity);
    if glass {
        bg = bg.glass(GLASS_BLUR, GLASS_SATURATION);
    }
    (bg, line.bg(border_subtle()).opacity(opacity))
}

// smoothstep 0..1 progress driven purely by scroll offset (0 FPS at rest, reversible both directions)
pub fn sticky_progress(scroll_y: f32, start: f32, span: f32, animations: bool) -> f32 {
    if !animations {
        return if scroll_y >= start + span { 1.0 } else { 0.0 };
    }
    let t = ((scroll_y - start) / span.max(1.0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// a song lifted out of a list while it moves
pub(crate) struct DragOverlayArgs<'a> {
    pub(crate) frame: &'a shelves::Frame,
    pub(crate) area: crate::gfx::Rect,
    pub(crate) width: f32,
    pub(crate) drag: &'a crate::ui::Reorder,
    pub(crate) animations: bool,
    pub(crate) glass: bool,
}

#[cfg(test)]
mod tests {
    use super::{
        sticky_expanding_height, sticky_progress, tab_sticky_thresholds, STICKY_COMPACT_H, STICKY_HEADER_H,
        STICKY_SUB_PAD_TOP, STICKY_TAB_PAD_BOTTOM, STICKY_TAB_PAD_TOP,
    };

    #[test]
    fn sticky_progress_eases_smoothly_and_respects_reduced_motion() {
        assert_eq!(sticky_progress(50.0, 100.0, 60.0, true), 0.0);
        assert_eq!(sticky_progress(100.0, 100.0, 60.0, true), 0.0);
        assert!((sticky_progress(130.0, 100.0, 60.0, true) - 0.5).abs() < 1e-5);
        let early = sticky_progress(115.0, 100.0, 60.0, true);
        assert!(early > 0.0 && early < 0.25, "smoothstep should ease in gently, got {early}");
        assert_eq!(sticky_progress(160.0, 100.0, 60.0, true), 1.0);
        assert_eq!(sticky_progress(240.0, 100.0, 60.0, true), 1.0);

        assert_eq!(sticky_progress(159.0, 100.0, 60.0, false), 0.0);
        assert_eq!(sticky_progress(160.0, 100.0, 60.0, false), 1.0);
    }

    #[test]
    fn tab_sticky_thresholds_align_with_zero_pixel_handoff() {
        for frame_top in [40.0, 20.0] {
            let (tab_at, sub_at) = tab_sticky_thresholds(frame_top);
            let tab_screen_y = frame_top + STICKY_HEADER_H + 16.0 - tab_at;
            let docked_tab_y = STICKY_COMPACT_H + STICKY_TAB_PAD_TOP;
            assert!((tab_screen_y - docked_tab_y).abs() < 1e-4, "tab handoff mismatch at frame_top={frame_top}");
            for bar_h in [38.0, 84.0] {
                let sub_screen_y = frame_top + STICKY_HEADER_H + 16.0 + bar_h + 14.0 - sub_at;
                let docked_sub_y = STICKY_COMPACT_H + STICKY_TAB_PAD_TOP + bar_h + STICKY_TAB_PAD_BOTTOM + STICKY_SUB_PAD_TOP;
                assert!((sub_screen_y - docked_sub_y).abs() < 1e-4, "sub handoff mismatch at frame_top={frame_top}, bar_h={bar_h}");
            }
        }
    }

    #[test]
    fn sticky_expanding_height_grows_smoothly_and_settles_to_full() {
        assert_eq!(sticky_expanding_height(44.0, &[]), None);
        assert_eq!(sticky_expanding_height(44.0, &[(false, 50.0, 0.2)]), None);
        assert_eq!(sticky_expanding_height(44.0, &[(true, 50.0, 1.0), (true, 40.0, 0.999)]), None);
        assert_eq!(sticky_expanding_height(44.0, &[(true, 50.0, 0.5)]), Some(69.0));
        assert_eq!(sticky_expanding_height(44.0, &[(true, 50.0, 1.0), (true, 40.0, 0.25)]), Some(104.0));
    }

    #[test]
    fn virtual_row_range_preserves_exact_total_height_across_boundaries() {
        use super::virtual_row_range;
        use crate::gfx::Rect;
        assert_eq!(virtual_row_range(None, None, 0, 48.0, 2.0, 8), (0, 0, 0.0, 0.0));
        let sr = Rect::new(0.0, 100.0, 800.0, 500.0);
        let total = 360usize;
        let row_h = 48.0;
        let gap = 2.0;
        let full_h = total as f32 * row_h + (total - 1) as f32 * gap;
        for list_y in [100.0, -500.0, -9000.0, -17500.0] {
            let lr = Rect::new(0.0, list_y, 800.0, full_h);
            let (s, e, top, bot) = virtual_row_range(Some(sr), Some(lr), total, row_h, gap, 8);
            assert!(s <= e && e <= total);
            let mid_h = if e > s { (e - s) as f32 * row_h + (e - s - 1) as f32 * gap } else { 0.0 };
            let sep = (if top > 0.0 && mid_h > 0.0 { gap } else { 0.0 })
                + (if bot > 0.0 && (mid_h > 0.0 || top > 0.0) { gap } else { 0.0 });
            assert!(((top + mid_h + bot + sep) - full_h).abs() < 0.01, "height mismatch at list_y={list_y}: s={s} e={e} top={top} mid={mid_h} bot={bot}");
        }
        let (s, e, top, bot) = virtual_row_range(None, None, 120, row_h, gap, 8);
        assert_eq!((s, e, top), (0, 32, 0.0));
        assert!(bot > 0.0);
    }
}

// handed to a page while it builds, covers on demand and the song someone clicked, if any
pub struct Covers<'c> {
    pub images: &'c mut Images,
    pub backend: &'c Backend,
    pub scale: f32,
    pub picked: Option<SongItem>,
    pub opened: Option<Opened>,
    // a song, album, playlist or artist someone right-clicked (or pressed its more button on), for its sheet
    pub menu: Option<YTItem>,
    // an artist someone clicked, their channel id and name
    pub artist: Option<(String, String)>,
    // a genre row's header someone clicked, its browse id, params and name
    pub category: Option<(String, Option<String>, String)>,
}

impl<'c> Covers<'c> {
    pub fn new(images: &'c mut Images, backend: &'c Backend, scale: f32) -> Self {
        Self { images, backend, scale, picked: None, opened: None, menu: None, artist: None, category: None }
    }

    // everything someone asked for while the page was built, handed back once it's drawn
    pub fn take(&mut self) -> Picks {
        Picks { picked: self.picked.take(), opened: self.opened.take(), menu: self.menu.take(), artist: self.artist.take(), category: self.category.take() }
    }

    // what an item does when clicked, songs play, albums and playlists open, artists open their page
    pub fn activate(&mut self, item: &YTItem) {
        match item {
            YTItem::Song(song) => self.picked = Some(song.clone()),
            YTItem::Artist(a) => self.artist = Some((a.id.clone(), a.title.clone())),
            other => self.opened = opens(other),
        }
    }

    pub fn get(&mut self, url: &str, w: f32, h: f32) -> Option<ImageId> {
        self.images.get(self.backend, url, w, h, self.scale)
    }

    pub fn get_fit(&mut self, url: &str, max_w: f32, max_h: f32) -> Option<(ImageId, f32)> {
        self.images.get_fit(self.backend, url, max_w, max_h, self.scale)
    }
}

// what the shell follows up on after a page is drawn
#[derive(Default)]
pub struct Picks {
    pub picked: Option<SongItem>,
    pub opened: Option<Opened>,
    pub menu: Option<YTItem>,
    pub artist: Option<(String, String)>,
    pub category: Option<(String, Option<String>, String)>,
}

impl Picks {
    pub fn any(&self) -> bool {
        self.picked.is_some() || self.opened.is_some() || self.artist.is_some() || self.category.is_some()
    }
}

// an album or playlist someone clicked, with what its page can show before the rest loads
#[derive(Clone, Debug)]
pub struct Opened {
    pub id: CollectionId,
    pub title: String,
    pub cover: Option<String>,
}

// what clicking an item opens, albums and playlists get a page while songs and artists go through the covers' activate
pub fn opens(item: &YTItem) -> Option<Opened> {
    match item {
        YTItem::Album(a) => Some(Opened { id: CollectionId::Album(a.browse_id.clone()), title: a.title.clone(), cover: Some(a.thumbnail.clone()) }),
        YTItem::Playlist(p) => Some(Opened { id: CollectionId::Playlist(p.id.clone()), title: p.title.clone(), cover: p.thumbnail.clone() }),
        _ => None,
    }
}
