// shared song filtering, ascending/descending sorting, liquid droplet filter chips, and sort popover

use crate::gfx::{Color, Rect};
use crate::theme::{
    accent, accent_ink, bold, border_glass, border_subtle, font, glass_tint, panel, pill_active, surface, surface_hover, text_color, text_secondary,
    text_tertiary, GLASS_BLUR, GLASS_SATURATION,
};
use crate::ui::{col, droplet, icon, id_at, row, sub, text, text_raw, DropletStyle, El, Id, Ui};
use crate::widgets::{bounce, hover, text_field, TextFieldOpts};
use natki_core::youtube::models::SongItem;
use natki_core::youtube::search::fold_phrase;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SongSort {
    #[default]
    Custom,
    Title,
    Artist,
    Album,
    Duration,
}

impl SongSort {
    pub const ALL: [Self; 5] = [Self::Custom, Self::Title, Self::Artist, Self::Album, Self::Duration];

    pub fn label(self) -> &'static str {
        match self {
            Self::Custom => "Custom order",
            Self::Title => "Title",
            Self::Artist => "Artist",
            Self::Album => "Album",
            Self::Duration => "Duration",
        }
    }

    pub fn label_with_default(self, default_label: &'static str) -> &'static str {
        match self {
            Self::Custom => default_label,
            other => other.label(),
        }
    }
}

pub fn song_matches_query(song: &SongItem, query_folded: &str) -> bool {
    if query_folded.is_empty() {
        return true;
    }
    if fold_phrase(&song.title).contains(query_folded) {
        return true;
    }
    if song.artists.iter().any(|a| fold_phrase(&a.name).contains(query_folded)) {
        return true;
    }
    song.album.as_ref().is_some_and(|al| fold_phrase(&al.name).contains(query_folded))
}

pub fn sort_song_indices(songs: &[SongItem], indices: &mut [usize], sort: SongSort, desc: bool) {
    match sort {
        SongSort::Custom => {
            if desc {
                indices.reverse();
            }
        }
        SongSort::Title => {
            indices.sort_by(|&a, &b| fold_phrase(&songs[a].title).cmp(&fold_phrase(&songs[b].title)));
            if desc {
                indices.reverse();
            }
        }
        SongSort::Artist => {
            indices.sort_by(|&a, &b| {
                fold_phrase(&songs[a].artist_names())
                    .cmp(&fold_phrase(&songs[b].artist_names()))
                    .then_with(|| fold_phrase(&songs[a].title).cmp(&fold_phrase(&songs[b].title)))
            });
            if desc {
                indices.reverse();
            }
        }
        SongSort::Album => {
            indices.sort_by(|&a, &b| {
                let alb_a = songs[a].album.as_ref().map(|al| fold_phrase(&al.name)).unwrap_or_default();
                let alb_b = songs[b].album.as_ref().map(|al| fold_phrase(&al.name)).unwrap_or_default();
                match (alb_a.is_empty(), alb_b.is_empty()) {
                    (true, false) => std::cmp::Ordering::Greater,
                    (false, true) => std::cmp::Ordering::Less,
                    (true, true) => fold_phrase(&songs[a].title).cmp(&fold_phrase(&songs[b].title)),
                    (false, false) => {
                        let ord = alb_a.cmp(&alb_b).then_with(|| fold_phrase(&songs[a].title).cmp(&fold_phrase(&songs[b].title)));
                        if desc { ord.reverse() } else { ord }
                    }
                }
            });
        }
        SongSort::Duration => {
            indices.sort_by(|&a, &b| match (songs[a].duration, songs[b].duration) {
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, None) => fold_phrase(&songs[a].title).cmp(&fold_phrase(&songs[b].title)),
                (Some(da), Some(db)) => {
                    let ord = da.cmp(&db).then_with(|| fold_phrase(&songs[a].title).cmp(&fold_phrase(&songs[b].title)));
                    if desc { ord.reverse() } else { ord }
                }
            });
        }
    }
}

