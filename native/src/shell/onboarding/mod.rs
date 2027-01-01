// the first run: a hello, a look, the music, a name and three keys to try, all one trip past the planet whose ring is a seek bar
// steps.rs holds what each step says, sky.rs the planet and its stars, stage.rs the small working picture of the app, phone.rs pairing

mod phone;
mod sky;
mod stage;
mod steps;

use super::profiles::load_avatar_textures;
use super::settings_prefs::{animations_enabled, ensure_profile_card_meta, profile_avatar_path, profile_name, set_pref};
use super::Shell;
use crate::gfx::{Color, Gpu, ImageId, Rect, Renderer, Scene, TextSystem};
use crate::planet;
use crate::theme::{accent, accent_ink, bg, bold, border_subtle, surface, surface_hover, text_color, text_secondary, text_tertiary};
use crate::ui::{div, droplet, icon, id, id_at, row, sub, text, Curve, DropletStyle, El, Id, Spring, Ui};
use crate::widgets::{bounce, hover};
use natki_core::library::AppSettings;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use sky::{Pose, Sky};

// the notes go once round the planet where the launch logo stands, and as they come home it rises and the words come in under it
const HOLD_SECS: f32 = 1.20;
const WORDS_AFTER: f32 = 1.45;
// how long a step takes to leave before the next one enters
const LEAVE_SECS: f32 = 0.15;
const EXIT_SECS: f32 = 0.70;
// narrower or lower windows have no room for a picture beside the words
const WIDE_W: f32 = 980.0;
const FOOT_H: f32 = 104.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Step {
    Hello,
    Look,
    Music,
    Profile,
    Keys,
}

impl Step {
    const ALL: [Self; 5] = [Self::Hello, Self::Look, Self::Music, Self::Profile, Self::Keys];

