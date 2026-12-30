// the first run onboarding, a splash, the phone sync modal, the importer, the profile creator and the welcome swipe

use super::profiles::{id_card, load_avatar_textures, IdCardProps};
use super::settings_prefs::{
    animations_enabled, ensure_profile_card_meta, profile_avatar_path, profile_card_number, profile_joined_label, profile_name, set_pref,
};
use super::Shell;
use crate::gfx::{Color, Gpu, ImageId, Rect, Renderer, Scene, TextSystem};
use crate::theme::{accent, accent_ink, bg, bold, border_glass, border_subtle, font, panel, pill_active, surface, surface_hover, text_color, text_secondary, text_tertiary};
use crate::ui::{col, damped_step, div, icon, id, id_at, image, paint, row, text, Curve, El, Painter, Ui};
use crate::widgets::{bounce, coming_soon_pill, hover, logo, text_field, toggle_switch, TextFieldOpts};
use resvg::{tiny_skia, usvg};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

// how long the splash stays before auto-advancing to the first-time question
const SPLASH_SECS: f32 = 2.6;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Step {
    Splash,
    FirstTime,
    Importer,
    Profile,
    Welcome,
}

impl Step {
    pub(crate) fn from_str(s: &str) -> Option<Self> {
        match s {
            "splash" | "0" => Some(Self::Splash),
            "first" | "question" | "1" => Some(Self::FirstTime),
            "importer" | "import" | "2" => Some(Self::Importer),
            "profile" | "3" => Some(Self::Profile),
            "welcome" | "swipe" | "4" => Some(Self::Welcome),
            _ => None,
        }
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

pub(crate) struct OnboardingUi {
    pub open: bool,
    pub step: Step,
    pub phone_modal: PhoneModal,
    // prevents splash auto-advance when pinned for headless snapshots
    pub pinned: bool,
    step_at: Option<f32>,
    modal_at: Option<f32>,
    // crisp vector textures for the welcome swipe panel's outlined chevrons and display type
    swipe_art: Option<(ImageId, ImageId)>,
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
    // welcome swipe gesture state
    swipe_drag_x: Option<f32>,
    swipe_progress: f32,
    swipe_vel: f32,
    completing: bool,
    exit_progress: f32,
    // whether we already checked first-run auto-launch after settings + library landed
    pub auto_checked: bool,
}

impl Default for OnboardingUi {
    fn default() -> Self {
        Self {
            open: false,
            step: Step::Splash,
            phone_modal: PhoneModal::Closed,
            pinned: false,
            step_at: None,
            modal_at: None,
            swipe_art: None,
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
            swipe_drag_x: None,
            swipe_progress: 0.0,
            swipe_vel: 0.0,
            completing: false,
            exit_progress: 0.0,
            auto_checked: false,
        }
    }
}

impl OnboardingUi {
    pub(crate) fn launch(&mut self, settings: &natki_core::library::AppSettings) {
        self.open = true;
        self.step = Step::Splash;
        self.phone_modal = PhoneModal::Closed;
        self.pinned = false;
        self.step_at = None;
        self.modal_at = None;
        self.completing = false;
        self.exit_progress = 0.0;
        self.swipe_progress = 0.0;
        self.swipe_drag_x = None;
        self.sync_started_at = None;
        self.sync_finished = false;
        self.username = profile_name(settings);
        self.username_seeded = true;
        self.avatar_path = profile_avatar_path(settings);
    }

    pub(crate) fn launch_at(&mut self, step: Step, modal: PhoneModal, settings: &natki_core::library::AppSettings) {
        self.launch(settings);
        self.step = step;
        self.phone_modal = modal;
        self.pinned = true;
    }

    pub(crate) fn go(&mut self, step: Step, now: f32) {
        self.step = step;
        self.step_at = Some(now);
        self.swipe_progress = 0.0;
        self.swipe_drag_x = None;
    }

    pub(crate) fn open_modal(&mut self, modal: PhoneModal, now: f32) {
        self.phone_modal = modal;
        self.modal_at = Some(now);
        if modal == PhoneModal::Syncing {
            self.sync_started_at = Some(now);
            self.sync_finished = false;
        }
    }

    // uploads welcome art and avatar textures lazily while open, and frees them as soon as onboarding closes
    pub(crate) fn sync_resources(&mut self, gpu: &Gpu, renderer: &mut Renderer) {
        if !self.open {
            if let Some((a, b)) = self.swipe_art.take() {
                renderer.remove_image(a);
                renderer.remove_image(b);
            }
            if let Some(av) = self.avatar_tex.take() {
                renderer.remove_image(av);
            }
            if let Some(av) = self.avatar_blur_tex.take() {
                renderer.remove_image(av);
            }
            if let Some(av) = self.stale_avatar_tex.take() {
                renderer.remove_image(av);
            }
            if let Some(av) = self.stale_avatar_blur_tex.take() {
                renderer.remove_image(av);
            }
            self.avatar_tint = None;
            return;
        }
        if let Some(stale) = self.stale_avatar_tex.take() {
            renderer.remove_image(stale);
        }
        if let Some(stale) = self.stale_avatar_blur_tex.take() {
            renderer.remove_image(stale);
        }
        if self.swipe_art.is_none() {
            self.swipe_art = upload_welcome_art(gpu, renderer);
        }
        // poll async avatar picker result
        if let Some(rx) = &self.avatar_rx {
            if let Ok(picked) = rx.try_recv() {
                self.avatar_rx = None;
                if let Some(path) = picked {
                    let s = path.to_string_lossy().to_string();
                    if let Some(old) = self.avatar_tex.take() {
                        renderer.remove_image(old);
                    }
                    if let Some(old) = self.avatar_blur_tex.take() {
                        renderer.remove_image(old);
                    }
                    if let Some(tex) = load_avatar_textures(gpu, renderer, &path) {
                        self.avatar_tex = Some(tex.sharp);
                        self.avatar_blur_tex = Some(tex.blurred);
                        self.avatar_tint = Some(tex.tint);
                    }
                    self.avatar_path = Some(s);
                }
            }
        }
        if self.avatar_tex.is_none() {
            if let Some(path) = self.avatar_path.as_deref() {
                if let Some(tex) = load_avatar_textures(gpu, renderer, Path::new(path)) {
                    self.avatar_tex = Some(tex.sharp);
                    self.avatar_blur_tex = Some(tex.blurred);
                    self.avatar_tint = Some(tex.tint);
                }
            }
        }
    }

    pub(crate) fn sync_profile_from_settings(&mut self, settings: &natki_core::library::AppSettings) {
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

    pub(crate) fn covers_app(&self) -> bool {
        self.open && !self.completing
    }
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, time: f32) {
    if !shell.onboarding.open {
        return;
    }
    if !shell.onboarding.username_seeded {
        shell.onboarding.username = profile_name(&shell.settings);
        shell.onboarding.username_seeded = true;
    }

    let anim = animations_enabled(&shell.settings);
    let step_at = *shell.onboarding.step_at.get_or_insert(time);
    let step_age = if shell.onboarding.pinned { 4.0 } else { (time - step_at).max(0.0) };

    // keep frames ticking smoothly while onboarding animations or timers are active
    if anim || shell.onboarding.step == Step::Splash || shell.onboarding.phone_modal != PhoneModal::Closed {
        ui.keep_moving();
    }

    // splash auto-advances after loading finishes, or immediately on click
    if shell.onboarding.step == Step::Splash && !shell.onboarding.pinned {
        if step_age >= SPLASH_SECS || ui.clicked(id("ob-splash-hit")) {
            shell.onboarding.go(Step::FirstTime, time);
        }
    }

    // advance phone syncing modal once sync completes and the bar has had a beat to fill
    if shell.onboarding.phone_modal == PhoneModal::Syncing && !shell.onboarding.pinned {
        let start = *shell.onboarding.sync_started_at.get_or_insert(time);
        let elapsed = (time - start).max(0.0);
        if (shell.onboarding.sync_finished && elapsed >= 1.1) || elapsed >= 4.5 {
            shell.onboarding.open_modal(PhoneModal::AllSet, time);
        }
    }
    if shell.onboarding.phone_modal == PhoneModal::AllSet && !shell.onboarding.pinned {
        let start = *shell.onboarding.modal_at.get_or_insert(time);
        if (time - start) >= 1.8 || ui.clicked(id("ob-allset-go")) {
            shell.onboarding.phone_modal = PhoneModal::Closed;
            shell.onboarding.go(Step::Welcome, time);
        }
    }

    // detect when a phone initiates pairing from its own side while the Connect modal is showing
    if shell.onboarding.phone_modal == PhoneModal::Connect {
        let count = shell.link_state.as_ref().map(|s| s.devices.len()).unwrap_or(0);
        if count > shell.onboarding.known_devices {
            shell.onboarding.known_devices = count;
            if let Some(dev) = shell.link_state.as_ref().and_then(|s| s.devices.last()) {
                let dev_id = dev.id.clone();
                shell.onboarding.on_paired(dev_id, &shell.backend);
            }
        }
    }

    // smooth exit dissolution into the main app when Welcome swipe completes
    if shell.onboarding.completing {
        let dt = ui.dt().min(0.05);
        shell.onboarding.exit_progress = if anim { (shell.onboarding.exit_progress + dt * 2.8).min(1.0) } else { 1.0 };
        if shell.onboarding.exit_progress >= 0.999 {
            finish_onboarding(shell);
            return;
        }
    }

    let exit_e = Curve::Ios.at(shell.onboarding.exit_progress);
    let overlay_alpha = 1.0 - exit_e;
    let full = Rect::new(0.0, 0.0, w, h);

    scene.push_opacity(overlay_alpha);
    if exit_e > 0.001 {
        scene.push_transform(1.0 + 0.03 * exit_e, (w * 0.5, h * 0.5), (0.0, 0.0));
    }
    // theme-synced backdrop
    scene.fill(full, 0.0, bg());

    let top_inset = if shell.mac { 54.0 } else { 30.0 };
    match shell.onboarding.step {
        Step::Splash => draw_splash(shell, ui, scene, text_system, full, step_age, time, anim),
        Step::FirstTime => draw_first_time(shell, ui, scene, text_system, full, step_age, time, anim),
        Step::Importer => draw_importer(shell, ui, scene, text_system, full, top_inset, step_age, time, anim),
        Step::Profile => draw_profile(shell, ui, scene, text_system, full, top_inset, step_age, time, anim),
        Step::Welcome => draw_welcome(shell, ui, scene, text_system, full, top_inset, step_age, time, anim),
    }

    // phone sync overlay modal can appear over FirstTime or Importer
    if shell.onboarding.phone_modal != PhoneModal::Closed {
        draw_phone_modal(shell, ui, scene, text_system, full, time, anim);
    }

    if exit_e > 0.001 {
        scene.pop_transform();
    }
    scene.pop_opacity();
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
    shell.onboarding.open = false;
    shell.onboarding.completing = false;
    shell.onboarding.exit_progress = 0.0;
}

// a smooth staggered entrance, giving back alpha and a y offset
fn stagger(age: f32, delay: f32, dur: f32, lift: f32, anim: bool) -> (f32, f32) {
    if !anim {
        return (1.0, 0.0);
    }
    let u = ((age - delay) / dur.max(0.01)).clamp(0.0, 1.0);
    let e = Curve::Ios.at(u);
    (e, lift * (1.0 - e))
}

// crisp dot-matrix grid matching Figma splash & welcome swipe panels
fn draw_dot_grid(scene: &mut Scene, r: Rect, spacing: f32, dot_size: f32, alpha: f32, time: f32, animated: bool) {
    let mut y = r.y + spacing * 0.5;
    while y < r.bottom() {
        let mut x = r.x + spacing * 0.5;
        while x < r.right() {
            let shimmer = if animated {
                let wave = (x * 0.007 + y * 0.005 - time * 1.1).sin() * 0.5 + 0.5;
                0.68 + 0.32 * wave
            } else {
                0.85
            };
            scene.fill(Rect::new(x - dot_size * 0.5, y - dot_size * 0.5, dot_size, dot_size), dot_size * 0.5, text_color().with_alpha(alpha * shimmer));
            x += spacing;
        }
        y += spacing;
    }
}

// screen 0, the hello splash

fn draw_splash(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, full: Rect, age: f32, time: f32, anim: bool) {
    draw_dot_grid(scene, full, 24.0, 2.2, 0.13, time, anim);

    let (logo_a, logo_y) = stagger(age, 0.04, 0.65, 18.0, anim);
    let (title_a, title_y) = stagger(age, 0.16, 0.65, 22.0, anim);
    let (sub_a, sub_y) = stagger(age, 0.28, 0.65, 16.0, anim);

    let load_frac = if shell.onboarding.pinned { 0.68 } else { Curve::Ios.at((age / SPLASH_SECS).clamp(0.0, 1.0)) };
    let dots_n = ((time * 2.4) as usize) % 4;
    let sub_label = crate::i18n::tr(format!("loading natki-desktop{}", ".".repeat(if shell.onboarding.pinned { 0 } else { dots_n })).into()).into_owned();

    let center_block = col()
        .align_center()
        .gap(10.0)
        .child(
            div()
                .opacity(logo_a)
                .offset(0.0, logo_y)
                .margin(0.0, 0.0, 14.0, 0.0)
                .child(logo(72.0, 1.0)),
        )
        .child(
            text("Hello, Stranger!", bold(42.0, text_color()).tracking(-0.03))
                .opacity(title_a)
                .offset(0.0, title_y),
        )
        .child(
            text(sub_label, font(15.0, text_secondary()))
                .opacity(sub_a)
                .offset(0.0, sub_y),
        )
        .child(
            div()
                .w(188.0)
                .h(3.0)
                .radius(1.5)
                .margin(12.0, 0.0, 0.0, 0.0)
                .bg(text_color().with_alpha(0.14))
                .opacity(sub_a)
                .child(div().w(188.0 * load_frac).h(3.0).radius(1.5).bg(accent().with_alpha(0.92))),
        );

    let root = row()
        .id(id("ob-splash-hit"))
        .w_full()
        .h_full()
        .center()
        .pad(0.0, 48.0, 0.0, 48.0)
        .child(center_block);
    ui.render(scene, text_system, root, full);
}

// screen 1, asks if this is the first time, yes goes to sync and no starts from scratch

fn draw_first_time(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, full: Rect, age: f32, time: f32, anim: bool) {
    let phone_soon = phone_coming_soon();
    if shell.onboarding.phone_modal == PhoneModal::Closed {
        if ui.clicked(id("ob-yes")) && !phone_soon {
            shell.onboarding.known_devices = shell.link_state.as_ref().map(|s| s.devices.len()).unwrap_or(0);
            shell.backend.link_open_pairing();
            shell.onboarding.open_modal(PhoneModal::Connect, time);
        }
        if ui.clicked(id("ob-first-skip")) {
            finish_onboarding(shell);
            return;
        }
        if ui.clicked(id("ob-no")) {
            shell.onboarding.go(Step::Importer, time);
        }
    }

    let (logo_a, logo_y) = stagger(age, 0.0, 0.55, 16.0, anim);
    let (h1_a, h1_y) = stagger(age, 0.10, 0.58, 20.0, anim);
    let (h2_a, h2_y) = stagger(age, 0.18, 0.58, 18.0, anim);
    let (c1_a, c1_y) = stagger(age, 0.28, 0.62, 26.0, anim);
    let (c2_a, c2_y) = stagger(age, 0.34, 0.62, 26.0, anim);

    let left_x = (full.w * 0.08).clamp(56.0, 112.0);
    let no_card = choice_card(ui, id("ob-no"), "music", "Start fresh", "YouTube Music built in, no login", false).opacity(c1_a).offset(0.0, c1_y);
    let yes_card = choice_card(ui, id("ob-yes"), "phone", "Sync Android phone", "Pair with Natki on your phone", phone_soon).opacity(c2_a).offset(0.0, c2_y);

    let skip_id = id("ob-first-skip");
    let sh = hover(ui, skip_id);
    let ss = bounce(ui, skip_id, 1.03, 0.96);
    let skip_btn = row()
        .id(skip_id)
        .h(54.0)
        .px(26.0)
        .gap(10.0)
        .radius(27.0)
        .center()
        .bg(surface().lerp(surface_hover(), sh))
        .stroke(1.0, border_subtle())
        .scale(ss)
        .child(text("SKIP", bold(16.0, text_color()).tracking(0.03)))
        .child(icon("chevron", 16.0, text_color()))
        .absolute(None, Some(52.0), Some(48.0), None);

    let body = col()
        .w_full()
        .h_full()
        .justify_center()
        .pad(40.0, left_x, 48.0, left_x)
        .child(div().opacity(logo_a).offset(0.0, logo_y).margin(0.0, 0.0, 26.0, 0.0).child(logo(76.0, 1.0)))
        .child(text("Looks like it's the first time you are here!", bold(38.0, text_color()).tracking(-0.03)).opacity(h1_a).offset(0.0, h1_y))
        .child(
            text("How would you like to get started?", font(21.0, text_secondary()))
                .margin(12.0, 0.0, 44.0, 0.0)
                .opacity(h2_a)
                .offset(0.0, h2_y),
        )
        .child(row().gap(22.0).wrap().child(no_card).child(yes_card))
        .child(skip_btn);

    ui.render(scene, text_system, body, full);
}

const SOON_ALPHA: f32 = 0.55;

// the phone app isn't out yet, so pairing opens here the day it opens in settings
fn phone_coming_soon() -> bool {
    super::settings_prefs::category_coming_soon(super::settings_prefs::Category::Devices)
}

// how a card answers the pointer, a locked one stays still
fn card_feel(ui: &mut Ui, me: crate::ui::Id, soon: bool) -> (f32, f32) {
    if soon {
        return (0.0, 1.0);
    }
    (hover(ui, me), bounce(ui, me, 1.02, 0.97))
}

fn title_color(soon: bool) -> Color {
    if soon { text_secondary() } else { text_color() }
}

// the line under a card's title, a locked card says so there and keeps its whole title
fn card_note<'a>(note: &'static str, size: f32, soon: bool) -> El<'a> {
    if soon {
        return row().margin(3.0, 0.0, 0.0, 0.0).child(coming_soon_pill());
    }
    text(note, font(size, text_secondary()).lines(2))
}

fn choice_card<'a>(ui: &mut Ui, me: crate::ui::Id, ic: &'static str, title: &'static str, subtitle: &'static str, soon: bool) -> El<'a> {
    let (h, s) = card_feel(ui, me, soon);
    row()
        .id(me)
        .w(360.0)
        .h(120.0)
        .px(22.0)
        .gap(18.0)
        .radius(28.0)
        .align_center()
        .bg(surface().lerp(surface_hover(), h))
        .stroke(1.0, border_subtle())
        .scale(s)
        .child(
            row()
                .size(62.0, 62.0)
                .radius(31.0)
                .center()
                .no_shrink()
                .bg(pill_active())
                .opacity(if soon { SOON_ALPHA } else { 1.0 })
                .child(icon(ic, 26.0, text_color())),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(text(title, bold(20.0, title_color(soon)).lines(1)))
                .child(card_note(subtitle, 13.0, soon)),
        )
}

