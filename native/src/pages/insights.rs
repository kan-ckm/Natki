// Listening Insights & Recap dashboard with Liquid Droplet period tabs, Story slides, 2.5D spatial recap card, and multi-aspect PNG export

use crate::gfx::{Align, Color, Fill, ImageId, Rect, Scene, TextSystem};
use crate::shell::settings_prefs::animations_enabled;
use crate::shell::Shell;
use crate::theme::{
    accent, accent_ink, bg, bold, border_glass, border_subtle, font, panel, panel_radius, pill_active, surface,
    surface_hover, text_color, text_secondary, text_tertiary,
};
use crate::ui::TextOp;
use crate::ui::{col, div, droplet, icon, id, id_at, image, paint, row, text, text_raw, DropletStyle, El, Painter, Spring, Ui};
use crate::widgets::{bounce, hover};
use natki_core::library::{ListeningInsights, PeriodStats};

pub const EXPORT_SCALE: f32 = 2.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InsightsTab {
    #[default]
    Overview,
    Story,
}

impl InsightsTab {
    pub const ALL: [Self; 2] = [Self::Overview, Self::Story];

    pub fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Story => "Story",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StorySlide {
    #[default]
    Spotlight,
    TopTrack,
    TopArtist,
    Rhythm,
}

impl StorySlide {
    pub const ALL: [Self; 4] = [Self::Spotlight, Self::TopTrack, Self::TopArtist, Self::Rhythm];

    pub fn index(self) -> usize {
        match self {
            Self::Spotlight => 0,
            Self::TopTrack => 1,
            Self::TopArtist => 2,
            Self::Rhythm => 3,
        }
    }

    pub fn prev(self) -> Self {
        let i = self.index();
        Self::ALL[(i + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    pub fn next(self) -> Self {
        let i = self.index();
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExportAspect {
    #[default]
    Portrait45,
    Story916,
    Square11,
}

impl ExportAspect {
    pub const ALL: [Self; 3] = [Self::Portrait45, Self::Story916, Self::Square11];

    pub fn label(self) -> &'static str {
        match self {
            Self::Portrait45 => "4:5",
            Self::Story916 => "9:16",
            Self::Square11 => "1:1",
        }
    }

    pub fn dimensions(self) -> (f32, f32) {
        match self {
            Self::Portrait45 => (540.0, 675.0),
            Self::Story916 => (540.0, 960.0),
            Self::Square11 => (540.0, 540.0),
        }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            Self::Portrait45 => "4x5",
            Self::Story916 => "9x16",
            Self::Square11 => "1x1",
        }
    }
}

pub fn export_filename(period: InsightsPeriod, aspect: ExportAspect) -> String {
    let p = match period {
        InsightsPeriod::Week => "7d",
        InsightsPeriod::Month => "30d",
        InsightsPeriod::AllTime => "all",
    };
    format!("natki-recap-{p}-{}.png", aspect.suffix())
}

pub fn listener_vibe(stats: &PeriodStats, streak_days: usize) -> (&'static str, &'static str) {
    if matches!(stats.peak_hour, Some(22..=23 | 0..=3)) {
        ("Night Owl", "Most of your listening happens after dark")
    } else if matches!(stats.peak_hour, Some(5..=10)) {
        ("Early Bird", "You start your mornings with music")
    } else if stats.plays >= 20 && stats.unique_songs > 0 && stats.unique_songs * 3 <= stats.plays {
        ("On Repeat", "When a track clicks, you stay with it")
    } else if stats.unique_songs >= 25 && stats.unique_songs * 2 >= stats.plays {
        ("Sound Explorer", "You constantly discover new tracks")
    } else if streak_days >= 7 {
        ("Daily Ritual", "Music is part of your everyday routine")
    } else {
        ("Steady Listener", "Balanced listening across your library")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InsightsPeriod {
    Week,
    #[default]
    Month,
    AllTime,
}

impl InsightsPeriod {
    pub const ALL: [InsightsPeriod; 3] = [Self::Week, Self::Month, Self::AllTime];

    pub fn label(self) -> &'static str {
        match self {
            Self::Week => "7 days",
            Self::Month => "30 days",
            Self::AllTime => "All time",
        }
    }

    pub fn stats<'a>(self, insights: &'a ListeningInsights) -> &'a PeriodStats {
        match self {
            Self::Week => &insights.week,
            Self::Month => &insights.month,
            Self::AllTime => &insights.all_time,
        }
    }
}

pub struct InsightsUi {
    pub open: bool,
    pub period: InsightsPeriod,
    pub tab: InsightsTab,
    pub slide: StorySlide,
    pub aspect: ExportAspect,
    spring_rx: Spring,
    spring_ry: Spring,
}

impl Default for InsightsUi {
    fn default() -> Self {
        Self {
            open: false,
            period: InsightsPeriod::Month,
            tab: InsightsTab::Overview,
            slide: StorySlide::Spotlight,
            aspect: ExportAspect::Portrait45,
            spring_rx: Spring::at(0.0),
            spring_ry: Spring::at(0.0),
        }
    }
}

impl InsightsUi {
    pub fn close(&mut self) {
        self.open = false;
        self.spring_rx = Spring::at(0.0);
        self.spring_ry = Spring::at(0.0);
    }
}

pub(crate) fn format_summary(period: InsightsPeriod, insights: &ListeningInsights) -> String {
    let st = period.stats(insights);
    let peak = st.peak_hour.map_or_else(|| "—".to_string(), |h| format!("{h:02}:00"));
    let top_song = st.top_songs.first().map_or("—", |s| s.song.title.as_str());
    let top_artist = st.top_artists.first().map_or("—", |a| a.name.as_str());
    let (vibe, _) = listener_vibe(st, insights.streak_days);
    format!(
        "Natki Listening Recap · {} ({})\n{} min · {} plays · {}d streak\nUnique: {} songs, {} artists · Peak: {}\nTop song: {}\nTop artist: {}",
        vibe,
        period.label(),
        st.minutes,
        st.plays,
        insights.streak_days,
        st.unique_songs,
        st.unique_artists,
        peak,
        top_song,
        top_artist,
    )
}

pub fn clicks(shell: &mut Shell, ui: &Ui) {
    if !shell.insights_ui.open {
        return;
    }
    if ui.clicked(id("ins-scrim")) || ui.clicked(id("ins-close")) || ui.input.escape {
        shell.insights_ui.close();
        return;
    }
    for (i, p) in InsightsPeriod::ALL.into_iter().enumerate() {
        if ui.clicked(id_at("ins-period", i)) {
            shell.insights_ui.period = p;
            return;
        }
    }
    for (i, tab) in InsightsTab::ALL.into_iter().enumerate() {
        if ui.clicked(id_at("ins-tab", i)) {
            shell.insights_ui.tab = tab;
            return;
        }
    }
    for (i, aspect) in ExportAspect::ALL.into_iter().enumerate() {
        if ui.clicked(id_at("ins-aspect", i)) {
            shell.insights_ui.aspect = aspect;
            return;
        }
    }
    if ui.clicked(id("ins-export-png")) {
        shell.pending_recap_export = true;
        return;
    }
    if shell.insights_ui.tab == InsightsTab::Story {
        for (i, slide) in StorySlide::ALL.into_iter().enumerate() {
            if ui.clicked(id_at("ins-story-seg", i)) {
                shell.insights_ui.slide = slide;
                return;
            }
        }
        if ui.clicked(id("ins-story-prev")) {
            shell.insights_ui.slide = shell.insights_ui.slide.prev();
            return;
        }
        if ui.clicked(id("ins-story-next")) {
            shell.insights_ui.slide = shell.insights_ui.slide.next();
            return;
        }
        for op in &ui.input.text_ops {
            match op {
                TextOp::MoveLeft { .. } => {
                    shell.insights_ui.slide = shell.insights_ui.slide.prev();
                    return;
                }
                TextOp::MoveRight { .. } => {
                    shell.insights_ui.slide = shell.insights_ui.slide.next();
                    return;
                }
                _ => {}
            }
        }
    }
    if let Some(snap) = shell.library.snapshot() {
        if ui.clicked(id("ins-copy")) {
            let summary = format_summary(shell.insights_ui.period, &snap.insights);
            if crate::system::copy_text(summary) {
                shell.toast("Copied recap summary to clipboard.".into());
            } else {
                shell.toast("Couldn't copy recap summary.".into());
            }
            return;
        }
        let stats = shell.insights_ui.period.stats(&snap.insights);
        if ui.clicked(id("ins-story-play")) {
            if !stats.top_songs.is_empty() {
                let songs: Vec<_> = stats.top_songs.iter().take(10).map(|e| e.song.clone()).collect();
                shell.play_list(songs, 0);
            }
            return;
        }
        if ui.clicked(id("ins-story-artist")) {
            if let Some(artist) = stats.top_artists.first().cloned() {
                if let Some(aid) = artist.id {
                    shell.insights_ui.close();
                    shell.open_artist(aid, artist.name, None);
                }
            }
            return;
        }
        if let Some(i) = (0..stats.top_songs.len().min(10)).find(|i| ui.clicked(id_at("ins-song", *i))) {
            let songs: Vec<_> = stats.top_songs.iter().take(10).map(|e| e.song.clone()).collect();
            shell.insights_ui.close();
            shell.play_list(songs, i);
            return;
        }
        if let Some(artist) = stats
            .top_artists
            .iter()
            .take(6)
            .enumerate()
            .find(|(i, _)| ui.clicked(id_at("ins-artist", *i)))
            .map(|(_, a)| a.clone())
        {
            if let Some(aid) = artist.id {
                shell.insights_ui.close();
                shell.open_artist(aid, artist.name, None);
            }
        }
    }
}

fn rhythm_chart<'a>(hourly: [u32; 24], max_hour: u32, peak_hour: Option<u8>, height: f32, bar_gap: f32, label_size: f32) -> El<'a> {
    paint(move |p: &mut Painter<'_>, r: Rect| {
        let bw = ((r.w - bar_gap * 23.0) / 24.0).max(3.0);
        let chart_h = (r.h - (label_size + 7.0)).max(20.0);
        for (h_idx, &count) in hourly.iter().enumerate() {
            let x = r.x + h_idx as f32 * (bw + bar_gap);
            if count == 0 || max_hour == 0 {
                p.scene.fill(Rect::new(x, r.y + chart_h - 3.5, bw, 3.5), 1.8, surface_hover());
            } else {
                let frac = (count as f32 / max_hour as f32).clamp(0.12, 1.0);
                let bh = (chart_h * frac).max(5.0);
                let is_peak = peak_hour == Some(h_idx as u8);
                let fill = if is_peak { accent() } else { accent().with_alpha(0.38 + 0.44 * frac) };
                p.scene.fill(Rect::new(x, r.y + chart_h - bh, bw, bh), (bw * 0.4).min(5.0), fill);
            }
            if matches!(h_idx, 0 | 6 | 12 | 18 | 23) {
                let label = format!("{h_idx:02}");
                let st = font(label_size, text_tertiary()).align(Align::Center).tabular().wrap(24.0);
                p.scene.text(p.text, &label, x + bw * 0.5 - 12.0, r.y + chart_h + 4.0, &st);
            }
        }
    })
    .w_full()
    .h(height)
}

fn spatial_card_bg(card_soft: Option<ImageId>, tilt_x: f32, tilt_y: f32, cr: f32) -> El<'static> {
    paint(move |p: &mut Painter<'_>, r: Rect| {
        p.scene.push_clip(r, cr);
        p.scene.fill(r, cr, panel());
        if let Some(soft) = card_soft {
            let drift_x = -tilt_x * 12.0;
            let drift_y = -tilt_y * 8.0;
            p.scene.image(soft, r.outset(20.0).translate(drift_x, drift_y), 0.0, 0.42);
        }
        p.scene.fill(
            r,
            cr,
            Fill::Linear {
                from: (r.x, r.y),
                to: (r.right(), r.bottom()),
                start: accent().with_alpha(0.18),
                end: bg().with_alpha(0.76),
            },
        );
        let glow_x = r.x + r.w * (0.5 + tilt_x * 0.35);
        let glow_y = r.y + r.h * (0.35 + tilt_y * 0.30);
        let mag = (tilt_x * tilt_x + tilt_y * tilt_y).sqrt().clamp(0.0, 1.0);
        if mag > 0.02 {
            p.scene.soft(Rect::new(glow_x - 110.0, glow_y - 70.0, 220.0, 140.0), 70.0, 56.0, accent().with_alpha(0.14 * mag));
        }
        p.scene.pop_clip();
        p.scene.stroke(r, cr, 1.0, border_glass());
    })
}

