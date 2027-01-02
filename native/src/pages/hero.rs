// the home hero frameless full-bleed ambient banner, dissolving softly into PANEL behind the shelves below

use super::shelves::Frame;
use super::Covers;
use crate::backend::CollectionId;
use crate::gfx::{Color, Fill, ImageId, Rect};
use crate::theme::{bold, font, accent, accent_ink, border_glass, border_subtle, panel, pill_active, surface, surface_hover, text_color, text_secondary};
use crate::ui::{col, div, droplet, icon, id, id_at, image, paint, row, text, Curve, DropletStyle, El, Painter, Ui};
use crate::widgets::{bounce, hover};
use natki_core::library::{local_clock_now, FollowedArtist, PlaylistSummary, SavedCollection, SavedCollectionKind};
use natki_core::youtube::models::{FeedSection, HomePage, SongItem, YTItem};
use std::collections::HashSet;

// ambient bleed height extending past Hero's layout bottom behind the Recently played heading
const BLEED_H: f32 = 84.0;

// slide timing
const SLIDE_SECS: f32 = 0.42;
const AUTO_TURN_SECS: f32 = 5.5;
const GACHA_AUTO_TURN_SECS: f32 = 11.0;

// horizontal swipe threshold, silence needed to end momentum and minimum gap between turns
const SWIPE_THRESHOLD: f32 = 46.0;
const SWIPE_QUIET_SECS: f32 = 0.28;
const SWIPE_COOLDOWN_SECS: f32 = 0.45;

// the gacha pointer's coral
const POINTER_CORAL: Color = Color::hex(0xf0908d);

// default gacha field colours before a cover's grid has loaded
const DEFAULT_LIGHT: [f32; 3] = [0.88, 0.45, 0.56];
const DEFAULT_DEEP: [f32; 3] = [0.16, 0.08, 0.14];

#[derive(Clone)]
pub enum HeroAction {
    None,
    Play(SongItem),
    AddToQueue(SongItem),
    TogglePlay,
    Open(super::Opened),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GachaFilter {
    #[default]
    All,
    Liked,
    Unplayed,
}

impl GachaFilter {
    const ALL: [Self; 3] = [Self::All, Self::Liked, Self::Unplayed];

    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Liked => "Liked",
            Self::Unplayed => "Unplayed",
        }
    }
}

#[derive(Clone)]
struct HeroCard {
    id: String,
    kind: CardKind,
    title: String,
    reason: String,
    subject: Option<String>,
    label_cover: Option<String>,
    round_label_cover: bool,
    thumbnail: Option<String>,
    song: Option<SongItem>,
    // the album or playlist the card's view button opens
    open: Option<super::Opened>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CardKind {
    Greeting,
    Gacha,
    Regular,
}

struct Slide {
    forward: bool,
    started: f32,
}

#[derive(Clone, Copy)]
enum GachaPhase {
    Idle,
    Rolling { start: f32, landing: f32, winner: usize, started: f32, duration: f32 },
    Landed { started: f32 },
}

struct Gacha {
    candidates: Vec<SongItem>,
    reel: f32,
    phase: GachaPhase,
    result: Option<SongItem>,
    speed: f32,
    kick: f32,
    burst: f32,
    pop: f32,
    last_slot: i32,
    last_time: f32,
    rng: u64,
}

impl Default for Gacha {
    fn default() -> Self {
        Self {
            candidates: Vec::new(),
            reel: 0.0,
            phase: GachaPhase::Idle,
            result: None,
            speed: 0.0,
            kick: 0.0,
            burst: 0.0,
            pop: 1.0,
            last_slot: 0,
            last_time: 0.0,
            rng: 0x9e37_79b9_7f4a_7c15,
        }
    }
}

impl Gacha {
    fn next_f32(&mut self) -> f32 {
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.rng >> 40) as f32) / ((1u32 << 24) as f32)
    }

    fn ensure_candidates(&mut self, pool: &[SongItem]) {
        if matches!(self.phase, GachaPhase::Rolling { .. }) {
            return;
        }
        if !self.candidates.is_empty() && (self.candidates.len() >= 10 || pool.len() <= self.candidates.len()) {
            return;
        }
        self.rebuild_candidates(pool);
    }

    fn rebuild_candidates(&mut self, pool: &[SongItem]) {
        if matches!(self.phase, GachaPhase::Rolling { .. }) {
            return;
        }
        let mut copy = pool.to_vec();
        for i in (1..copy.len()).rev() {
            let j = (self.next_f32() * (i + 1) as f32) as usize % (i + 1);
            copy.swap(i, j);
        }
        copy.truncate(10);
        self.candidates = copy;
        self.reel = 0.0;
        self.result = None;
    }

    fn start_roll(&mut self, pool: &[SongItem], now: f32) -> Option<SongItem> {
        if matches!(self.phase, GachaPhase::Rolling { .. }) {
            return None;
        }
        self.rng ^= (now.to_bits() as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
        self.ensure_candidates(pool);
        if self.candidates.len() < 2 {
            return pool.first().cloned();
        }
        let count = self.candidates.len();
        let winner = (self.next_f32() * count as f32) as usize % count;
        let duration = 3.2 + self.next_f32() * 2.2;
        let start = self.reel.round();
        let spins = (count * (2 + (duration / 2.5) as usize)) as f32;
        let rem = ((winner as i32 - (start as i32 + spins as i32)).rem_euclid(count as i32)) as f32;
        let landing = start + spins + rem;
        self.phase = GachaPhase::Rolling { start, landing, winner, started: now, duration };
        self.last_slot = start as i32;
        self.last_time = now;
        self.burst = 0.0;
        self.pop = 1.0;
        None
    }

    // advances the spin or win pop, giving back the winning song once on the frame it lands
    fn tick(&mut self, now: f32) -> Option<SongItem> {
        let dt = (now - self.last_time).clamp(0.001, 0.05);
        self.last_time = now;
        match self.phase {
            GachaPhase::Idle => {
                self.speed = 0.0;
                self.kick = 0.0;
                self.burst = 0.0;
                self.pop = 1.0;
                None
            }
            GachaPhase::Rolling { start, landing, winner, started, duration } => {
                let t = ((now - started) / duration).clamp(0.0, 1.0);
                let prev = self.reel;
                self.reel = start + (landing - start) * gacha_ease(t);
                let inst_speed = (self.reel - prev).abs() / dt;
                self.speed += (inst_speed - self.speed) * (1.0 - (-dt / 0.12).exp());
                let slot = self.reel.round() as i32;
                if slot != self.last_slot {
                    self.last_slot = slot;
                    self.kick = 1.0;
                } else {
                    self.kick *= (-dt / 0.08).exp();
                }
                if t >= 1.0 {
                    self.reel = landing;
                    self.speed = 0.0;
                    self.kick = 0.0;
                    let won = self.candidates.get(winner).cloned();
                    self.result = won.clone();
                    self.phase = GachaPhase::Landed { started: now };
                    return won;
                }
                None
            }
            GachaPhase::Landed { started } => {
                let bt = ((now - started) / 1.1).clamp(0.0, 1.0);
                if bt < 1.0 {
                    self.burst = bt;
                    self.pop = if bt < 0.14 {
                        1.0 + (bt / 0.14) * 0.1
                    } else {
                        let d = bt - 0.14;
                        1.0 + 0.1 * (-d * 6.0).exp() * (d * 18.0).cos()
                    };
                } else {
                    self.burst = 0.0;
                    self.pop = 1.0;
                }
                None
            }
        }
    }

    fn rolling(&self) -> bool {
        matches!(self.phase, GachaPhase::Rolling { .. })
    }
}

pub struct Hero {
    // who is greeted, nobody by name when empty
    name: String,
    day: DayPart,
    cards: Vec<HeroCard>,
    pool: Vec<SongItem>,
    liked_pool: Vec<SongItem>,
    unplayed_pool: Vec<SongItem>,
    gacha_filter: GachaFilter,
    gacha_filter_applied: GachaFilter,
    dismissed_ids: HashSet<String>,
    index: usize,
    shown_id: Option<String>,
    slide: Option<Slide>,
    last_turn: f32,
    swipe_travel: f32,
    last_swipe: f32,
    last_swipe_fire: f32,
    swipe_spent: bool,
    swipe_dir: f32,
    auto_turn_enabled: bool,
    animations_enabled: bool,
    over_hero: bool,
    scroll_p: f32,
    gacha: Gacha,
    // tracks what the cards were last built from so we only rebuild when the feed or current song changes
    built_signature: u64,
}

// what is playing while the hero is drawn
struct HeroPlayback<'s> {
    current: Option<&'s SongItem>,
    playing: bool,
    time: f32,
}

impl Hero {
    pub fn new() -> Self {
        Self {
            name: String::new(),
            day: DayPart::now(),
            cards: Vec::new(),
            pool: Vec::new(),
            liked_pool: Vec::new(),
            unplayed_pool: Vec::new(),
            gacha_filter: GachaFilter::All,
            gacha_filter_applied: GachaFilter::All,
            dismissed_ids: HashSet::new(),
            index: 0,
            shown_id: None,
            slide: None,
            last_turn: 0.0,
            swipe_travel: 0.0,
            last_swipe: -10.0,
            last_swipe_fire: -10.0,
            swipe_spent: false,
            swipe_dir: 0.0,
            auto_turn_enabled: true,
            animations_enabled: true,
            over_hero: false,
            scroll_p: 0.0,
            gacha: Gacha::default(),
            built_signature: 0,
        }
    }

