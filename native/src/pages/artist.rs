// an artist's page, apple music's moving banner (or its still, or youtube's) behind the round photo and name, about and latest release side by side, then the phone's sections

use super::sections::Look;
use super::shelves::{self, Frame};
use super::{play_pause_pill, play_pause_pill_interactive, shuffle_pill_interactive, sticky_progress, Covers, PagePlayback};
use crate::backend::ArtistData;
use natki_core::moving_covers::{apple_art, apple_art_format, ArtistEditorial};
use crate::gfx::{Color, Fill, ImageId, Rect};
use crate::theme::{bold, display, font, mono, accent, border_glass, border_subtle, GLASS_BLUR, GLASS_SATURATION, glass_tint, panel, pill_active, surface, surface_hover, text_color, text_secondary};
use crate::ui::{col, div, icon, id, image, paint, row, sub, text, text_raw, El, Id, Painter, Ui};
use crate::widgets::{bounce, hover};
use natki_core::youtube::models::{ArtistPage, SongItem, YTItem};

// artist shelves keep their scroll ids apart from home's
const SHELF_BASE: usize = 700;

pub struct ArtistView {
    pub id: String,
    pub name: String,
    pub loaded: Option<Result<ArtistData, String>>,
    // stored apart from loaded so apple music's logo, banner and bio never get dropped if they land before youtube
    pub apple: Option<ArtistEditorial>,
}

pub enum ArtistAction {
    None,
    Back,
    Retry,
    Play(Vec<SongItem>, bool),
    TogglePlay,
    ToggleShuffle,
    ToggleFollow,
    Radio,
    Open(YTItem),
}

pub struct ArtistViewArgs<'a> {
    pub frame: &'a Frame,
    pub area: Rect,
    pub live: Option<ImageId>,
    pub live_fade: f32,
    pub playback: PagePlayback<'a>,
    pub followed: bool,
    pub animations: bool,
    pub glass: bool,
}

impl ArtistView {
    pub fn new(id: String, name: String) -> Self {
        Self { id, name, loaded: None, apple: None }
    }

    pub fn editorial(&self) -> Option<&ArtistEditorial> {
        self.apple.as_ref().or_else(|| self.loaded.as_ref()?.as_ref().ok()?.apple.as_ref())
    }

    // the songs the play and shuffle buttons start
    pub fn songs(&self) -> Vec<SongItem> {
        let Some(Ok(data)) = &self.loaded else { return Vec::new() };
        artist_songs(&data.page)
    }

    // the link to the moving banner, if apple music or its fallback has one
    pub fn video(&self) -> Option<&str> {
        self.editorial()?.preferred_video()
    }

    // taller by most of what the player bar covers, so the way back and the picture don't meet
    pub fn hero_height(area_h: f32, lift: f32) -> f32 {
        (area_h * 0.34).clamp(240.0, 310.0) + lift * 0.8
    }

    // a still for behind the name, quantized so window resizes reuse the same cached banner
    fn still(&self, w: f32, h: f32) -> Option<String> {
        if let Some(t) = self.editorial().and_then(|a| a.preview_frame.as_deref().or(a.banner.as_deref())) {
            let rw = ((w * 2.0).ceil() as u32).div_ceil(128).saturating_mul(128).clamp(512, 1920);
            let rh = ((h * 2.0).ceil() as u32).div_ceil(128).saturating_mul(128).clamp(384, 1080);
            return Some(apple_art(t, rw, rh));
        }
        let Some(Ok(data)) = &self.loaded else { return None };
        data.page.banner.clone().or_else(|| data.page.artist.thumbnail.clone())
    }

    // apple's transparent artist name wordmark fitted cleanly without cropping, matching the phone's artist header
    fn logo(&self, covers: &mut Covers<'_>) -> Option<(ImageId, f32, f32)> {
        let apple = self.editorial()?;
        let tpl = apple.logo.as_deref()?;
        let hinted = apple.logo_aspect.unwrap_or(3.0).clamp(0.6, 12.0);
        let req_w = 900u32;
        let req_h = (req_w as f32 / hinted).round().max(1.0) as u32;
        let url = apple_art_format(tpl, req_w, req_h, "png");
        let max_w = 360.0f32;
        let max_h = 84.0f32;
        let (img, real_aspect) = covers.get_fit(&url, max_w, max_h)?;
        let aspect = real_aspect.clamp(0.6, 12.0);
        let (w, h) = if max_w / max_h > aspect { (max_h * aspect, max_h) } else { (max_w, max_w / aspect) };
        Some((img, w, h))
    }