pub fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, _time: f32) {
    let anim = animations_enabled(&shell.settings);
    let open_dur = if !anim {
        0.0
    } else if shell.insights_ui.open {
        0.34
    } else {
        0.24
    };
    let t = ui.flag(id("insights-open"), shell.insights_ui.open, open_dur);
    if t < 0.001 {
        return;
    }

    let full = Rect::new(0.0, 0.0, w, h);
    let scrim = div()
        .id(id("ins-scrim"))
        .w_full()
        .h_full()
        .bg(Color::BLACK.with_alpha(0.62 * t));
    ui.render(scene, text_system, scrim, full);

    let panel_w = (w - 64.0).clamp(320.0, 900.0);
    let panel_h = (h - 64.0).clamp(360.0, 760.0);
    let px = (w - panel_w) * 0.5;
    let py = (h - panel_h) * 0.5 + (1.0 - t) * 20.0;
    let panel_rect = Rect::new(px, py, panel_w, panel_h);
    let rad = panel_radius().max(16.0);

    // 2.5D tilt springs driven only while pointer sits over the recap card
    let card_id = id("ins-hero-card");
    let (mut target_rx, mut target_ry) = (0.0f32, 0.0f32);
    if anim && shell.insights_ui.open {
        if let (Some(cr), Some((mx, my))) = (ui.rect(card_id), ui.input.pointer) {
            if cr.contains(mx, my) && cr.w > 1.0 && cr.h > 1.0 {
                let nx = ((mx - cr.x) / cr.w - 0.5) * 2.0;
                let ny = ((my - cr.y) / cr.h - 0.5) * 2.0;
                target_rx = nx.clamp(-1.0, 1.0);
                target_ry = ny.clamp(-1.0, 1.0);
            }
        }
    }
    let dt = ui.dt().clamp(0.0, 0.05);
    if anim {
        shell.insights_ui.spring_rx.step(target_rx, 180.0, 0.80, dt);
        shell.insights_ui.spring_ry.step(target_ry, 180.0, 0.80, dt);
        if !shell.insights_ui.spring_rx.settled(target_rx) || !shell.insights_ui.spring_ry.settled(target_ry) {
            ui.keep_moving();
        }
    } else {
        shell.insights_ui.spring_rx = Spring::at(0.0);
        shell.insights_ui.spring_ry = Spring::at(0.0);
    }
    let tilt_x = shell.insights_ui.spring_rx.x;
    let tilt_y = shell.insights_ui.spring_ry.x;

    let insights = shell.library.snapshot().map(|s| s.insights.clone()).unwrap_or_default();
    let period = shell.insights_ui.period;
    let tab = shell.insights_ui.tab;
    let slide = shell.insights_ui.slide;
    let aspect = shell.insights_ui.aspect;
    let stats = period.stats(&insights).clone();
    let (vibe_title, vibe_desc) = listener_vibe(&stats, insights.streak_days);
    let scale = scene.scale();

    // Header
    let close_id = id("ins-close");
    let close_lit = hover(ui, close_id);
    let close_press = bounce(ui, close_id, 1.0, 0.92);

    let copy_id = id("ins-copy");
    let copy_lit = hover(ui, copy_id);
    let copy_press = bounce(ui, copy_id, 1.0, 0.94);

    let export_id = id("ins-export-png");
    let export_lit = hover(ui, export_id);
    let export_press = bounce(ui, export_id, 1.0, 0.94);

    let active_pid = InsightsPeriod::ALL
        .iter()
        .position(|&p| p == period)
        .map(|i| id_at("ins-period", i));
    let p_drop = droplet(ui, id("ins-period-drop"), active_pid, None, DropletStyle::subtle(999.0));
    let mut period_bar = row()
        .p(3.0)
        .gap(2.0)
        .radius(999.0)
        .bg(surface())
        .stroke(1.0, border_subtle())
        .child(p_drop.layer);
    for (i, p) in InsightsPeriod::ALL.into_iter().enumerate() {
        let me = id_at("ins-period", i);
        let on = p == period;
        let on_t = ui.active_t(me, on);
        let h_btn = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.95);
        let bg_btn = if on && !p_drop.active_drawn {
            pill_active()
        } else if on {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha(h_btn * (1.0 - on_t))
        };
        period_bar = period_bar.child(
            row()
                .id(me)
                .h(28.0)
                .px(12.0)
                .radius(999.0)
                .center()
                .bg(bg_btn)
                .scale(press)
                .child(text(p.label(), bold(12.0, text_secondary().lerp(text_color(), on_t)).lines(1))),
        );
    }

    let header = row()
        .w_full()
        .h(58.0)
        .px(20.0)
        .gap(12.0)
        .align_center()
        .justify_between()
        .child(
            row()
                .gap(10.0)
                .align_center()
                .child(
                    row()
                        .size(34.0, 34.0)
                        .radius(10.0)
                        .center()
                        .bg(accent().with_alpha(0.16))
                        .child(icon("chart", 16.0, accent())),
                )
                .child(
                    col()
                        .gap(1.0)
                        .child(text("Listening Insights", bold(16.5, text_color()).lines(1)))
                        .child(text("Your listening habits, on this device", font(11.5, text_tertiary()).lines(1))),
                ),
        )
        .child(
            row()
                .gap(8.0)
                .align_center()
                .no_shrink()
                .child(period_bar)
                .child(
                    row()
                        .id(export_id)
                        .h(32.0)
                        .px(12.0)
                        .gap(6.0)
                        .radius(999.0)
                        .align_center()
                        .bg(accent().with_alpha(0.90 + 0.10 * export_lit))
                        .scale(export_press)
                        .child(icon("download", 13.0, accent_ink()))
                        .child(text("Export PNG", bold(12.0, accent_ink()).lines(1))),
                )
                .child(
                    row()
                        .id(copy_id)
                        .h(32.0)
                        .px(12.0)
                        .gap(6.0)
                        .radius(999.0)
                        .align_center()
                        .bg(surface().lerp(surface_hover(), copy_lit))
                        .stroke(1.0, border_subtle())
                        .scale(copy_press)
                        .child(icon("share", 13.0, text_color()))
                        .child(text("Copy summary", bold(12.0, text_color()).lines(1))),
                )
                .child(
                    row()
                        .id(close_id)
                        .size(32.0, 32.0)
                        .radius(16.0)
                        .center()
                        .bg(surface().lerp(surface_hover(), close_lit))
                        .stroke(1.0, border_subtle())
                        .scale(close_press)
                        .child(icon("close", 13.0, text_secondary().lerp(text_color(), close_lit))),
                ),
        );

    // Sub-toolbar: Overview / Story toggle + Export aspect selector
    let active_tab_id = InsightsTab::ALL.iter().position(|&v| v == tab).map(|i| id_at("ins-tab", i));
    let tab_drop = droplet(ui, id("ins-tab-drop"), active_tab_id, None, DropletStyle::subtle(999.0));
    let mut tab_bar = row()
        .p(3.0)
        .gap(2.0)
        .radius(999.0)
        .bg(surface())
        .stroke(1.0, border_subtle())
        .child(tab_drop.layer);
    for (i, item) in InsightsTab::ALL.into_iter().enumerate() {
        let me = id_at("ins-tab", i);
        let on = item == tab;
        let on_t = ui.active_t(me, on);
        let h_btn = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.95);
        let bg_btn = if on && !tab_drop.active_drawn {
            pill_active()
        } else if on {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha(h_btn * (1.0 - on_t))
        };
        tab_bar = tab_bar.child(
            row()
                .id(me)
                .h(26.0)
                .px(12.0)
                .radius(999.0)
                .center()
                .bg(bg_btn)
                .scale(press)
                .child(text(item.label(), bold(11.5, text_secondary().lerp(text_color(), on_t)).lines(1))),
        );
    }

    let active_aspect_id = ExportAspect::ALL.iter().position(|&a| a == aspect).map(|i| id_at("ins-aspect", i));
    let aspect_drop = droplet(ui, id("ins-aspect-drop"), active_aspect_id, None, DropletStyle::subtle(999.0));
    let mut aspect_bar = row()
        .p(3.0)
        .gap(2.0)
        .radius(999.0)
        .bg(surface())
        .stroke(1.0, border_subtle())
        .child(aspect_drop.layer);
    for (i, a) in ExportAspect::ALL.into_iter().enumerate() {
        let me = id_at("ins-aspect", i);
        let on = a == aspect;
        let on_t = ui.active_t(me, on);
        let h_btn = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.95);
        let bg_btn = if on && !aspect_drop.active_drawn {
            pill_active()
        } else if on {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha(h_btn * (1.0 - on_t))
        };
        aspect_bar = aspect_bar.child(
            row()
                .id(me)
                .h(26.0)
                .px(10.0)
                .radius(999.0)
                .center()
                .bg(bg_btn)
                .scale(press)
                .child(text_raw(a.label(), bold(11.5, text_secondary().lerp(text_color(), on_t)).tabular().lines(1))),
        );
    }

    let sub_toolbar = row()
        .w_full()
        .h(46.0)
        .px(20.0)
        .gap(12.0)
        .align_center()
        .justify_between()
        .child(tab_bar)
        .child(
            row()
                .gap(8.0)
                .align_center()
                .no_shrink()
                .child(text("Export size", font(11.5, text_tertiary()).lines(1)))
                .child(aspect_bar),
        );

    // Pre-warm covers at display and export sizes
    let top_cover_url = stats
        .top_songs
        .first()
        .map(|e| e.song.thumbnail.as_str())
        .or_else(|| stats.top_artists.first().and_then(|a| a.cover.as_deref()))
        .unwrap_or("");
    let top_artist_url = stats.top_artists.first().and_then(|a| a.cover.as_deref()).unwrap_or("");
    let export_art_size = match aspect {
        ExportAspect::Story916 => 176.0,
        ExportAspect::Portrait45 => 132.0,
        ExportAspect::Square11 => 96.0,
    };
    if !top_cover_url.is_empty() {
        let _ = shell.images.get(&shell.backend, top_cover_url, export_art_size, export_art_size, EXPORT_SCALE);
    }

    let peak_label = stats.peak_hour.map_or_else(|| "—".into(), |hr| format!("{hr:02}:00"));
    let streak_label = format!("{}d", insights.streak_days);

    let body = if tab == InsightsTab::Story {
        let active_cover_url = match slide {
            StorySlide::TopArtist if !top_artist_url.is_empty() => top_artist_url,
            _ => top_cover_url,
        };
        let story_soft = if active_cover_url.is_empty() { None } else { shell.images.soft(&shell.backend, active_cover_url) };
        let stage_art = if active_cover_url.is_empty() {
            None
        } else {
            shell.images.get(&shell.backend, active_cover_url, 168.0, 168.0, scale)
        };

        let mut segs = row().w_full().gap(6.0);
        for (i, s) in StorySlide::ALL.into_iter().enumerate() {
            let fill = if s == slide {
                accent()
            } else if i < slide.index() {
                accent().with_alpha(0.45)
            } else {
                surface_hover()
            };
            segs = segs.child(
                div()
                    .id(id_at("ins-story-seg", i))
                    .grow(1.0)
                    .w(0.0)
                    .h(12.0)
                    .justify_center()
                    .child(div().w_full().h(4.0).radius(2.0).bg(fill)),
            );
        }

        let vibe_badge = row()
            .px(12.0)
            .py(5.0)
            .radius(999.0)
            .bg(pill_active())
            .stroke(1.0, border_subtle())
            .child(text(vibe_title, bold(12.0, text_color()).lines(1)));

        let stage_chip = |label: &'static str, value: String| -> El<'static> {
            col()
                .px(16.0)
                .py(12.0)
                .gap(2.0)
                .radius(14.0)
                .bg(bg().with_alpha(0.48))
                .stroke(1.0, border_subtle())
                .min_w(116.0)
                .align_center()
                .child(text_raw(value, bold(20.0, text_color()).tabular().lines(1)))
                .child(text(label, font(11.0, text_secondary()).lines(1)))
        };

        let stage_inner: El<'static> = match slide {
            StorySlide::Spotlight => col()
                .w_full()
                .grow(1.0)
                .align_center()
                .justify_center()
                .gap(16.0)
                .child(vibe_badge)
                .child(
                    col()
                        .align_center()
                        .gap(4.0)
                        .child(text_raw(format!("{} min", stats.minutes), bold(52.0, text_color()).tabular().tracking(-0.04).lines(1)))
                        .child(text_raw(format!("{} plays", stats.plays), bold(17.0, text_secondary()).tabular().lines(1))),
                )
                .child(text(vibe_desc, font(13.5, text_secondary()).align(Align::Center)))
                .child(
                    row()
                        .gap(10.0)
                        .wrap()
                        .justify_center()
                        .margin(6.0, 0.0, 0.0, 0.0)
                        .child(stage_chip("Streak", streak_label))
                        .child(stage_chip("Peak hour", peak_label))
                        .child(stage_chip("Unique songs", stats.unique_songs.to_string()))
                        .child(stage_chip("Unique artists", stats.unique_artists.to_string())),
                ),
            StorySlide::TopTrack => {
                let top_song = stats.top_songs.first();
                let play_id = id("ins-story-play");
                let play_lit = hover(ui, play_id);
                let play_press = bounce(ui, play_id, 1.0, 0.94);
                col()
                    .w_full()
                    .grow(1.0)
                    .align_center()
                    .justify_center()
                    .gap(14.0)
                    .child(text("Top track", bold(13.0, text_secondary()).tracking(0.06)))
                    .child(
                        div()
                            .size(168.0, 168.0)
                            .radius(18.0)
                            .no_shrink()
                            .clip()
                            .offset(tilt_x * 6.0, tilt_y * 4.5)
                            .bg(surface())
                            .stroke(1.0, border_glass())
                            .shadow(12.0, 30.0, Color::BLACK.with_alpha(0.45))
                            .child(match stage_art {
                                Some(img) => image(img).size(168.0, 168.0).radius(18.0),
                                None => row().size(168.0, 168.0).center().child(icon("music", 42.0, text_tertiary())),
                            }),
                    )
                    .child(match top_song {
                        Some(entry) => col()
                            .align_center()
                            .gap(6.0)
                            .max_w(520.0)
                            .child(text_raw(entry.song.title.clone(), bold(24.0, text_color()).align(Align::Center).lines(2)))
                            .child(text_raw(entry.song.artist_names(), font(14.0, text_secondary()).align(Align::Center).lines(1)))
                            .child(text_raw(format!("{} plays", entry.plays), bold(13.0, text_tertiary()).tabular().lines(1)))
                            .child(
                                row()
                                    .id(play_id)
                                    .h(36.0)
                                    .px(18.0)
                                    .gap(8.0)
                                    .radius(999.0)
                                    .margin(6.0, 0.0, 0.0, 0.0)
                                    .align_center()
                                    .bg(surface_hover().lerp(pill_active(), play_lit))
                                    .stroke(1.0, border_glass())
                                    .scale(play_press)
                                    .child(icon("play", 13.0, accent()))
                                    .child(text("Play now", bold(13.0, text_color()).lines(1))),
                            ),
                        None => text("No plays recorded yet in this period.", font(13.5, text_tertiary()).align(Align::Center)),
                    })
            }
            StorySlide::TopArtist => {
                let top_artist = stats.top_artists.first();
                let open_id = id("ins-story-artist");
                let open_lit = hover(ui, open_id);
                let open_press = bounce(ui, open_id, 1.0, 0.94);
                col()
                    .w_full()
                    .grow(1.0)
                    .align_center()
                    .justify_center()
                    .gap(14.0)
                    .child(text("Top artist", bold(13.0, text_secondary()).tracking(0.06)))
                    .child(
                        div()
                            .size(168.0, 168.0)
                            .radius(84.0)
                            .no_shrink()
                            .clip()
                            .offset(tilt_x * 6.0, tilt_y * 4.5)
                            .bg(surface())
                            .stroke(1.0, border_glass())
                            .shadow(12.0, 30.0, Color::BLACK.with_alpha(0.45))
                            .child(match stage_art {
                                Some(img) => image(img).size(168.0, 168.0).radius(84.0),
                                None => row().size(168.0, 168.0).center().child(icon("artist", 42.0, text_tertiary())),
                            }),
                    )
                    .child(match top_artist {
                        Some(entry) => col()
                            .align_center()
                            .gap(6.0)
                            .max_w(520.0)
                            .child(text_raw(entry.name.clone(), bold(26.0, text_color()).align(Align::Center).lines(2)))
                            .child(text_raw(format!("{} plays", entry.plays), bold(13.5, text_secondary()).tabular().lines(1)))
                            .child_if(entry.id.is_some(), || {
                                row()
                                    .id(open_id)
                                    .h(36.0)
                                    .px(18.0)
                                    .gap(8.0)
                                    .radius(999.0)
                                    .margin(6.0, 0.0, 0.0, 0.0)
                                    .align_center()
                                    .bg(surface_hover().lerp(pill_active(), open_lit))
                                    .stroke(1.0, border_glass())
                                    .scale(open_press)
                                    .child(icon("artist", 13.0, accent()))
                                    .child(text("Open artist", bold(13.0, text_color()).lines(1)))
                            }),
                        None => text("No artists recorded yet in this period.", font(13.5, text_tertiary()).align(Align::Center)),
                    })
            }
            StorySlide::Rhythm => {
                let hourly = stats.hourly;
                let max_hour = hourly.iter().copied().max().unwrap_or(0);
                col()
                    .w_full()
                    .grow(1.0)
                    .align_center()
                    .justify_center()
                    .gap(16.0)
                    .px(16.0)
                    .child(vibe_badge)
                    .child(
                        col()
                            .align_center()
                            .gap(4.0)
                            .child(text_raw(peak_label, bold(40.0, text_color()).tabular().lines(1)))
                            .child(text(vibe_desc, font(13.0, text_secondary()).align(Align::Center))),
                    )
                    .child(
                        div()
                            .w_full()
                            .max_w(640.0)
                            .p(16.0)
                            .radius(16.0)
                            .bg(bg().with_alpha(0.46))
                            .stroke(1.0, border_subtle())
                            .child(rhythm_chart(hourly, max_hour, stats.peak_hour, 120.0, 6.0, 10.5)),
                    )
                    .child(
                        row()
                            .gap(10.0)
                            .wrap()
                            .justify_center()
                            .child(stage_chip("Unique songs", stats.unique_songs.to_string()))
                            .child(stage_chip("Unique artists", stats.unique_artists.to_string()))
                            .child(stage_chip("Skips", stats.skips.to_string())),
                    )
            }
        };

        let prev_id = id("ins-story-prev");
        let prev_lit = hover(ui, prev_id);
        let prev_press = bounce(ui, prev_id, 1.0, 0.94);
        let next_id = id("ins-story-next");
        let next_lit = hover(ui, next_id);
        let next_press = bounce(ui, next_id, 1.0, 0.94);

        let nav_bar = row()
            .w_full()
            .justify_between()
            .align_center()
            .child(
                row()
                    .id(prev_id)
                    .h(34.0)
                    .px(14.0)
                    .gap(6.0)
                    .radius(999.0)
                    .align_center()
                    .bg(surface().lerp(surface_hover(), prev_lit))
                    .stroke(1.0, border_subtle())
                    .scale(prev_press)
                    .child(icon("back", 12.0, text_color()))
                    .child(text("Previous", bold(12.0, text_color()).lines(1))),
            )
            .child(text_raw(format!("{} / {}", slide.index() + 1, StorySlide::ALL.len()), bold(12.5, text_secondary()).tabular().lines(1)))
            .child(
                row()
                    .id(next_id)
                    .h(34.0)
                    .px(14.0)
                    .gap(6.0)
                    .radius(999.0)
                    .align_center()
                    .bg(surface().lerp(surface_hover(), next_lit))
                    .stroke(1.0, border_subtle())
                    .scale(next_press)
                    .child(text("Next", bold(12.0, text_color()).lines(1)))
                    .child(icon("chevron", 12.0, text_color())),
            );

        col()
            .grow(1.0)
            .min_h(0.0)
            .w_full()
            .pad(12.0, 20.0, 18.0, 20.0)
            .gap(12.0)
            .child(segs)
            .child(
                div()
                    .id(card_id)
                    .grow(1.0)
                    .min_h(320.0)
                    .w_full()
                    .radius(20.0)
                    .offset(tilt_x * 4.0, tilt_y * 3.0)
                    .clip()
                    .child(spatial_card_bg(story_soft, tilt_x, tilt_y, 20.0).absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)))
                    .child(div().w_full().h_full().p(24.0).child(stage_inner)),
            )
            .child(nav_bar)
    } else {
        // Overview dashboard
        let card_soft = if top_cover_url.is_empty() { None } else { shell.images.soft(&shell.backend, top_cover_url) };
        let card_thumb = if top_cover_url.is_empty() { None } else { shell.images.get(&shell.backend, top_cover_url, 128.0, 128.0, scale) };

        let stat_chip = |label: &'static str, value: String| -> El<'static> {
            col()
                .px(14.0)
                .py(10.0)
                .gap(2.0)
                .radius(12.0)
                .bg(bg().with_alpha(0.45))
                .stroke(1.0, border_subtle())
                .min_w(100.0)
                .child(text_raw(value, bold(18.0, text_color()).tabular().lines(1)))
                .child(text(label, font(11.0, text_secondary()).lines(1)))
        };

        let hero_card = div()
            .id(card_id)
            .w_full()
            .radius(18.0)
            .offset(tilt_x * 4.0, tilt_y * 3.0)
            .clip()
            .child(spatial_card_bg(card_soft, tilt_x, tilt_y, 18.0).absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)))
            .child(
                row()
                    .w_full()
                    .p(20.0)
                    .gap(20.0)
                    .align_center()
                    .justify_between()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(12.0)
                            .child(
                                row()
                                    .gap(8.0)
                                    .align_center()
                                    .wrap()
                                    .child(
                                        row()
                                            .px(10.0)
                                            .py(4.0)
                                            .radius(999.0)
                                            .bg(pill_active())
                                            .child(text(period.label(), bold(11.0, text_color()).lines(1))),
                                    )
                                    .child(
                                        row()
                                            .px(10.0)
                                            .py(4.0)
                                            .radius(999.0)
                                            .bg(bg().with_alpha(0.45))
                                            .stroke(1.0, border_subtle())
                                            .child(text(vibe_title, bold(11.0, text_secondary()).lines(1))),
                                    )
                                    .child(text("Natki Recap", bold(12.0, text_secondary()).lines(1))),
                            )
                            .child(
                                row()
                                    .gap(16.0)
                                    .align_end()
                                    .wrap()
                                    .child(text_raw(format!("{} min", stats.minutes), bold(36.0, text_color()).tabular().tracking(-0.04).lines(1)))
                                    .child(text_raw(format!("{} plays", stats.plays), bold(16.0, text_secondary()).tabular().lines(1)).margin(0.0, 0.0, 6.0, 0.0)),
                            )
                            .child(
                                row()
                                    .gap(8.0)
                                    .wrap()
                                    .child(stat_chip("Streak", streak_label))
                                    .child(stat_chip("Peak hour", peak_label))
                                    .child(stat_chip("Unique songs", stats.unique_songs.to_string()))
                                    .child(stat_chip("Unique artists", stats.unique_artists.to_string())),
                            ),
                    )
                    .child(
                        div()
                            .size(116.0, 116.0)
                            .radius(14.0)
                            .no_shrink()
                            .clip()
                            .offset(tilt_x * 6.0, tilt_y * 4.5)
                            .bg(surface())
                            .stroke(1.0, border_glass())
                            .child(match card_thumb {
                                Some(img) => image(img).size(116.0, 116.0).radius(14.0),
                                None => row().size(116.0, 116.0).center().child(icon("music", 32.0, text_tertiary())),
                            }),
                    ),
            );

        let hourly = stats.hourly;
        let max_hour = hourly.iter().copied().max().unwrap_or(0);
        let rhythm_card = col()
            .w_full()
            .p(16.0)
            .gap(12.0)
            .radius(16.0)
            .bg(surface())
            .stroke(1.0, border_subtle())
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .align_center()
                    .child(text("Listening rhythm", bold(14.0, text_color())))
                    .child(text_raw(format!("{} skips", stats.skips), font(11.5, text_tertiary()).tabular())),
            )
            .child(rhythm_chart(hourly, max_hour, stats.peak_hour, 92.0, 5.0, 10.0));

        let max_song_plays = stats.top_songs.first().map_or(1, |s| s.plays.max(1));
        let mut songs_col = col()
            .grow(1.0)
            .w(0.0)
            .min_w(260.0)
            .p(16.0)
            .gap(8.0)
            .radius(16.0)
            .bg(surface())
            .stroke(1.0, border_subtle())
            .child(text("Top songs", bold(14.0, text_color())));
        if stats.top_songs.is_empty() {
            songs_col = songs_col.child(text("No plays recorded yet in this period.", font(12.5, text_tertiary())).pad(8.0, 0.0, 8.0, 0.0));
        } else {
            for (i, entry) in stats.top_songs.iter().take(10).enumerate() {
                let me = id_at("ins-song", i);
                let h_row = hover(ui, me);
                let frac = (entry.plays as f32 / max_song_plays as f32).clamp(0.0, 1.0);
                let art = shell.images.get(&shell.backend, &entry.song.thumbnail, 36.0, 36.0, scale);
                songs_col = songs_col.child(
                    row()
                        .id(me)
                        .w_full()
                        .h(48.0)
                        .px(8.0)
                        .gap(10.0)
                        .radius(10.0)
                        .align_center()
                        .bg(surface_hover().with_alpha(h_row))
                        .clip()
                        .child(div().absolute(Some(0.0), None, Some(0.0), Some(0.0)).w_pct(frac).bg(accent().with_alpha(0.14)))
                        .child(text_raw(format!("{}", i + 1), bold(12.0, text_tertiary()).tabular().align(Align::Center)).w(18.0).no_shrink())
                        .child(match art {
                            Some(img) => image(img).size(34.0, 34.0).radius(7.0),
                            None => row().size(34.0, 34.0).radius(7.0).no_shrink().center().bg(panel()).child(icon("music", 13.0, text_tertiary())),
                        })
                        .child(
                            col()
                                .grow(1.0)
                                .w(0.0)
                                .min_w(0.0)
                                .gap(1.0)
                                .child(text_raw(entry.song.title.clone(), bold(12.5, text_color()).lines(1)))
                                .child(text_raw(entry.song.artist_names(), font(11.0, text_secondary()).lines(1))),
                        )
                        .child(text_raw(format!("{}", entry.plays), bold(12.0, text_secondary()).tabular()).no_shrink()),
                );
            }
        }

        let max_artist_plays = stats.top_artists.first().map_or(1, |a| a.plays.max(1));
        let mut artists_col = col()
            .grow(1.0)
            .w(0.0)
            .min_w(240.0)
            .p(16.0)
            .gap(8.0)
            .radius(16.0)
            .bg(surface())
            .stroke(1.0, border_subtle())
            .child(text("Top artists", bold(14.0, text_color())));
        if stats.top_artists.is_empty() {
            artists_col = artists_col.child(text("No artists recorded yet in this period.", font(12.5, text_tertiary())).pad(8.0, 0.0, 8.0, 0.0));
        } else {
            for (i, entry) in stats.top_artists.iter().take(6).enumerate() {
                let me = id_at("ins-artist", i);
                let h_row = hover(ui, me);
                let frac = (entry.plays as f32 / max_artist_plays as f32).clamp(0.0, 1.0);
                let art = entry
                    .cover
                    .as_deref()
                    .and_then(|u| shell.images.get(&shell.backend, u, 36.0, 36.0, scale));
                artists_col = artists_col.child(
                    row()
                        .id(me)
                        .w_full()
                        .h(48.0)
                        .px(8.0)
                        .gap(10.0)
                        .radius(10.0)
                        .align_center()
                        .bg(surface_hover().with_alpha(h_row))
                        .clip()
                        .child(div().absolute(Some(0.0), None, Some(0.0), Some(0.0)).w_pct(frac).bg(accent().with_alpha(0.14)))
                        .child(text_raw(format!("{}", i + 1), bold(12.0, text_tertiary()).tabular().align(Align::Center)).w(18.0).no_shrink())
                        .child(match art {
                            Some(img) => image(img).size(34.0, 34.0).radius(17.0),
                            None => row().size(34.0, 34.0).radius(17.0).no_shrink().center().bg(panel()).child(icon("artist", 13.0, text_tertiary())),
                        })
                        .child(text_raw(entry.name.clone(), bold(13.0, text_color()).lines(1)).grow(1.0).min_w(0.0))
                        .child(text_raw(format!("{}", entry.plays), bold(12.0, text_secondary()).tabular()).no_shrink()),
                );
            }
        }

        col()
            .scroll_y(id("ins-scroll"))
            .grow(1.0)
            .min_h(0.0)
            .w_full()
            .pad(12.0, 20.0, 20.0, 20.0)
            .gap(14.0)
            .child(hero_card)
            .child(rhythm_card)
            .child(row().w_full().gap(14.0).wrap().align_start().child(songs_col).child(artists_col))
    };

    let card = col()
        .w_full()
        .h_full()
        .radius(rad)
        .bg(panel())
        .stroke(1.0, border_glass())
        .shadow(18.0, 48.0, Color::BLACK.with_alpha(0.55 * t))
        .opacity(t)
        .clip()
        .child(header)
        .child(div().w_full().h(1.0).bg(border_subtle()))
        .child(sub_toolbar)
        .child(div().w_full().h(1.0).bg(border_subtle()))
        .child(body);
    ui.render(scene, text_system, card, panel_rect);
}