    fn active_gacha_pool(&self) -> &[SongItem] {
        match self.gacha_filter {
            GachaFilter::All => &self.pool,
            GachaFilter::Liked if self.liked_pool.len() >= 2 => &self.liked_pool,
            GachaFilter::Unplayed if self.unplayed_pool.len() >= 2 => &self.unplayed_pool,
            _ => &self.pool,
        }
    }

    #[cfg(test)]
    pub fn greeting(&self) -> String {
        self.day.hello_to(&self.name)
    }

    pub fn set_name(&mut self, name: &str) {
        if self.name != name {
            self.name = name.into();
            self.built_signature = 0;
        }
    }

    // the app can stay open from the morning into the night
    fn set_day(&mut self, day: DayPart) {
        if self.day != day {
            self.day = day;
            self.built_signature = 0;
        }
    }

    pub fn height(viewport_h: f32) -> f32 {
        (viewport_h * 0.36).clamp(260.0, 320.0)
    }

    // rebuilds the carousel cards whenever the home feed, your listening or the currently playing song changes
    pub fn sync(&mut self, page: Option<&HomePage>, current: Option<&SongItem>, personal: Personal<'_>, now: f32) {
        self.set_day(DayPart::now());
        let sig = signature(page, current, personal, self.dismissed_ids.len());
        if sig == self.built_signature && !self.cards.is_empty() {
            return;
        }
        self.built_signature = sig;
        // the gacha spins your own recent and liked songs once there are enough, youtube's home only before that
        let feed_pool = extract_pool(page);
        let played_ids: HashSet<&str> = personal.gacha.iter().map(|s| s.id.as_str()).collect();
        self.pool = if personal.gacha.len() >= 4 { personal.gacha.to_vec() } else { feed_pool.clone() };
        self.liked_pool = personal.liked.iter().filter(|s| !s.thumbnail.is_empty()).cloned().collect();
        self.unplayed_pool = feed_pool.into_iter().filter(|s| !played_ids.contains(s.id.as_str())).collect();
        if self.gacha_filter != self.gacha_filter_applied {
            self.gacha_filter_applied = self.gacha_filter;
            let active = self.active_gacha_pool().to_vec();
            self.gacha.rebuild_candidates(&active);
        } else {
            let active = self.active_gacha_pool().to_vec();
            self.gacha.ensure_candidates(&active);
        }
        self.cards = build_cards(self.day, &self.name, page, current, personal, &self.pool, &self.dismissed_ids);
        if let Some(id) = &self.shown_id {
            if let Some(pos) = self.cards.iter().position(|c| &c.id == id) {
                self.index = pos;
            } else {
                self.index = self.index.min(self.cards.len().saturating_sub(1));
            }
        } else {
            self.index = 0;
        }
        self.shown_id = self.cards.get(self.index).map(|c| c.id.clone());
        self.slide = None;
        self.last_turn = now;
    }

    // advances animations, handles dot clicks, cta clicks, trackpad swipes, and auto-turn
    pub fn update(&mut self, ui: &Ui, current: Option<&SongItem>, playing: bool, scroll_p: f32, auto_turn: bool, animations: bool, now: f32) -> HeroAction {
        self.auto_turn_enabled = auto_turn;
        self.animations_enabled = animations;
        self.scroll_p = scroll_p;

        let mut action = HeroAction::None;
        if let Some(won) = self.gacha.tick(now) {
            action = HeroAction::Play(won);
        }

        if let Some(s) = &self.slide {
            if !animations || now - s.started >= SLIDE_SECS {
                self.slide = None;
                self.last_turn = now;
            }
        }

        // pager dot & arrow clicks
        if ui.clicked(id("hero-prev")) {
            self.step(-1, now);
        }
        if ui.clicked(id("hero-next")) {
            self.step(1, now);
        }
        for i in 0..self.cards.len() {
            if ui.clicked(id_at("hero-dot", i)) {
                self.go_to(i, now);
            }
        }

        // gacha source filter clicks
        for (i, &filter) in GachaFilter::ALL.iter().enumerate() {
            if ui.clicked(id_at("hero-gacha-filter", i)) && self.gacha_filter != filter {
                self.gacha_filter = filter;
                self.gacha_filter_applied = filter;
                let active = self.active_gacha_pool().to_vec();
                self.gacha.rebuild_candidates(&active);
                self.last_turn = now;
            }
        }

        // secondary glass actions
        let current_card = self.cards.get(self.index).cloned();
        if ui.clicked(id("hero-queue")) {
            if let Some(song) = current_card.as_ref().and_then(|c| c.song.clone()) {
                action = HeroAction::AddToQueue(song);
            }
        }
        if ui.clicked(id("hero-open-album")) {
            if let Some(song) = current_card.as_ref().and_then(|c| c.song.as_ref()) {
                if let Some(album) = song.album.as_ref().filter(|a| !a.id.is_empty()) {
                    action = HeroAction::Open(super::Opened {
                        id: CollectionId::Album(album.id.clone()),
                        title: album.name.clone(),
                        cover: (!song.thumbnail.is_empty()).then(|| song.thumbnail.clone()),
                    });
                }
            }
        }
        if ui.clicked(id("hero-dismiss")) {
            if let Some(card) = current_card.as_ref().filter(|c| c.kind == CardKind::Regular) {
                self.dismissed_ids.insert(card.id.clone());
                self.cards.retain(|c| c.id != card.id);
                if self.index >= self.cards.len() {
                    self.index = 0;
                }
                self.shown_id = self.cards.get(self.index).map(|c| c.id.clone());
                self.built_signature = 0;
                self.last_turn = now;
            }
        }

        // cta pill, gacha reel, headline, or right artwork click
        let current_card = self.cards.get(self.index).cloned();
        let body_clicked = current_card.as_ref().is_some_and(|c| c.kind != CardKind::Gacha)
            && (ui.clicked(id("hero-title-hit")) || ui.clicked(id("hero-art-hit")));
        if ui.clicked(id("hero-cta"))
            || body_clicked
            || (current_card.as_ref().is_some_and(|c| c.kind == CardKind::Gacha) && ui.clicked(id("hero-gacha-reel")))
        {
            if let Some(card) = current_card {
                match card.kind {
                    CardKind::Gacha => {
                        let pool = self.active_gacha_pool().to_vec();
                        if let Some(fallback) = self.gacha.start_roll(&pool, now) {
                            action = HeroAction::Play(fallback);
                        }
                        self.last_turn = now;
                    }
                    CardKind::Greeting | CardKind::Regular => {
                        if let Some(opened) = card.open.clone().filter(|_| card.song.is_none()) {
                            action = HeroAction::Open(opened);
                        } else if let Some(song) = card.song {
                            if current.is_some_and(|c| c.id == song.id) {
                                let _ = playing;
                                action = HeroAction::TogglePlay;
                            } else {
                                action = HeroAction::Play(song);
                            }
                        }
                    }
                }
            }
        }

        if ui.clicked(id("hero-quick-gacha")) {
            if let Some(gacha_idx) = self.cards.iter().position(|c| c.kind == CardKind::Gacha) {
                self.go_to(gacha_idx, now);
                let pool = self.active_gacha_pool().to_vec();
                if let Some(fallback) = self.gacha.start_roll(&pool, now) {
                    action = HeroAction::Play(fallback);
                }
                self.last_turn = now;
            }
        }

        // one card per swipe gesture so trackpad momentum never double turns the hero
        let over_hero = ui.pointer_in(id("home-hero"));
        self.over_hero = over_hero;
        self.handle_swipe(over_hero, ui.input.raw_scroll_x(), ui.input.raw_scroll_y(), now);

        // auto-advance when enabled, idle, unhovered, and near the top of the page
        let gacha_busy = self.cards.get(self.index).is_some_and(|c| c.kind == CardKind::Gacha && !matches!(self.gacha.phase, GachaPhase::Idle));
        if auto_turn && self.cards.len() > 1 && self.slide.is_none() && !over_hero && scroll_p <= 0.08 && !gacha_busy {
            let delay = if self.cards.get(self.index).is_some_and(|c| c.kind == CardKind::Gacha) { GACHA_AUTO_TURN_SECS } else { AUTO_TURN_SECS };
            if now - self.last_turn >= delay {
                self.step(1, now);
            }
        } else {
            self.last_turn = now;
        }

        action
    }

    // latches after firing so trackpad momentum tails never fire a second card turn
    fn handle_swipe(&mut self, over_hero: bool, dx: f32, dy: f32, now: f32) {
        let horiz = dx.abs() > 0.1 && dx.abs() >= dy.abs();
        if !over_hero || !horiz {
            if now - self.last_swipe > SWIPE_QUIET_SECS {
                self.swipe_travel = 0.0;
                self.swipe_spent = false;
            }
            return;
        }
        if self.swipe_spent {
            let reversed = dx.signum() != self.swipe_dir && dx.abs() >= 14.0 && now - self.last_swipe_fire >= SWIPE_COOLDOWN_SECS;
            if reversed {
                self.swipe_spent = false;
                self.swipe_travel = 0.0;
            } else {
                self.last_swipe = now;
                self.swipe_travel = 0.0;
                return;
            }
        }
        if now - self.last_swipe > SWIPE_QUIET_SECS || (self.swipe_travel != 0.0 && dx.signum() != self.swipe_travel.signum()) {
            self.swipe_travel = 0.0;
        }
        self.last_swipe = now;
        if now - self.last_swipe_fire < SWIPE_COOLDOWN_SECS || dx.abs() < 1.5 {
            return;
        }
        self.swipe_travel += dx;
        if self.swipe_travel.abs() >= SWIPE_THRESHOLD {
            let step = if self.swipe_travel > 0.0 { 1 } else { -1 };
            self.swipe_dir = step as f32;
            self.swipe_spent = true;
            self.swipe_travel = 0.0;
            self.last_swipe_fire = now;
            self.step(step, now);
        }
    }