    pub fn view<'a>(
        &'a self,
        ui: &mut Ui,
        covers: &mut Covers<'_>,
        args: ArtistViewArgs<'a>,
    ) -> (El<'a>, ArtistAction) {
        let ArtistViewArgs { frame, area, live, live_fade, playback, followed, animations, glass } = args;
        let mut action = ArtistAction::None;
        let songs = self.songs();
        let mine = playback.playing_id.is_some_and(|pid| songs.iter().any(|s| s.id == pid));
        let sounding_here = mine && playback.sounding;
        let shuffle_here = mine && playback.shuffle;

        if ui.clicked(id("artist-back")) || ui.clicked(id("artist-sticky-back")) {
            action = ArtistAction::Back;
        }
        if ui.clicked(id("artist-retry")) {
            action = ArtistAction::Retry;
        }
        if ui.clicked(id("artist-play")) || ui.clicked(id("artist-sticky-play")) {
            action = if mine { ArtistAction::TogglePlay } else { ArtistAction::Play(songs.clone(), false) };
        }
        if ui.clicked(id("artist-follow")) || ui.clicked(id("artist-sticky-follow")) {
            action = ArtistAction::ToggleFollow;
        }
        if ui.clicked(id("artist-shuffle")) || ui.clicked(id("artist-sticky-shuffle")) {
            action = if mine { ArtistAction::ToggleShuffle } else { ArtistAction::Play(songs, true) };
        }
        if ui.clicked(id("artist-radio")) {
            action = ArtistAction::Radio;
        }
        let hero_h = Self::hero_height(area.h, frame.lift);
        let scroll = ui.scroll_offset(id("artist"));
        // one size of picture whatever the bar covers, so moving it never asks for another
        let still_h = Self::hero_height(area.h, 0.0);
        let still = self.still(area.w, still_h).and_then(|url| covers.get(&url, area.w, still_h));
        let logo = self.logo(covers);
        let thumb = match &self.loaded {
            Some(Ok(d)) => d.page.artist.thumbnail.clone(),
            _ => None,
        };
        let photo = thumb.as_deref().and_then(|u| covers.get(u, 88.0, 88.0));

        // the picture moves subtly, and fades into panel beneath the name
        let backdrop = paint(move |p: &mut Painter<'_>, r: Rect| {
            let drift = scroll * 0.35;
            let pic = Rect::new(r.x, r.y + drift, r.w, r.h);
            p.scene.push_clip(r, 0.0);
            match (still, live) {
                (_, Some(video)) if live_fade > 0.999 => draw_cover(p, video, pic, 16.0 / 9.0, 1.0),
                (Some(s), video) => {
                    p.scene.image(s, pic, 0.0, 1.0);
                    if let Some(v) = video {
                        draw_cover(p, v, pic, 16.0 / 9.0, live_fade);
                    }
                }
                (None, Some(v)) => draw_cover(p, v, pic, 16.0 / 9.0, live_fade),
                (None, None) => p.scene.fill(pic, 0.0, surface()),
            }
            p.scene.fill(r, 0.0, Color::BLACK.with_alpha(0.28));
            p.scene.fill(r, 0.0, Fill::Linear { from: (0.0, r.y + r.h * 0.36), to: (0.0, r.bottom()), start: Color::TRANSPARENT, end: panel() });
            p.scene.pop_clip();
        })
        .absolute(Some(0.0), Some(0.0), None, Some(0.0))
        .h(hero_h);

        let (subscribers, listeners) = match &self.loaded {
            Some(Ok(d)) => (d.page.subscribers.clone(), d.page.monthly_listeners.clone()),
            _ => (None, None),
        };
        let line = [subscribers, listeners].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let avatar = match photo {
            Some(img) => image(img).size(88.0, 88.0).radius(44.0).stroke(1.5, border_glass()).shadow(8.0, 24.0, Color::BLACK.with_alpha(0.42)),
            None => row().size(88.0, 88.0).radius(44.0).center().bg(surface()).stroke(1.0, border_glass()).shadow(8.0, 24.0, Color::BLACK.with_alpha(0.32)).child(icon("artist", 30.0, text_secondary())),
        };
        let buttons = row()
            .gap(8.0)
            .align_center()
            .child(play_pause_pill(ui, id("artist-play"), sounding_here, "Play", 36.0))
            .child(follow_pill_interactive(ui, Some(id("artist-follow")), followed, 36.0))
            .child(shuffle_round(ui, "artist-shuffle", shuffle_here))
            .child(round(ui, "artist-radio", "radio"));
        let logo_fade = ui.flag(sub(id("artist-logo-fade"), id(&self.id)), logo.is_some(), 0.35);
        let heading = match logo {
            Some((img, lw, lh)) => image(img).size(lw, lh).no_shrink().opacity(logo_fade).margin(0.0, 0.0, 4.0, 0.0),
            None => text_raw(self.name.as_str(), display(38.0, text_color()).lines(2)),
        };
        let name_block = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(4.0)
            .child(avatar.margin(0.0, 0.0, 8.0, 0.0))
            .child(text_raw(crate::i18n::tr_str("Artist").to_uppercase(), mono(10.0, accent().with_alpha(0.85)).lines(1)))
            .child(heading)
            .child_if(!line.is_empty(), || text(line, mono(11.5, text_secondary()).lines(1)));
        let hero = div()
            .w_full()
            .h(hero_h)
            .no_shrink()
            .child(backdrop)
            .child(row().absolute(None, Some(frame.gutter), Some(20.0), Some(frame.content_x)).align_end().gap(16.0).child(name_block).child(buttons));

        let mut page = col().scroll_y(id("artist")).w_full().h_full().child(hero);
        match &self.loaded {
            None => page = page.child(text("Opening...", font(14.0, text_secondary())).margin(16.0, 0.0, 0.0, frame.content_x)),
            Some(Err(message)) => {
                let retry = pill(ui, "artist-retry", "update", "Try again");
                page = page.child(col().gap(12.0).pad(16.0, 0.0, 0.0, frame.content_x).child(text(crate::i18n::tr(message.clone().into()), font(14.0, text_secondary()))).child(retry));
            }
            Some(Ok(data)) => {
                page = page.child(self.cards(ui, covers, data, frame, &mut action));
                for (i, section) in data.page.sections.iter().enumerate() {
                    if section.items.is_empty() {
                        continue;
                    }
                    page = page.child(shelves::shelf(ui, covers, section, Look::Auto, SHELF_BASE + i, frame, None));
                }
                page = page.child(div().h(frame.bottom));
            }
        }
        let sticky_t = sticky_progress(scroll, (hero_h - 116.0 - frame.lift).max(20.0), 64.0, animations);
        let back_alpha = (1.0 - sticky_t * 1.4).clamp(0.0, 1.0);
        let floating_back = (back_alpha > 0.01).then(|| {
            let back_me = id("artist-back");
            let lit = if back_alpha >= 0.35 { hover(ui, back_me) } else { 0.0 };
            let mut btn = row()
                .h(32.0)
                .px(12.0)
                .gap(6.0)
                .radius(16.0)
                .align_center()
                .bg(surface().with_alpha(0.88).lerp(surface_hover(), lit))
                .stroke(1.0, border_subtle())
                .opacity(back_alpha)
                .child(icon("arrowLeft", 13.0, text_color()))
                .child(text("Back", bold(13.0, text_color())))
                .absolute(Some(frame.top), None, None, Some(frame.content_x));
            if back_alpha >= 0.35 {
                btn = btn.id(back_me);
            }
            btn
        });
        let sticky_bar = (sticky_t > 0.005).then(|| {
            let interactive = sticky_t >= 0.35;
            let sback_id = id("artist-sticky-back");
            let sback_lit = if interactive { hover(ui, sback_id) } else { 0.0 };
            let sback_press = if interactive { bounce(ui, sback_id, 1.0, 0.94) } else { 1.0 };
            let mut sback = row()
                .size(30.0, 30.0)
                .no_shrink()
                .radius(15.0)
                .center()
                .bg(surface().lerp(surface_hover(), sback_lit))
                .stroke(1.0, border_subtle())
                .scale(sback_press)
                .child(icon("arrowLeft", 13.0, text_color()));
            if interactive {
                sback = sback.id(sback_id);
            }
            let mini_avatar = match thumb.as_deref().and_then(|u| covers.get(u, 30.0, 30.0)) {
                Some(img) => image(img).size(30.0, 30.0).radius(15.0).no_shrink().stroke(1.0, border_subtle()),
                None => row().size(30.0, 30.0).radius(15.0).no_shrink().center().bg(surface()).stroke(1.0, border_subtle()).child(icon("artist", 14.0, text_secondary())),
            };
            let splay = play_pause_pill_interactive(ui, interactive.then(|| id("artist-sticky-play")), sounding_here, "Play", 30.0);
            let sfollow = follow_pill_interactive(ui, interactive.then(|| id("artist-sticky-follow")), followed, 30.0);
            let sshuffle = shuffle_pill_interactive(ui, interactive.then(|| id("artist-sticky-shuffle")), shuffle_here, 30.0);
            let mut bg = div()
                .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .bg(if glass { glass_tint() } else { panel() })
                .opacity(sticky_t);
            if glass {
                bg = bg.glass(GLASS_BLUR, GLASS_SATURATION);
            }
            col()
                .absolute(Some(0.0), Some(0.0), None, Some(0.0))
                .w_full()
                .pad(frame.lift, 0.0, 0.0, 0.0)
                .child(bg)
                .child(
                    row()
                        .w_full()
                        .h(44.0)
                        .gap(10.0)
                        .align_center()
                        .pad(7.0, frame.sticky_right, 7.0, frame.content_x)
                        .opacity(sticky_t)
                        .offset(0.0, (1.0 - sticky_t) * 8.0)
                        .child(sback)
                        .child(mini_avatar)
                        .child(text_raw(self.name.as_str(), display(15.5, text_color()).lines(1)).grow(1.0).min_w(0.0))
                        .child(splay)
                        .child(sfollow)
                        .child(sshuffle),
                )
                .child(div().w_full().h(1.0).no_shrink().bg(border_subtle()).opacity(sticky_t))
        });
        (div().w_full().h_full().child(page).child_opt(floating_back).child_opt(sticky_bar), action)
    }

    // about and the latest release, compact bento cards side by side
    fn cards<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, data: &'a ArtistData, frame: &Frame, action: &mut ArtistAction) -> El<'a> {
        let apple = self.editorial();
        let bio = apple.and_then(|a| a.bio.clone()).or_else(|| data.page.description.clone()).unwrap_or_else(|| format!("{} on YouTube Music.", self.name));
        // the card shows the first paragraph, since the clamp counts lines per paragraph and the rest would spill past it
        let bio = bio.split('\n').map(str::trim).find(|p| !p.is_empty()).unwrap_or_default().to_string();
        let about = col()
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .h(136.0)
            .p(18.0)
            .gap(8.0)
            .radius(14.0)
            .bg(surface())
            .stroke(1.0, border_subtle())
            .clip()
            .child(text("About", display(16.0, text_color())))
            .child(text(bio, font(13.0, text_secondary()).line_height(1.4).lines(3)));

        // youtube's newest album or single when it has one since that's what can open, and apple's details fill in the rest
        let latest_album = data.page.latest_release();
        let apple_latest = apple.and_then(|a| a.latest.clone());
        let me = id("artist-latest");
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.98);
        if ui.clicked(me) {
            if let Some(album) = latest_album {
                *action = ArtistAction::Open(YTItem::Album(album.clone()));
            }
        }
        let (name, detail, cover) = match (latest_album, &apple_latest) {
            (Some(a), apple) => {
                let kind = apple.as_ref().map(|r| if r.single { "Single" } else { "Album" }).unwrap_or("Album");
                let when = apple.as_ref().and_then(|r| r.date.clone()).or_else(|| a.year.map(|y| y.to_string())).unwrap_or_default();
                (a.title.clone(), if when.is_empty() { kind.to_string() } else { format!("{kind} · {when}") }, Some(a.thumbnail.clone()))
            }
            (_, Some(r)) => (r.name.clone(), r.date.clone().unwrap_or_default(), r.artwork.as_deref().map(|t| apple_art(t, 300, 300))),
            _ => ("Nothing new yet".to_string(), String::new(), None),
        };
        let art = match cover.as_deref().and_then(|u| covers.get(u, 72.0, 72.0)) {
            Some(img) => image(img).size(72.0, 72.0).radius(10.0).no_shrink(),
            None => div().size(72.0, 72.0).radius(10.0).bg(surface_hover()).no_shrink(),
        };
        let latest = col()
            .id(me)
            .w(0.0)
            .grow(1.0)
            .min_w(0.0)
            .h(136.0)
            .p(18.0)
            .gap(10.0)
            .radius(14.0)
            .bg(surface().lerp(surface_hover(), lit))
            .stroke(1.0, border_subtle().lerp(border_glass(), lit))
            .shadow(10.0 * lit, 24.0 * lit, Color::BLACK.with_alpha(0.40 * lit))
            .scale(press)
            .offset(0.0, -2.0 * lit)
            .child(text("Latest Release", display(16.0, text_color())))
            .child(row().gap(12.0).align_center().child(art).child(col().grow(1.0).min_w(0.0).gap(3.0).child(text(name, font(14.0, text_color()).lines(2))).child(text(detail, mono(11.0, text_secondary()).lines(1)))));
        row().w_full().no_shrink().gap(16.0).pad(12.0, frame.gutter, 12.0, frame.content_x).child(about).child(latest)
    }
}