// renders a crisp recap poster (4:5, 9:16, or 1:1) into an offscreen scene using a throwaway Ui
pub fn render_export_card(shell: &mut Shell, scene: &mut Scene, text_system: &mut TextSystem) {
    let aspect = shell.insights_ui.aspect;
    let (ew, eh) = aspect.dimensions();
    scene.begin(ew, eh, EXPORT_SCALE);
    scene.background = bg();

    let insights = shell.library.snapshot().map(|s| s.insights.clone()).unwrap_or_default();
    let period = shell.insights_ui.period;
    let stats = period.stats(&insights).clone();
    let (vibe_title, vibe_desc) = listener_vibe(&stats, insights.streak_days);

    let top_cover_url = stats
        .top_songs
        .first()
        .map(|e| e.song.thumbnail.as_str())
        .or_else(|| stats.top_artists.first().and_then(|a| a.cover.as_deref()))
        .unwrap_or("");
    let art_size = match aspect {
        ExportAspect::Story916 => 176.0,
        ExportAspect::Portrait45 => 132.0,
        ExportAspect::Square11 => 96.0,
    };
    let card_soft = if top_cover_url.is_empty() { None } else { shell.images.soft(&shell.backend, top_cover_url) };
    let hero_thumb = if top_cover_url.is_empty() {
        None
    } else {
        shell.images.get_or_best_loaded(&shell.backend, top_cover_url, art_size, art_size, EXPORT_SCALE)
    };
    let top_song_title = stats.top_songs.first().map(|s| s.song.title.clone()).unwrap_or_default();
    let top_song_artist = stats.top_songs.first().map(|s| s.song.artist_names()).unwrap_or_default();
    let peak_label = stats.peak_hour.map_or_else(|| "—".into(), |hr| format!("{hr:02}:00"));
    let (_, _, _, date_label) = natki_core::library::local_clock_now();

    let backdrop = paint(move |p: &mut Painter<'_>, r: Rect| {
        p.scene.fill(r, 0.0, panel());
        if let Some(soft) = card_soft {
            p.scene.image(soft, r.outset(36.0), 0.0, 0.48);
        }
        p.scene.fill(
            r,
            0.0,
            Fill::Linear {
                from: (r.x, r.y),
                to: (r.right(), r.bottom()),
                start: accent().with_alpha(0.24),
                end: bg().with_alpha(0.88),
            },
        );
        p.scene.soft(Rect::new(r.x + 280.0, r.y - 40.0, 260.0, 260.0), 130.0, 80.0, accent().with_alpha(0.18));
        p.scene.stroke(r.outset(-12.0), 22.0, 1.0, border_glass());
    });

    let header = row()
        .w_full()
        .justify_between()
        .align_center()
        .child(
            row()
                .gap(8.0)
                .align_center()
                .child(icon("natki", 20.0, text_color()))
                .child(text_raw("NATKI RECAP", bold(13.0, text_color()).tracking(0.10).lines(1))),
        )
        .child(
            row()
                .gap(6.0)
                .align_center()
                .child(
                    row()
                        .px(10.0)
                        .py(5.0)
                        .radius(999.0)
                        .bg(bg().with_alpha(0.55))
                        .stroke(1.0, border_subtle())
                        .child(text(vibe_title, bold(11.0, text_color()).lines(1))),
                )
                .child(
                    row()
                        .px(12.0)
                        .py(5.0)
                        .radius(999.0)
                        .bg(accent())
                        .child(text(period.label(), bold(11.5, accent_ink()).lines(1))),
                ),
        );

    let stat_box = |label: &'static str, value: String| -> El<'static> {
        col()
            .grow(1.0)
            .w(0.0)
            .min_w(0.0)
            .px(12.0)
            .py(10.0)
            .gap(2.0)
            .radius(14.0)
            .bg(bg().with_alpha(0.50))
            .stroke(1.0, border_subtle())
            .child(text_raw(value, bold(18.0, text_color()).tabular().lines(1)))
            .child(text(label, font(10.5, text_secondary()).lines(1)))
    };

    let build_top_songs = |shell: &mut Shell, count: usize, row_h: f32| -> El<'static> {
        let max_song_plays = stats.top_songs.first().map_or(1, |s| s.plays.max(1));
        let mut box_el = col()
            .grow(1.0)
            .w(0.0)
            .min_w(0.0)
            .p(12.0)
            .gap(7.0)
            .radius(16.0)
            .bg(bg().with_alpha(0.45))
            .stroke(1.0, border_subtle())
            .child(text("Top songs", bold(12.5, text_color())));
        for (i, entry) in stats.top_songs.iter().take(count).enumerate() {
            let frac = (entry.plays as f32 / max_song_plays as f32).clamp(0.0, 1.0);
            let art = shell.images.get_or_best_loaded(&shell.backend, &entry.song.thumbnail, 32.0, 32.0, EXPORT_SCALE);
            box_el = box_el.child(
                row()
                    .w_full()
                    .h(row_h)
                    .px(6.0)
                    .gap(8.0)
                    .radius(9.0)
                    .align_center()
                    .bg(surface().with_alpha(0.32))
                    .clip()
                    .child(div().absolute(Some(0.0), None, Some(0.0), Some(0.0)).w_pct(frac).bg(accent().with_alpha(0.18)))
                    .child(text_raw(format!("{}", i + 1), bold(11.0, text_tertiary()).tabular().align(Align::Center)).w(14.0).no_shrink())
                    .child(match art {
                        Some(img) => image(img).size(28.0, 28.0).radius(6.0),
                        None => row().size(28.0, 28.0).radius(6.0).no_shrink().center().bg(panel()).child(icon("music", 12.0, text_tertiary())),
                    })
                    .child(
                        col()
                            .grow(1.0)
                            .w(0.0)
                            .min_w(0.0)
                            .gap(1.0)
                            .child(text_raw(entry.song.title.clone(), bold(11.5, text_color()).lines(1)))
                            .child(text_raw(entry.song.artist_names(), font(10.0, text_secondary()).lines(1))),
                    )
                    .child(text_raw(format!("{}", entry.plays), bold(11.0, text_secondary()).tabular()).no_shrink()),
            );
        }
        box_el
    };

    let build_top_artists = |shell: &mut Shell, count: usize, row_h: f32| -> El<'static> {
        let max_artist_plays = stats.top_artists.first().map_or(1, |a| a.plays.max(1));
        let mut box_el = col()
            .grow(1.0)
            .w(0.0)
            .min_w(0.0)
            .p(12.0)
            .gap(7.0)
            .radius(16.0)
            .bg(bg().with_alpha(0.45))
            .stroke(1.0, border_subtle())
            .child(text("Top artists", bold(12.5, text_color())));
        for (i, entry) in stats.top_artists.iter().take(count).enumerate() {
            let frac = (entry.plays as f32 / max_artist_plays as f32).clamp(0.0, 1.0);
            let art = entry
                .cover
                .as_deref()
                .and_then(|u| shell.images.get_or_best_loaded(&shell.backend, u, 32.0, 32.0, EXPORT_SCALE));
            box_el = box_el.child(
                row()
                    .w_full()
                    .h(row_h)
                    .px(6.0)
                    .gap(8.0)
                    .radius(9.0)
                    .align_center()
                    .bg(surface().with_alpha(0.32))
                    .clip()
                    .child(div().absolute(Some(0.0), None, Some(0.0), Some(0.0)).w_pct(frac).bg(accent().with_alpha(0.18)))
                    .child(text_raw(format!("{}", i + 1), bold(11.0, text_tertiary()).tabular().align(Align::Center)).w(14.0).no_shrink())
                    .child(match art {
                        Some(img) => image(img).size(28.0, 28.0).radius(14.0),
                        None => row().size(28.0, 28.0).radius(14.0).no_shrink().center().bg(panel()).child(icon("artist", 12.0, text_tertiary())),
                    })
                    .child(text_raw(entry.name.clone(), bold(11.5, text_color()).lines(1)).grow(1.0).min_w(0.0))
                    .child(text_raw(format!("{}", entry.plays), bold(11.0, text_secondary()).tabular()).no_shrink()),
            );
        }
        box_el
    };

    let hourly = stats.hourly;
    let max_hour = hourly.iter().copied().max().unwrap_or(0);
    let build_rhythm = |chart_h: f32| -> El<'static> {
        col()
            .w_full()
            .p(12.0)
            .gap(6.0)
            .radius(16.0)
            .bg(bg().with_alpha(0.45))
            .stroke(1.0, border_subtle())
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .align_center()
                    .child(text("Listening rhythm", bold(12.5, text_color())))
                    .child(text_raw(format!("{} skips", stats.skips), font(10.5, text_tertiary()).tabular())),
            )
            .child(rhythm_chart(hourly, max_hour, stats.peak_hour, chart_h, 4.0, 9.5))
    };

    let footer = row()
        .w_full()
        .justify_between()
        .align_center()
        .pad(8.0, 0.0, 0.0, 0.0)
        .child(text_raw("Natki Music", bold(11.5, text_secondary()).lines(1)))
        .child(text_raw(date_label, font(11.0, text_tertiary()).lines(1)));

    let content: El<'static> = match aspect {
        ExportAspect::Portrait45 => {
            let spotlight = row()
                .w_full()
                .gap(18.0)
                .align_center()
                .child(
                    div()
                        .size(132.0, 132.0)
                        .radius(18.0)
                        .no_shrink()
                        .clip()
                        .bg(surface())
                        .stroke(1.0, border_glass())
                        .shadow(12.0, 28.0, Color::BLACK.with_alpha(0.45))
                        .child(match hero_thumb {
                            Some(img) => image(img).size(132.0, 132.0).radius(18.0),
                            None => row().size(132.0, 132.0).center().child(icon("music", 36.0, text_tertiary())),
                        }),
                )
                .child(
                    col()
                        .grow(1.0)
                        .w(0.0)
                        .min_w(0.0)
                        .gap(4.0)
                        .child(text_raw(format!("{} min", stats.minutes), bold(44.0, text_color()).tabular().tracking(-0.04).lines(1)))
                        .child(text_raw(format!("{} plays", stats.plays), bold(17.0, text_secondary()).tabular().lines(1)))
                        .child_if(!top_song_title.is_empty(), || {
                            col()
                                .margin(8.0, 0.0, 0.0, 0.0)
                                .gap(1.0)
                                .child(text_raw(top_song_title.clone(), bold(13.0, text_color()).lines(1)))
                                .child(text_raw(top_song_artist.clone(), font(11.5, text_secondary()).lines(1)))
                        }),
                );
            let stats_row = row()
                .w_full()
                .gap(8.0)
                .child(stat_box("Streak", format!("{}d", insights.streak_days)))
                .child(stat_box("Peak hour", peak_label))
                .child(stat_box("Unique songs", stats.unique_songs.to_string()))
                .child(stat_box("Unique artists", stats.unique_artists.to_string()));
            let top_songs = build_top_songs(shell, 3, 40.0);
            let top_artists = build_top_artists(shell, 3, 40.0);
            col()
                .w_full()
                .gap(16.0)
                .child(header)
                .child(spotlight)
                .child(stats_row)
                .child(build_rhythm(72.0))
                .child(row().w_full().gap(10.0).align_start().child(top_songs).child(top_artists))
        }
        ExportAspect::Story916 => {
            let top_songs = build_top_songs(shell, 3, 42.0);
            let top_artists = build_top_artists(shell, 3, 42.0);
            col()
                .w_full()
                .gap(16.0)
                .align_center()
                .child(header)
                .child(
                    div()
                        .size(176.0, 176.0)
                        .radius(22.0)
                        .margin(10.0, 0.0, 0.0, 0.0)
                        .no_shrink()
                        .clip()
                        .bg(surface())
                        .stroke(1.0, border_glass())
                        .shadow(16.0, 34.0, Color::BLACK.with_alpha(0.48))
                        .child(match hero_thumb {
                            Some(img) => image(img).size(176.0, 176.0).radius(22.0),
                            None => row().size(176.0, 176.0).center().child(icon("music", 46.0, text_tertiary())),
                        }),
                )
                .child(
                    col()
                        .w_full()
                        .align_center()
                        .gap(4.0)
                        .child(text_raw(format!("{} min", stats.minutes), bold(48.0, text_color()).tabular().tracking(-0.04).lines(1)))
                        .child(text_raw(format!("{} plays", stats.plays), bold(17.0, text_secondary()).tabular().lines(1)))
                        .child(text(vibe_desc, font(12.5, text_tertiary()).align(Align::Center)).margin(2.0, 0.0, 0.0, 0.0)),
                )
                .child(
                    col()
                        .w_full()
                        .gap(8.0)
                        .child(row().w_full().gap(8.0).child(stat_box("Streak", format!("{}d", insights.streak_days))).child(stat_box("Peak hour", peak_label)))
                        .child(row().w_full().gap(8.0).child(stat_box("Unique songs", stats.unique_songs.to_string())).child(stat_box("Unique artists", stats.unique_artists.to_string()))),
                )
                .child(build_rhythm(84.0))
                .child(top_songs.w_full().grow(0.0))
                .child(top_artists.w_full().grow(0.0))
        }
        ExportAspect::Square11 => {
            let spotlight = row()
                .w_full()
                .gap(14.0)
                .align_center()
                .child(
                    div()
                        .size(96.0, 96.0)
                        .radius(14.0)
                        .no_shrink()
                        .clip()
                        .bg(surface())
                        .stroke(1.0, border_glass())
                        .child(match hero_thumb {
                            Some(img) => image(img).size(96.0, 96.0).radius(14.0),
                            None => row().size(96.0, 96.0).center().child(icon("music", 28.0, text_tertiary())),
                        }),
                )
                .child(
                    col()
                        .grow(1.0)
                        .w(0.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text_raw(format!("{} min", stats.minutes), bold(36.0, text_color()).tabular().tracking(-0.04).lines(1)))
                        .child(text_raw(format!("{} plays", stats.plays), bold(14.5, text_secondary()).tabular().lines(1)))
                        .child_if(!top_song_title.is_empty(), || {
                            text_raw(top_song_title.clone(), bold(12.0, text_color()).lines(1)).margin(3.0, 0.0, 0.0, 0.0)
                        }),
                );
            let stats_row = row()
                .w_full()
                .gap(8.0)
                .child(stat_box("Streak", format!("{}d", insights.streak_days)))
                .child(stat_box("Peak hour", peak_label))
                .child(stat_box("Unique songs", stats.unique_songs.to_string()))
                .child(stat_box("Unique artists", stats.unique_artists.to_string()));
            let top_songs = build_top_songs(shell, 2, 36.0);
            let top_artists = build_top_artists(shell, 2, 36.0);
            col()
                .w_full()
                .gap(12.0)
                .child(header)
                .child(spotlight)
                .child(stats_row)
                .child(build_rhythm(58.0))
                .child(row().w_full().gap(10.0).align_start().child(top_songs).child(top_artists))
        }
    };

    let pad_v = match aspect {
        ExportAspect::Square11 => 24.0,
        _ => 30.0,
    };
    let poster = div()
        .w_full()
        .h_full()
        .child(backdrop.absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)))
        .child(
            col()
                .w_full()
                .h_full()
                .pad(pad_v, 30.0, 24.0, 30.0)
                .gap(12.0)
                .justify_between()
                .child(content)
                .child(col().w_full().gap(0.0).child(div().w_full().h(1.0).bg(border_subtle())).child(footer)),
        );

    let mut export_ui = Ui::new();
    export_ui.render(scene, text_system, poster, Rect::new(0.0, 0.0, ew, eh));
}