// the phone connect, syncing and all set modal

fn draw_phone_modal(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, full: Rect, time: f32, anim: bool) {
    if ui.clicked(id("ob-modal-close")) || ui.clicked(id("ob-modal-scrim")) {
        if shell.onboarding.phone_modal == PhoneModal::Connect {
            shell.backend.link_close_pairing();
        }
        shell.onboarding.phone_modal = PhoneModal::Closed;
        return;
    }

    let modal_at = *shell.onboarding.modal_at.get_or_insert(time);
    let age = if shell.onboarding.pinned { 2.0 } else { (time - modal_at).max(0.0) };
    let pop = if anim { Curve::Ios.at((age / 0.42).clamp(0.0, 1.0)) } else { 1.0 };

    scene.fill(full, 0.0, Color::BLACK.with_alpha(0.68 * pop));
    ui.render(scene, text_system, div().id(id("ob-modal-scrim")).w_full().h_full(), full);

    let card_w = (full.w - 120.0).clamp(680.0, 960.0);
    let card_h = (full.h - 110.0).clamp(480.0, 620.0);
    let card_rect = Rect::new((full.w - card_w) * 0.5, (full.h - card_h) * 0.5, card_w, card_h);

    let close_id = id("ob-modal-close");
    let ch = hover(ui, close_id);
    let cs = bounce(ui, close_id, 1.06, 0.92);
    let close_btn = row()
        .id(close_id)
        .size(44.0, 44.0)
        .radius(22.0)
        .center()
        .bg(surface().lerp(surface_hover(), ch))
        .stroke(1.0, border_subtle())
        .scale(cs)
        .child(icon("close", 16.0, text_color()))
        .absolute(Some(28.0), Some(28.0), None, None);

    let content = match shell.onboarding.phone_modal {
        PhoneModal::Closed => div(),
        PhoneModal::Connect => build_phone_connect(shell, ui, time, anim),
        PhoneModal::Syncing => build_phone_syncing(shell, time, anim),
        PhoneModal::AllSet => build_phone_allset(shell, age, anim),
    };

    let card = div()
        .w_full()
        .h_full()
        .radius(38.0)
        .bg(panel())
        .stroke(1.0, border_glass())
        .shadow(24.0, 80.0, Color::BLACK.with_alpha(0.60 * pop))
        .opacity(pop)
        .scale(0.95 + 0.05 * pop)
        .offset(0.0, 18.0 * (1.0 - pop))
        .child(content)
        .child(close_btn);

    ui.render(scene, text_system, card, card_rect);
}