// an artist's songs for play and shuffle, from the first section that has songs in it
pub fn artist_songs(page: &ArtistPage) -> Vec<SongItem> {
    page.sections
        .iter()
        .find_map(|s| {
            let songs: Vec<SongItem> = s.items.iter().filter_map(|i| if let YTItem::Song(x) = i { Some(x.clone()) } else { None }).collect();
            (!songs.is_empty()).then_some(songs)
        })
        .unwrap_or_default()
}

// a video frame cropped from the middle to fill the rect, like css object-fit cover
fn draw_cover(p: &mut Painter<'_>, img: ImageId, r: Rect, aspect: f32, alpha: f32) {
    let want = r.w / r.h.max(1.0);
    let uv = if want > aspect {
        let v = aspect / want;
        [0.0, 0.5 - v * 0.5, 1.0, 0.5 + v * 0.5]
    } else {
        let u = want / aspect;
        [0.5 - u * 0.5, 0.0, 0.5 + u * 0.5, 1.0]
    };
    p.scene.image_uv(img, r, uv, 0.0, alpha);
}

fn pill<'a>(ui: &mut Ui, me: &'static str, glyph: &'static str, label: &'static str) -> El<'a> {
    let me = id(me);
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.95);
    row()
        .id(me)
        .h(36.0)
        .px(16.0)
        .gap(7.0)
        .radius(18.0)
        .center()
        .bg(accent().with_alpha(0.92 + 0.08 * lit))
        .scale(press)
        .child(icon(glyph, 13.0, crate::theme::accent_ink()))
        .child(text(label, bold(13.0, crate::theme::accent_ink())))
}