pub fn filter_chips<'a>(ui: &mut Ui, group_id: Id, chip_prefix: &'static str, labels: &[&'static str], active_idx: Option<usize>) -> El<'a> {
    let chip_drop = droplet(ui, group_id, active_idx.map(|i| id_at(chip_prefix, i)), None, DropletStyle::pill(15.0));
    let mut chips = row().wrap().align_center().gap(6.0).child(chip_drop.layer);
    for (k, &label) in labels.iter().enumerate() {
        let chip_id = id_at(chip_prefix, k);
        let on = active_idx == Some(k);
        let on_t = ui.active_t(chip_id, on);
        let lit = hover(ui, chip_id);
        let press = bounce(ui, chip_id, 1.0, 0.96);
        let bg = if on && !chip_drop.active_drawn {
            pill_active()
        } else if on {
            Color::TRANSPARENT
        } else {
            surface().lerp(surface_hover(), lit).with_alpha(1.0 - on_t)
        };
        let stroke_c = if on && !chip_drop.active_drawn {
            border_subtle()
        } else if on {
            Color::TRANSPARENT
        } else {
            border_subtle().with_alpha(border_subtle().a * (1.0 - on_t))
        };
        chips = chips.child(
            row()
                .id(chip_id)
                .h(30.0)
                .px(12.0)
                .radius(15.0)
                .center()
                .no_shrink()
                .bg(bg)
                .stroke(1.0, stroke_c)
                .scale(press)
                .child(text(label, bold(12.5, text_secondary().lerp(text_color(), on_t.max(lit * 0.5))))),
        );
    }
    chips
}

// only shown while actively narrowing a list so unfiltered views never display noisy "94 / 94"
pub fn count_badge<'a>(ui: &mut Ui, badge_id: Id, shown: usize, total: usize) -> Option<El<'a>> {
    let vis = ui.flag(badge_id, shown < total, if ui.animations { 0.18 } else { 0.0 });
    (vis > 0.01).then(|| text_raw(format!("{shown} / {total}"), font(11.5, text_tertiary()).tabular()).no_shrink().opacity(vis))
}

fn sort_pill<'a>(ui: &mut Ui, me: Id, label: &'static str, non_default: bool, desc: bool, menu_open: bool) -> El<'a> {
    let lit_on = non_default || menu_open;
    let sort_t = ui.active_t(me, lit_on);
    let sort_lit = hover(ui, me);
    let sort_press = bounce(ui, me, 1.0, 0.96);
    let sort_fg = text_secondary().lerp(text_color(), sort_t.max(sort_lit * 0.5));
    row()
        .id(me)
        .h(30.0)
        .px(12.0)
        .gap(5.0)
        .radius(15.0)
        .center()
        .no_shrink()
        .bg(surface().lerp(surface_hover(), sort_lit).lerp(pill_active(), sort_t))
        .stroke(1.0, border_subtle())
        .scale(sort_press)
        .child(text(label, bold(12.0, sort_fg)))
        .child_if(non_default, || text_raw(if desc { "↓" } else { "↑" }, bold(11.5, accent())))
        .child(icon("list", 13.0, sort_fg))
}

// how one list is ordered, with the menu it's picked from
#[derive(Clone, Copy, Debug, Default)]
pub struct ListSort<S> {
    pub by: S,
    pub desc: bool,
    pub menu_open: bool,
}

impl<S: Copy + PartialEq + Default> ListSort<S> {
    pub fn is_default(&self) -> bool {
        self.by == S::default() && !self.desc
    }

    // the pill opens and closes the menu, and picking the same order again turns it around
    pub fn listen(&mut self, ui: &Ui, pill: Id, all: &[S]) {
        if ui.clicked(pill) {
            self.menu_open = !self.menu_open;
        } else if self.menu_open {
            if ui.clicked(sort_part(pill, SORT_ASC)) {
                self.desc = false;
            } else if ui.clicked(sort_part(pill, SORT_DESC)) {
                self.desc = true;
            } else if let Some(k) = (0..all.len()).find(|&k| ui.clicked(sort_part(pill, SORT_OPTIONS + k as u64))) {
                if all[k] == self.by {
                    self.desc = !self.desc;
                } else {
                    *self = Self { by: all[k], desc: false, menu_open: false };
                }
            } else if ui.input.escape || (ui.input.pressed && !ui.pointer_in(sort_part(pill, SORT_MENU)) && !ui.pointer_in(pill)) {
                self.menu_open = false;
            }
        }
    }

    pub fn pill<'a>(&self, ui: &mut Ui, me: Id, label: &'static str) -> El<'a> {
        sort_pill(ui, me, label, !self.is_default(), self.desc, self.menu_open)
    }

    pub fn menu<'a>(&self, ui: &mut Ui, pill: Id, all: &[S], label: impl Fn(S) -> &'static str, place: SortMenuPlace) -> Option<El<'a>> {
        let options: Vec<&'static str> = all.iter().map(|&o| label(o)).collect();
        let active_idx = all.iter().position(|&o| o == self.by).unwrap_or(0);
        sort_popover(ui, pill, SortMenuSpec { options: &options, active_idx, desc: self.desc, open: self.menu_open && place.shown, place })
    }
}

// a list narrowed by words, by one chip and by an order
#[derive(Clone, Debug, Default)]
pub struct ListTools<F, S> {
    pub query: String,
    pub filter: F,
    pub sort: ListSort<S>,
}

impl<F: Copy + PartialEq + Default, S: Copy + PartialEq + Default> ListTools<F, S> {
    pub fn is_default(&self) -> bool {
        self.query.trim().is_empty() && self.filter == F::default() && self.sort.is_default()
    }