fn phone_silhouette<'a>() -> El<'a> {
    row()
        .size(58.0, 88.0)
        .radius(16.0)
        .center()
        .bg(Color::hex(0xd8d8dc))
        .child(logo(26.0, 1.0))
}

fn modal_action_pill<'a>(ui: &mut Ui, me: crate::ui::Id, label: &'static str) -> El<'a> {
    let h = hover(ui, me);
    let s = bounce(ui, me, 1.03, 0.96);
    row()
        .id(me)
        .h(38.0)
        .px(16.0)
        .radius(19.0)
        .center()
        .no_shrink()
        .bg(accent().with_alpha(0.90 + 0.10 * h))
        .scale(s)
        .child(text(label, bold(13.0, accent_ink())))
}

fn build_phone_connect<'a>(shell: &mut Shell, ui: &mut Ui, time: f32, anim: bool) -> El<'a> {
    let tog_id = id("ob-sync-local");
    if ui.clicked(tog_id) {
        shell.settings.share_local_files = !shell.settings.share_local_files;
        shell.backend.update_settings(shell.settings.clone());
    }
    let th = hover(ui, tog_id);

    let state = shell.link_state.clone();
    let pairing = state.as_ref().and_then(|s| s.pairing.clone());
    let nearby_peer = state.as_ref().and_then(|s| s.nearby.first().cloned());
    let existing_dev = state.as_ref().and_then(|s| s.devices.first().cloned());

    let code_str = if let Some(p) = &pairing {
        p.code.chars().map(|c| c.to_string()).collect::<Vec<_>>().join("  ")
    } else if shell.onboarding.pinned {
        "2  4  2  1  4  5".to_string()
    } else {
        let pulse = if anim { ((time * 3.0) as usize) % 3 } else { 0 };
        format!("•  •  •  •  •  {}", if pulse == 0 { "•" } else { "◦" })
    };

    let addr_hint = pairing
        .as_ref()
        .map(|p| match &p.address {
            Some(ip) => format!("{}  ·  {}:{}", p.name, ip, p.port),
            None => format!("{}  ·  port {}", p.name, p.port),
        })
        .or_else(|| {
            shell
                .link_state
                .as_ref()
                .and_then(|s| s.address.as_ref().map(|ip| format!("{}  ·  {}:{}", s.name, ip, natki_core::link::PAIR_PORT)))
                .or_else(|| natki_core::link::local_address().map(|ip| format!("This PC  ·  {ip}:{}", natki_core::link::PAIR_PORT)))
        });

    if let Some(dev) = &existing_dev {
        if ui.clicked(id("ob-sync-existing")) {
            let dev_id = dev.id.clone();
            shell.onboarding.start_syncing_existing(dev_id, &shell.backend);
        }
    }

    if ui.clicked(id("ob-manual-toggle")) {
        shell.onboarding.manual_open = !shell.onboarding.manual_open;
        if shell.onboarding.manual_open && shell.onboarding.manual_addr.trim().is_empty() {
            if let Some(gw) = state.as_ref().and_then(|s| s.gateway.as_ref()) {
                shell.onboarding.manual_addr = format!("{gw}:{}", natki_core::link::PAIR_PORT);
            }
        }
    }

    let nearby_row = nearby_peer.map(|peer| {
        let (code_el, _, sub) = text_field(
            ui,
            id("ob-peer-code"),
            &mut shell.onboarding.peer_code,
            TextFieldOpts {
                placeholder: "Code",
                max_len: 6,
                digits_only: true,
                height: 38.0,
                radius: 19.0,
                font_size: 13.5,
                tracking: 0.1,
                ..TextFieldOpts::default()
            },
        );
        let pair_btn = id("ob-peer-pair");
        let code_now = shell.onboarding.peer_code.trim().to_string();
        if (sub || ui.clicked(pair_btn)) && code_now.len() == 6 {
            shell.onboarding.pair_note = Some((format!("Pairing with {}...", peer.name), false));
            shell.backend.link_pair(Some(peer.id.clone()), None, code_now);
        }
        row()
            .w_full()
            .pad(10.0, 14.0, 10.0, 14.0)
            .gap(10.0)
            .radius(18.0)
            .align_center()
            .bg(surface())
            .stroke(1.0, border_subtle())
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(1.0)
                    .child(text(crate::i18n::tr(format!("Found {}", peer.name).into()), bold(13.5, text_color()).lines(1)))
                    .child(text(format!("{}:{}", peer.host, peer.port), font(11.0, text_secondary()))),
            )
            .child(div().w(104.0).no_shrink().child(code_el))
            .child(modal_action_pill(ui, pair_btn, "Pair"))
    });

    let existing_row = existing_dev.as_ref().map(|dev| {
        row()
            .w_full()
            .pad(10.0, 14.0, 10.0, 14.0)
            .gap(10.0)
            .radius(18.0)
            .align_center()
            .bg(surface())
            .stroke(1.0, border_subtle())
            .child(text(crate::i18n::tr(format!("Already paired: {}", dev.name).into()), bold(13.5, text_color()).lines(1)).grow(1.0).min_w(0.0))
            .child(modal_action_pill(ui, id("ob-sync-existing"), "Sync now"))
    });

    let manual_link_h = hover(ui, id("ob-manual-toggle"));
    let manual_toggle = row()
        .id(id("ob-manual-toggle"))
        .self_start()
        .py(4.0)
        .child(text(
            if shell.onboarding.manual_open { "Hide manual IP" } else { "Enter phone IP instead" },
            bold(12.5, text_secondary().lerp(text_color(), manual_link_h)),
        ));

    let manual_form = if shell.onboarding.manual_open {
        let (addr_el, _, sub1) = text_field(
            ui,
            id("ob-manual-addr"),
            &mut shell.onboarding.manual_addr,
            TextFieldOpts {
                placeholder: "192.168.1.42:47802",
                max_len: 64,
                height: 38.0,
                radius: 19.0,
                font_size: 13.0,
                ..TextFieldOpts::default()
            },
        );
        let (code_el, _, sub2) = text_field(
            ui,
            id("ob-manual-code"),
            &mut shell.onboarding.manual_code,
            TextFieldOpts {
                placeholder: "Code",
                max_len: 6,
                digits_only: true,
                height: 38.0,
                radius: 19.0,
                font_size: 13.5,
                tracking: 0.1,
                ..TextFieldOpts::default()
            },
        );
        if sub1 || sub2 || ui.clicked(id("ob-manual-go")) {
            let addr = shell.onboarding.manual_addr.trim().to_string();
            let code = shell.onboarding.manual_code.trim().to_string();
            if addr.is_empty() || code.len() != 6 {
                shell.onboarding.pair_note = Some(("Enter both phone IP and 6-digit code.".into(), true));
            } else {
                shell.onboarding.pair_note = Some((format!("Connecting to {addr}..."), false));
                shell.backend.link_pair(None, Some(addr), code);
            }
        }
        Some(
            row()
                .w_full()
                .gap(8.0)
                .child(div().grow(1.0).min_w(0.0).child(addr_el))
                .child(div().w(96.0).no_shrink().child(code_el))
                .child(modal_action_pill(ui, id("ob-manual-go"), "Link")),
        )
    } else {
        None
    };

    let note_el = shell.onboarding.pair_note.as_ref().map(|(msg, err)| {
        text(crate::i18n::tr(msg.clone().into()), font(12.0, if *err { Color::hex(0xff6b6b) } else { text_secondary() }))
    });

    let options_pill = row()
        .id(tog_id)
        .h(48.0)
        .px(16.0)
        .gap(14.0)
        .radius(16.0)
        .align_center()
        .bg(surface().lerp(surface_hover(), th))
        .stroke(1.0, border_subtle())
        .child(text("Sync local & downloaded too", bold(14.0, text_color())))
        .child(toggle_switch(ui, tog_id, shell.settings.share_local_files));

    let left = col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .justify_between()
        .child(
            col()
                .gap(10.0)
                .child(phone_silhouette())
                .child(text("Lets connect to\nyour phone", bold(30.0, text_color()).tracking(-0.025).line_height(1.12)))
                .child(text("open Settings → Device integration → Add device", font(13.5, text_secondary())))
                .child_opt(existing_row)
                .child_opt(nearby_row)
                .child(manual_toggle)
                .child_opt(manual_form)
                .child_opt(note_el),
        )
        .child(
            col()
                .gap(8.0)
                .child(text("Options", bold(14.0, text_secondary())))
                .child(options_pill),
        );

    let right = col()
        .h_full()
        .justify_end()
        .align_start()
        .gap(10.0)
        .pad(0.0, 12.0, 6.0, 20.0)
        .child(text("Code", bold(34.0, text_secondary()).tracking(-0.02)))
        .child(text(code_str, font(44.0, text_color()).tracking(0.08)))
        .child_opt(addr_hint.map(|h| text(h, font(12.0, text_tertiary()))));

    row().w_full().h_full().pad(44.0, 48.0, 40.0, 48.0).gap(24.0).child(left).child(right)
}