    // the names and numbers --onboarding-step takes
    pub(crate) fn from_str(s: &str) -> Option<Self> {
        match s {
            "hello" | "0" => Some(Self::Hello),
            "look" | "1" => Some(Self::Look),
            "music" | "2" => Some(Self::Music),
            "profile" | "3" => Some(Self::Profile),
            "keys" | "4" => Some(Self::Keys),
            _ => None,
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap_or(0)
    }

    fn next(self) -> Option<Self> {
        Self::ALL.get(self.index() + 1).copied()
    }

    fn previous(self) -> Option<Self> {
        self.index().checked_sub(1).map(|i| Self::ALL[i])
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PhoneModal {
    Closed,
    Connect,
    Syncing,
    AllSet,
}

impl PhoneModal {
    pub(crate) fn from_str(s: &str) -> Option<Self> {
        match s {
            "connect" => Some(Self::Connect),
            "syncing" => Some(Self::Syncing),
            "allset" | "done" => Some(Self::AllSet),
            _ => None,
        }
    }
}

// a service that needs signing in, so its own page opens once the first run is over instead of cutting it short
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FollowUp {
    Spotify,
    AppleMusic,
    Server,
}

impl FollowUp {
    // where it's set up in settings
    fn page(self) -> (&'static str, &'static str) {
        match self {
            Self::Spotify => ("integrations", "spotify"),
            Self::AppleMusic => ("integrations", "apple_music"),
            Self::Server => ("media_servers", "add"),
        }
    }

    fn action(self) -> &'static str {
        match self {
            Self::Spotify => "Connect Spotify",
            Self::AppleMusic => "Connect Apple Music",
            Self::Server => "Connect your server",
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Self::Spotify => "spotify",
            Self::AppleMusic => "appleMusic",
            Self::Server => "link",
        }
    }
}

// the one thing on the keys step that has no key, the player bar is clicked for it
const OPEN_PLAYER: usize = 3;

// what a key press asks for, answered on the next frame
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Nav {
    Next,
    Back,
}

// the picture's own player, moved by the keys being tried and never by the real one
#[derive(Clone, Copy, PartialEq, Debug)]
struct Demo {
    playing: bool,
    finder: bool,
    lyrics: bool,
    player: bool,
    tried: [bool; 4],
    // when each key last went down
    pressed_at: [f32; 4],
    played: f32,
}

impl Default for Demo {
    fn default() -> Self {
        Self { playing: true, finder: false, lyrics: false, player: false, tried: [false; 4], pressed_at: [f32::MIN; 4], played: 0.0 }
    }
}

impl Demo {
    fn press(&mut self, key: usize, now: f32) {
        match key {
            0 => self.playing = !self.playing,
            1 => self.finder = !self.finder,
            // the lyrics slide in beside the page, so an open player steps aside for them and the other way round
            2 => (self.lyrics, self.player) = (!self.lyrics, false),
            _ => (self.player, self.lyrics, self.finder) = (!self.player, false, false),
        }
        self.tried[key] = true;
        self.pressed_at[key] = now;
    }
}

pub(crate) struct OnboardingUi {
    pub open: bool,
    pub step: Step,
    pub phone_modal: PhoneModal,
    // a saved picture shows the step settled, with nothing still arriving
    pub pinned: bool,
    step_at: Option<f32>,
    // the step being left for and when leaving began
    leaving: Option<(Step, f32)>,
    forward: bool,
    // true until the planet has moved out of the launch logo's place once
    intro: bool,
    nav: Option<Nav>,
    sky: Sky,
    demo: Demo,
    // every key was tried and the notes went round for it
    cheered: bool,
    bar: Option<(Spring, Spring)>,
    follow_up: Option<FollowUp>,
    // the glyph on the service's tile, kept while it fades out for the next one
    source_glyph: &'static str,
    folders_before: usize,
    modal_at: Option<f32>,
    // profile creator state + async avatar file picker
    pub username: String,
    username_seeded: bool,
    avatar_path: Option<String>,
    avatar_tex: Option<ImageId>,
    avatar_blur_tex: Option<ImageId>,
    avatar_tint: Option<Color>,
    stale_avatar_tex: Option<ImageId>,
    stale_avatar_blur_tex: Option<ImageId>,
    avatar_rx: Option<mpsc::Receiver<Option<PathBuf>>>,
    // phone sync tracking
    sync_started_at: Option<f32>,
    sync_finished: bool,
    syncing_id: Option<String>,
    known_devices: usize,
    // inline manual/nearby pairing inside the Connect modal
    manual_open: bool,
    manual_addr: String,
    manual_code: String,
    peer_code: String,
    pub pair_note: Option<(String, bool)>,
    // leaving for the app, and whether the picked service opens after it
    completing: bool,
    open_follow_up: bool,
    exit_progress: f32,
    // whether we already checked first-run auto-launch after settings + library landed
    pub auto_checked: bool,
}

impl Default for OnboardingUi {
    fn default() -> Self {
        Self {
            open: false,
            step: Step::Hello,
            phone_modal: PhoneModal::Closed,
            pinned: false,
            step_at: None,
            leaving: None,
            forward: true,
            intro: true,
            nav: None,
            sky: Sky::default(),
            demo: Demo::default(),
            cheered: false,
            bar: None,
            follow_up: None,
            source_glyph: "youtubeMusic",
            folders_before: 0,
            modal_at: None,
            username: String::new(),
            username_seeded: false,
            avatar_path: None,
            avatar_tex: None,
            avatar_blur_tex: None,
            avatar_tint: None,
            stale_avatar_tex: None,
            stale_avatar_blur_tex: None,
            avatar_rx: None,
            sync_started_at: None,
            sync_finished: false,
            syncing_id: None,
            known_devices: 0,
            manual_open: false,
            manual_addr: String::new(),
            manual_code: String::new(),
            peer_code: String::new(),
            pair_note: None,
            completing: false,
            open_follow_up: false,
            exit_progress: 0.0,
            auto_checked: false,
        }
    }
}

impl OnboardingUi {
    pub(crate) fn launch(&mut self, settings: &AppSettings) {
        self.open = true;
        self.step = Step::Hello;
        self.phone_modal = PhoneModal::Closed;
        self.pinned = false;
        self.step_at = None;
        self.leaving = None;
        self.forward = true;
        self.intro = true;
        self.nav = None;
        self.sky = Sky::default();
        self.demo = Demo::default();
        self.cheered = false;
        self.bar = None;
        self.follow_up = None;
        self.folders_before = settings.shared_folders.len();
        self.modal_at = None;
        self.completing = false;
        self.open_follow_up = false;
        self.exit_progress = 0.0;
        self.sync_started_at = None;
        self.sync_finished = false;
        self.username = profile_name(settings);
        self.username_seeded = true;
        self.avatar_path = profile_avatar_path(settings);
    }

    pub(crate) fn launch_at(&mut self, step: Step, modal: PhoneModal, settings: &AppSettings) {
        self.launch(settings);
        self.step = step;
        self.phone_modal = modal;
        self.pinned = true;
        self.intro = false;
    }

    pub(crate) fn go(&mut self, step: Step, now: f32) {
        if self.leaving.is_none() && !self.completing && step != self.step {
            self.forward = step.index() > self.step.index();
            // a service's icon rides where the note is, so there it goes straight to its place
            if step != Step::Music {
                self.sky.spin(self.forward);
            }
            self.leaving = Some((step, now));
        }
    }

    // one step back: an open part of the picture first, then the step before
    pub(crate) fn back(&mut self, now: f32) {
        if self.demo.finder {
            self.demo.finder = false;
        } else if self.demo.lyrics || self.demo.player {
            self.demo.lyrics = false;
            self.demo.player = false;
        } else if let Some(step) = self.step.previous() {
            self.go(step, now);
        }
    }

    // the keyboard while the first run is up, so nothing under it answers
    pub(crate) fn key(&mut self, key: &str, cmd: bool, now: f32) -> bool {
        if self.completing || self.leaving.is_some() || self.phone_modal != PhoneModal::Closed {
            return false;
        }
        let tried = match (key, cmd) {
            (" ", false) => Some(0),
            ("k", true) => Some(1),
            ("l", true) => Some(2),
            _ => None,
        };
        match (tried, key, cmd) {
            (Some(i), ..) if self.step == Step::Keys => self.demo.press(i, now),
            (_, "enter" | "right", false) => self.nav = Some(Nav::Next),
            (_, "left", false) => self.nav = Some(Nav::Back),
            _ => return false,
        }
        true
    }

    fn finish(&mut self, open_follow_up: bool) {
        if !self.completing {
            self.completing = true;
            self.open_follow_up = open_follow_up;
            self.leaving = None;
        }
    }

    pub(crate) fn open_modal(&mut self, modal: PhoneModal, now: f32) {
        self.phone_modal = modal;
        self.modal_at = Some(now);
        if modal == PhoneModal::Syncing {
            self.sync_started_at = Some(now);
            self.sync_finished = false;
        }
    }

    fn drop_avatar(&mut self, renderer: &mut Renderer) {
        for tex in [self.avatar_tex.take(), self.avatar_blur_tex.take()].into_iter().flatten() {
            renderer.remove_image(tex);
        }
        self.avatar_tint = None;
    }

    // uploads the avatar's textures while open, and frees them as soon as onboarding closes
    pub(crate) fn sync_resources(&mut self, gpu: &Gpu, renderer: &mut Renderer) {
        for stale in [self.stale_avatar_tex.take(), self.stale_avatar_blur_tex.take()].into_iter().flatten() {
            renderer.remove_image(stale);
        }
        if !self.open {
            self.drop_avatar(renderer);
            return;
        }
        if let Some(Ok(picked)) = self.avatar_rx.as_ref().map(|rx| rx.try_recv()) {
            self.avatar_rx = None;
            if let Some(path) = picked {
                self.drop_avatar(renderer);
                self.avatar_path = Some(path.to_string_lossy().to_string());
            }
        }
        if self.avatar_tex.is_none() {
            if let Some(tex) = self.avatar_path.as_deref().and_then(|p| load_avatar_textures(gpu, renderer, Path::new(p))) {
                self.avatar_tex = Some(tex.sharp);
                self.avatar_blur_tex = Some(tex.blurred);
                self.avatar_tint = Some(tex.tint);
            }
        }
    }

    pub(crate) fn sync_profile_from_settings(&mut self, settings: &AppSettings) {
        let name = profile_name(settings);
        if !name.is_empty() && (self.username.trim().is_empty() || self.phone_modal == PhoneModal::Syncing || !self.username_seeded) {
            self.username = name;
            self.username_seeded = true;
        }
        let next_avatar = profile_avatar_path(settings);
        if next_avatar.is_some() && next_avatar != self.avatar_path {
            self.avatar_path = next_avatar;
            if let Some(old) = self.avatar_tex.take() {
                self.stale_avatar_tex = Some(old);
            }
            if let Some(old) = self.avatar_blur_tex.take() {
                self.stale_avatar_blur_tex = Some(old);
            }
            self.avatar_tint = None;
        }
    }

    // the link runs the first sync itself once a phone pairs, and onboarding waits for that one
    pub(crate) fn on_paired(&mut self, dev_id: String, backend: &crate::backend::Backend) {
        if self.open && self.phone_modal == PhoneModal::Connect {
            self.syncing_id = Some(dev_id);
            self.phone_modal = PhoneModal::Syncing;
            self.modal_at = None;
            self.sync_started_at = None;
            self.sync_finished = false;
            self.pair_note = None;
            // the code has done its job, so the computer stops waiting on the wi-fi for another one
            backend.link_close_pairing();
        }
    }

    pub(crate) fn start_syncing_existing(&mut self, dev_id: String, backend: &crate::backend::Backend) {
        if self.open && self.phone_modal == PhoneModal::Connect {
            self.syncing_id = Some(dev_id.clone());
            self.phone_modal = PhoneModal::Syncing;
            self.modal_at = None;
            self.sync_started_at = None;
            self.sync_finished = false;
            self.pair_note = None;
            backend.link_sync(dev_id);
        }
    }

    pub(crate) fn on_synced(&mut self, dev_id: &str) {
        if self.open && self.phone_modal == PhoneModal::Syncing && self.syncing_id.as_deref().map_or(true, |id| id == dev_id) {
            self.sync_finished = true;
        }
    }

    pub(crate) fn active(&self) -> bool {
        self.open
    }

    // with animations off only the phone's timed screens still need frames of their own
    pub(crate) fn needs_frames(&self, anim: bool) -> bool {
        self.open && (anim || self.completing || self.leaving.is_some() || self.phone_modal != PhoneModal::Closed)
    }

    // the planet is on its way to the corner, so the mark there waits for it
    pub(crate) fn flying(&self) -> bool {
        self.open && self.completing
    }

    pub(crate) fn covers_app(&self) -> bool {
        self.open && !self.completing
    }
}

// where things go in this window and how far the step on screen has come in
#[derive(Clone, Copy)]
struct Spot {
    w: f32,
    h: f32,
    wide: bool,
    left: f32,
    col_w: f32,
    age: f32,
    // 1 while a step stays, down to 0 as it leaves
    here: f32,
    dir: f32,
    time: f32,
    anim: bool,
    // the hello stands in the middle under the planet, every other step beside its picture
    middle: bool,
    // the room the hello left the planet
    above: Option<Rect>,
}

impl Spot {
    fn new(w: f32, h: f32) -> Self {
        let wide = w >= WIDE_W;
        let left = if wide { (w * 0.065).max((w - 1440.0) * 0.5) } else { (w * 0.07).clamp(36.0, 72.0) };
        let col_w = if wide { (w * 0.36).clamp(380.0, 500.0) } else { (w - left * 2.0).min(540.0) };
        Self { w, h, wide, left, col_w, age: 0.0, here: 1.0, dir: 1.0, time: 0.0, anim: true, middle: false, above: None }
    }

    fn in_the_middle(self) -> Self {
        let col_w = (self.w - 72.0).min(660.0);
        Self { left: (self.w - col_w) * 0.5, col_w, middle: true, ..self }
    }

    // the planet over the hello
    fn hello_planet(&self) -> f32 {
        planet::whole_cells((self.h * 0.62).min(self.w * 0.80))
    }

    // the space beside the words, for the picture and the card
    fn side(&self) -> Rect {
        let x = self.left + self.col_w + 52.0;
        let right = self.w - (self.left * 0.72).max(40.0);
        Rect::new(x, 64.0, (right - x).max(0.0), (self.h - 64.0 - FOOT_H).max(0.0))
    }

    // the i-th thing in a step, a beat after the one before it. the hello rises from the planet, the others come in the way
    // the stars go by and leave with them
    fn enter<'a>(&self, el: El<'a>, i: usize) -> El<'a> {
        if !self.anim {
            return el;
        }
        let e = Curve::Ios.at(((self.age - 0.055 * i as f32) / 0.55).clamp(0.0, 1.0));
        let (x, y) = if self.middle { (0.0, 22.0) } else { (28.0 * self.dir, 0.0) };
        div().opacity(e * self.here).offset(self.dir * -28.0 * (1.0 - self.here) + x * (1.0 - e), y * (1.0 - e)).child(el)
    }
}