    pub fn step(&mut self, delta: isize, now: f32) {
        let count = self.cards.len();
        if count <= 1 || (self.cards.get(self.index).is_some_and(|c| c.kind == CardKind::Gacha) && self.gacha.rolling()) {
            return;
        }
        let to = ((self.index as isize + delta).rem_euclid(count as isize)) as usize;
        self.transition(to, delta > 0, now);
    }

    pub fn go_to(&mut self, to: usize, now: f32) {
        let count = self.cards.len();
        if count <= 1 || to >= count || to == self.index {
            return;
        }
        if self.cards.get(self.index).is_some_and(|c| c.kind == CardKind::Gacha) && self.gacha.rolling() {
            return;
        }
        self.transition(to, to > self.index, now);
    }

    fn transition(&mut self, to: usize, forward: bool, now: f32) {
        self.index = to;
        self.shown_id = self.cards.get(to).map(|c| c.id.clone());
        self.slide = Some(Slide { forward, started: now });
        self.last_turn = now;
    }

    // the cover url currently featured by the hero, useful for tinting the ambient wash
    pub fn active_cover(&self) -> Option<&str> {
        self.cards.get(self.index).and_then(|c| c.thumbnail.as_deref())
    }

    // true while the hero itself is continuously animating (a slide or an active gacha spin)
    pub fn is_animating(&self, scroll_y: f32, viewport_h: f32) -> bool {
        let p = (scroll_y / Self::height(viewport_h).max(1.0)).clamp(0.0, 1.0);
        if p >= 0.99 {
            return false;
        }
        if self.slide.is_some() {
            return true;
        }
        self.cards.get(self.index).is_some_and(|c| c.kind == CardKind::Gacha) && (self.gacha.rolling() || self.gacha.burst > 0.0)
    }

    // seconds until the hero wants to redraw for auto-turn or its thin active-dot progress bar
    pub fn next_auto_turn(&self, scroll_y: f32, viewport_h: f32, now: f32) -> Option<f32> {
        let p = (scroll_y / Self::height(viewport_h).max(1.0)).clamp(0.0, 1.0);
        if !self.auto_turn_enabled || self.cards.len() <= 1 || self.slide.is_some() || self.over_hero || p > 0.08 {
            return None;
        }
        let is_gacha = self.cards.get(self.index).is_some_and(|c| c.kind == CardKind::Gacha);
        if is_gacha && !matches!(self.gacha.phase, GachaPhase::Idle) {
            return None;
        }
        let delay = if is_gacha { GACHA_AUTO_TURN_SECS } else { AUTO_TURN_SECS };
        let remaining = (self.last_turn + delay - now).max(0.0);
        if self.animations_enabled {
            Some(remaining.min(0.12))
        } else {
            Some(remaining)
        }
    }

    fn auto_turn_progress(&self, now: f32) -> Option<f32> {
        let is_gacha = self.cards.get(self.index).is_some_and(|c| c.kind == CardKind::Gacha);
        if !self.auto_turn_enabled
            || !self.animations_enabled
            || self.cards.len() <= 1
            || self.slide.is_some()
            || self.over_hero
            || self.scroll_p > 0.08
            || (is_gacha && !matches!(self.gacha.phase, GachaPhase::Idle))
        {
            return None;
        }
        let delay = if is_gacha { GACHA_AUTO_TURN_SECS } else { AUTO_TURN_SECS };
        Some(((now - self.last_turn) / delay).clamp(0.0, 1.0))
    }