fn build_phone_syncing<'a>(shell: &Shell, time: f32, anim: bool) -> El<'a> {
    let frac = if shell.onboarding.pinned {
        0.72
    } else {
        let start = shell.onboarding.sync_started_at.unwrap_or(time);
        let t = ((time - start) / 2.2).clamp(0.0, 1.0);
        if shell.onboarding.sync_finished {
            1.0
        } else {
            (0.18 + 0.72 * Curve::Ios.at(t)).min(0.92)
        }
    };
    let bar = paint(move |p: &mut Painter<'_>, r: Rect| {
        p.scene.fill(r, r.h * 0.5, text_color().with_alpha(0.14));
        let w = (r.w * frac).max(r.h);
        p.scene.fill(Rect::new(r.x, r.y, w, r.h), r.h * 0.5, accent());
        if anim && frac < 0.99 {
            let glow_x = r.x + w - 28.0;
            p.scene.soft(Rect::new(glow_x.max(r.x), r.y - 2.0, 32.0, r.h + 4.0), 6.0, 8.0, accent().with_alpha(0.35));
        }
    })
    .w_full()
    .h(6.0);

    col()
        .w_full()
        .h_full()
        .pad(112.0, 64.0, 68.0, 64.0)
        .justify_between()
        .child(
            col()
                .gap(22.0)
                .child(phone_silhouette())
                .child(text("syncing...", bold(32.0, text_color()).tracking(-0.02))),
        )
        .child(bar)
}

