// In-app 3D VRM companion ("Desktop Mate"-style inside Natki):
// perches on the Player Bar top edge, reacts to playback and cursor gestures,
// hosts a Liquid Glass speech bubble, quick menu, and chat popover wired to MCP tools.

use super::{settings_prefs, Shell};
use crate::audio::spectrum;
use crate::audio::Player;
use crate::gfx::{Align, Gpu, Rect, Renderer, Scene, TextSystem};
use crate::pet3d::{AnimInputs, Pet3dRenderer, VrmModelData};
use crate::theme::{
    accent, accent_ink, bold, border_glass, border_subtle, font, glass_tint, pill_active, surface,
    surface_hover, text_color, text_secondary, text_tertiary, GLASS_BLUR, GLASS_SATURATION,
};
use crate::ui::{col, div, icon, id, id_at, image, paint, row, text, text_raw, El, Painter, Spring, Ui};
use crate::widgets::{bounce, hover, text_field, TextFieldOpts};
use natki_core::companion::{
    is_destructive_tool, ChatMessage, ChatReply, ChatRole, CompanionConfig,
    LlmProfile, PetPose, ToolCallRequest, TriggerEngine, TriggerEvent,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

fn current_hour_utc() -> u8 {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    ((secs / 3600) % 24) as u8
}

const PET_BASE_W: f32 = 220.0;
const PET_BASE_H: f32 = 300.0;
const PET_MIN_TEX_W: u32 = 384;
const PET_MAX_TEX_W: u32 = 768;
const PET_MIN_TEX_H: u32 = 512;
const PET_MAX_TEX_H: u32 = 1024;
const BUBBLE_SECS: f32 = 6.5;
const DOUBLE_CLICK_SECS: f32 = 0.36;
const PAT_DURATION_SECS: f32 = 2.6;

pub(crate) struct CompanionUi {
    pub config: CompanionConfig,
    pub loaded_from_settings: bool,
    trigger: TriggerEngine,
    pet3d: Option<Pet3dRenderer>,
    pending_vrm: Option<(String, VrmModelData)>,
    pub vrm_loading_path: Option<String>,
    pub vrm_error: Option<String>,
    pub vrm_model_name: Option<String>,
    pub vrm_version_label: Option<&'static str>,

    // Perch & 2D free pick-up / gravity landing physics (Desktop Mate style)
    perch_x: Spring,
    perch_y: Spring,
    perch_initialized: bool,
    dragging: bool,
    drag_grab_dx: f32,
    drag_grab_dy: f32,
    drag_last_x: f32,
    drag_vx: f32,
    last_scale: f32,
    last_pose: PetPose,
    last_pet_rect: Option<Rect>,

    // Interaction state
    look_x: f32,
    look_y: f32,
    head_pat_until: f32,
    pat_window_start: f32,
    pat_last_x: f32,
    pat_last_dir: f32,
    pat_reversals: u8,
    last_click_at: f32,
    pending_click_at: Option<f32>,
    menu_open: bool,
    menu_pos: (f32, f32),

    // Speech bubble
    bubble_text: Option<String>,
    bubble_until: f32,
    bubble_talking_until: f32,

    // Chat popover
    pub chat_open: bool,
    pub chat_messages: Vec<ChatMessage>,
    pub chat_input: String,
    pub chat_busy: bool,
    pub pending_destructive: Option<ToolCallRequest>,

    // Settings editor UI state
    pub selected_profile_idx: usize,
    pub llm_test_status: Option<Result<String, String>>,
    pub llm_testing: bool,
    pub fetched_models: Vec<String>,
    pub models_fetching: bool,
    pub models_error: Option<String>,

    // Proactive context tracking
    last_track_id: Option<String>,
    track_play_counts: HashMap<String, u32>,
    skip_streak: u32,
    listen_started_at: Option<Instant>,
    reported_90m: bool,
    opened_triggered: bool,

    // Adaptive render pacing
    next_render_at: f32,
    last_render_time: f32,
    needs_first_3d_frame: bool,
}

impl Default for CompanionUi {
    fn default() -> Self {
        Self {
            config: CompanionConfig::default(),
            loaded_from_settings: false,
            trigger: TriggerEngine::new(),
            pet3d: None,
            pending_vrm: None,
            vrm_loading_path: None,
            vrm_error: None,
            vrm_model_name: None,
            vrm_version_label: None,
            perch_x: Spring::at(0.0),
            perch_y: Spring::at(0.0),
            perch_initialized: false,
            dragging: false,
            drag_grab_dx: 0.0,
            drag_grab_dy: 0.0,
            drag_last_x: 0.0,
            drag_vx: 0.0,
            last_scale: 1.0,
            last_pose: PetPose::Sitting,
            last_pet_rect: None,
            look_x: 0.0,
            look_y: 0.0,
            head_pat_until: 0.0,
            pat_window_start: 0.0,
            pat_last_x: 0.0,
            pat_last_dir: 0.0,
            pat_reversals: 0,
            last_click_at: -10.0,
            pending_click_at: None,
            menu_open: false,
            menu_pos: (0.0, 0.0),
            bubble_text: None,
            bubble_until: 0.0,
            bubble_talking_until: 0.0,
            chat_open: false,
            chat_messages: Vec::new(),
            chat_input: String::new(),
            chat_busy: false,
            pending_destructive: None,
            selected_profile_idx: 0,
            llm_test_status: None,
            llm_testing: false,
            fetched_models: Vec::new(),
            models_fetching: false,
            models_error: None,
            last_track_id: None,
            track_play_counts: HashMap::new(),
            skip_streak: 0,
            listen_started_at: None,
            reported_90m: false,
            opened_triggered: false,
            next_render_at: 0.0,
            last_render_time: 0.0,
            needs_first_3d_frame: false,
        }
    }
}

impl CompanionUi {
    pub fn sync_from_settings(&mut self, settings: &natki_core::library::AppSettings) {
        self.config = CompanionConfig::from_prefs(&settings.prefs);
        self.loaded_from_settings = true;
        if self.selected_profile_idx >= self.config.profiles.len() {
            self.selected_profile_idx = 0;
        }
    }

    pub fn save_config(&mut self, shell_settings: &mut natki_core::library::AppSettings, backend: &crate::backend::Backend) {
        settings_prefs::set_pref(shell_settings, &["companion"], self.config.to_prefs_value());
        backend.update_settings(shell_settings.clone());
    }

    pub fn queue_vrm(&mut self, path: String, model: VrmModelData) {
        self.pending_vrm = Some((path, model));
        self.vrm_error = None;
    }

    pub fn install_vrm(&mut self, gpu: &Gpu, renderer: &mut Renderer, path: String, model: VrmModelData) {
        if let Some(old) = self.pet3d.take() {
            old.destroy(renderer);
        }
        self.vrm_loading_path = None;
        self.vrm_error = None;
        let name = model.name.clone();
        let ver = match model.version {
            crate::pet3d::VrmVersion::V0x => "VRM 0.x",
            crate::pet3d::VrmVersion::V10 => "VRM 1.0",
        };
        let (tw, th) = self.desired_tex_size();
        let p3d = Pet3dRenderer::new(gpu, renderer, model, tw, th);
        self.pet3d = Some(p3d);
        self.vrm_model_name = Some(name);
        self.vrm_version_label = Some(ver);
        self.needs_first_3d_frame = true;
        self.next_render_at = 0.0;
        let _ = path;
    }

    fn desired_tex_size(&self) -> (u32, u32) {
        let s = (self.config.pet_scale * self.last_scale.max(1.0)).max(1.0);
        let tw = ((PET_BASE_W * s).round() as u32).clamp(PET_MIN_TEX_W, PET_MAX_TEX_W);
        let th = ((PET_BASE_H * s).round() as u32).clamp(PET_MIN_TEX_H, PET_MAX_TEX_H);
        (tw, th)
    }

    pub fn sync_resources(
        &mut self,
        gpu: &Gpu,
        renderer: &mut Renderer,
        backend: &crate::backend::Backend,
        player: &Player,
        playing: bool,
        anim_enabled: bool,
        restricted: bool,
        time: f32,
        visible: bool,
    ) -> bool {
        // Hard off invariant: 0 GPU textures, 0 buffers, 0% CPU when disabled.
        if !self.config.enabled {
            self.pending_vrm = None;
            if let Some(old) = self.pet3d.take() {
                old.destroy(renderer);
            }
            self.vrm_loading_path = None;
            self.chat_open = false;
            self.menu_open = false;
            self.bubble_text = None;
            return false;
        }

        if let Some((path, model)) = self.pending_vrm.take() {
            self.install_vrm(gpu, renderer, path, model);
        }

        // Lazy-load configured .vrm if not loaded yet
        if let Some(path) = self.config.model_path.clone() {
            if self.pet3d.is_none()
                && self.vrm_loading_path.is_none()
                && self.vrm_error.is_none()
            {
                self.vrm_loading_path = Some(path.clone());
                backend.companion_load_vrm(path);
            }
        } else if let Some(old) = self.pet3d.take() {
            old.destroy(renderer);
            self.vrm_model_name = None;
            self.vrm_version_label = None;
        }

        let (tw, th) = self.desired_tex_size();
        let Some(p3d) = self.pet3d.as_mut() else {
            return false;
        };
        if !visible {
            return false;
        }

        if self.config.pose != self.last_pose {
            self.last_pose = self.config.pose;
            self.next_render_at = 0.0;
        }

        // Respect performance settings: 0 FPS when unfocused/restricted or animations off
        if !self.needs_first_3d_frame && (restricted || !anim_enabled) {
            return false;
        }

        // UX-First: stay smoothly alive at fps_cap whenever companion is enabled & focused
        let fps = self.config.fps_cap.max(15) as f32;
        let min_step = 1.0 / fps;
        if !self.needs_first_3d_frame && time < self.next_render_at {
            return true;
        }

        let dt = if self.last_render_time > 0.0 {
            (time - self.last_render_time).clamp(0.0, 0.05)
        } else {
            0.016
        };
        self.last_render_time = time;
        self.next_render_at = time + min_step;
        self.needs_first_3d_frame = false;

        let (bands, level, _) = if playing && self.config.audio_reactive {
            player.spectrum()
        } else {
            ([0.0; spectrum::BANDS], 0.0, 0.0)
        };
        let bass = (bands[0] + bands[1] + bands[2] + bands[3]) * 0.25;

        let inputs = AnimInputs {
            pose: self.config.pose,
            playing,
            audio_level: level,
            bass,
            look_x: self.look_x,
            look_y: self.look_y,
            talking: time < self.bubble_talking_until || self.chat_busy,
            head_pat: time < self.head_pat_until,
            dragging: self.dragging,
            drag_vx: self.drag_vx,
            audio_reactive: self.config.audio_reactive,
        };
        p3d.render_frame(gpu, renderer, tw, th, dt, inputs, accent());
        true
    }

    pub fn want_spectrum(&self, playing: bool, anim_enabled: bool, restricted: bool, full_open: bool) -> bool {
        self.config.enabled
            && self.config.audio_reactive
            && self.pet3d.is_some()
            && playing
            && anim_enabled
            && !restricted
            && !full_open
    }

    pub fn show_bubble(&mut self, text: String, time: f32) {
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        self.bubble_text = Some(trimmed);
        self.bubble_until = time + BUBBLE_SECS;
        self.bubble_talking_until = time + 2.4;
    }

    pub fn selected_profile(&self) -> Option<&LlmProfile> {
        self.config.profiles.get(self.selected_profile_idx)
    }

    pub fn fire_event(
        &mut self,
        backend: &crate::backend::Backend,
        event: TriggerEvent,
        lang: &str,
        focused: bool,
        time: f32,
    ) {
        let Some(decision) = self.trigger.evaluate(&self.config, &event, lang, focused, Instant::now()) else {
            return;
        };
        if let Some(profile) = self.config.active_reaction_profile().cloned() {
            // Show offline line immediately only if manual test wants instant fallback; otherwise wait for LLM.
            if decision.interactive {
                self.show_bubble(decision.offline_line, time);
            }
            backend.companion_react(profile, self.config.clone(), lang.to_string(), decision.llm_context);
        } else {
            self.show_bubble(decision.offline_line, time);
        }
    }

    pub fn on_track_started(
        &mut self,
        backend: &crate::backend::Backend,
        track_id: &str,
        title: &str,
        artist: &str,
        lang: &str,
        focused: bool,
        time: f32,
    ) {
        if self.last_track_id.as_deref() == Some(track_id) {
            return;
        }
        self.last_track_id = Some(track_id.to_string());
        if self.listen_started_at.is_none() {
            self.listen_started_at = Some(Instant::now());
        }
        let count = {
            let e = self.track_play_counts.entry(track_id.to_string()).or_insert(0);
            *e += 1;
            *e
        };
        let hour = current_hour_utc();
        self.fire_event(
            backend,
            TriggerEvent::TrackStarted {
                title: title.to_string(),
                artist: artist.to_string(),
                repeat_count: count,
                hour,
            },
            lang,
            focused,
            time,
        );
    }

    pub fn on_skip(&mut self, backend: &crate::backend::Backend, lang: &str, focused: bool, time: f32) {
        self.skip_streak = self.skip_streak.saturating_add(1);
        if self.skip_streak >= 4 {
            let count = self.skip_streak;
            self.skip_streak = 0;
            self.fire_event(backend, TriggerEvent::SkipStreak { count }, lang, focused, time);
        }
    }

    pub fn on_liked(&mut self, backend: &crate::backend::Backend, title: &str, lang: &str, focused: bool, time: f32) {
        self.skip_streak = 0;
        self.fire_event(
            backend,
            TriggerEvent::TrackLiked { title: title.to_string() },
            lang,
            focused,
            time,
        );
    }

    pub fn reset_vrm_error(&mut self) {
        self.vrm_error = None;
    }
}

pub(super) fn draw(
    shell: &mut Shell,
    ui: &mut Ui,
    scene: &mut Scene,
    text_system: &mut TextSystem,
    screen_w: f32,
    screen_h: f32,
    bar_rect: Rect,
    bar_top: bool,
    time: f32,
) {
    if !shell.companion.config.enabled {
        return;
    }
    let lang = settings_prefs::language(&shell.settings).to_string();
    if !shell.companion.opened_triggered {
        shell.companion.opened_triggered = true;
        let hour = current_hour_utc();
        shell.companion.fire_event(
            &shell.backend,
            TriggerEvent::AppOpened { hour },
            &lang,
            !shell.restricted,
            time,
        );
    }
    if let Some(start) = shell.companion.listen_started_at {
        if !shell.companion.reported_90m && start.elapsed().as_secs() >= 90 * 60 && shell.playing() {
            shell.companion.reported_90m = true;
            shell.companion.fire_event(
                &shell.backend,
                TriggerEvent::ListeningDuration { minutes: 90 },
                &lang,
                !shell.restricted,
                time,
            );
        }
    }

    let hide = shell.full_open || shell.onboarding.active() || shell.settings_ui.open;
    let vis = ui.flag(id("companion-vis"), !hide, if hide { 0.20 } else { 0.28 });
    if vis <= 0.005 {
        return;
    }

    let scale = shell.companion.config.pet_scale;
    shell.companion.last_scale = scene.scale();
    let pet_w = PET_BASE_W * scale;
    let pet_h = PET_BASE_H * scale;
    let min_x = 8.0;
    let max_x = (screen_w - pet_w - 8.0).max(min_x);
    let min_y = 24.0;
    let max_y = (screen_h - pet_h - 6.0).max(min_y);

    let desired_center_x = (bar_rect.x + bar_rect.w * shell.companion.config.perch_x_ratio).clamp(min_x + pet_w * 0.5, max_x + pet_w * 0.5);
    let target_x = (desired_center_x - pet_w * 0.5).clamp(min_x, max_x);

    // Seat directly on Player Bar top edge when horizontally over it; otherwise rest on window floor.
    let landing_y = |cx: f32, pose: PetPose| -> f32 {
        let on_bar = !bar_top && cx >= bar_rect.x - 16.0 && cx <= bar_rect.right() + 16.0;
        if on_bar {
            let overlap = if matches!(pose, PetPose::Sitting | PetPose::Sleepy) {
                pet_h * 0.28
            } else {
                pet_h * 0.05
            };
            (bar_rect.y - pet_h + overlap).clamp(min_y, max_y)
        } else {
            let floor_overlap = if matches!(pose, PetPose::Sitting | PetPose::Sleepy) {
                pet_h * 0.14
            } else {
                pet_h * 0.02
            };
            (screen_h - pet_h + floor_overlap - 6.0).clamp(min_y, max_y)
        }
    };
    let target_y = landing_y(target_x + pet_w * 0.5, shell.companion.config.pose);

    if !shell.companion.perch_initialized {
        shell.companion.perch_x = Spring::at(target_x);
        shell.companion.perch_y = Spring::at(target_y);
        shell.companion.perch_initialized = true;
    }

    let pet_id = id("companion-pet-hit");
    let dragging_now = ui.dragging(pet_id);
    if dragging_now {
        if !shell.companion.dragging {
            shell.companion.dragging = true;
            if let Some((px, py)) = ui.input.pointer {
                shell.companion.drag_grab_dx = px - shell.companion.perch_x.x;
                shell.companion.drag_grab_dy = py - shell.companion.perch_y.x;
                shell.companion.drag_last_x = px;
            }
        }
        if let Some((px, py)) = ui.input.pointer {
            let new_x = (px - shell.companion.drag_grab_dx).clamp(min_x, max_x);
            let new_y = (py - shell.companion.drag_grab_dy).clamp(min_y, max_y);
            let dt = ui.dt().max(1.0 / 240.0);
            shell.companion.drag_vx = (px - shell.companion.drag_last_x) / dt;
            shell.companion.drag_last_x = px;
            shell.companion.perch_x = Spring::at(new_x);
            shell.companion.perch_y = Spring::at(new_y);
            shell.companion.config.perch_x_ratio =
                ((new_x + pet_w * 0.5 - bar_rect.x) / bar_rect.w.max(1.0)).clamp(0.06, 0.94);
            ui.keep_moving();
        }
    } else if shell.companion.dragging {
        shell.companion.dragging = false;
        shell.companion.drag_vx = 0.0;
        shell.companion.save_config(&mut shell.settings, &shell.backend);
    } else {
        if (shell.companion.perch_x.x - target_x).abs() > 0.5 || !shell.companion.perch_x.settled(target_x) {
            if ui.animations {
                shell.companion.perch_x.step(target_x, 300.0, 0.85, ui.dt());
                ui.keep_moving();
            } else {
                shell.companion.perch_x = Spring::at(target_x);
            }
        }
        if (shell.companion.perch_y.x - target_y).abs() > 0.5 || !shell.companion.perch_y.settled(target_y) {
            if ui.animations {
                shell.companion.perch_y.step(target_y, 260.0, 0.82, ui.dt());
                ui.keep_moving();
            } else {
                shell.companion.perch_y = Spring::at(target_y);
            }
        }
    }

    let pet_x = shell.companion.perch_x.x.clamp(min_x, max_x);
    let pet_y = shell.companion.perch_y.x.clamp(min_y, max_y);
    let pet_rect = Rect::new(pet_x, pet_y, pet_w, pet_h);
    shell.companion.last_pet_rect = Some(pet_rect);

    // 3-tier look-at tracking & head-pat gesture
    if let Some((px, py)) = ui.input.pointer {
        let cx = pet_rect.x + pet_rect.w * 0.5;
        let cy = pet_rect.y + pet_rect.h * 0.28;
        shell.companion.look_x = ((px - cx) / 260.0).clamp(-1.0, 1.0);
        shell.companion.look_y = ((cy - py) / 220.0).clamp(-1.0, 1.0);

        let head_zone = Rect::new(pet_rect.x + pet_rect.w * 0.15, pet_rect.y, pet_rect.w * 0.70, pet_rect.h * 0.36);
        if head_zone.contains(px, py) && !shell.companion.dragging {
            let dx = px - shell.companion.pat_last_x;
            if dx.abs() > 3.5 {
                let dir = dx.signum();
                if time - shell.companion.pat_window_start > 1.2 {
                    shell.companion.pat_window_start = time;
                    shell.companion.pat_reversals = 0;
                    shell.companion.pat_last_dir = 0.0;
                }
                if shell.companion.pat_last_dir != 0.0 && dir != shell.companion.pat_last_dir {
                    shell.companion.pat_reversals = shell.companion.pat_reversals.saturating_add(1);
                }
                shell.companion.pat_last_x = px;
                shell.companion.pat_last_dir = dir;
                if shell.companion.pat_reversals >= 4 {
                    shell.companion.pat_reversals = 0;
                    shell.companion.head_pat_until = time + PAT_DURATION_SECS;
                    shell.companion.fire_event(&shell.backend, TriggerEvent::HeadPat, &lang, true, time);
                }
            }
        }
    }

    // Handle click / double-click / right-click on the pet
    if ui.clicked(pet_id) && shell.companion.drag_vx.abs() < 60.0 {
        if time - shell.companion.last_click_at <= DOUBLE_CLICK_SECS {
            shell.companion.chat_open = !shell.companion.chat_open;
            shell.companion.menu_open = false;
            shell.companion.pending_click_at = None;
            shell.companion.last_click_at = -10.0;
        } else {
            shell.companion.last_click_at = time;
            shell.companion.pending_click_at = Some(time + DOUBLE_CLICK_SECS);
        }
    }
    if let Some(fire_at) = shell.companion.pending_click_at {
        if time >= fire_at {
            shell.companion.pending_click_at = None;
            shell.companion.fire_event(&shell.backend, TriggerEvent::Poke, &lang, true, time);
        } else {
            ui.keep_moving();
        }
    }
    if ui.input.secondary && ui.hovered(pet_id) {
        if let Some((px, py)) = ui.input.pointer {
            shell.companion.menu_open = true;
            shell.companion.menu_pos = (px, py);
            ui.input.secondary = false;
        }
    }

    // Draw pet visual (3D VRM ImageId or minimalist built-in 2D mascot)
    scene.push_opacity(vis);
    let pet_img = shell.companion.pet3d.as_ref().map(|p| p.image_id());
    let pet_pose = shell.companion.config.pose;
    let pet_playing = shell.playing();
    let pet_pat = time < shell.companion.head_pat_until;
    let pet_look = (shell.companion.look_x, shell.companion.look_y);
    let mascot_el = if let Some(img_id) = pet_img {
        div()
            .id(pet_id)
            .size(pet_rect.w, pet_rect.h)
            .child(image(img_id).size(pet_rect.w, pet_rect.h))
    } else {
        div()
            .id(pet_id)
            .size(pet_rect.w, pet_rect.h)
            .child(
                paint(move |p: &mut Painter<'_>, r: Rect| {
                    draw_builtin_mascot(p, r, time, pet_playing, pet_pose, pet_pat, pet_look);
                })
                .size(pet_rect.w, pet_rect.h),
            )
    };
    ui.render(scene, text_system, mascot_el, pet_rect);

    // Speech bubble (auto-hides smoothly)
    if time > shell.companion.bubble_until {
        shell.companion.bubble_text = None;
    }
    let bubble_on = shell.companion.bubble_text.is_some() && !shell.companion.chat_open && !shell.companion.menu_open;
    let bubble_t = ui.flag(id("companion-bubble"), bubble_on, if bubble_on { 0.24 } else { 0.18 });
    if bubble_t > 0.005 {
        if let Some(msg) = shell.companion.bubble_text.clone() {
            let bw = 250.0f32.min((screen_w - 32.0).max(160.0));
            let bx = (pet_rect.x + pet_rect.w * 0.5 - bw * 0.5).clamp(16.0, (screen_w - bw - 16.0).max(16.0));
            let by = (pet_rect.y - 68.0).max(16.0);
            let close_id = id("companion-bubble-close");
            if ui.clicked(close_id) {
                shell.companion.bubble_text = None;
            }
            let bubble = row()
                .id(close_id)
                .w(bw)
                .px(14.0)
                .py(10.0)
                .radius(16.0)
                .glass(GLASS_BLUR, GLASS_SATURATION)
                .bg(glass_tint())
                .stroke(1.0, border_glass())
                .opacity(bubble_t)
                .child(text_raw(msg, font(12.5, text_color()).line_height(1.38).lines(3)).grow(1.0).min_w(0.0));
            ui.render(scene, text_system, bubble, Rect::new(bx, by + (1.0 - bubble_t) * 6.0, bw, 72.0));
        }
    }

    // Right-click quick menu
    draw_context_menu(shell, ui, scene, text_system, screen_w, screen_h, &lang);

    // Chat popover wired to custom LLM profile + MCP tools
    draw_chat_popover(shell, ui, scene, text_system, screen_w, screen_h, pet_rect, &lang);

    scene.pop_opacity();
    if ui.animations && !shell.restricted {
        ui.keep_moving();
    }
}