// a planet of this size around this point
fn around(cx: f32, cy: f32, side: f32) -> Rect {
    let side = planet::whole_cells(side);
    Rect::new(cx - side * 0.5, cy - side * 0.5, side, side)
}

// a planet on top of something, all of its ring in sight and as large as the room over it allows
fn standing(cx: f32, top: f32) -> Rect {
    let side = planet::whole_cells(((top - 14.0) / 0.59).min(480.0));
    Rect::new(cx - side * 0.5, top - side * 0.765, side, side)
}

// where the planet is on each step
fn planet_box(step: Step, spot: &Spot) -> Rect {
    if step == Step::Hello || !spot.wide {
        let y = spot.above.map_or(spot.h * 0.32, |r| r.y + r.h * 0.5);
        return around(spot.w * 0.5, y, spot.hello_planet());
    }
    let side = spot.side();
    let (cx, cy) = (side.x + side.w * 0.5, side.y + side.h * 0.5);
    match step {
        Step::Look | Step::Keys => {
            let wide = stage::fit(side);
            standing(cx + wide * 0.20, cy - wide * stage::H / stage::W * 0.5)
        }
        Step::Profile => standing(cx + 40.0, cy - steps::CARD_H * 0.5),
        _ => around(cx, cy, side.w.min(side.h * 1.25)),
    }
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, now: super::WindowNow) {
    if !shell.onboarding.open {
        return;
    }
    let super::WindowNow { w, h, time } = now;
    let anim = animations_enabled(&shell.settings);
    let still = !anim || shell.onboarding.pinned;
    phone::advance(shell, ui, time);
    answer_nav(shell, ui);

    // the step on screen goes before the next one comes, so the two never overlap
    let mut here = 1.0;
    if let Some((next, at)) = shell.onboarding.leaving {
        let gone = if still { 1.0 } else { ((time - at) / LEAVE_SECS).clamp(0.0, 1.0) };
        if gone >= 1.0 {
            ui.blur();
            shell.onboarding.step = next;
            shell.onboarding.step_at = Some(time);
            shell.onboarding.leaving = None;
            shell.onboarding.intro = false;
            shell.onboarding.demo.finder = false;
            shell.onboarding.demo.lyrics = false;
            shell.onboarding.demo.player = false;
            shell.onboarding.demo.playing = true;
            if next == Step::Profile {
                ui.focus(id("ob-prof-name"));
            }
        } else {
            here = 1.0 - gone;
        }
        ui.keep_moving();
    }

    if shell.onboarding.completing {
        shell.onboarding.exit_progress = if still { 1.0 } else { (shell.onboarding.exit_progress + ui.dt().min(0.05) / EXIT_SECS).min(1.0) };
        ui.keep_moving();
        if shell.onboarding.exit_progress >= 0.999 {
            // the corner was drawn empty earlier this frame, so the landed planet is drawn once more
            planet::draw(scene, corner(ui), planet::Look::STILL, 1.0);
            finish_onboarding(shell);
            return;
        }
    }
    let exit = shell.onboarding.exit_progress;
    here *= 1.0 - Curve::Ios.at((exit / 0.4).clamp(0.0, 1.0));

    let step = shell.onboarding.step;
    let since = time - *shell.onboarding.step_at.get_or_insert(time);
    let intro = shell.onboarding.intro && !still;
    let age = if still { 60.0 } else { (since - if intro { WORDS_AFTER } else { 0.0 }).max(0.0) };
    if !still && since < 2.0 {
        ui.keep_moving();
    }
    let room = Spot::new(w, h);
    let room = if step == Step::Hello { room.in_the_middle() } else { room };
    let spot = Spot { age, here, dir: if shell.onboarding.forward { 1.0 } else { -1.0 }, time, anim: !still, above: ui.rect(id("ob-planet-room")), ..room };

    // the planet flies into its corner as the app comes up from under the backdrop
    let veil = 1.0 - Curve::Ease.at(((exit - 0.22) / 0.78).clamp(0.0, 1.0));
    let full = Rect::new(0.0, 0.0, w, h);
    scene.push_opacity(veil);
    scene.fill(full, 0.0, bg());
    ui.render(scene, text_system, div().id(id("ob-blocker")).w_full().h_full(), full);

    let toward = shell.onboarding.leaving.map_or(step, |(next, _)| next);
    let completing = shell.onboarding.completing;
    let pose = Pose {
        at: planet_box(toward, &spot),
        part: steps::played(shell, toward, &spot),
        alpha: if spot.wide || toward == Step::Hello { 1.0 } else { 0.0 },
        song: matches!(toward, Step::Look | Step::Keys),
        along: toward.index() as f32,
    };
    if !shell.onboarding.cheered && shell.onboarding.demo.tried == [true; 4] {
        shell.onboarding.cheered = true;
        shell.onboarding.sky.spin(true);
    }
    if !completing {
        shell.onboarding.sky.step(ui, (w, h), &pose, !still, !intro || since >= HOLD_SECS);
    }
    let words = Rect::new(spot.left - 12.0, h * 0.10, spot.col_w + 24.0, h * 0.78);
    shell.onboarding.sky.draw(scene, (w, h), time, !still, words);
    if !completing {
        shell.onboarding.sky.draw_planet(scene, time, !still);
    }

    steps::behind(shell, ui, scene, text_system, &spot);
    steps::draw(shell, ui, scene, text_system, &spot);
    footer(shell, ui, scene, text_system, &spot);

    if shell.onboarding.phone_modal != PhoneModal::Closed {
        phone::draw(shell, ui, scene, text_system, full, time, anim);
    }
    scene.pop_opacity();
    // over the backdrop, so it's still there once the app shows and lands on the app's own mark
    if completing {
        shell.onboarding.sky.draw_leaving(scene, corner(ui), exit / 0.92, time);
    }
}