fn build_phone_allset<'a>(shell: &Shell, age: f32, anim: bool) -> El<'a> {
    let pop = if anim { Curve::Ios.at((age / 0.55).clamp(0.0, 1.0)) } else { 1.0 };
    let display_name = if shell.onboarding.username.trim().is_empty() {
        crate::i18n::tr_str("friend").to_string()
    } else {
        shell.onboarding.username.trim().to_string()
    };
    let avatar = if let Some(tex) = shell.onboarding.avatar_tex {
        div().size(144.0, 144.0).radius(72.0).clip().child(image(tex).w_full().h_full().radius(72.0))
    } else {
        row()
            .size(144.0, 144.0)
            .radius(72.0)
            .center()
            .bg(Color::hex(0xd8d8dc))
            .child(icon("profile", 54.0, Color::hex(0x18181b)))
    };

    col()
        .id(id("ob-allset-go"))
        .w_full()
        .h_full()
        .center()
        .gap(30.0)
        .child(avatar.scale(0.84 + 0.16 * pop).opacity(pop))
        .child(text(crate::i18n::tr(format!("all set, {display_name}!").into()), bold(28.0, text_color()).tracking(-0.02)).opacity(pop))
}

// screen 2, import from your favourite music app

fn draw_importer(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, full: Rect, top_inset: f32, age: f32, time: f32, anim: bool) {
    if ui.clicked(id("ob-crumb-root")) {
        shell.onboarding.go(Step::FirstTime, time);
        return;
    }
    if ui.clicked(id("ob-imp-skip")) {
        shell.onboarding.go(Step::Profile, time);
        return;
    }
    if ui.clicked(id("ob-imp-local")) {
        shell.backend.pick_music_folder();
        shell.toast("Choose a local music folder to index.".into());
    }
    if ui.clicked(id("ob-imp-backup")) {
        shell.backend.import_user_data();
    }
    let phone_soon = phone_coming_soon();
    if ui.clicked(id("ob-imp-phone")) && !phone_soon {
        shell.onboarding.known_devices = shell.link_state.as_ref().map(|s| s.devices.len()).unwrap_or(0);
        shell.backend.link_open_pairing();
        shell.onboarding.open_modal(PhoneModal::Connect, time);
    }
    if ui.clicked(id("ob-imp-server")) {
        finish_onboarding(shell);
        shell.open_settings(Some("media_servers"), Some("add"));
        return;
    }
    if ui.clicked(id_at("ob-imp-svc", 0)) {
        finish_onboarding(shell);
        shell.open_settings(Some("integrations"), Some("spotify"));
        return;
    }
    if ui.clicked(id_at("ob-imp-svc", 1)) {
        finish_onboarding(shell);
        shell.open_settings(Some("integrations"), Some("apple_music"));
        return;
    }
    if ui.clicked(id_at("ob-imp-svc", 2)) {
        finish_onboarding(shell);
        shell.tab = super::Tab::Search;
        shell.focus_search = true;
        shell.toast("YouTube Music is built in — search any song to play.".into());
        return;
    }

    let (h_a, h_y) = stagger(age, 0.04, 0.55, 18.0, anim);
    let left_x = (full.w * 0.065).clamp(48.0, 92.0);

    let crumb = breadcrumb(ui, &[("natki onboarding", Some(id("ob-crumb-root"))), ("Importer", None)]);

    let sources = [
        (id_at("ob-imp-svc", 0), "music", "Spotify", "Import playlists", 0.12),
        (id_at("ob-imp-svc", 1), "album", "Apple Music", "Import library", 0.16),
        (id_at("ob-imp-svc", 2), "radio", "YouTube Music", "Built into Natki", 0.20),
        (id("ob-imp-local"), "download", "Local music", "Add a folder", 0.24),
        (id("ob-imp-server"), "link", "Your music server", "Navidrome, Jellyfin, Plex and more", 0.28),
    ];
    let card_row = || row().w_full().max_w(IMPORT_CARD_W * 3.0 + 40.0).gap(20.0).wrap();
    let mut source_row = card_row();
    for spec in sources {
        source_row = source_row.child(importer_card(ui, spec, false, age, anim));
    }
    let other_row = card_row()
        .child(importer_card(ui, (id("ob-imp-backup"), "library", "Natki Backup", "Import .json file", 0.38), false, age, anim))
        .child(importer_card(ui, (id("ob-imp-phone"), "phone", "Android Phone", "Sync over Wi-Fi", 0.44), phone_soon, age, anim));

    let skip_id = id("ob-imp-skip");
    let sh = hover(ui, skip_id);
    let ss = bounce(ui, skip_id, 1.03, 0.96);
    let skip_btn = row()
        .id(skip_id)
        .h(54.0)
        .px(26.0)
        .gap(10.0)
        .radius(27.0)
        .center()
        .bg(surface().lerp(surface_hover(), sh))
        .stroke(1.0, border_subtle())
        .scale(ss)
        .child(text("SKIP", bold(16.0, text_color()).tracking(0.03)))
        .child(icon("chevron", 16.0, text_color()))
        .absolute(None, Some(52.0), Some(48.0), None);

    let (or_a, or_y) = stagger(age, 0.34, 0.45, 10.0, anim);
    // short windows can't fit every card, so the page scrolls and leaves room under it for the skip button
    let page = col()
        .w_full()
        .h_full()
        .scroll_y(id("ob-imp-scroll"))
        .pad(top_inset, left_x, 124.0, left_x)
        .child(crumb)
        .child(
            text("Let's import from your favorite music app", bold(38.0, text_color()).tracking(-0.03))
                .margin(42.0, 0.0, 28.0, 0.0)
                .opacity(h_a)
                .offset(0.0, h_y),
        )
        .child(source_row.no_shrink())
        .child(text("or", bold(18.0, text_color())).margin(22.0, 0.0, 18.0, 4.0).opacity(or_a).offset(0.0, or_y))
        .child(other_row.no_shrink());
    let root = div().w_full().h_full().child(page).child(skip_btn);

    ui.render(scene, text_system, root, full);
}