    // frameless full-bleed ambient banner: blurred cover + brightness-clamped color bleed + feathered right artwork
    pub fn view<'a>(
        &self,
        ui: &mut Ui,
        covers: &mut Covers<'_>,
        frame: &Frame,
        viewport_h: f32,
        scroll_y: f32,
        current: Option<&SongItem>,
        playing: bool,
        time: f32,
    ) -> El<'a> {
        let hero_h = Self::height(viewport_h);
        if scroll_y >= hero_h + BLEED_H {
            return div().w_full().h(hero_h).no_shrink();
        }

        let base_bg = panel();
        let usable = (frame.width - frame.content_x - frame.gutter).max(240.0);
        let art_h = hero_h + 44.0;
        let art_w = (frame.width * 0.48).min(art_h * 1.55).min(600.0).max(frame.width * 0.44);
        let cover_side = art_w.max(art_h);
        let top_pad = (frame.top - 4.0).max(36.0);

        // pre-warm adjacent hero covers (as square 1:1 textures) and soft blur textures so slides never flash blank
        if self.cards.len() > 1 {
            for step in [1isize, -1isize] {
                let idx = ((self.index as isize + step).rem_euclid(self.cards.len() as isize)) as usize;
                if let Some(card) = self.cards.get(idx) {
                    if card.kind == CardKind::Gacha {
                        for s in self.gacha.candidates.iter().take(6) {
                            covers.get(&s.thumbnail, 160.0, 160.0);
                        }
                    } else if let Some(url) = card.thumbnail.as_deref() {
                        covers.get(url, cover_side, cover_side);
                        let _ = covers.images.soft(covers.backend, url);
                    }
                }
            }
        }

        let active_idx = self.index;
        let Some(card) = self.cards.get(active_idx) else {
            return div().w_full().h(hero_h).no_shrink().bg_vertical(surface(), base_bg);
        };

        let slide_ease = self.slide.as_ref().map(|s| {
            let t = ((time - s.started) / SLIDE_SECS).clamp(0.0, 1.0);
            (s.forward, hero_ease(t))
        });
        let (slide_op, slide_dx) = match slide_ease {
            Some((forward, u)) => (u, (if forward { 12.0 } else { -12.0 }) * (1.0 - u)),
            None => (1.0, 0.0),
        };

        let gacha_covers: Vec<Option<ImageId>> = if card.kind == CardKind::Gacha {
            self.gacha.candidates.iter().map(|s| covers.get(&s.thumbnail, 160.0, 160.0)).collect()
        } else {
            Vec::new()
        };

        let gacha_cover_url = if card.kind == CardKind::Gacha && !self.gacha.candidates.is_empty() {
            let idx = (self.gacha.reel.round() as i32).rem_euclid(self.gacha.candidates.len() as i32) as usize;
            self.gacha.candidates.get(idx).map(|s| s.thumbnail.as_str())
        } else {
            None
        };
        let cover_url = match card.kind {
            CardKind::Gacha => gacha_cover_url,
            CardKind::Greeting | CardKind::Regular => card.thumbnail.as_deref(),
        };
        let soft_bg = cover_url.and_then(|u| covers.images.soft(covers.backend, u));
        let glare = cover_url.map_or(0.0, |u| covers.images.glare(u));
        let left_lum = cover_url.map_or(0.08, |u| cover_left_luminance(u, covers));
        let (scrim_left_a, scrim_mid_a) = adaptive_scrim_alphas(left_lum, glare);
        let right_cover = if card.kind != CardKind::Gacha {
            cover_url.and_then(|u| covers.get(u, cover_side, cover_side))
        } else {
            None
        };
        let tint = match card.kind {
            CardKind::Gacha => {
                let (light, _) = gacha_tint(&self.gacha, covers);
                banner_ambient_tint(light)
            }
            CardKind::Greeting | CardKind::Regular => cover_url
                .map(|url| hero_cover_tint(url, covers))
                .unwrap_or(Color::hex(0x282832)),
        };

        let ambient_layer = paint(move |painter, rect| {
            // 1. base cover color wash across the full-bleed banner and 72px overflow bleed
            painter.scene.fill(
                rect,
                0.0,
                Fill::Linear {
                    from: (rect.x, rect.y),
                    to: (rect.x, rect.bottom()),
                    start: tint.with_alpha(0.58),
                    end: Color::TRANSPARENT,
                },
            );
            painter.scene.fill(
                rect,
                0.0,
                Fill::Radial {
                    center: (rect.right() - art_w * 0.45, rect.y + hero_h * 0.45),
                    radius: (rect.w * 0.65, rect.h * 0.95),
                    inner: tint.with_alpha(0.32),
                    outer: Color::TRANSPARENT,
                    eased: true,
                },
            );

            // 2. magnified soft-blurred cover backdrop fading vertically into the page
            if let Some(soft) = soft_bg {
                painter.scene.image_uv_ramped(
                    soft,
                    rect,
                    [0.12, 0.08, 0.88, 0.72],
                    (0.46 - 0.16 * glare).max(0.18),
                    [Some(((rect.x, rect.bottom()), (rect.x, rect.y + hero_h * 0.36))), None],
                );
            }
            if glare > 0.05 {
                painter.scene.fill(
                    rect,
                    0.0,
                    Fill::Linear {
                        from: (rect.x, rect.y),
                        to: (rect.x, rect.bottom()),
                        start: base_bg.with_alpha(0.26 * glare),
                        end: Color::TRANSPARENT,
                    },
                );
            }

            // 3. right-side feathered cover artwork anchored at the top so portraits never lose heads
            if let Some(tex) = right_cover {
                let art_rect = Rect::new(rect.right() - art_w, rect.y, art_w, art_h.min(rect.h));
                let a = art_rect.w / art_rect.h.max(1.0);
                let uv = if a >= 1.0 {
                    let v_span = (1.0 / a).clamp(0.4, 1.0);
                    [0.0, 0.0, 1.0, v_span]
                } else {
                    let u_span = a.clamp(0.4, 1.0);
                    [0.5 - u_span * 0.5, 0.0, 0.5 + u_span * 0.5, 1.0]
                };
                painter.scene.image_uv_ramped(
                    tex,
                    art_rect,
                    uv,
                    (0.94 - 0.12 * glare) * slide_op,
                    [
                        Some(((art_rect.x, art_rect.y), (art_rect.x + art_rect.w * 0.36, art_rect.y))),
                        Some(((art_rect.x, art_rect.bottom()), (art_rect.x, art_rect.bottom() - art_rect.h * 0.38))),
                    ],
                );
            }

            // 4. adaptive luminance-aware readability scrim behind Hello / metadata / CTA pills (WCAG AA >= 4.5:1)
            painter.scene.fill(
                rect,
                0.0,
                Fill::Linear {
                    from: (rect.x, rect.y),
                    to: (rect.x + rect.w * 0.72, rect.y),
                    start: base_bg.with_alpha(scrim_left_a),
                    end: base_bg.with_alpha(scrim_mid_a),
                },
            );

            // 5. two-stage smooth bottom-to-top dissolve ending cleanly at PANEL (#101012)
            painter.scene.fill(
                rect,
                0.0,
                Fill::Linear {
                    from: (rect.x, rect.y + hero_h * 0.26),
                    to: (rect.x, rect.bottom()),
                    start: Color::TRANSPARENT,
                    end: base_bg.with_alpha(0.42),
                },
            );
            painter.scene.fill(
                rect,
                0.0,
                Fill::Linear {
                    from: (rect.x, rect.y + hero_h * 0.58),
                    to: (rect.x, rect.bottom()),
                    start: Color::TRANSPARENT,
                    end: base_bg,
                },
            );
        })
        .absolute(Some(0.0), Some(0.0), Some(-BLEED_H), Some(0.0));

        let gacha_side = (hero_h - top_pad - 24.0).clamp(140.0, 200.0);
        let right_slot = if card.kind == CardKind::Gacha {
            let reel = self.gacha.reel;
            let speed = self.gacha.speed;
            let kick = self.gacha.kick;
            let burst = self.gacha.burst;
            let pop = self.gacha.pop;
            div()
                .id(id("hero-gacha-reel"))
                .size(gacha_side, gacha_side)
                .no_shrink()
                .radius(14.0)
                .bg(Color::rgba(18.0 / 255.0, 18.0 / 255.0, 21.0 / 255.0, 0.85))
                .clip()
                .child(
                    paint(move |painter, rect| {
                        painter.scene.push_clip(rect, 14.0);
                        paint_gacha_reel_compact(painter, rect, &gacha_covers, reel, speed, kick, burst, pop);
                        painter.scene.pop_clip();
                    })
                    .w_full()
                    .h_full(),
                )
        } else if usable >= 520.0 {
            let can_open_art = card.open.is_some() || card.song.is_some();
            let art_hit = div().w((art_w * 0.62).max(120.0)).h_full().no_shrink();
            if can_open_art { art_hit.id(id("hero-art-hit")) } else { art_hit }
        } else {
            div().w(0.0).h(0.0).no_shrink()
        };

        let raw_rubber = if self.swipe_travel.abs() > 0.5 {
            -self.swipe_travel.signum() * (1.0 - (-self.swipe_travel.abs() / 42.0).exp()) * 26.0
        } else {
            0.0
        };
        let rubber_dx = if self.animations_enabled {
            ui.anim(id("hero-rubber"), raw_rubber, 0.14, Curve::Ios)
        } else {
            0.0
        };
        let left_col = self.left_column(ui, covers, card, usable, HeroPlayback { current, playing, time });
        let body = row()
            .w_full()
            .h_full()
            .align_center()
            .gap(16.0)
            .pad(top_pad, frame.gutter, 28.0, frame.content_x)
            .opacity(slide_op)
            .offset(slide_dx + rubber_dx, 0.0)
            .child(left_col)
            .child(right_slot);

        div()
            .sensor(id("home-hero"))
            .w_full()
            .h(hero_h)
            .no_shrink()
            .child(ambient_layer)
            .child(body)
    }

    fn left_column<'a>(&self, ui: &mut Ui, covers: &mut Covers<'_>, card: &HeroCard, usable: f32, playback: HeroPlayback<'_>) -> El<'a> {
        let HeroPlayback { current, playing, time } = playback;
        let title_size = (usable * 0.030).clamp(26.0, 36.0);
        let is_gacha = card.kind == CardKind::Gacha;
        let is_greeting = card.kind == CardKind::Greeting;

        let (reason, subject, title, card_playing) = if is_gacha {
            let rolling = self.gacha.rolling();
            match &self.gacha.result {
                Some(res) if !rolling => {
                    let res_playing = playing && current.is_some_and(|c| c.id == res.id);
                    let lbl = if res_playing { "Now playing" } else { "You got" };
                    (lbl.to_string(), None, format_song_title(res), res_playing)
                }
                _ => ("Quick mix".to_string(), None, crate::i18n::tr_str("Random plays").to_string(), false),
            }
        } else {
            let is_playing = playing && card.song.as_ref().is_some_and(|s| current.is_some_and(|c| c.id == s.id));
            let reason = if is_playing { "Now playing".to_string() } else { card.reason.clone() };
            let subject = if is_greeting || !is_playing { card.subject.clone() } else { None };
            (reason, subject, card.title.clone(), is_playing)
        };

        let label_cover_img = if !card_playing {
            card.label_cover.as_deref().and_then(|url| covers.get(url, 20.0, 20.0))
        } else {
            None
        };

        let eyebrow = if is_greeting {
            let mut line = row().w_full().min_w(0.0).gap(6.0).align_center();
            line = line.child(text(crate::i18n::tr(reason.into()), font(14.0, text_secondary()).lines(1)).no_shrink());
            if let Some(sub) = subject {
                line = line.child(text(sub, font(14.0, text_color()).lines(1)).grow(1.0).min_w(0.0));
            }
            line
        } else {
            let mut line = row().w_full().min_w(0.0).gap(6.0).align_center();
            line = line.child(text(crate::i18n::tr(reason.into()), font(13.0, text_secondary()).lines(1)).no_shrink());
            if let Some(img) = label_cover_img {
                let rad = if card.round_label_cover { 9.0 } else { 4.0 };
                line = line.child(image(img).size(18.0, 18.0).radius(rad).no_shrink());
            }
            if let Some(sub) = subject {
                line = line.child(text(sub, font(13.0, text_color()).lines(1)).grow(1.0).min_w(0.0));
            }
            line
        };

        let gacha_filter_row = is_gacha.then(|| {
            let active_idx = GachaFilter::ALL.iter().position(|&f| f == self.gacha_filter);
            let gf_drop = droplet(
                ui,
                id("hero-gacha-filter-drop"),
                active_idx.map(|i| id_at("hero-gacha-filter", i)),
                None,
                DropletStyle::subtle(999.0),
            );
            let mut pills = row().gap(4.0).align_center().child(gf_drop.layer);
            for (i, &filter) in GachaFilter::ALL.iter().enumerate() {
                let fid = id_at("hero-gacha-filter", i);
                let active = self.gacha_filter == filter;
                let act_t = ui.active_t(fid, active);
                let fh = hover(ui, fid);
                let fp = bounce(ui, fid, 1.0, 0.94);
                let bg = if active && !gf_drop.active_drawn {
                    pill_active()
                } else if active {
                    Color::TRANSPARENT
                } else {
                    surface().with_alpha(0.45 + 0.25 * fh)
                };
                pills = pills.child(
                    row()
                        .id(fid)
                        .h(24.0)
                        .px(10.0)
                        .radius(999.0)
                        .center()
                        .no_shrink()
                        .bg(bg)
                        .stroke(1.0, border_subtle().with_alpha(border_subtle().a * (1.0 - act_t)))
                        .scale(fp)
                        .child(text(filter.label(), bold(11.5, text_secondary().lerp(text_color(), act_t.max(fh * 0.6))).lines(1))),
                );
            }
            pills
        });

        let title_str = if is_greeting { crate::i18n::tr(title.into()).into_owned() } else { title };
        let title_el = text(title_str, bold(title_size, text_color()).line_height(1.12).lines(2));
        let top_raw = if is_greeting {
            col().min_w(0.0).gap(6.0).child(title_el).child(eyebrow)
        } else {
            col().min_w(0.0).gap(6.0).child(eyebrow).child(title_el).child_opt(gacha_filter_row)
        };
        let top_clickable = !is_gacha && (card.open.is_some() || card.song.is_some());
        let top_block = if top_clickable {
            let th = hover(ui, id("hero-title-hit"));
            top_raw.id(id("hero-title-hit")).opacity(0.92 + 0.08 * th)
        } else {
            top_raw
        };

        let opens_page = !is_gacha && card.song.is_none();
        let rolling = is_gacha && self.gacha.rolling();
        let (lead_icon, btn_word, trail_icon) = if is_gacha {
            (Some("shuffle"), if rolling { "Rolling..." } else { "Roll" }, None)
        } else if opens_page {
            (None, "View", Some("arrowRight"))
        } else if card_playing {
            (Some("pause"), "Pause", None)
        } else {
            (Some("play"), "Play", None)
        };

        let mut actions = row().w_full().align_center().gap(8.0);
        if is_gacha || card.song.is_some() || card.thumbnail.is_some() {
            let cta_id = id("hero-cta");
            let h = hover(ui, cta_id);
            let press = bounce(ui, cta_id, 1.0, 0.94);
            let mut pill = row()
                .id(cta_id)
                .h(38.0)
                .px(20.0)
                .gap(7.0)
                .radius(19.0)
                .align_center()
                .no_shrink()
                .bg(accent().with_alpha(if rolling { 0.70 } else { 0.92 + 0.08 * h }))
                .scale(if rolling { 1.0 } else { press });
            if let Some(name) = lead_icon {
                pill = pill.child(icon(name, 13.0, accent_ink()));
            }
            pill = pill.child(text(btn_word, bold(13.5, accent_ink()).lines(1)));
            if let Some(name) = trail_icon {
                pill = pill.child(icon(name, 13.0, accent_ink()));
            }
            actions = actions.child(pill);
        }

        let glass_pill_bg = |h: f32| surface().with_alpha(0.76 + 0.18 * h);

        if !is_gacha && card.song.is_some() && usable >= 540.0 {
            let qid = id("hero-queue");
            let qh = hover(ui, qid);
            let qp = bounce(ui, qid, 1.0, 0.94);
            actions = actions.child(
                row()
                    .id(qid)
                    .h(38.0)
                    .px(14.0)
                    .gap(6.0)
                    .radius(19.0)
                    .align_center()
                    .no_shrink()
                    .bg(glass_pill_bg(qh))
                    .stroke(1.0, border_glass())
                    .scale(qp)
                    .child(icon("queueMusic", 13.5, text_secondary().lerp(text_color(), qh)))
                    .child(text("Add to queue", bold(12.5, text_color()).lines(1))),
            );
        }

        if !is_gacha && card.song.as_ref().is_some_and(|s| s.album.as_ref().is_some_and(|a| !a.id.is_empty())) && usable >= 680.0 {
            let aid = id("hero-open-album");
            let ah = hover(ui, aid);
            let ap = bounce(ui, aid, 1.0, 0.94);
            actions = actions.child(
                row()
                    .id(aid)
                    .h(38.0)
                    .px(14.0)
                    .gap(6.0)
                    .radius(19.0)
                    .align_center()
                    .no_shrink()
                    .bg(glass_pill_bg(ah))
                    .stroke(1.0, border_glass())
                    .scale(ap)
                    .child(icon("album", 13.5, text_secondary().lerp(text_color(), ah)))
                    .child(text("Open album", bold(12.5, text_color()).lines(1))),
            );
        }

        let has_gacha = self.cards.iter().any(|c| c.kind == CardKind::Gacha);
        if !is_gacha && has_gacha && usable >= 520.0 && card.song.is_none() {
            let qid = id("hero-quick-gacha");
            let qh = hover(ui, qid);
            let qp = bounce(ui, qid, 1.0, 0.95);
            actions = actions.child(
                row()
                    .id(qid)
                    .h(38.0)
                    .px(16.0)
                    .gap(6.0)
                    .radius(19.0)
                    .align_center()
                    .no_shrink()
                    .bg(glass_pill_bg(qh))
                    .stroke(1.0, border_glass())
                    .scale(qp)
                    .child(icon("shuffle", 13.5, text_secondary().lerp(text_color(), qh)))
                    .child(text("Quick mix", bold(13.0, text_color()).lines(1))),
            );
        }

        if card.kind == CardKind::Regular && self.cards.len() > 2 {
            let did = id("hero-dismiss");
            let dh = hover(ui, did);
            let dp = bounce(ui, did, 1.0, 0.90);
            actions = actions.child(
                row()
                    .id(did)
                    .size(28.0, 28.0)
                    .radius(14.0)
                    .center()
                    .no_shrink()
                    .bg(surface().with_alpha(0.62 + 0.24 * dh))
                    .stroke(1.0, border_subtle().lerp(border_glass(), dh))
                    .scale(dp)
                    .child(icon("close", 11.5, text_secondary().lerp(text_color(), dh))),
            );
        }

        if self.cards.len() > 1 {
            let prev_id = id("hero-prev");
            let prev_h = hover(ui, prev_id);
            let prev_p = bounce(ui, prev_id, 1.0, 0.90);
            let next_id = id("hero-next");
            let next_h = hover(ui, next_id);
            let next_p = bounce(ui, next_id, 1.0, 0.90);
            let progress = self.auto_turn_progress(time);

            let mut dots = row().gap(2.0).align_center().no_shrink();
            for i in 0..self.cards.len() {
                let dot_id = id_at("hero-dot", i);
                let active = i == self.index;
                let target_w = if active { if progress.is_some() { 24.0 } else { 18.0 } } else { 6.0 };
                let w = if self.animations_enabled {
                    ui.anim(id_at("hero-dot-w", i), target_w, 0.30, Curve::Ios)
                } else {
                    target_w
                };
                let h = hover(ui, dot_id);
                let pill_el = if active {
                    if let Some(p) = progress {
                        div()
                            .size(w, 6.0)
                            .radius(3.0)
                            .bg(text_color().with_alpha(0.26))
                            .clip()
                            .child(div().w(w * p).h(6.0).radius(3.0).bg(accent()))
                    } else {
                        div().size(w, 6.0).radius(3.0).bg(text_color().with_alpha(0.92))
                    }
                } else {
                    div().size(w, 6.0).radius(3.0).bg(text_color().with_alpha(0.32 + 0.36 * h))
                };
                // taller hit box around the sleek visual pill so clicking dots is effortless
                dots = dots.child(div().id(dot_id).h(26.0).px(3.0).center().child(pill_el));
            }
            let nav_btn = |bid, glyph, h: f32, p: f32| {
                row()
                    .id(bid)
                    .size(28.0, 28.0)
                    .radius(14.0)
                    .center()
                    .no_shrink()
                    .bg(surface().with_alpha(0.62 + 0.24 * h))
                    .stroke(1.0, border_subtle().lerp(border_glass(), h))
                    .scale(p)
                    .child(icon(glyph, 12.0, text_secondary().lerp(text_color(), h)))
            };
            actions = actions.child(
                row()
                    .gap(4.0)
                    .align_center()
                    .no_shrink()
                    .margin(0.0, 0.0, 0.0, 6.0)
                    .child(nav_btn(prev_id, "arrowLeft", prev_h, prev_p))
                    .child(dots)
                    .child(nav_btn(next_id, "arrowRight", next_h, next_p)),
            );
        }

        col().grow(1.0).min_w(0.0).h_full().justify_between().child(top_block).child(actions)
    }
}