    // a second press on the lit chip goes back to everything, and so does a chip that isn't offered any more
    pub fn listen_chips(&mut self, ui: &Ui, prefix: &str, offered: &[F]) {
        for (k, &chip) in offered.iter().enumerate() {
            if ui.clicked(id_at(prefix, k)) {
                self.filter = if self.filter == chip { F::default() } else { chip };
            }
        }
        if !offered.contains(&self.filter) {
            self.filter = F::default();
        }
    }
}

pub fn search_field<'a>(ui: &mut Ui, me: Id, query: &mut String, placeholder: &'static str, width: f32) -> El<'a> {
    let opts = TextFieldOpts {
        placeholder,
        max_len: 80,
        height: 32.0,
        radius: 16.0,
        px: 12.0,
        icon_size: 13.0,
        icon: Some("search"),
        clearable: false,
        ..TextFieldOpts::default()
    };
    text_field(ui, me, query, opts).0.w(width).no_shrink()
}

// nothing matches, with the way back to the whole list
pub fn no_matches<'a>(ui: &mut Ui, reset: Id, words: &'static str) -> El<'a> {
    let lit = hover(ui, reset);
    row().gap(10.0).align_center().child(text(words, font(14.0, text_tertiary()))).child(
        row()
            .id(reset)
            .h(28.0)
            .px(12.0)
            .radius(14.0)
            .center()
            .no_shrink()
            .bg(surface().lerp(surface_hover(), lit))
            .stroke(1.0, border_subtle())
            .child(text("Show all", bold(12.0, text_color()))),
    )
}

// everything in a sort menu goes by the pill that opens it
const SORT_MENU: u64 = 1;
const SORT_OPEN: u64 = 2;
const SORT_DROP: u64 = 3;
const SORT_DIR_DROP: u64 = 4;
const SORT_ASC: u64 = 5;
const SORT_DESC: u64 = 6;
const SORT_OPTIONS: u64 = 16;

fn sort_part(pill: Id, part: u64) -> Id {
    sub(pill, part)
}

pub struct SortMenuPlace {
    pub shown: bool,
    pub width: f32,
    pub area: Rect,
    pub fallback_pos: (f32, f32),
    pub animations: bool,
    pub glass: bool,
}

struct SortMenuSpec<'a> {
    options: &'a [&'static str],
    active_idx: usize,
    desc: bool,
    open: bool,
    place: SortMenuPlace,
}

fn sort_popover<'a>(ui: &mut Ui, pill: Id, spec: SortMenuSpec<'_>) -> Option<El<'a>> {
    let menu_t = ui.flag(sort_part(pill, SORT_OPEN), spec.open, if spec.place.animations { 0.16 } else { 0.0 });
    if menu_t <= 0.005 {
        return None;
    }
    let est_h = (60.0 + spec.options.len() as f32 * 36.0).max(160.0);
    let trigger_rect = ui.rect(pill);
    let (menu_top, menu_left) = match trigger_rect {
        Some(r) => (
            (r.bottom() - spec.place.area.y + 6.0).clamp(8.0, (spec.place.area.h - est_h).max(8.0)),
            (r.right() - spec.place.area.x - spec.place.width).clamp(8.0, (spec.place.area.w - spec.place.width - 8.0).max(8.0)),
        ),
        None => spec.place.fallback_pos,
    };

    let dir_active = if spec.desc { sort_part(pill, SORT_DESC) } else { sort_part(pill, SORT_ASC) };
    let dir_drop = droplet(ui, sort_part(pill, SORT_DIR_DROP), Some(dir_active), None, DropletStyle::accent(999.0));
    let dir_btn = |ui: &mut Ui, btn_id: Id, glyph: &'static str, on: bool| -> El<'static> {
        let on_t = ui.active_t(btn_id, on);
        let lit = hover(ui, btn_id);
        let bg = if on && !dir_drop.active_drawn {
            accent()
        } else if on {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha(lit * (1.0 - on_t))
        };
        row()
            .id(btn_id)
            .size(24.0, 22.0)
            .radius(999.0)
            .center()
            .bg(bg)
            .child(text_raw(glyph, bold(11.5, text_secondary().lerp(accent_ink(), on_t))))
    };
    let dir_switch = row()
        .p(2.0)
        .gap(2.0)
        .radius(999.0)
        .bg(surface())
        .stroke(1.0, border_subtle())
        .child(dir_drop.layer)
        .child(dir_btn(ui, sort_part(pill, SORT_ASC), "↑", !spec.desc))
        .child(dir_btn(ui, sort_part(pill, SORT_DESC), "↓", spec.desc));

    let opt_drop = droplet(ui, sort_part(pill, SORT_DROP), Some(sort_part(pill, SORT_OPTIONS + spec.active_idx as u64)), None, DropletStyle::subtle(8.0));
    let mut opt_col = col().w_full().gap(2.0).child(opt_drop.layer);
    for (k, &label) in spec.options.iter().enumerate() {
        let opt_id = sort_part(pill, SORT_OPTIONS + k as u64);
        let active = k == spec.active_idx;
        let act_t = ui.active_t(opt_id, active);
        let lit = hover(ui, opt_id);
        let bg = if active && !opt_drop.active_drawn {
            pill_active()
        } else if active {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha(lit * (1.0 - act_t))
        };
        opt_col = opt_col.child(
            row()
                .id(opt_id)
                .w_full()
                .h(34.0)
                .px(10.0)
                .radius(8.0)
                .justify_between()
                .align_center()
                .bg(bg)
                .child(text(label, if active { bold(13.0, text_color().lerp(accent(), act_t)) } else { font(13.0, text_secondary().lerp(text_color(), lit * 0.6)) }))
                .child_if(act_t > 0.01, || icon("check", 13.0, accent().with_alpha(act_t))),
        );
    }

    let mut menu = col()
        .id(sort_part(pill, SORT_MENU))
        .absolute(Some(menu_top), None, None, Some(menu_left))
        .w(spec.place.width)
        .p(6.0)
        .gap(4.0)
        .radius(12.0)
        .bg(if spec.place.glass { glass_tint() } else { panel() })
        .stroke(1.0, border_glass())
        .shadow(12.0, 32.0, Color::BLACK.with_alpha(0.5 * menu_t))
        .opacity(menu_t)
        .scale(0.95 + 0.05 * menu_t)
        .offset(0.0, -6.0 * (1.0 - menu_t))
        .child(
            row()
                .w_full()
                .px(6.0)
                .py(2.0)
                .align_center()
                .justify_between()
                .child(text("Sort by", bold(11.0, text_tertiary())))
                .child(dir_switch),
        )
        .child(opt_col);
    if spec.place.glass {
        menu = menu.glass(GLASS_BLUR, GLASS_SATURATION);
    }
    Some(menu)
}