fn draw_builtin_mascot(
    p: &mut Painter<'_>,
    r: Rect,
    time: f32,
    playing: bool,
    pose: PetPose,
    head_pat: bool,
    look: (f32, f32),
) {
    let bob = if playing {
        (time * 4.8).sin().abs() * -4.5
    } else if pose == PetPose::Sleepy {
        (time * 1.2).sin() * 1.5
    } else {
        (time * 1.8).sin() * 2.0
    };
    let cx = r.x + r.w * 0.5;
    let body_w = r.w * 0.54;
    let body_h = r.h * 0.42;
    let head_size = r.w * 0.52;
    let head_x = cx - head_size * 0.5 + look.0 * 3.0;
    let head_y = r.bottom() - body_h - head_size * 0.88 + bob;
    let body_rect = Rect::new(cx - body_w * 0.5, r.bottom() - body_h + bob * 0.5, body_w, body_h - 6.0);
    let head_rect = Rect::new(head_x, head_y, head_size, head_size * 0.92);

    // Soft glass silhouette body
    p.scene.fill(body_rect, body_w * 0.46, surface().lerp(accent(), 0.22));
    p.scene.stroke(body_rect, body_w * 0.46, 1.0, border_glass());
    // Head
    p.scene.fill(head_rect, head_size * 0.44, surface().lerp(text_color(), 0.14));
    p.scene.stroke(head_rect, head_size * 0.44, 1.2, accent().with_alpha(0.65));
    // Minimal headphone cups
    let cup_w = 10.0;
    let cup_h = 20.0;
    let cup_y = head_rect.y + head_rect.h * 0.34;
    p.scene.fill(Rect::new(head_rect.x - 5.0, cup_y, cup_w, cup_h), 5.0, accent());
    p.scene.fill(Rect::new(head_rect.right() - 5.0, cup_y, cup_w, cup_h), 5.0, accent());
    // Eyes (blink every ~4s, squint gently on head pat or sleepy)
    let blink = (time % 4.2) > 4.04;
    let eye_h = if blink || head_pat || pose == PetPose::Sleepy { 2.2 } else { 6.5 };
    let eye_y = head_rect.y + head_rect.h * 0.46 + look.1 * 2.0;
    let ex_off = head_rect.w * 0.22;
    let eye_col = if head_pat { accent() } else { text_color() };
    p.scene.fill(Rect::new(head_rect.x + head_rect.w * 0.5 - ex_off - 3.0 + look.0 * 2.5, eye_y, 6.0, eye_h), 2.5, eye_col);
    p.scene.fill(Rect::new(head_rect.x + head_rect.w * 0.5 + ex_off - 3.0 + look.0 * 2.5, eye_y, 6.0, eye_h), 2.5, eye_col);
}