// the app's own mark in the top left
fn corner(ui: &Ui) -> Rect {
    ui.rect(id("corner-logo-mark")).unwrap_or(Rect::new(6.0, 16.0, super::rail::MARK, super::rail::MARK))
}

fn answer_nav(shell: &mut Shell, ui: &Ui) {
    let ob = &mut shell.onboarding;
    let settled = !ob.completing && ob.leaving.is_none() && ob.phone_modal == PhoneModal::Closed;
    let nav = ob.nav.take();
    if !settled {
        return;
    }
    let now = ui.time();
    if ui.clicked(id("ob-skip")) {
        ob.finish(false);
    } else if ui.clicked(id("ob-next")) || nav == Some(Nav::Next) {
        match ob.step.next() {
            Some(step) => ob.go(step, now),
            None => ob.finish(true),
        }
    } else if ui.clicked(id("ob-back")) || nav == Some(Nav::Back) {
        if let Some(step) = ob.step.previous() {
            ob.go(step, now);
        }
    } else if let Some(i) = (1..Step::ALL.len()).find(|i| ui.clicked(id_at("ob-dot", *i))) {
        ob.go(Step::ALL[i], now);
    }
}

fn finish_onboarding(shell: &mut Shell) {
    let name = shell.onboarding.username.trim().to_string();
    set_pref(&mut shell.settings, &["onboarding", "completed"], json!(true));
    super::settings_prefs::mark_tour_seen(&mut shell.settings);
    ensure_profile_card_meta(&mut shell.settings);
    if !name.is_empty() {
        shell.settings.profile_name = name.clone();
        set_pref(&mut shell.settings, &["profile", "name"], json!(name.clone()));
        shell.home.set_greeting_name(&name);
        // the profile itself carries the name too, so the greeting and the profile page agree after a restart
        if let Some(active) = shell.profiles.active().map(|p| p.id.clone()) {
            shell.backend.profile(crate::backend::ProfileEdit::Rename { id: active, name: name.clone() });
        }
    }
    if let Some(av) = shell.onboarding.avatar_path.clone() {
        set_pref(&mut shell.settings, &["profile", "avatarPath"], json!(av));
    }
    shell.backend.update_settings(shell.settings.clone());
    let then = shell.onboarding.follow_up.filter(|_| shell.onboarding.open_follow_up);
    shell.onboarding.open = false;
    shell.onboarding.completing = false;
    shell.onboarding.exit_progress = 0.0;
    if let Some(service) = then {
        let (cat, sub) = service.page();
        shell.open_settings(Some(cat), Some(sub));
    }
}