#[cfg(test)]
mod tests {
    use super::*;
    use natki_core::youtube::models::{AlbumRef, ArtistRef};

    fn make_song(id: &str, title: &str, artist: &str, album: Option<&str>, duration: Option<i64>) -> SongItem {
        SongItem {
            id: id.into(),
            title: title.into(),
            artists: vec![ArtistRef { name: artist.into(), id: None }],
            album: album.map(|n| AlbumRef { id: String::new(), name: n.into() }),
            duration,
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        }
    }

    #[test]
    fn song_matches_query_handles_vietnamese_diacritics() {
        let s = make_song("1", "Em Của Ngày Hôm Qua", "Sơn Tùng M-TP", Some("Tuyển Tập"), Some(230));
        assert!(song_matches_query(&s, ""));
        assert!(song_matches_query(&s, &fold_phrase("ngay hom qua")));
        assert!(song_matches_query(&s, &fold_phrase("son tung")));
        assert!(song_matches_query(&s, &fold_phrase("tuyen tap")));
        assert!(!song_matches_query(&s, &fold_phrase("no match")));
    }

    #[test]
    fn sort_song_indices_supports_asc_desc_and_keeps_missing_last() {
        let songs = vec![
            make_song("a", "Zebra", "Gamma", Some("Zed"), Some(200)),
            make_song("b", "Alpha", "Beta", None, None),
            make_song("c", "Middle", "Alpha", Some("Ace"), Some(120)),
        ];

        let mut idx = vec![0, 1, 2];
        sort_song_indices(&songs, &mut idx, SongSort::Custom, true);
        assert_eq!(idx, vec![2, 1, 0]);

        let mut idx = vec![0, 1, 2];
        sort_song_indices(&songs, &mut idx, SongSort::Title, false);
        assert_eq!(idx, vec![1, 2, 0]);
        sort_song_indices(&songs, &mut idx, SongSort::Title, true);
        assert_eq!(idx, vec![0, 2, 1]);

        let mut idx = vec![0, 1, 2];
        sort_song_indices(&songs, &mut idx, SongSort::Album, false);
        assert_eq!(idx, vec![2, 0, 1]);
        sort_song_indices(&songs, &mut idx, SongSort::Album, true);
        assert_eq!(idx, vec![0, 2, 1]);

        let mut idx = vec![0, 1, 2];
        sort_song_indices(&songs, &mut idx, SongSort::Duration, false);
        assert_eq!(idx, vec![2, 0, 1]);
        sort_song_indices(&songs, &mut idx, SongSort::Duration, true);
        assert_eq!(idx, vec![0, 2, 1]);
    }
}