fn paint_gacha_reel_compact(p: &mut Painter<'_>, rect: Rect, covers: &[Option<ImageId>], reel: f32, speed: f32, kick: f32, burst: f32, pop: f32) {
    let unit = rect.h / 204.0;
    let focus = 112.0 * unit;
    let center_x = rect.x + rect.w * 0.56;
    let center_y = rect.y + rect.h * 0.50;
    let count = covers.len();

    if count > 0 {
        let stretch = 1.0 + (speed / 120.0).min(0.08);
        let mut order: Vec<(usize, f32)> = (0..count)
            .map(|i| (i, reel_distance(i, reel, count)))
            .filter(|(_, d)| d.abs() < 2.2)
            .collect();
        order.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));

        for (i, d) in order {
            let near = (1.0 - d.abs()).clamp(0.0, 1.0);
            let landed = if near > 0.5 { pop } else { 1.0 };
            let scale = (0.82 + 0.18 * near) * landed;
            let op = (1.9 - d.abs()).clamp(0.0, 1.0);
            let card_w = focus * scale;
            let card_h = focus * scale * stretch * (1.0 - d.abs().min(1.2) * 0.08);
            let x = center_x - card_w * 0.5;
            let y = center_y + d * 102.0 * unit - card_h * 0.5;
            let card_rect = Rect::new(x, y, card_w, card_h);
            let radius = 12.0 * unit * scale;
            if let Some(img) = covers[i] {
                p.scene.image(img, card_rect, radius, op);
            } else {
                p.scene.fill(card_rect, radius, surface_hover().with_alpha(op));
            }
        }
    }

    let top_h = rect.h * 0.30;
    p.scene.fill(
        Rect::new(rect.x, rect.y, rect.w, top_h),
        0.0,
        Fill::Linear { from: (rect.x, rect.y), to: (rect.x, rect.y + top_h), start: Color::BLACK.with_alpha(0.68), end: Color::TRANSPARENT },
    );
    let bot_y = rect.y + rect.h * 0.70;
    p.scene.fill(
        Rect::new(rect.x, bot_y, rect.w, rect.bottom() - bot_y),
        0.0,
        Fill::Linear { from: (rect.x, bot_y), to: (rect.x, rect.bottom()), start: Color::TRANSPARENT, end: Color::BLACK.with_alpha(0.76) },
    );

    let win_pop = if burst > 0.0 { 1.0 + 0.14 * (burst * std::f32::consts::PI).sin() } else { 1.0 };
    let ptr_size = 24.0 * unit * win_pop;
    let px = center_x - focus * 0.5 - 30.0 * unit - kick * 4.0;
    let py = center_y - ptr_size * 0.5;
    p.icons.draw(p.scene, p.text, "pointer", Rect::new(px, py, ptr_size, ptr_size), POINTER_CORAL);
}