fn draw_context_menu(
    shell: &mut Shell,
    ui: &mut Ui,
    scene: &mut Scene,
    text_system: &mut TextSystem,
    screen_w: f32,
    screen_h: f32,
    _lang: &str,
) {
    let open = shell.companion.menu_open;
    let t = ui.flag(id("companion-menu"), open, if open { 0.18 } else { 0.14 });
    if t <= 0.005 {
        return;
    }
    let mw = 200.0;
    let (mx, my) = shell.companion.menu_pos;
    let x = mx.clamp(12.0, (screen_w - mw - 12.0).max(12.0));
    let y = (my - 210.0).clamp(12.0, (screen_h - 240.0).max(12.0));

    let item = |ui: &mut Ui, me: crate::ui::Id, glyph: &'static str, label: &'static str, active: bool| -> (El<'static>, bool) {
        let h = hover(ui, me);
        let clicked = ui.clicked(me);
        let bg = if active { pill_active() } else { surface_hover().with_alpha(0.75 * h) };
        let el = row()
            .id(me)
            .w_full()
            .h(34.0)
            .px(10.0)
            .gap(10.0)
            .radius(9.0)
            .align_center()
            .bg(bg)
            .child(icon(glyph, 14.0, if active { accent() } else { text_secondary() }))
            .child(text(label, bold(12.5, text_color())));
        (el, clicked)
    };

    let (el_chat, c_chat) = item(ui, id("cm-chat"), "lyrics", "Open chat", shell.companion.chat_open);
    let (el_sit, c_sit) = item(ui, id("cm-sit"), "home", "Sitting pose", shell.companion.config.pose == PetPose::Sitting);
    let (el_stand, c_stand) = item(ui, id("cm-stand"), "artist", "Standing pose", shell.companion.config.pose == PetPose::Standing);
    let (el_dance, c_dance) = item(ui, id("cm-dance"), "graphicEq", "Dance to music", shell.companion.config.pose == PetPose::Dancing);
    let (el_sleep, c_sleep) = item(ui, id("cm-sleep"), "clock", "Sleepy pose", shell.companion.config.pose == PetPose::Sleepy);
    let (el_vrm, c_vrm) = item(ui, id("cm-vrm"), "grid", "Choose VRM model", false);
    let (el_mute, c_mute) = item(ui, id("cm-mute"), "volume", "Mute proactive speech", shell.companion.config.muted);
    let (el_set, c_set) = item(ui, id("cm-settings"), "settings", "Companion settings", false);
    let (el_hide, c_hide) = item(ui, id("cm-hide"), "close", "Hide companion", false);

    if ui.input.escape || (ui.input.pressed && !ui.hovered(id("companion-menu-card"))) {
        shell.companion.menu_open = false;
    }
    if c_chat {
        shell.companion.chat_open = !shell.companion.chat_open;
        shell.companion.menu_open = false;
    }
    if c_sit {
        shell.companion.config.pose = PetPose::Sitting;
        shell.companion.save_config(&mut shell.settings, &shell.backend);
        shell.companion.menu_open = false;
    }
    if c_stand {
        shell.companion.config.pose = PetPose::Standing;
        shell.companion.save_config(&mut shell.settings, &shell.backend);
        shell.companion.menu_open = false;
    }
    if c_dance {
        shell.companion.config.pose = PetPose::Dancing;
        shell.companion.save_config(&mut shell.settings, &shell.backend);
        shell.companion.menu_open = false;
    }
    if c_sleep {
        shell.companion.config.pose = PetPose::Sleepy;
        shell.companion.save_config(&mut shell.settings, &shell.backend);
        shell.companion.menu_open = false;
    }
    if c_vrm {
        shell.backend.companion_pick_vrm();
        shell.companion.menu_open = false;
    }
    if c_mute {
        shell.companion.config.muted = !shell.companion.config.muted;
        shell.companion.save_config(&mut shell.settings, &shell.backend);
        shell.companion.menu_open = false;
    }
    if c_set {
        shell.settings_ui.open_at(settings_prefs::Category::Companion, &shell.backend);
        shell.companion.menu_open = false;
    }
    if c_hide {
        shell.companion.config.enabled = false;
        shell.companion.save_config(&mut shell.settings, &shell.backend);
        shell.companion.menu_open = false;
    }

    let menu = col()
        .id(id("companion-menu-card"))
        .w(mw)
        .pad(6.0, 6.0, 6.0, 6.0)
        .gap(2.0)
        .radius(14.0)
        .glass(GLASS_BLUR, GLASS_SATURATION)
        .bg(glass_tint())
        .stroke(1.0, border_glass())
        .opacity(t)
        .child(el_chat)
        .child(div().w_full().h(1.0).bg(border_subtle()).margin(2.0, 0.0, 2.0, 0.0))
        .child(el_sit)
        .child(el_stand)
        .child(el_dance)
        .child(el_sleep)
        .child(div().w_full().h(1.0).bg(border_subtle()).margin(2.0, 0.0, 2.0, 0.0))
        .child(el_vrm)
        .child(el_mute)
        .child(el_set)
        .child(el_hide);
    ui.render(scene, text_system, menu, Rect::new(x, y, mw, 344.0));
}