#[cfg(test)]
mod tests {
    use super::*;
    use natki_core::library::PeriodStats;

    #[test]
    fn format_summary_includes_period_stats_and_peak_hour() {
        let ins = ListeningInsights {
            streak_days: 4,
            active_days_30d: 10,
            today_minutes: 25,
            week: PeriodStats {
                plays: 12,
                minutes: 42,
                unique_songs: 7,
                unique_artists: 3,
                skips: 1,
                peak_hour: Some(21),
                ..Default::default()
            },
            ..Default::default()
        };
        let txt = format_summary(InsightsPeriod::Week, &ins);
        assert!(txt.contains("7 days"));
        assert!(txt.contains("42 min"));
        assert!(txt.contains("12 plays"));
        assert!(txt.contains("4d streak"));
        assert!(txt.contains("Peak: 21:00"));
    }

    #[test]
    fn export_filename_matches_period_and_aspect() {
        assert_eq!(export_filename(InsightsPeriod::Week, ExportAspect::Portrait45), "natki-recap-7d-4x5.png");
        assert_eq!(export_filename(InsightsPeriod::Month, ExportAspect::Story916), "natki-recap-30d-9x16.png");
        assert_eq!(export_filename(InsightsPeriod::AllTime, ExportAspect::Square11), "natki-recap-all-1x1.png");
    }