fn relative_luminance(rgb: [f32; 3]) -> f32 {
    let ch = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * ch(rgb[0]) + 0.7152 * ch(rgb[1]) + 0.0722 * ch(rgb[2])
}

fn cover_left_luminance(url: &str, covers: &Covers<'_>) -> f32 {
    let Some(grid) = covers.images.grid(url) else {
        return covers.images.glare(url) * 0.6;
    };
    let mut sum = 0.0f32;
    let mut weight = 0.0f32;
    for (idx, c) in grid.chunks_exact(4).enumerate() {
        let col = idx % 4;
        let row = idx / 4;
        let w = match (col, row) {
            (0..=1, 0..=2) => 2.0,
            (0..=1, _) => 1.5,
            (2, _) => 0.75,
            _ => 0.25,
        };
        sum += relative_luminance([c[0], c[1], c[2]]) * w;
        weight += w;
    }
    if weight > 0.0 { sum / weight } else { 0.08 }
}

// maps background luminance + glare to dark scrim alphas guaranteeing WCAG AA >= 4.5:1 even over white artwork
fn adaptive_scrim_alphas(luminance: f32, glare: f32) -> (f32, f32) {
    let brightness = luminance.clamp(0.0, 1.0).max(glare.clamp(0.0, 1.0) * 0.85);
    let left = 0.68 + 0.20 * brightness;
    let mid = 0.10 + 0.14 * brightness;
    (left.min(0.88), mid.min(0.24))
}

fn hero_cover_tint(url: &str, covers: &Covers<'_>) -> Color {
    if let Some(grid) = covers.images.grid(url) {
        let mut best: Option<[f32; 3]> = None;
        let mut best_score = -1.0f32;
        for c in grid.chunks_exact(4) {
            let max = c[0].max(c[1]).max(c[2]);
            let min = c[0].min(c[1]).min(c[2]);
            if max <= 0.08 {
                continue;
            }
            let score = (max - min) + max * 0.35;
            if score > best_score {
                best_score = score;
                best = Some([c[0], c[1], c[2]]);
            }
        }
        if let Some(rgb) = best {
            return banner_ambient_tint(rgb);
        }
    }
    if let Some(theme) = covers.images.theme(url) {
        return banner_ambient_tint([theme.r, theme.g, theme.b]);
    }
    Color::hex(0x282832)
}

// clamps cover hues into a controlled ambient brightness range so white or bright covers never blow out the banner
fn banner_ambient_tint(rgb: [f32; 3]) -> Color {
    let (r, g, b) = (rgb[0].clamp(0.0, 1.0), rgb[1].clamp(0.0, 1.0), rgb[2].clamp(0.0, 1.0));
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let l = (max + min) * 0.5;
    let mut s = if d < 1e-5 { 0.0 } else { d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5) };
    let h = if d < 1e-5 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } * 60.0;
    let l_out = if d > 0.04 {
        s = s.clamp(0.28, 0.62);
        l.clamp(0.18, 0.36)
    } else {
        s = s.min(0.10);
        l.clamp(0.14, 0.24)
    };
    let c = (1.0 - (2.0 * l_out - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let (r1, g1, b1) = match (h as u32 / 60) % 6 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l_out - c * 0.5;
    Color::rgba((r1 + m).clamp(0.0, 1.0), (g1 + m).clamp(0.0, 1.0), (b1 + m).clamp(0.0, 1.0), 1.0)
}

// extracts a light and deep tint pair from the focused gacha song's cover colour grid
fn gacha_tint(gacha: &Gacha, covers: &Covers<'_>) -> ([f32; 3], [f32; 3]) {
    let n = gacha.candidates.len();
    if n == 0 {
        return (DEFAULT_LIGHT, DEFAULT_DEEP);
    }
    let base = gacha.reel.floor() as i32;
    let frac = gacha.reel - base as f32;
    let ia = base.rem_euclid(n as i32) as usize;
    let ib = (base + 1).rem_euclid(n as i32) as usize;
    let tint_of = |song: &SongItem| -> ([f32; 3], [f32; 3]) {
        let Some(grid) = covers.images.grid(&song.thumbnail) else {
            return (DEFAULT_LIGHT, DEFAULT_DEEP);
        };
        let mut best = DEFAULT_LIGHT;
        let mut best_sat = -1.0f32;
        for c in grid.chunks_exact(4) {
            let max = c[0].max(c[1]).max(c[2]);
            let min = c[0].min(c[1]).min(c[2]);
            let score = (max - min) + max * 0.35;
            if score > best_sat {
                best_sat = score;
                best = [c[0], c[1], c[2]];
            }
        }
        let light = [(best[0] * 1.35 + 0.12).min(0.96), (best[1] * 1.35 + 0.12).min(0.96), (best[2] * 1.35 + 0.12).min(0.96)];
        let deep = [(best[0] * 0.32).max(0.04), (best[1] * 0.32).max(0.04), (best[2] * 0.32).max(0.04)];
        (light, deep)
    };
    let (la, da) = tint_of(&gacha.candidates[ia]);
    let (lb, db) = tint_of(&gacha.candidates[ib]);
    let mix = |a: [f32; 3], b: [f32; 3]| [a[0] + (b[0] - a[0]) * frac, a[1] + (b[1] - a[1]) * frac, a[2] + (b[2] - a[2]) * frac];
    (mix(la, lb), mix(da, db))
}

fn reel_distance(index: usize, reel: f32, count: usize) -> f32 {
    let c = count as f32;
    let mut d = (reel - index as f32).rem_euclid(c);
    if d >= c * 0.5 {
        d -= c;
    }
    d
}

fn gacha_ease(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u * u
}

// cubic-bezier(0.32, 0.0, 0.15, 1.0), the hero's slide curve
fn hero_ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let bez = |a: f32, b: f32, t: f32| {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    let slope = |a: f32, b: f32, t: f32| {
        let u = 1.0 - t;
        3.0 * u * u * a + 6.0 * u * t * (b - a) + 3.0 * t * t * (1.0 - b)
    };
    let mut t = x;
    for _ in 0..8 {
        let err = bez(0.32, 0.15, t) - x;
        let d = slope(0.32, 0.15, t);
        if err.abs() < 1e-5 || d.abs() < 1e-6 {
            break;
        }
        t = (t - err / d).clamp(0.0, 1.0);
    }
    bez(0.0, 1.0, t)
}

fn format_song_title(song: &SongItem) -> String {
    let artists = song.artist_names();
    if artists.is_empty() { song.title.clone() } else { format!("{} - {}", song.title, artists) }
}

fn sentence_case(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str().to_lowercase()),
        None => String::new(),
    }
}

fn extract_pool(page: Option<&HomePage>) -> Vec<SongItem> {
    let Some(page) = page else { return Vec::new() };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for sec in &page.sections {
        for item in &sec.items {
            if let YTItem::Song(song) = item {
                if !song.thumbnail.is_empty() && seen.insert(song.id.clone()) {
                    out.push(song.clone());
                }
            }
        }
    }
    out
}

fn item_card_title(item: &YTItem) -> String {
    match item {
        YTItem::Song(s) => format_song_title(s),
        _ => item.title().to_string(),
    }
}

// what home knows about your own listening, so the carousel is about you first and youtube's home only fills in
#[derive(Clone, Copy, Default)]
pub struct Personal<'a> {
    // the song you played last, for continue when nothing is playing
    pub recent: Option<&'a SongItem>,
    // your recent and liked songs for the gacha
    pub gacha: &'a [SongItem],
    pub liked: &'a [SongItem],
    pub forgotten: &'a [SongItem],
    pub followed: &'a [FollowedArtist],
    pub saved_collections: &'a [SavedCollection],
    pub playlists: &'a [PlaylistSummary],
    pub hourly: &'a [u32],
    // the recommendation rows grown from what you play, new releases from your artists first
    pub picks: &'a [FeedSection],
}

// the most personal rows go first and get at most this many cards, so youtube's home still has a say
const PERSONAL_CARDS: usize = 4;

// the time of day, which the greeting and the mix for right now go by, with the phone's hours (HomeBanner.kt)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayPart {
    Morning,
    Afternoon,
    Evening,
    Night,
}

impl DayPart {
    pub fn now() -> Self {
        Self::at(local_clock_now().0)
    }

    fn at(hour: u32) -> Self {
        match hour {
            5..=11 => Self::Morning,
            12..=17 => Self::Afternoon,
            18..=22 => Self::Evening,
            _ => Self::Night,
        }
    }

    pub fn hello(self) -> &'static str {
        match self {
            Self::Morning => "Good morning",
            Self::Afternoon => "Good afternoon",
            Self::Evening => "Good evening",
            Self::Night => "It's late",
        }
    }

    fn hello_to(self, name: &str) -> String {
        if name.is_empty() {
            return self.hello().into();
        }
        format!("{}, {name}", self.hello())
    }

    fn mix(self) -> &'static str {
        match self {
            Self::Morning => "Morning mix",
            Self::Afternoon => "Afternoon focus",
            Self::Evening => "Evening unwind",
            Self::Night => "Late night",
        }
    }
}