fn shuffle_round<'a>(ui: &mut Ui, me: &'static str, active: bool) -> El<'a> {
    let me = id(me);
    let lit = hover(ui, me);
    let act_t = ui.active_t(me, active);
    let press = bounce(ui, me, 1.0, 0.94);
    div()
        .id(me)
        .size(36.0, 36.0)
        .radius(18.0)
        .center()
        .bg(surface().lerp(surface_hover(), lit).lerp(pill_active(), act_t))
        .stroke(1.0, border_subtle().lerp(border_glass(), act_t))
        .scale(press)
        .child(icon("shuffle", 15.0, text_color()))
        .child_if(act_t > 0.01, || div().absolute(None, None, Some(4.0), None).size(3.5, 3.5).radius(2.0).bg(accent().with_alpha(act_t)))
}

fn follow_pill_interactive<'a>(ui: &mut Ui, btn_id: Option<Id>, followed: bool, height: f32) -> El<'a> {
    let (lit, act_t, press) = match btn_id {
        Some(me) => (hover(ui, me), ui.active_t(me, followed), bounce(ui, me, 1.0, 0.95)),
        None => (0.0, if followed { 1.0 } else { 0.0 }, 1.0),
    };
    let icon_size = if height <= 32.0 { 12.0 } else { 13.0 };
    let px = if height <= 32.0 { 12.0 } else { 15.0 };
    let mut el = row()
        .h(height)
        .px(px)
        .gap(6.0)
        .radius(height * 0.5)
        .align_center()
        .no_shrink()
        .bg(surface().lerp(surface_hover(), lit).lerp(pill_active(), act_t))
        .stroke(1.0, border_subtle().lerp(accent().with_alpha(0.45), act_t))
        .scale(press)
        .child(icon(if followed { "check" } else { "plus" }, icon_size, text_color().lerp(accent(), act_t)))
        .child(text(if followed { "Following" } else { "Follow" }, bold(13.0, text_color()).lines(1)));
    if let Some(me) = btn_id {
        el = el.id(me);
    }
    el
}

fn round<'a>(ui: &mut Ui, me: &'static str, glyph: &'static str) -> El<'a> {
    let me = id(me);
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.94);
    row()
        .id(me)
        .size(36.0, 36.0)
        .radius(18.0)
        .center()
        .bg(surface().lerp(surface_hover(), lit))
        .stroke(1.0, border_subtle())
        .scale(press)
        .child(icon(glyph, 15.0, text_color()))
}