// the one filled button of a step
fn main_button<'a>(ui: &mut Ui, me: Id, label: &'static str) -> El<'a> {
    let h = hover(ui, me);
    let s = bounce(ui, me, 1.02, 0.96);
    row()
        .id(me)
        .h(48.0)
        .pad(0.0, 20.0, 0.0, 24.0)
        .gap(9.0)
        .radius(24.0)
        .no_shrink()
        .bg(accent().lerp(text_color(), 0.22 * h))
        .scale(s)
        .child(text(label, bold(15.0, accent_ink()).lines(1)))
        .child(icon("arrowRight", 15.0, accent_ink()).offset(3.0 * h, 0.0))
}

fn quiet_button<'a>(ui: &mut Ui, me: Id, label: &'static str) -> El<'a> {
    let h = hover(ui, me);
    let s = bounce(ui, me, 1.0, 0.96);
    row()
        .id(me)
        .h(48.0)
        .px(18.0)
        .radius(24.0)
        .center()
        .no_shrink()
        .bg(surface_hover().with_alpha(0.7 * h))
        .scale(s)
        .child(text(label, bold(14.0, text_secondary().lerp(text_color(), h)).lines(1)))
}

// back, where you are, and on: it stays put while the steps change above it
fn footer(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, spot: &Spot) {
    let step = shell.onboarding.leaving.map_or(shell.onboarding.step, |(next, _)| next);
    let shown = ui.flag(id("ob-foot"), step != Step::Hello && !shell.onboarding.completing, if spot.anim { 0.36 } else { 0.0 });
    if shown < 0.001 {
        return;
    }
    let back_id = id("ob-back");
    let bh = hover(ui, back_id);
    let bs = bounce(ui, back_id, 1.04, 0.92);
    let back = row()
        .id(back_id)
        .size(48.0, 48.0)
        .radius(24.0)
        .center()
        .no_shrink()
        .bg(surface().lerp(surface_hover(), bh))
        .stroke(1.0, border_subtle())
        .scale(bs)
        .child(icon("arrowLeft", 16.0, text_color()));

    let at = step.index().max(1);
    let drop = droplet(ui, id("ob-dot-drop"), Some(id_at("ob-dot", at)), None, DropletStyle::accent(999.0));
    let mut dots = row().gap(2.0).child(drop.layer);
    for i in 1..Step::ALL.len() {
        let me = id_at("ob-dot", i);
        let on = i == at;
        let t = ui.active_t(sub(me, 1), on);
        let h = hover(ui, me);
        let rest = text_tertiary().with_alpha((0.45 + 0.35 * h) * (1.0 - t));
        let fill = if on && !drop.active_drawn { accent() } else { rest };
        dots = dots.child(row().id(me).w(8.0 + 16.0 * t).h(8.0).margin(8.0, 3.0, 8.0, 3.0).radius(4.0).bg(fill));
    }

    let last = step == Step::Keys;
    let follow = shell.onboarding.follow_up.filter(|_| last);
    let next_label = match follow {
        Some(service) => service.action(),
        None if last => "Start listening",
        None => "Continue",
    };
    let skip = match (last, follow) {
        (true, Some(_)) => Some("Not now"),
        (true, None) => None,
        _ => Some("Skip setup"),
    };
    let skip = skip.map(|label| quiet_button(ui, id("ob-skip"), label));
    let on = row().gap(8.0).no_shrink().child_opt(skip).child(main_button(ui, id("ob-next"), next_label));

    let side = if spot.wide { spot.left } else { spot.left.min(40.0) };
    let bar = row().w_full().h_full().pad(0.0, (side * 0.72).max(32.0), 0.0, side).justify_between().opacity(shown).child(row().gap(16.0).child(back).child(dots)).child(on);
    ui.render(scene, text_system, bar, Rect::new(0.0, spot.h - FOOT_H, spot.w, FOOT_H - 20.0).translate(0.0, 14.0 * (1.0 - shown)));
}