fn draw_chat_popover(
    shell: &mut Shell,
    ui: &mut Ui,
    scene: &mut Scene,
    text_system: &mut TextSystem,
    screen_w: f32,
    screen_h: f32,
    pet_rect: Rect,
    lang: &str,
) {
    let open = shell.companion.chat_open;
    let t = ui.flag(id("companion-chat"), open, if open { 0.28 } else { 0.20 });
    if t <= 0.005 {
        return;
    }
    let cw = 340.0f32.min((screen_w - 32.0).max(260.0));
    let ch = 410.0f32.min((screen_h - 140.0).max(280.0));
    let cx = (pet_rect.x + pet_rect.w * 0.5 - cw * 0.72).clamp(16.0, (screen_w - cw - 16.0).max(16.0));
    let cy = (pet_rect.y - ch + 20.0).clamp(24.0, (screen_h - ch - 96.0).max(24.0));

    let close_id = id("companion-chat-close");
    if ui.clicked(close_id) {
        shell.companion.chat_open = false;
    }

    let profile_label = shell
        .companion
        .config
        .active_chat_profile()
        .map(|p| p.model.clone())
        .unwrap_or_else(|| "Offline".to_string());

    let header = row()
        .w_full()
        .h(52.0)
        .px(14.0)
        .gap(10.0)
        .align_center()
        .no_shrink()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text("Companion", bold(14.0, text_color())))
                .child(text_raw(profile_label, font(11.0, text_tertiary()).lines(1))),
        )
        .child(
            row()
                .id(id("companion-chat-settings"))
                .size(28.0, 28.0)
                .radius(8.0)
                .center()
                .bg(surface_hover().with_alpha(hover(ui, id("companion-chat-settings"))))
                .child(icon("settings", 14.0, text_secondary())),
        )
        .child(
            row()
                .id(close_id)
                .size(28.0, 28.0)
                .radius(8.0)
                .center()
                .bg(surface_hover().with_alpha(hover(ui, close_id)))
                .child(icon("close", 14.0, text_secondary())),
        );
    if ui.clicked(id("companion-chat-settings")) {
        shell.settings_ui.open_at(settings_prefs::Category::Companion, &shell.backend);
        shell.companion.chat_open = false;
    }

    let mut msg_list = col()
        .w_full()
        .pad(10.0, 12.0, 10.0, 12.0)
        .gap(8.0);
    if shell.companion.chat_messages.is_empty() {
        msg_list = msg_list.child(
            text(
                "Ask to control playback, check the queue, or chat about what is playing.",
                font(12.5, text_tertiary()).line_height(1.45).align(Align::Center),
            )
            .margin(48.0, 12.0, 12.0, 12.0),
        );
    } else {
        for (idx, msg) in shell.companion.chat_messages.iter().enumerate() {
            let is_user = msg.role == ChatRole::User;
            let mut bubble = col()
                .px(12.0)
                .py(8.0)
                .radius(13.0)
                .gap(4.0)
                .max_w(cw - 76.0)
                .bg(if is_user { accent() } else { surface_hover() })
                .child(text_raw(
                    msg.content.clone(),
                    font(12.5, if is_user { accent_ink() } else { text_color() }).line_height(1.38),
                ));
            if !msg.tool_chips.is_empty() {
                let mut chips = row().gap(4.0);
                for chip in &msg.tool_chips {
                    chips = chips.child(
                        row()
                            .px(7.0)
                            .py(2.0)
                            .radius(999.0)
                            .bg(pill_active())
                            .child(text_raw(chip.clone(), font(10.5, text_secondary()).lines(1))),
                    );
                }
                bubble = bubble.child(chips);
            }
            let wrap = row()
                .id(id_at("companion-msg", idx))
                .w_full()
                .child(if is_user { div().grow(1.0) } else { div() })
                .child(bubble)
                .child(if is_user { div() } else { div().grow(1.0) });
            msg_list = msg_list.child(wrap);
        }
    }
    if shell.companion.chat_busy {
        msg_list = msg_list.child(text("Thinking...", font(11.5, text_tertiary())));
    }

    let body = col()
        .grow(1.0)
        .h(0.0)
        .min_h(0.0)
        .w_full()
        .scroll_y(id("companion-chat-scroll"))
        .child(msg_list);

    // Explicit confirmation strip for destructive tool calls (never executed silently)
    let confirm_strip = if let Some(pending) = shell.companion.pending_destructive.clone() {
        let ok_id = id("companion-confirm-ok");
        let cancel_id = id("companion-confirm-cancel");
        if ui.clicked(ok_id) {
            shell.companion.pending_destructive = None;
            let result = execute_tool_call(shell, &pending.name, &pending.arguments);
            let label = format!("{} -> {}", pending.name, if result.is_ok() { "done" } else { "failed" });
            shell.companion.chat_messages.push(ChatMessage::assistant_with_chips(
                result.unwrap_or_else(|e| e),
                vec![label],
            ));
        } else if ui.clicked(cancel_id) {
            shell.companion.pending_destructive = None;
            shell.companion.chat_messages.push(ChatMessage::assistant("Action cancelled."));
        }
        Some(
            row()
                .w_full()
                .px(12.0)
                .py(8.0)
                .gap(8.0)
                .align_center()
                .no_shrink()
                .bg(pill_active())
                .child(
                    text_raw(format!("Confirm {}", pending.name), font(11.5, text_color()).lines(1))
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    row()
                        .id(cancel_id)
                        .h(28.0)
                        .px(10.0)
                        .radius(8.0)
                        .center()
                        .bg(surface_hover())
                        .child(text("Cancel", bold(11.5, text_secondary()))),
                )
                .child(
                    row()
                        .id(ok_id)
                        .h(28.0)
                        .px(10.0)
                        .radius(8.0)
                        .center()
                        .bg(accent())
                        .child(text("Confirm", bold(11.5, accent_ink()))),
                ),
        )
    } else {
        None
    };

    let input_id = id("companion-chat-input");
    let send_id = id("companion-chat-send");
    let (field_el, _edited, submitted) = text_field(
        ui,
        input_id,
        &mut shell.companion.chat_input,
        TextFieldOpts {
            placeholder: "Message companion",
            max_len: 400,
            height: 36.0,
            radius: 18.0,
            font_size: 12.5,
            ..Default::default()
        },
    );
    let send_clicked = ui.clicked(send_id);
    if (submitted || send_clicked) && !shell.companion.chat_busy {
        let msg = shell.companion.chat_input.trim().to_string();
        if !msg.is_empty() {
            shell.companion.chat_input.clear();
            shell.companion.chat_messages.push(ChatMessage::user(msg));
            if let Some(profile) = shell.companion.config.active_chat_profile().cloned() {
                shell.companion.chat_busy = true;
                let now_playing = shell
                    .current
                    .as_ref()
                    .map(|s| format!("{} - {} ({})", s.title, s.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "), if shell.playing() { "playing" } else { "paused" }))
                    .unwrap_or_else(|| "Nothing playing".to_string());
                shell.backend.companion_chat(
                    profile,
                    shell.companion.config.clone(),
                    lang.to_string(),
                    shell.companion.chat_messages.clone(),
                    now_playing,
                );
            } else {
                shell.companion.chat_messages.push(ChatMessage::assistant(
                    "Add a model profile in Settings -> Companion to enable AI chat.",
                ));
            }
        }
    }

    let footer = row()
        .w_full()
        .h(54.0)
        .px(10.0)
        .gap(8.0)
        .align_center()
        .no_shrink()
        .child(field_el.grow(1.0).min_w(0.0))
        .child(
            row()
                .id(send_id)
                .size(34.0, 34.0)
                .radius(17.0)
                .center()
                .no_shrink()
                .bg(accent())
                .scale(bounce(ui, send_id, 1.04, 0.94))
                .child(icon("arrowRight", 15.0, accent_ink())),
        );

    let mut card = col()
        .size(cw, ch)
        .radius(18.0)
        .glass(GLASS_BLUR, GLASS_SATURATION)
        .bg(glass_tint())
        .stroke(1.0, border_glass())
        .opacity(t)
        .clip()
        .child(header)
        .child(div().w_full().h(1.0).bg(border_subtle()).no_shrink())
        .child(body);
    if let Some(strip) = confirm_strip {
        card = card.child(div().w_full().h(1.0).bg(border_subtle()).no_shrink()).child(strip);
    }
    card = card.child(div().w_full().h(1.0).bg(border_subtle()).no_shrink()).child(footer);
    ui.render(scene, text_system, card, Rect::new(cx, cy + (1.0 - t) * 10.0, cw, ch));
}

pub(super) fn handle_chat_reply(shell: &mut Shell, res: Result<ChatReply, String>, time: f32) {
    shell.companion.chat_busy = false;
    match res {
        Ok(reply) => {
            let mut chips = Vec::new();
            let mut deferred = None;
            for tc in reply.tool_calls {
                if is_destructive_tool(&tc.name) {
                    deferred = Some(tc);
                    break;
                }
                match execute_tool_call(shell, &tc.name, &tc.arguments) {
                    Ok(summary) => chips.push(summary),
                    Err(err) => chips.push(format!("{}: {err}", tc.name)),
                }
            }
            if let Some(pending) = deferred {
                shell.companion.pending_destructive = Some(pending);
            }
            let text = reply
                .text
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| {
                    if chips.is_empty() {
                        "Done.".to_string()
                    } else {
                        chips.join(" | ")
                    }
                });
            shell.companion.show_bubble(text.clone(), time);
            shell.companion.chat_messages.push(ChatMessage::assistant_with_chips(text, chips));
        }
        Err(err) => {
            shell.companion.chat_messages.push(ChatMessage::assistant(format!("Request failed: {err}")));
        }
    }
}