    #[test]
    fn export_aspect_dimensions_scale_to_expected_pixels() {
        assert_eq!(ExportAspect::Portrait45.dimensions(), (540.0, 675.0));
        assert_eq!(ExportAspect::Story916.dimensions(), (540.0, 960.0));
        assert_eq!(ExportAspect::Square11.dimensions(), (540.0, 540.0));
    }

    #[test]
    fn story_slide_navigation_wraps_cleanly() {
        assert_eq!(StorySlide::Spotlight.prev(), StorySlide::Rhythm);
        assert_eq!(StorySlide::Rhythm.next(), StorySlide::Spotlight);
        assert_eq!(StorySlide::TopTrack.next(), StorySlide::TopArtist);
        assert_eq!(StorySlide::TopArtist.prev(), StorySlide::TopTrack);
    }

    #[test]
    fn listener_vibe_classifies_real_patterns() {
        assert_eq!(listener_vibe(&PeriodStats { peak_hour: Some(23), ..Default::default() }, 1).0, "Night Owl");
        assert_eq!(listener_vibe(&PeriodStats { peak_hour: Some(7), ..Default::default() }, 1).0, "Early Bird");
        assert_eq!(listener_vibe(&PeriodStats { plays: 30, unique_songs: 8, ..Default::default() }, 1).0, "On Repeat");
        assert_eq!(listener_vibe(&PeriodStats { plays: 40, unique_songs: 30, ..Default::default() }, 1).0, "Sound Explorer");
        assert_eq!(listener_vibe(&PeriodStats { plays: 10, unique_songs: 10, ..Default::default() }, 7).0, "Daily Ritual");
        assert_eq!(listener_vibe(&PeriodStats { plays: 5, unique_songs: 4, ..Default::default() }, 2).0, "Steady Listener");
    }
}