// the phone app isn't out yet, so pairing opens here the day it opens in settings
fn phone_coming_soon() -> bool {
    super::settings_prefs::category_coming_soon(super::settings_prefs::Category::Devices)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_and_modals_answer_to_their_names() {
        for (i, name) in ["hello", "look", "music", "profile", "keys"].into_iter().enumerate() {
            assert_eq!(Step::from_str(name), Some(Step::ALL[i]));
            assert_eq!(Step::from_str(&i.to_string()), Some(Step::ALL[i]));
        }
        assert_eq!(PhoneModal::from_str("connect"), Some(PhoneModal::Connect));
        assert_eq!(PhoneModal::from_str("syncing"), Some(PhoneModal::Syncing));
        assert_eq!(PhoneModal::from_str("allset"), Some(PhoneModal::AllSet));
    }

    #[test]
    fn steps_run_in_order_and_stop_at_both_ends() {
        let mut step = Step::Hello;
        assert_eq!(step.previous(), None);
        let mut seen = vec![step];
        while let Some(next) = step.next() {
            assert_eq!(next.previous(), Some(step));
            step = next;
            seen.push(step);
        }
        assert_eq!(seen, Step::ALL);
    }

    #[test]
    fn keys_only_move_the_picture_on_their_own_step() {
        let mut ob = OnboardingUi { open: true, step: Step::Look, ..OnboardingUi::default() };
        assert!(!ob.key(" ", false, 1.0));
        assert!(!ob.key("k", true, 1.0));
        assert_eq!(ob.demo, Demo::default());
        ob.step = Step::Keys;
        assert!(ob.key(" ", false, 1.0) && ob.key("k", true, 1.0) && ob.key("l", true, 1.0));
        assert!(!ob.demo.playing && ob.demo.finder && ob.demo.lyrics);
        assert_eq!(ob.demo.tried, [true, true, true, false]);
        // the player takes the place of the lyrics and gives it back
        ob.demo.press(OPEN_PLAYER, 1.0);
        assert!(ob.demo.player && !ob.demo.lyrics && !ob.demo.finder && ob.demo.tried == [true; 4]);
        assert!(ob.key("l", true, 1.0));
        assert!(ob.demo.lyrics && !ob.demo.player);
        // a plain k or l isn't the shortcut
        assert!(!ob.key("k", false, 1.0));
    }

    #[test]
    fn back_closes_the_picture_before_it_leaves_the_step() {
        let mut ob = OnboardingUi { open: true, step: Step::Keys, ..OnboardingUi::default() };
        ob.demo.press(1, 0.0);
        ob.back(1.0);
        assert!(!ob.demo.finder && ob.leaving.is_none());
        ob.back(2.0);
        assert_eq!(ob.leaving, Some((Step::Profile, 2.0)));
        // a second press while it's leaving doesn't skip a step
        ob.back(2.05);
        assert_eq!(ob.leaving, Some((Step::Profile, 2.0)));
    }

    #[test]
    fn the_picture_always_fits_beside_the_words() {
        for (w, h) in [(980.0, 540.0), (1240.0, 800.0), (1920.0, 1080.0), (3440.0, 1440.0)] {
            let spot = Spot::new(w, h);
            let side = spot.side();
            assert!(spot.wide && side.w >= 380.0 && side.right() <= w, "{w}x{h}: {side:?}");
        }
        assert!(!Spot::new(640.0, 540.0).wide);
    }
}