fn execute_tool_call(shell: &mut Shell, name: &str, args: &Value) -> Result<String, String> {
    match name {
        "now_playing" => {
            let snap = shell.mcp_state_snapshot();
            Ok(if snap.track.title.is_empty() {
                "Nothing playing".to_string()
            } else {
                format!("{} ({})", snap.track.title, snap.status)
            })
        }
        "playback" => {
            let action = args.get("action").and_then(Value::as_str).unwrap_or("toggle");
            match action {
                "play" => {
                    if shell.current.is_none() && !shell.queue.is_empty() {
                        shell.play_index(shell.index.min(shell.queue.len() - 1));
                    } else {
                        shell.resume_or_retry();
                    }
                }
                "pause" => shell.pause_playback(),
                "toggle" => shell.toggle_play(),
                "next" => shell.next(),
                "previous" => shell.previous(),
                _ => return Err("invalid playback action".to_string()),
            }
            Ok(format!("playback: {action}"))
        }
        "set_volume" => {
            let vol = args.get("volume").and_then(Value::as_f64).unwrap_or(50.0).clamp(0.0, 100.0);
            shell.player.set_volume((vol / 100.0) as f32);
            shell.save_volume();
            Ok(format!("volume: {}%", vol.round() as i32))
        }
        "set_shuffle" => {
            let on = args.get("enabled").and_then(Value::as_bool).unwrap_or(!shell.shuffle);
            shell.set_shuffle(on);
            Ok(format!("shuffle: {}", if on { "on" } else { "off" }))
        }
        "set_repeat" => {
            let mode = args.get("mode").and_then(Value::as_u64).unwrap_or(0) as u8;
            shell.repeat = super::RepeatMode::from_mcp_wire(mode);
            shell.push_player_mirror(true);
            Ok(format!("repeat: {mode}"))
        }
        "seek" => {
            let secs = args.get("seconds").and_then(Value::as_f64).unwrap_or(0.0).max(0.0);
            shell.seek(secs);
            Ok(format!("seek: {}s", secs.round() as i64))
        }
        "queue_clear" => {
            if shell.current.is_some() && shell.index + 1 < shell.queue.len() {
                let keep = shell.queue[..=shell.index].iter().map(|s| s.id.clone()).collect::<std::collections::HashSet<_>>();
                shell.queue.truncate(shell.index + 1);
                if let Some(u) = shell.unshuffled.as_mut() {
                    u.retain(|s| keep.contains(&s.id));
                }
                shell.player.unqueue();
            }
            Ok("Upcoming queue cleared.".to_string())
        }
        "queue_remove" => {
            let idx = args.get("index").and_then(Value::as_u64).unwrap_or(usize::MAX as u64) as usize;
            if idx >= shell.queue.len() {
                return Err("queue index out of range".to_string());
            }
            if shell.current.is_some() && idx == shell.index {
                return Err("cannot remove the playing track".to_string());
            }
            shell.remove_from_queue(idx);
            Ok(format!("Removed track #{idx}."))
        }
        "like" => {
            shell.toggle_like();
            Ok("toggled like".to_string())
        }
        "start_radio" => {
            if shell.current.is_none() {
                return Err("start playback first".to_string());
            }
            shell.start_radio();
            Ok("radio started".to_string())
        }
        "queue_list" => {
            let titles: Vec<String> = shell
                .queue
                .iter()
                .skip(shell.index)
                .take(5)
                .map(|s| s.title.clone())
                .collect();
            Ok(json!({ "upcoming": titles }).to_string())
        }
        other => Err(format!("tool '{other}' is available via MCP host")),
    }
}