const IMPORT_CARD_W: f32 = 292.0;

fn importer_card<'a>(ui: &mut Ui, spec: (crate::ui::Id, &'static str, &'static str, &'static str, f32), soon: bool, age: f32, anim: bool) -> El<'a> {
    let (me, ic, title, sub_txt, delay) = spec;
    let (a, y) = stagger(age, delay, 0.55, 20.0, anim);
    let (h, s) = card_feel(ui, me, soon);
    row()
        .id(me)
        .w(IMPORT_CARD_W)
        .h(108.0)
        .px(22.0)
        .gap(18.0)
        .radius(26.0)
        .align_center()
        .bg(surface().lerp(surface_hover(), h))
        .stroke(1.0, border_subtle())
        .opacity(a)
        .offset(0.0, y)
        .scale(s)
        .child(row().size(56.0, 56.0).radius(28.0).center().no_shrink().bg(pill_active()).opacity(if soon { SOON_ALPHA } else { 1.0 }).child(icon(ic, 24.0, text_color())))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(text(title, bold(18.0, title_color(soon)).lines(1)))
                .child(card_note(sub_txt, 12.5, soon)),
        )
}

// screen 3, make your profile

fn draw_profile(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, full: Rect, top_inset: f32, age: f32, time: f32, anim: bool) {
    if ui.clicked(id("ob-crumb-root")) {
        shell.onboarding.go(Step::FirstTime, time);
        return;
    }
    if ui.clicked(id("ob-crumb-imp")) {
        shell.onboarding.go(Step::Importer, time);
        return;
    }
    if ui.clicked(id("ob-prof-avatar")) && shell.onboarding.avatar_rx.is_none() {
        let (tx, rx) = mpsc::channel();
        let wake = shell.wake.clone();
        shell.onboarding.avatar_rx = Some(rx);
        std::thread::spawn(move || {
            let picked = crate::system::pick_file_now("Choose profile picture", "Images", &["png", "jpg", "jpeg", "webp"]);
            let _ = tx.send(picked);
            wake();
        });
    }

    let (name_field, _, submitted) = text_field(
        ui,
        id("ob-prof-name"),
        &mut shell.onboarding.username,
        TextFieldOpts {
            placeholder: "Your name",
            max_len: 32,
            height: 50.0,
            radius: 25.0,
            font_size: 16.0,
            bg: Some(surface_hover()),
            ..TextFieldOpts::default()
        },
    );

    if submitted || ui.clicked(id("ob-prof-next")) {
        ui.blur();
        shell.onboarding.go(Step::Welcome, time);
        return;
    }

    let (h1_a, h1_y) = stagger(age, 0.04, 0.55, 18.0, anim);
    let (h2_a, h2_y) = stagger(age, 0.12, 0.55, 14.0, anim);
    let (card_a, card_y) = stagger(age, 0.22, 0.62, 26.0, anim);
    let left_x = (full.w * 0.065).clamp(48.0, 92.0);

    let crumb = breadcrumb(
        ui,
        &[
            ("natki onboarding", Some(id("ob-crumb-root"))),
            ("Importer", Some(id("ob-crumb-imp"))),
            ("Profile Creator", None),
        ],
    );

    let av_id = id("ob-prof-avatar");
    let ah = hover(ui, av_id);
    let av_s = bounce(ui, av_id, 1.04, 0.95);
    let avatar_btn = if let Some(tex) = shell.onboarding.avatar_tex {
        div()
            .id(av_id)
            .size(144.0, 144.0)
            .radius(72.0)
            .clip()
            .scale(av_s)
            .stroke(2.0, border_glass().lerp(accent(), ah * 0.7))
            .child(image(tex).w_full().h_full().radius(72.0))
    } else {
        row()
            .id(av_id)
            .size(144.0, 144.0)
            .radius(72.0)
            .center()
            .bg(pill_active().lerp(surface_hover(), ah))
            .stroke(1.0, border_subtle())
            .scale(av_s)
            .child(icon("plus", 44.0, text_color()))
    };

    let card = col()
        .w(490.0)
        .pad(44.0, 42.0, 44.0, 42.0)
        .gap(32.0)
        .radius(34.0)
        .bg(panel())
        .stroke(1.0, border_glass())
        .opacity(card_a)
        .offset(0.0, card_y)
        .child(avatar_btn)
        .child(
            col()
                .w_full()
                .gap(12.0)
                .child(text("Username", bold(20.0, text_secondary())))
                .child(name_field),
        );

    let next_id = id("ob-prof-next");
    let nh = hover(ui, next_id);
    let ns = bounce(ui, next_id, 1.06, 0.92);
    let next_btn = row()
        .id(next_id)
        .size(56.0, 56.0)
        .radius(28.0)
        .center()
        .bg(accent().with_alpha(0.90 + 0.10 * nh))
        .scale(ns)
        .child(icon("chevron", 20.0, accent_ink()))
        .absolute(None, Some(52.0), Some(48.0), None);

    let root = col()
        .w_full()
        .h_full()
        .pad(top_inset, left_x, 44.0, left_x)
        .child(crumb)
        .child(text("Let's create your profile", bold(40.0, text_color()).tracking(-0.03)).margin(42.0, 0.0, 4.0, 0.0).opacity(h1_a).offset(0.0, h1_y))
        .child(text("make it cool", bold(22.0, text_color())).margin(0.0, 0.0, 36.0, 0.0).opacity(h2_a).offset(0.0, h2_y))
        .child(card)
        .child(next_btn);

    ui.render(scene, text_system, root, full);
}