fn first_artist(item: &YTItem) -> Option<String> {
    match item {
        YTItem::Song(s) => s.artists.first().map(|a| a.name.to_lowercase()),
        _ => None,
    }
}

fn build_cards(
    day: DayPart,
    name: &str,
    page: Option<&HomePage>,
    current: Option<&SongItem>,
    personal: Personal<'_>,
    pool: &[SongItem],
    dismissed: &HashSet<String>,
) -> Vec<HeroCard> {
    let greeting = day.hello_to(name);
    let mut cards = Vec::new();
    let mut shown = HashSet::new();
    let mut artists = HashSet::new();

    // card 0, greeting with now playing / last song / saved collection or pinned playlist
    let first_song = current.or(personal.recent).cloned().or_else(|| pool.first().cloned());
    if let Some(song) = first_song {
        shown.insert(format!("song-{}", song.id));
        cards.push(HeroCard {
            id: format!("greeting-{}", song.id),
            kind: CardKind::Greeting,
            title: greeting.clone(),
            reason: if current.is_some() { "Continue listening".to_string() } else { "Continue".to_string() },
            subject: Some(song.title.clone()),
            label_cover: None,
            round_label_cover: false,
            thumbnail: Some(song.thumbnail.clone()),
            song: Some(song),
            open: None,
        });
    } else if let Some(saved) = personal.saved_collections.first() {
        let cid = match saved.kind {
            SavedCollectionKind::Album => CollectionId::Album(saved.id.clone()),
            SavedCollectionKind::Playlist => CollectionId::Playlist(saved.id.clone()),
        };
        let cover = saved.custom_cover.clone().or_else(|| saved.cover.clone());
        cards.push(HeroCard {
            id: format!("greeting-saved-{}", saved.id),
            kind: CardKind::Greeting,
            title: greeting.clone(),
            reason: "Continue listening".to_string(),
            subject: Some(saved.title.clone()),
            label_cover: cover.clone(),
            round_label_cover: false,
            thumbnail: cover,
            song: None,
            open: Some(super::Opened { id: cid, title: saved.title.clone(), cover: saved.cover.clone() }),
        });
    } else if let Some(pl) = personal.playlists.iter().find(|p| p.is_pinned).or_else(|| personal.playlists.first()) {
        let cover = pl.cover.clone().or_else(|| pl.covers.first().cloned());
        cards.push(HeroCard {
            id: format!("greeting-pl-{}", pl.id),
            kind: CardKind::Greeting,
            title: greeting.clone(),
            reason: "Continue listening".to_string(),
            subject: Some(pl.name.clone()),
            label_cover: None,
            round_label_cover: false,
            thumbnail: cover.clone(),
            song: None,
            open: Some(super::Opened { id: CollectionId::Playlist(pl.id.clone()), title: pl.name.clone(), cover }),
        });
    } else if let Some(item) = page.and_then(|p| p.sections.iter().flat_map(|s| s.items.iter()).find(|i| i.thumbnail().is_some_and(|t| !t.is_empty()))) {
        shown.insert(item.id());
        cards.push(HeroCard {
            id: format!("greeting-{}", item.id()),
            kind: CardKind::Greeting,
            title: greeting.clone(),
            reason: "Featured".to_string(),
            subject: Some(item.title().to_string()),
            label_cover: None,
            round_label_cover: false,
            thumbnail: item.thumbnail().map(str::to_string),
            song: item.song().cloned(),
            open: super::opens(item),
        });
    } else {
        cards.push(HeroCard {
            id: "greeting-empty".to_string(),
            kind: CardKind::Greeting,
            title: greeting.clone(),
            reason: "Welcome".to_string(),
            subject: None,
            label_cover: None,
            round_label_cover: false,
            thumbnail: None,
            song: None,
            open: None,
        });
    }

    // card 1, the gacha reel of random plays when there are enough songs to spin
    if pool.len() >= 4 {
        cards.push(HeroCard {
            id: "gacha".to_string(),
            kind: CardKind::Gacha,
            title: "Random plays".to_string(),
            reason: "Quick mix".to_string(),
            subject: None,
            label_cover: None,
            round_label_cover: false,
            thumbnail: None,
            song: None,
            open: None,
        });
    }

    // contextual card: newest release from followed artists (unseen first)
    let release_artist = personal
        .followed
        .iter()
        .find(|a| a.has_unseen_release && a.latest_release.is_some())
        .or_else(|| personal.followed.iter().find(|a| a.latest_release.is_some()));
    if let Some(artist) = release_artist {
        if let Some(rel) = &artist.latest_release {
            let cid = format!("release-{}-{}", artist.id, rel.browse_id);
            if !dismissed.contains(&cid) {
                let thumb = rel.cover.clone().or_else(|| artist.thumbnail.clone());
                let open = (!rel.browse_id.is_empty()).then(|| super::Opened {
                    id: CollectionId::Album(rel.browse_id.clone()),
                    title: rel.title.clone(),
                    cover: thumb.clone(),
                });
                cards.push(HeroCard {
                    id: cid,
                    kind: CardKind::Regular,
                    title: format!("{} - {}", rel.title, artist.name),
                    reason: "New release".to_string(),
                    subject: Some(artist.name.clone()),
                    label_cover: artist.thumbnail.clone(),
                    round_label_cover: artist.thumbnail.is_some(),
                    thumbnail: thumb,
                    song: None,
                    open,
                });
            }
        }
    }

    // contextual card: rediscover high-play favorite not heard in >30 days
    if let Some(song) = personal
        .forgotten
        .iter()
        .find(|s| !s.thumbnail.is_empty() && !shown.contains(&format!("song-{}", s.id)) && !dismissed.contains(&format!("rediscover-{}", s.id)))
    {
        let cid = format!("rediscover-{}", song.id);
        shown.insert(format!("song-{}", song.id));
        cards.push(HeroCard {
            id: cid,
            kind: CardKind::Regular,
            title: format_song_title(song),
            reason: "Rediscover".to_string(),
            subject: None,
            label_cover: None,
            round_label_cover: false,
            thumbnail: Some(song.thumbnail.clone()),
            song: Some(song.clone()),
            open: None,
        });
    }

    // contextual card: time-of-day mix when there is listening history
    let has_history = personal.hourly.iter().any(|&c| c > 0) || !personal.liked.is_empty();
    if has_history {
        let label = day.mix();
        if let Some(song) = personal
            .liked
            .iter()
            .chain(personal.gacha.iter())
            .find(|s| !s.thumbnail.is_empty() && !shown.contains(&format!("song-{}", s.id)) && !dismissed.contains(&format!("tod-{}", s.id)))
        {
            let cid = format!("tod-{}", song.id);
            shown.insert(format!("song-{}", song.id));
            cards.push(HeroCard {
                id: cid,
                kind: CardKind::Regular,
                title: format_song_title(song),
                reason: label.to_string(),
                subject: None,
                label_cover: None,
                round_label_cover: false,
                thumbnail: Some(song.thumbnail.clone()),
                song: Some(song.clone()),
                open: None,
            });
        }
    }

    // cards from your own recommendation rows, one per row and per artist, before anything from youtube's home
    let mut personal_cards = 0;
    for sec in personal.picks {
        if personal_cards >= PERSONAL_CARDS || cards.len() >= 6 {
            break;
        }
        let fresh = |i: &&YTItem| !shown.contains(&i.id()) && !dismissed.contains(&i.id()) && first_artist(i).is_none_or(|a| !artists.contains(&a));
        let pick = sec
            .items
            .iter()
            .filter(fresh)
            .find(|i| matches!(i, YTItem::Song(s) if !s.thumbnail.is_empty()))
            .or_else(|| sec.items.iter().filter(fresh).find(|i| i.thumbnail().is_some_and(|t| !t.is_empty())));
        let Some(item) = pick else { continue };
        shown.insert(item.id());
        if let Some(a) = first_artist(item) {
            artists.insert(a);
        }
        personal_cards += 1;
        // a labelled row reads "because you like" over the song it grew from, the new releases row is its own title
        let (reason, subject) = match sec.label.as_deref().filter(|l| !l.is_empty()) {
            Some(label) => (sentence_case(label), Some(sec.title.clone())),
            None => (sec.title.clone(), None),
        };
        cards.push(HeroCard {
            id: item.id(),
            kind: CardKind::Regular,
            title: item_card_title(item),
            reason,
            subject,
            label_cover: sec.thumbnail.clone(),
            round_label_cover: sec.thumbnail.is_some(),
            thumbnail: item.thumbnail().map(str::to_string),
            song: item.song().cloned(),
            open: super::opens(item),
        });
    }

    // spotlight cards from feed sections with labels and thumbnails, songs first and any cover item as a fallback
    if let Some(page) = page.filter(|_| cards.len() < 6) {
        for sec in page.sections.iter().filter(|s| s.label.as_deref().is_some_and(|l| !l.is_empty()) && s.thumbnail.is_some()).take(4) {
            if cards.len() >= 6 {
                break;
            }
            let pick = sec
                .items
                .iter()
                .find(|i| matches!(i, YTItem::Song(s) if !s.thumbnail.is_empty()) && !shown.contains(&i.id()) && !dismissed.contains(&i.id()))
                .or_else(|| sec.items.iter().find(|i| i.thumbnail().is_some_and(|t| !t.is_empty()) && !shown.contains(&i.id()) && !dismissed.contains(&i.id())));
            if let Some(item) = pick {
                shown.insert(item.id());
                cards.push(HeroCard {
                    id: item.id(),
                    kind: CardKind::Regular,
                    title: item_card_title(item),
                    reason: sentence_case(sec.label.as_deref().unwrap_or("")),
                    subject: Some(sec.title.clone()),
                    label_cover: sec.thumbnail.clone(),
                    round_label_cover: true,
                    thumbnail: item.thumbnail().map(str::to_string),
                    song: item.song().cloned(),
                    open: super::opens(item),
                });
            }
        }

        // fill up to 6 cards from remaining feed sections (songs first, then albums, playlists, artists)
        for sec in &page.sections {
            if cards.len() >= 6 {
                break;
            }
            let pick = sec
                .items
                .iter()
                .find(|i| matches!(i, YTItem::Song(s) if !s.thumbnail.is_empty()) && !shown.contains(&i.id()) && !dismissed.contains(&i.id()))
                .or_else(|| sec.items.iter().find(|i| i.thumbnail().is_some_and(|t| !t.is_empty()) && !shown.contains(&i.id()) && !dismissed.contains(&i.id())));
            if let Some(item) = pick {
                shown.insert(item.id());
                cards.push(HeroCard {
                    id: item.id(),
                    kind: CardKind::Regular,
                    title: item_card_title(item),
                    reason: sec.title.clone(),
                    subject: None,
                    label_cover: None,
                    round_label_cover: false,
                    thumbnail: item.thumbnail().map(str::to_string),
                    song: item.song().cloned(),
                    open: super::opens(item),
                });
            }
        }
    }

    cards
}