// screen 4, the welcome swipe to continue

fn draw_welcome(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, full: Rect, top_inset: f32, age: f32, time: f32, anim: bool) {
    if ui.clicked(id("ob-welcome-tour")) {
        finish_onboarding(shell);
        shell.tour.open_tour(time);
        return;
    }

    let panel_w = (full.w * 0.40).clamp(320.0, 540.0);
    let panel_base_x = full.w - panel_w;

    // interactive swipe / drag / trackpad / click on the right panel
    if !shell.onboarding.completing && !shell.onboarding.pinned {
        let over_panel = ui.input.pointer.is_some_and(|(px, _)| px >= panel_base_x - 24.0);
        if ui.input.pressed && over_panel {
            shell.onboarding.swipe_drag_x = ui.input.pointer.map(|(px, _)| px);
        }
        if ui.input.down {
            if let (Some(start_x), Some((px, _))) = (shell.onboarding.swipe_drag_x, ui.input.pointer) {
                let dx = (start_x - px).max(0.0);
                shell.onboarding.swipe_progress = (dx / 240.0).clamp(0.0, 1.0);
            }
        }
        if ui.input.released && shell.onboarding.swipe_drag_x.is_some() {
            let dragged = shell.onboarding.swipe_progress;
            shell.onboarding.swipe_drag_x = None;
            if dragged >= 0.30 || (dragged < 0.03 && over_panel) {
                shell.onboarding.completing = true;
            }
        }
        // horizontal two-finger trackpad swipe left also drives the panel
        let sx = ui.input.raw_scroll_x();
        if sx.abs() > 0.5 {
            shell.onboarding.swipe_progress = (shell.onboarding.swipe_progress + sx.abs() / 320.0).clamp(0.0, 1.0);
            if shell.onboarding.swipe_progress >= 0.36 {
                shell.onboarding.completing = true;
            }
        }
        // spring back gently when released short of the threshold
        if !ui.input.down && !shell.onboarding.completing && shell.onboarding.swipe_progress > 0.001 {
            let (p, v) = damped_step(shell.onboarding.swipe_progress, shell.onboarding.swipe_vel, 0.0, 0.14, ui.dt());
            shell.onboarding.swipe_progress = p.max(0.0);
            shell.onboarding.swipe_vel = v;
        }
    }

    let (w_a, w_y) = stagger(age, 0.04, 0.58, 18.0, anim);
    let (card_a, card_y) = stagger(age, 0.16, 0.62, 24.0, anim);
    let (hint_a, hint_y) = stagger(age, 0.28, 0.58, 14.0, anim);
    let (panel_a, panel_slide) = stagger(age, 0.12, 0.72, 60.0, anim);

    let swipe = shell.onboarding.swipe_progress;
    let panel_x = panel_base_x + panel_slide - swipe * (panel_w * 0.55);
    let panel_rect = Rect::new(panel_x, 0.0, full.w - panel_x + 40.0, full.h);

    // draw the rounded-left dot-matrix swipe panel on the right
    scene.push_opacity(panel_a);
    scene.push_clip(panel_rect, 72.0);
    scene.fill_corners(panel_rect, [72.0, 0.0, 0.0, 72.0], panel().lerp(bg(), 0.45));
    draw_dot_grid(scene, panel_rect, 22.0, 2.2, 0.15, time, anim);
    if let Some((chev_tex, word_tex)) = shell.onboarding.swipe_art {
        let wave = if anim { (time * 2.2).sin() * 7.0 } else { 0.0 };
        let chev_w = (panel_w * 1.05).min(480.0);
        let chev_h = chev_w * (220.0 / 480.0);
        let chev_y = full.h * 0.24;
        scene.image(chev_tex, Rect::new(panel_x + 48.0 + wave, chev_y, chev_w, chev_h), 0.0, 0.85 + 0.15 * swipe);

        let word_w = (panel_w * 1.05).min(480.0);
        let word_h = word_w * (180.0 / 480.0);
        let word_y = chev_y + chev_h + 44.0;
        scene.image(word_tex, Rect::new(panel_x + 56.0, word_y, word_w, word_h), 0.0, 0.78 + 0.22 * swipe);
    }
    scene.pop_clip();
    scene.pop_opacity();

    let display_name = if shell.onboarding.username.trim().is_empty() {
        crate::i18n::tr_str("Stranger").to_string()
    } else {
        shell.onboarding.username.trim().to_string()
    };
    let left_x = (full.w * 0.075).clamp(52.0, 108.0);
    let pulse_hint = if anim { 0.65 + 0.35 * (time * 2.4).sin().abs() } else { 0.88 };

    let card_number = profile_card_number(&shell.settings);
    let joined_label = profile_joined_label(&shell.settings);
    let (profile_card, _) = id_card(
        ui,
        IdCardProps {
            card_id: id("ob-spatial-card"),
            name: display_name.clone(),
            card_number,
            joined_label,
            avatar: shell.onboarding.avatar_tex,
            avatar_blur: shell.onboarding.avatar_blur_tex,
            avatar_tint: shell.onboarding.avatar_tint,
            avatar_click_id: None,
            stats: None,
            locked: false,
            silver: true,
            show_edit_hint: false,
            edit_name: None,
            width: 432.0,
            anim,
        },
    );
    let profile_card = profile_card
        .opacity(card_a)
        .offset(-swipe * 26.0, card_y);

    let tour_btn_id = id("ob-welcome-tour");
    let tour_h = hover(ui, tour_btn_id);
    let tour_p = bounce(ui, tour_btn_id, 1.02, 0.96);

    let top_bar = row()
        .gap(12.0)
        .align_center()
        .child(logo(22.0, 1.0))
        .child(text("welcome to natki", font(13.0, text_tertiary())));

    let left_col = col()
        .w(panel_base_x)
        .h_full()
        .pad(top_inset, 32.0, 48.0, left_x)
        .child(top_bar)
        .child(
            col()
                .grow(1.0)
                .justify_center()
                .gap(24.0)
                .child(text(crate::i18n::tr(format!("Welcome {display_name}").into()), bold(38.0, text_color()).tracking(-0.03)).opacity(w_a).offset(-swipe * 18.0, w_y))
                .child(profile_card)
                .child(
                    row()
                        .gap(14.0)
                        .align_center()
                        .opacity(hint_a)
                        .offset(-swipe * 12.0, hint_y)
                        .child(text("swipe to continue", bold(16.0, text_color().with_alpha(pulse_hint))))
                        .child(
                            row()
                                .id(tour_btn_id)
                                .h(34.0)
                                .px(14.0)
                                .gap(6.0)
                                .radius(17.0)
                                .align_center()
                                .bg(surface().lerp(surface_hover(), tour_h))
                                .stroke(1.0, border_subtle())
                                .scale(tour_p)
                                .child(text("Explore what's new", bold(12.5, text_color())))
                                .child(icon("arrowRight", 12.0, text_secondary())),
                        ),
                ),
        );

    ui.render(scene, text_system, left_col, full);
}