fn signature(page: Option<&HomePage>, current: Option<&SongItem>, personal: Personal<'_>, dismissed_len: usize) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    dismissed_len.hash(&mut h);
    personal.recent.map(|s| &s.id).hash(&mut h);
    personal.gacha.len().hash(&mut h);
    personal.gacha.first().map(|s| &s.id).hash(&mut h);
    personal.liked.len().hash(&mut h);
    personal.forgotten.len().hash(&mut h);
    personal.followed.len().hash(&mut h);
    for a in personal.followed.iter().take(4) {
        a.id.hash(&mut h);
        a.has_unseen_release.hash(&mut h);
        a.latest_release.as_ref().map(|r| &r.browse_id).hash(&mut h);
    }
    for s in personal.picks {
        s.title.hash(&mut h);
        s.items.len().hash(&mut h);
    }
    if let Some(p) = page {
        p.sections.len().hash(&mut h);
        for s in p.sections.iter().take(6) {
            s.title.hash(&mut h);
            s.items.len().hash(&mut h);
            if let Some(first) = s.items.first() {
                first.title().hash(&mut h);
            }
        }
    }
    if let Some(c) = current {
        c.id.hash(&mut h);
    }
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use natki_core::youtube::models::{ArtistRef, FeedSection};

    fn sample_song(id: &str, title: &str) -> SongItem {
        SongItem {
            id: id.into(),
            title: title.into(),
            artists: vec![ArtistRef { name: "Artist".into(), id: None }],
            album: None,
            duration: Some(180),
            thumbnail: format!("https://example.com/{id}.jpg"),
            explicit: false,
            music_video_type: None,
            source: None,
        }
    }

    #[test]
    fn the_greeting_goes_by_the_time_of_day() {
        for (hour, hello) in [(4, "It's late"), (5, "Good morning"), (12, "Good afternoon"), (18, "Good evening"), (22, "Good evening"), (23, "It's late"), (0, "It's late")] {
            assert_eq!(DayPart::at(hour).hello_to(""), hello, "{hour}");
        }
        let mut hero = Hero::new();
        hero.set_name("Kan");
        hero.set_day(DayPart::Evening);
        assert_eq!(hero.greeting(), "Good evening, Kan");
        hero.built_signature = 7;
        hero.set_day(DayPart::Evening);
        assert_eq!(hero.built_signature, 7, "the same evening builds nothing anew");
        hero.set_day(DayPart::Night);
        assert_eq!(hero.built_signature, 0);
    }

    #[test]
    fn builds_greeting_gacha_and_spotlights() {
        let page = HomePage {
            chips: vec![],
            sections: vec![FeedSection {
                title: "Quick picks".into(),
                label: Some("LISTEN AGAIN".into()),
                thumbnail: Some("https://example.com/sec.jpg".into()),
                more_browse_id: None,
                more_params: None,
                items: (0..6).map(|i| YTItem::Song(sample_song(&format!("s{i}"), &format!("Song {i}")))).collect(),
            }],
            continuation: None,
        };
        let pool = extract_pool(Some(&page));
        let cards = build_cards(DayPart::Morning, "Roo", Some(&page), None, Personal::default(), &pool, &HashSet::new());
        assert!(cards.len() >= 3);
        assert_eq!(cards[0].kind, CardKind::Greeting);
        assert_eq!(cards[0].title, "Good morning, Roo");
        assert_eq!(cards[1].kind, CardKind::Gacha);
        assert_eq!(cards[2].reason, "Listen again");
    }

    #[test]
    fn adaptive_scrim_guarantees_wcag_aa_on_white_cover() {
        let (left_a, _mid_a) = adaptive_scrim_alphas(1.0, 1.0);
        let bg = panel();
        let composite = [
            bg.r * left_a + (1.0 - left_a),
            bg.g * left_a + (1.0 - left_a),
            bg.b * left_a + (1.0 - left_a),
        ];
        let l_bg = relative_luminance(composite);
        let l_fg = relative_luminance([1.0, 1.0, 1.0]);
        let ratio = (l_fg.max(l_bg) + 0.05) / (l_fg.min(l_bg) + 0.05);
        assert!(ratio >= 4.5, "expected WCAG AA contrast >= 4.5 on white artwork, got {ratio:.2} (alpha={left_a})");
    }

    #[test]
    fn hero_ease_starts_at_zero_and_lands_at_one() {
        assert!(hero_ease(0.0).abs() < 1e-4);
        assert!((hero_ease(1.0) - 1.0).abs() < 1e-4);
        assert!(hero_ease(0.5) > 0.7);
    }

    #[test]
    fn single_swipe_with_long_momentum_only_turns_once() {
        let mut hero = Hero::new();
        let page = HomePage {
            chips: vec![],
            sections: vec![FeedSection {
                title: "Quick picks".into(),
                label: None,
                thumbnail: None,
                more_browse_id: None,
                more_params: None,
                items: (0..6).map(|i| YTItem::Song(sample_song(&format!("s{i}"), &format!("Song {i}")))).collect(),
            }],
            continuation: None,
        };
        hero.sync(
            Some(&page),
            None,
            Personal {
                recent: None,
                gacha: &[],
                liked: &[],
                forgotten: &[],
                followed: &[],
                saved_collections: &[],
                playlists: &[],
                hourly: &[],
                picks: &[],
            },
            0.0,
        );
        assert_eq!(hero.index, 0);

        // simulate one flick followed by 1.2s of decaying trackpad momentum
        for step in 0..75 {
            let t = 1.0 + step as f32 * 0.016;
            let dx = (28.0 * (-step as f32 * 0.045).exp()).max(0.5);
            hero.handle_swipe(true, dx, 0.0, t);
        }
        assert_eq!(hero.index, 1, "momentum tail must not trigger a second card turn");

        // after the gesture stops cleanly, a second swipe turns to card 2
        hero.handle_swipe(true, 0.0, 0.0, 2.7);
        hero.handle_swipe(true, 30.0, 0.0, 2.72);
        hero.handle_swipe(true, 30.0, 0.0, 2.74);
        assert_eq!(hero.index, 2);
    }

    #[test]
    fn hero_height_stays_compact_and_tint_clamps_white_glare() {
        for vh in [600.0, 800.0, 1080.0, 1440.0] {
            let h = Hero::height(vh);
            assert!((260.0..=320.0).contains(&h), "unexpected height {h} for {vh}");
        }
        let white = banner_ambient_tint([1.0, 1.0, 1.0]);
        let l_white = (white.r.max(white.g).max(white.b) + white.r.min(white.g).min(white.b)) * 0.5;
        assert!(l_white <= 0.30, "expected white cover ambient clamped dark, got {white:?}");

        let red = banner_ambient_tint([0.9, 0.2, 0.2]);
        assert!(red.r.is_finite() && red.g.is_finite() && red.b.is_finite());
        assert!(red.r > red.g * 1.4 && red.r <= 0.62, "expected rich clamped red tint, got {red:?}");
    }

    #[test]
    fn hero_step_and_go_to_wrap_cleanly() {
        let mut hero = Hero::new();
        hero.cards = (0..3)
            .map(|i| HeroCard {
                id: format!("c{i}"),
                kind: CardKind::Regular,
                title: format!("Card {i}"),
                reason: String::new(),
                subject: None,
                label_cover: None,
                round_label_cover: false,
                thumbnail: None,
                song: None,
                open: None,
            })
            .collect();
        hero.index = 0;
        hero.step(-1, 1.0);
        assert_eq!(hero.index, 2);
        hero.step(1, 2.0);
        assert_eq!(hero.index, 0);
        hero.go_to(1, 3.0);
        assert_eq!(hero.index, 1);
    }
}