fn breadcrumb<'a>(ui: &mut Ui, items: &[(&'static str, Option<crate::ui::Id>)]) -> El<'a> {
    let mut r = row().gap(10.0).align_center().child(logo(22.0, 1.0));
    for (idx, (label, click_id)) in items.iter().enumerate() {
        if idx > 0 {
            r = r.child(text(">", font(13.0, text_tertiary().with_alpha(0.6))));
        }
        if let Some(cid) = click_id {
            let h = hover(ui, *cid);
            r = r.child(div().id(*cid).child(text(*label, font(13.0, text_secondary().lerp(text_color(), h)))));
        } else {
            r = r.child(text(*label, font(13.0, text_color())));
        }
    }
    r
}

// draws the outlined chevrons and the big outlined LET for the welcome swipe panel
fn upload_welcome_art(gpu: &Gpu, renderer: &mut Renderer) -> Option<(ImageId, ImageId)> {
    let chev_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 220" width="960" height="440">
  <g fill="none" stroke="#FFFFFF" stroke-opacity="0.30" stroke-width="3.2" stroke-linejoin="round" stroke-linecap="round">
    <path d="M138 22 L42 96 C26 108 26 112 42 124 L138 198 C154 210 174 198 164 180 L88 110 L164 40 C174 22 154 10 138 22 Z"/>
    <path d="M292 22 L196 96 C180 108 180 112 196 124 L292 198 C308 210 328 198 318 180 L242 110 L318 40 C328 22 308 10 292 22 Z"/>
    <path d="M446 22 L350 96 C334 108 334 112 350 124 L446 198 C462 210 482 198 472 180 L396 110 L472 40 C482 22 462 10 446 22 Z"/>
  </g>
</svg>"##;
    let word_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 180" width="960" height="360">
  <g fill="none" stroke="#FFFFFF" stroke-opacity="0.28" stroke-width="3.2" stroke-linejoin="miter">
    <path d="M22 18 H64 V126 H134 V162 H22 Z"/>
    <path d="M162 18 H280 V52 H204 V72 H270 V106 H204 V128 H284 V162 H162 Z"/>
    <path d="M306 18 H446 V54 H397 V162 H355 V54 H306 Z"/>
  </g>
</svg>"##;
    Some((upload_svg(gpu, renderer, chev_svg, 960, 440)?, upload_svg(gpu, renderer, word_svg, 960, 360)?))
}

fn upload_svg(gpu: &Gpu, renderer: &mut Renderer, svg: &str, w: u32, h: u32) -> Option<ImageId> {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(w, h)?;
    let sx = w as f32 / tree.size().width();
    let sy = h as f32 / tree.size().height();
    resvg::render(&tree, tiny_skia::Transform::from_scale(sx, sy), &mut pixmap.as_mut());
    Some(renderer.upload_image_premul(gpu, w, h, pixmap.data()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_and_modal_parsing_round_trips() {
        assert_eq!(Step::from_str("splash"), Some(Step::Splash));
        assert_eq!(Step::from_str("first"), Some(Step::FirstTime));
        assert_eq!(Step::from_str("importer"), Some(Step::Importer));
        assert_eq!(Step::from_str("profile"), Some(Step::Profile));
        assert_eq!(Step::from_str("welcome"), Some(Step::Welcome));
        assert_eq!(PhoneModal::from_str("connect"), Some(PhoneModal::Connect));
        assert_eq!(PhoneModal::from_str("syncing"), Some(PhoneModal::Syncing));
        assert_eq!(PhoneModal::from_str("allset"), Some(PhoneModal::AllSet));
    }

    #[test]
    fn welcome_svgs_parse_cleanly() {
        let opts = usvg::Options::default();
        let chev = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 220"><path d="M138 22 L42 96 L138 198 Z"/></svg>"##;
        assert!(usvg::Tree::from_str(chev, &opts).is_ok());
    }
}
