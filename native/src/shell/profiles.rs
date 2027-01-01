// profiles, the who's listening screen when the app opens with more than one person or a passcode, the passcode pad, and the 2.5D spatial profile card in settings

use super::settings::{action_pill, card_group, page_title, row_divider, section_title};
use super::settings_prefs::{
    animations_enabled, ensure_profile_card_meta, profile_avatar_path, profile_card_number, profile_joined_label, profile_name, set_pref,
};
use super::Shell;
use crate::backend::{ProfileEdit, ProfileNews};
use crate::gfx::{Color, Fill, Gpu, ImageId, Rect, Renderer, Scene, TextSystem};
use crate::theme::{accent, bold, border_glass, border_subtle, font, panel, surface, text_color, text_secondary, text_tertiary};
use crate::ui::{col, div, icon, id, id_at, image, paint, row, sub, text, text_raw, Curve, El, Id, Painter, Spring, TextOp, Ui};
use crate::widgets::{bounce, hover, text_field, TextFieldOpts};
use natki_core::profiles::{Check, Profile, Registry, PASSCODE_LENGTH};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

// what a right passcode leads to, into the app as this profile or a restart into another one
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Then {
    Enter,
    Switch,
}

// the passcode being typed while setting one up, first the new code and then the same again
#[derive(Clone, Debug, PartialEq, Eq)]
enum Setup {
    First,
    Again(String),
}

// the rail's circle, and its picture at twice that. the card's picture shrunk straight down to it skipped most of its pixels
pub(crate) const RAIL_AVATAR: f32 = 28.0;
const SMALL_AVATAR: u32 = 2 * RAIL_AVATAR as u32;

pub(crate) struct AvatarTextures {
    pub sharp: ImageId,
    pub blurred: ImageId,
    pub tint: Color,
}

#[derive(Default)]
pub(crate) struct ProfilesUi {
    pub registry: Registry,
    // the who's listening screen covers the app until someone's picked
    pub gate: bool,
    // the profile whose passcode is being typed, and what happens once it's right
    asking: Option<(String, Then)>,
    pin: String,
    note: Option<String>,
    checking: bool,
    shake_at: f32,
    // the settings page's state, a new profile's name, the open one's new name, a passcode being set up, and a delete waiting for its second press
    new_name: String,
    rename: Option<String>,
    setup: Option<Setup>,
    setup_pin: String,
    delete_armed: Option<String>,
    // synced or picked avatar textures (sharp for the card, small for the rail + blurred 64x64 cover backdrop + sampled accent tint)
    avatar_path: Option<String>,
    pub(crate) avatar_tex: Option<ImageId>,
    pub(crate) avatar_small_tex: Option<ImageId>,
    pub(crate) avatar_blur_tex: Option<ImageId>,
    pub(crate) avatar_tint: Option<Color>,
    avatar_rx: Option<mpsc::Receiver<Option<PathBuf>>>,
    picked_avatar: Option<String>,
    // inline edit draft opened from the card edit button
    editing_name: Option<String>,
}

impl ProfilesUi {
    // reads the list at start, and more than one person or a passcode on the open profile puts the gate up
    pub fn load(&mut self) {
        self.registry = natki_core::profiles::load();
        let active_locked = self.active().is_some_and(Profile::locked);
        self.gate = self.registry.profiles.len() > 1 || active_locked;
    }

    pub fn active(&self) -> Option<&Profile> {
        self.registry.profiles.iter().find(|p| p.id == self.registry.active)
    }

    fn clear_avatar(&mut self, renderer: &mut Renderer) {
        for old in [self.avatar_tex.take(), self.avatar_small_tex.take(), self.avatar_blur_tex.take()].into_iter().flatten() {
            renderer.remove_image(old);
        }
        self.avatar_tint = None;
    }

    fn show_avatar(&mut self, gpu: &Gpu, renderer: &mut Renderer, path: &Path) {
        let Some(photo) = read_avatar(path) else { return };
        let tex = avatar_textures(gpu, renderer, &photo);
        self.avatar_tex = Some(tex.sharp);
        self.avatar_small_tex = Some(upload_avatar(gpu, renderer, &photo, SMALL_AVATAR));
        self.avatar_blur_tex = Some(tex.blurred);
        self.avatar_tint = Some(tex.tint);
    }

    pub(crate) fn sync_resources(
        &mut self,
        gpu: &Gpu,
        renderer: &mut Renderer,
        settings: &natki_core::library::AppSettings,
    ) {
        if let Some(rx) = &self.avatar_rx {
            if let Ok(picked) = rx.try_recv() {
                self.avatar_rx = None;
                if let Some(path) = picked {
                    let path_str = path.to_string_lossy().to_string();
                    self.clear_avatar(renderer);
                    self.show_avatar(gpu, renderer, &path);
                    self.avatar_path = Some(path_str.clone());
                    self.picked_avatar = Some(path_str);
                }
            }
        }

        let desired_path = profile_avatar_path(settings);
        if desired_path != self.avatar_path && self.picked_avatar.is_none() {
            self.clear_avatar(renderer);
            if let Some(path) = desired_path.as_deref() {
                self.show_avatar(gpu, renderer, Path::new(path));
            }
            self.avatar_path = desired_path;
        }
    }
}

fn premultiply_rgba(mut rgba: Vec<u8>) -> Vec<u8> {
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a < 255 {
            px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
            px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
            px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
        }
    }
    rgba
}

// builds a creamy 64x64 gaussian-blurred cover backdrop and extracts a lively tint color from the avatar
fn rasterize_avatar_blur(cropped: &image::RgbaImage) -> (Vec<u8>, Color) {
    let small = image::imageops::resize(cropped, 64, 64, image::imageops::FilterType::Triangle);
    let blurred = image::imageops::blur(&small, 5.5);

    let (mut r_sum, mut g_sum, mut b_sum, mut w_sum) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for px in small.pixels() {
        if px[3] < 40 {
            continue;
        }
        let (r, g, b) = (px[0] as f32 / 255.0, px[1] as f32 / 255.0, px[2] as f32 / 255.0);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let sat = max - min;
        // weight saturated midtones higher so the rim glow matches the avatar's visual mood
        let weight = 0.15 + sat * 1.6 + (1.0 - (max - 0.55).abs()).max(0.0) * 0.25;
        r_sum += r * weight;
        g_sum += g * weight;
        b_sum += b * weight;
        w_sum += weight;
    }
    let tint = if w_sum > 0.001 {
        let (r, g, b) = (r_sum / w_sum, g_sum / w_sum, b_sum / w_sum);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        if max - min < 0.06 {
            accent()
        } else {
            // lift slightly so the glow stays vivid on dark panels
            let boost = (0.82 / max.max(0.25)).clamp(1.0, 1.55);
            Color::rgba((r * boost).clamp(0.0, 1.0), (g * boost).clamp(0.0, 1.0), (b * boost).clamp(0.0, 1.0), 1.0)
        }
    } else {
        accent()
    };

    (premultiply_rgba(blurred.into_raw()), tint)
}

pub(crate) fn load_avatar_textures(gpu: &Gpu, renderer: &mut Renderer, path: &Path) -> Option<AvatarTextures> {
    Some(avatar_textures(gpu, renderer, &read_avatar(path)?))
}

// the middle square of the photo
fn read_avatar(path: &Path) -> Option<image::RgbaImage> {
    let img = image::open(path).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let side = w.min(h);
    Some(image::imageops::crop_imm(&img, (w - side) / 2, (h - side) / 2, side, side).to_image())
}

fn upload_avatar(gpu: &Gpu, renderer: &mut Renderer, photo: &image::RgbaImage, side: u32) -> ImageId {
    let pixels = premultiply_rgba(image::imageops::resize(photo, side, side, image::imageops::FilterType::CatmullRom).into_raw());
    renderer.upload_image_premul(gpu, side, side, &pixels)
}

fn avatar_textures(gpu: &Gpu, renderer: &mut Renderer, photo: &image::RgbaImage) -> AvatarTextures {
    let (blur_rgba, tint) = rasterize_avatar_blur(photo);
    AvatarTextures {
        sharp: upload_avatar(gpu, renderer, photo, 256),
        blurred: renderer.upload_image_premul(gpu, 64, 64, &blur_rgba),
        tint,
    }
}

#[derive(Clone, Copy, Default)]
struct CardParallax {
    tx: Spring,
    ty: Spring,
    lift: Spring,
}

// normalizes pointer position into [-1, 1] relative to the card center, returning (nx, ny, target_lift)
fn normalize_pointer(rect: Rect, pointer: Option<(f32, f32)>) -> (f32, f32, f32) {
    let Some((px, py)) = pointer else { return (0.0, 0.0, 0.0) };
    if !rect.contains(px, py) {
        return (0.0, 0.0, 0.0);
    }
    let nx = (((px - rect.x) / rect.w.max(1.0)) * 2.0 - 1.0).clamp(-1.0, 1.0);
    let ny = (((py - rect.y) / rect.h.max(1.0)) * 2.0 - 1.0).clamp(-1.0, 1.0);
    (nx, ny, 1.0)
}

#[derive(Default)]
pub(crate) struct CardEdits {
    pub save_name: Option<String>,
    pub cancel_name: bool,
}

pub(crate) struct IdCardProps<'a> {
    pub card_id: Id,
    pub name: String,
    pub card_number: String,
    pub joined_label: String,
    pub avatar: Option<ImageId>,
    pub avatar_blur: Option<ImageId>,
    pub avatar_tint: Option<Color>,
    pub avatar_click_id: Option<Id>,
    pub stats: Option<(usize, usize, usize)>,
    pub locked: bool,
    pub silver: bool,
    pub show_edit_hint: bool,
    pub edit_name: Option<&'a mut String>,
    pub width: f32,
    pub anim: bool,
}

fn mini_icon_btn<'a>(ui: &mut Ui, btn_id: Id, ic: &'static str, bg: Color, fg: Color) -> El<'a> {
    let h = hover(ui, btn_id);
    row()
        .id(btn_id)
        .size(22.0, 22.0)
        .radius(11.0)
        .center()
        .no_shrink()
        .bg(Color::rgba(bg.r, bg.g, bg.b, (bg.a + 0.14 * h).min(1.0)))
        .child(icon(ic, 11.0, fg))
}

fn stat_chip<'a>(icon_name: &'static str, value: usize, label: &'static str, tint: Color, silver: bool) -> El<'a> {
    let bg = if silver {
        Color::BLACK.with_alpha(0.10)
    } else {
        surface().with_alpha(0.56)
    };
    let fg = if silver { Color::hex(0x18181c) } else { text_color() };
    let muted = if silver { Color::hex(0x3a3a42) } else { text_secondary() };
    let border = if silver { Color::BLACK.with_alpha(0.14) } else { border_glass() };
    row()
        .h(26.0)
        .px(9.0)
        .gap(5.0)
        .radius(999.0)
        .align_center()
        .bg(bg)
        .stroke(1.0, border)
        .child(icon(icon_name, 11.5, tint))
        .child(text_raw(value.to_string(), bold(11.5, fg).tabular()))
        .child(text(label, font(11.0, muted).lines(1)))
}

// 2.5D spatial parallax profile card (Aceternity 3D Card spirit) with blurred avatar cover backdrop & specular sheen
pub(crate) fn id_card<'a>(ui: &mut Ui, mut props: IdCardProps<'_>) -> (El<'a>, CardEdits) {
    let silver = props.silver;
    let width = if props.width > 0.0 { props.width } else { 440.0 };
    let height = (width * 0.56).round().max(232.0);
    let radius = 22.0;
    let outer_pad = 12.0;

    let (target_tx, target_ty, target_lift) = match ui.rect(props.card_id) {
        Some(rect) => normalize_pointer(rect, ui.input.pointer),
        None => (0.0, 0.0, 0.0),
    };
    let dt = ui.dt();
    let (tx, ty, lift, still_moving) = {
        let state = ui.memory::<CardParallax>(props.card_id);
        if props.anim {
            state.tx.step(target_tx, 220.0, 0.78, dt);
            state.ty.step(target_ty, 220.0, 0.78, dt);
            state.lift.step(target_lift, 200.0, 0.80, dt);
            let moving = !state.tx.settled(target_tx) || !state.ty.settled(target_ty) || !state.lift.settled(target_lift);
            (state.tx.x, state.ty.x, state.lift.x.clamp(0.0, 1.0), moving)
        } else {
            *state = CardParallax::default();
            (0.0, 0.0, 0.0, false)
        }
    };
    if still_moving {
        ui.keep_moving();
    }

    let glow = props.avatar_tint.unwrap_or_else(accent);
    let blur_tex = props.avatar_blur;
    let primary = if silver { Color::hex(0x111114) } else { text_color() };
    let muted = if silver { Color::hex(0x3a3a40) } else { text_secondary() };
    let subtle = if silver { Color::hex(0x4b4b52) } else { text_tertiary() };
    let avatar_bg = if silver { Color::hex(0x525258) } else { surface().lerp(glow, 0.24) };

    // dynamic floating drop shadow + soft accent aura shifting opposite to the pointer (z = -24)
    let shadow_paint = paint(move |p: &mut Painter<'_>, r: Rect| {
        let sx = r.x - tx * 12.0;
        let sy = r.y + 10.0 - ty * 8.0;
        let shadow_r = Rect::new(sx, sy, r.w, r.h);
        p.scene.soft(shadow_r, radius, 22.0 + 14.0 * lift, Color::BLACK.with_alpha(0.46 + 0.14 * lift));
        if lift > 0.01 {
            p.scene.soft(
                Rect::new(r.x - tx * 6.0, r.y + 4.0 - ty * 5.0, r.w, r.h),
                radius,
                26.0,
                glow.with_alpha((if silver { 0.14 } else { 0.22 }) * lift),
            );
        }
    })
    .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0));

    // card body backdrop: blurred avatar cover (parallaxed opposite), dark readability veil, and specular sheen
    let base_panel = panel();
    let base_surface = surface();
    let backdrop = paint(move |p: &mut Painter<'_>, r: Rect| {
        p.scene.push_clip(r, radius);
        if silver {
            p.scene.fill(
                r,
                radius,
                Fill::Linear {
                    from: (r.x, r.y),
                    to: (r.right(), r.bottom()),
                    start: Color::hex(0xd0d2d7),
                    end: Color::hex(0xa4a6ae),
                },
            );
        } else {
            p.scene.fill(
                r,
                radius,
                Fill::Linear {
                    from: (r.x, r.y),
                    to: (r.right(), r.bottom()),
                    start: base_panel.lerp(glow, 0.18),
                    end: base_surface,
                },
            );
        }

        if let Some(btex) = blur_tex {
            // draw blurred avatar zoomed 1.18x and counter-shifted for deep background parallax
            let zoom = 1.18;
            let side = r.w.max(r.h) * zoom;
            let bx = r.x + (r.w - side) * 0.5 - tx * 8.0;
            let by = r.y + (r.h - side) * 0.5 - ty * 6.0;
            p.scene.image(btex, Rect::new(bx, by, side, side), 0.0, if silver { 0.50 } else { 0.88 });
        }

        // readability veil so text remains crisp over bright or busy avatars
        p.scene.fill(r, 0.0, base_panel.with_alpha(if silver { 0.28 } else { 0.48 }));
        p.scene.fill(
            r,
            0.0,
            Fill::Linear {
                from: (r.x, r.y),
                to: (r.x, r.bottom()),
                start: Color::BLACK.with_alpha(0.06),
                end: Color::BLACK.with_alpha(if silver { 0.24 } else { 0.56 }),
            },
        );

        // pointer-following specular sheen (holographic Apple Card / Aceternity glare feel)
        if lift > 0.005 {
            let cx = r.x + (0.5 + tx * 0.42) * r.w;
            let cy = r.y + (0.5 + ty * 0.42) * r.h;
            let spot_w = r.w * 0.62;
            let spot_h = r.h * 0.78;
            let spot = Rect::new(cx - spot_w * 0.5, cy - spot_h * 0.5, spot_w, spot_h);
            p.scene.soft(spot, spot_h * 0.5, 42.0, Color::WHITE.with_alpha(0.14 * lift));
            p.scene.soft(spot, spot_h * 0.5, 58.0, glow.with_alpha(0.14 * lift));
        }

        // subtle top highlight edge
        p.scene.fill(
            Rect::new(r.x, r.y, r.w, 1.5),
            0.0,
            Color::WHITE.with_alpha((if silver { 0.45 } else { 0.16 }) + 0.14 * lift),
        );
        p.scene.pop_clip();
    })
    .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0));

    let border_col = if silver {
        Color::WHITE.with_alpha(0.36 + 0.22 * lift)
    } else {
        border_glass().lerp(glow, 0.36 * lift)
    };

    // top metadata row (z = +30)
    let badge_bg = if silver { Color::BLACK.with_alpha(0.10) } else { Color::BLACK.with_alpha(0.28) };
    let status_pill = row()
        .h(24.0)
        .px(10.0)
        .gap(5.0)
        .radius(999.0)
        .align_center()
        .bg(badge_bg)
        .stroke(1.0, border_col.with_alpha(border_col.a * 0.85))
        .child(icon(if props.locked { "lock" } else { "profile" }, 11.0, if props.locked { glow } else { muted }))
        .child(text(if props.locked { "Passcode on" } else { "Spatial ID" }, bold(10.5, primary.with_alpha(0.9)).lines(1)));

    let top_row = row()
        .w_full()
        .align_center()
        .justify_between()
        .offset(tx * 5.0, ty * 3.5)
        .child(
            row()
                .gap(7.0)
                .align_center()
                .child(crate::widgets::logo(32.0, 1.0))
                .child(text_raw("NATKI LISTENER", bold(10.5, muted).tracking(0.10).lines(1))),
        )
        .child(status_pill);

    // hero avatar (z = +90 — floats highest above the card surface)
    let avatar_sz = (width * 0.215).round().clamp(84.0, 102.0);
    let avatar_rad = avatar_sz * 0.5;
    let avatar_el = {
        let (click_hover, click_scale) = if let Some(cid) = props.avatar_click_id {
            (hover(ui, cid), bounce(ui, cid, 1.04, 0.95))
        } else {
            (0.0, 1.0)
        };
        let mut inner = if let Some(tex) = props.avatar {
            div().size(avatar_sz, avatar_sz).radius(avatar_rad).clip().no_shrink().child(image(tex).w_full().h_full().radius(avatar_rad))
        } else {
            row()
                .size(avatar_sz, avatar_sz)
                .radius(avatar_rad)
                .center()
                .no_shrink()
                .bg(avatar_bg)
                .child(icon(if props.avatar_click_id.is_some() { "plus" } else { "profile" }, 32.0, Color::WHITE.with_alpha(0.92)))
        };
        if let Some(cid) = props.avatar_click_id {
            inner = inner.id(cid).scale(click_scale);
        }
        inner
            .stroke(2.0, Color::WHITE.with_alpha(0.24 + 0.34 * lift.max(click_hover)))
            .shadow(10.0 + 6.0 * lift, 22.0, Color::BLACK.with_alpha(0.45))
            .scale(1.0 + 0.03 * lift)
            .offset(tx * 12.0, ty * 8.5)
    };

    let display_name = if props.name.trim().is_empty() {
        "Stranger".to_string()
    } else {
        props.name.trim().to_string()
    };

    let mut edits = CardEdits::default();
    let name_row = if let Some(draft) = props.edit_name.as_deref_mut() {
        let (field, _, submitted) = text_field(
            ui,
            id("pf-card-name-input"),
            draft,
            TextFieldOpts {
                placeholder: "Name",
                max_len: 32,
                font_size: 14.0,
                height: 30.0,
                radius: 8.0,
                bg: Some(Color::BLACK.with_alpha(0.42)),
                ..TextFieldOpts::default()
            },
        );
        if submitted || ui.clicked(id("pf-card-name-save")) {
            edits.save_name = Some(draft.trim().to_string());
        }
        if ui.clicked(id("pf-card-name-cancel")) {
            edits.cancel_name = true;
        }
        row()
            .w_full()
            .align_center()
            .gap(5.0)
            .child(div().grow(1.0).min_w(0.0).child(field))
            .child(mini_icon_btn(ui, id("pf-card-name-save"), "check", glow.with_alpha(0.28), primary))
            .child(mini_icon_btn(ui, id("pf-card-name-cancel"), "close", Color::WHITE.with_alpha(0.08), muted))
    } else {
        row()
            .align_center()
            .gap(6.0)
            .child(text_raw(display_name, bold(23.0, primary).tracking(-0.025).lines(1)))
    };

    let stats_row = props.stats.map(|(liked, offline, local)| {
        row()
            .gap(6.0)
            .wrap()
            .offset(tx * 6.0, ty * 4.0)
            .child(stat_chip("heartFilled", liked, "liked", glow, silver))
            .child(stat_chip("download", offline, "offline", glow, silver))
            .child(stat_chip("folderFilled", local, "local", glow, silver))
    });

    let hero = row()
        .w_full()
        .align_center()
        .gap(16.0)
        .child(avatar_el)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(5.0)
                .offset(tx * 8.0, ty * 5.5)
                .child(name_row)
                .child(text(crate::i18n::tr(format!("joined at {}", props.joined_label).into()).into_owned(), font(12.0, muted).lines(1)))
                .child_opt(stats_row.map(|s| div().pad(4.0, 0.0, 0.0, 0.0).child(s))),
        );

    // bottom action bar (z = +25 — Aceternity footer style)
    let mut footer_right = row().gap(8.0).align_center();
    if props.show_edit_hint && props.edit_name.is_none() {
        let photo_id = id("pf-card-photo-btn");
        let photo_lit = hover(ui, photo_id);
        let photo_press = bounce(ui, photo_id, 1.0, 0.94);
        footer_right = footer_right.child(
            row()
                .id(photo_id)
                .h(28.0)
                .px(11.0)
                .gap(5.0)
                .radius(999.0)
                .align_center()
                .bg(Color::WHITE.with_alpha(0.08 + 0.08 * photo_lit))
                .stroke(1.0, border_glass())
                .scale(photo_press)
                .child(icon("album", 12.0, primary))
                .child(text("Photo", bold(11.5, primary).lines(1))),
        );

        let edit_id = id("pf-card-edit-name");
        let edit_lit = hover(ui, edit_id);
        let edit_press = bounce(ui, edit_id, 1.0, 0.94);
        footer_right = footer_right.child(
            row()
                .id(edit_id)
                .h(28.0)
                .px(12.0)
                .gap(5.0)
                .radius(999.0)
                .align_center()
                .bg(glow.with_alpha(0.90 + 0.10 * edit_lit))
                .scale(edit_press)
                .child(icon("edit", 11.5, Color::hex(0x0c0e16)))
                .child(text("Edit name", bold(11.5, Color::hex(0x0c0e16)).lines(1))),
        );
    }

    let footer = row()
        .w_full()
        .align_center()
        .justify_between()
        .offset(tx * 4.0, ty * 2.5)
        .child(text_raw(format!("ID · {}", props.card_number), bold(11.0, subtle).tracking(0.06).tabular().lines(1)))
        .child(footer_right);

    let card_body = col()
        .w(width)
        .h(height)
        .radius(radius)
        .pad(18.0, 20.0, 16.0, 20.0)
        .justify_between()
        .stroke(1.0, border_col)
        .scale(1.0 + 0.016 * lift)
        .offset(tx * 3.0, ty * 2.2)
        .child(shadow_paint)
        .child(backdrop)
        .child(top_row)
        .child(hero)
        .child(footer);

    let outer = row().id(props.card_id).pad(outer_pad, outer_pad, outer_pad + 4.0, outer_pad).child(card_body);
    (outer, edits)
}

impl Shell {
    // Prefer the saved in-app profile name over the OS account name so Home stays consistent with Profile.
    pub(crate) fn refresh_greeting(&mut self) {
        let saved = super::settings_prefs::pref_str(&self.settings, &["profile", "name"], "").trim().to_string();
        let active = self.profiles.active().map(|p| p.name.trim().to_string()).filter(|n| !n.is_empty());
        let name = if !saved.is_empty() {
            saved
        } else {
            active.filter(|n| n != "You").unwrap_or_default()
        };
        self.home.set_greeting_name(&name);
    }
}

impl Shell {
    pub(crate) fn accept_profiles(&mut self, news: ProfileNews) {
        let ui = &mut self.profiles;
        match news {
            ProfileNews::Changed(reg) => {
                ui.registry = reg;
                ui.setup = None;
                ui.setup_pin.clear();
                ui.new_name.clear();
                ui.delete_armed = None;
                self.refresh_greeting();
            }
            ProfileNews::Failed(message) => self.toast(message),
            ProfileNews::Checked { id, result } => {
                ui.checking = false;
                let Some((asked, then)) = ui.asking.clone().filter(|(a, _)| *a == id) else { return };
                match result {
                    Check::Right => {
                        ui.asking = None;
                        ui.pin.clear();
                        ui.note = None;
                        match then {
                            Then::Enter => ui.gate = false,
                            Then::Switch => self.restart_as(&asked),
                        }
                    }
                    Check::Wrong { tries_left } => {
                        ui.pin.clear();
                        ui.shake_at = self.clock_at;
                        ui.note = Some(match tries_left {
                            0 => "That's not it.".into(),
                            1 => "That's not it. One more try before a short wait.".into(),
                            n => format!("That's not it. {n} tries left."),
                        });
                    }
                    Check::Waiting { until_ms } => {
                        ui.pin.clear();
                        let secs = ((until_ms - chrono_now()) / 1000).max(1);
                        ui.note = Some(if secs >= 90 { format!("Too many tries. Wait {} minutes.", (secs + 59) / 60) } else { format!("Too many tries. Wait {secs} seconds.") });
                    }
                }
            }
        }
    }

    // picking the open profile just goes in, another one restarts the app as it, and a passcode is asked for first either way
    fn choose_profile(&mut self, id: String) {
        let Some(p) = self.profiles.registry.profiles.iter().find(|p| p.id == id).cloned() else { return };
        let then = if p.id == self.profiles.registry.active { Then::Enter } else { Then::Switch };
        if p.locked() {
            self.profiles.asking = Some((p.id, then));
            self.profiles.pin.clear();
            self.profiles.note = None;
            return;
        }
        match then {
            Then::Enter => self.profiles.gate = false,
            Then::Switch => self.restart_as(&p.id),
        }
    }

    // the next start opens this profile, so the app closes and opens itself again into it
    fn restart_as(&mut self, id: &str) {
        if let Err(message) = natki_core::profiles::set_active(id) {
            self.toast(message);
            return;
        }
        match std::env::current_exe().map(|exe| std::process::Command::new(exe).arg("--wait-instance").spawn()) {
            Ok(Ok(_)) => self.window.request = Some(super::WindowRequest::Quit),
            _ => self.toast("Close and open Natki again to switch profiles.".into()),
        }
    }

    // a digit from the pad or the keyboard, and six of them check the passcode
    fn pin_digit(&mut self, d: char) {
        let ui = &mut self.profiles;
        if ui.checking || ui.pin.len() >= PASSCODE_LENGTH {
            return;
        }
        ui.pin.push(d);
        if ui.pin.len() == PASSCODE_LENGTH {
            if let Some((id, _)) = ui.asking.clone() {
                ui.checking = true;
                self.backend.profile(ProfileEdit::Check { id, code: ui.pin.clone() });
            }
        }
    }
}

fn chrono_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

// a round badge with the first letter, tinted the profile's colour
fn avatar<'a>(p: &Profile, size: f32) -> El<'a> {
    let tint = if p.tint == 0 { Color::hex(0x8e8e93) } else { Color::hex(p.tint) };
    let letter: String = p.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into());
    row()
        .size(size, size)
        .radius(size * 0.5)
        .center()
        .no_shrink()
        .bg_vertical(tint, Color::rgba(tint.r * 0.55, tint.g * 0.55, tint.b * 0.55, 1.0))
        .child(text(letter, bold(size * 0.42, Color::WHITE)))
}

// the who's listening screen, over everything until someone's picked
pub(super) fn draw_gate(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32) {
    let open = ui.flag(id("profile-gate"), shell.profiles.gate, if shell.profiles.gate { 0.01 } else { 0.5 });
    if open < 0.001 {
        return;
    }
    let profiles: Vec<Profile> = shell.profiles.registry.profiles.clone();
    if shell.profiles.asking.is_none() {
        for (i, p) in profiles.iter().enumerate() {
            if ui.clicked(id_at("gate-profile", i)) {
                shell.choose_profile(p.id.clone());
            }
        }
    }
    let full = Rect::new(0.0, 0.0, w, h);
    scene.fill(full, 0.0, Color::BLACK.with_alpha(open));
    let content = match shell.profiles.asking.clone() {
        Some((asked, _)) => passcode_pad(shell, ui, &profiles, &asked),
        None => {
            let mut cards = row().gap(28.0).justify_center().wrap();
            for (i, p) in profiles.iter().enumerate() {
                let me = id_at("gate-profile", i);
                let lit = hover(ui, me);
                let press = bounce(ui, me, 1.05, 0.95);
                cards = cards.child(
                    col()
                        .id(me)
                        .w(150.0)
                        .gap(14.0)
                        .align_center()
                        .scale(press)
                        .child(avatar(p, 120.0).shadow(14.0 + 10.0 * lit, 40.0, Color::BLACK.with_alpha(0.5)).stroke(3.0, Color::WHITE.with_alpha(0.7 * lit)))
                        .child(row().gap(6.0).align_center().child(text(p.name.clone(), bold(17.0, Color::WHITE.with_alpha(0.75 + 0.25 * lit)).lines(1))).child_if(p.locked(), || icon("lock", 13.0, text_secondary()))),
                );
            }
            col().gap(42.0).align_center().child(text("Who's listening?", bold(46.0, text_color()).tracking(-0.05))).child(cards)
        }
    };
    let layer = col().id(id("gate-cover")).w_full().h_full().center().opacity(open).scale(1.0 + 0.04 * (1.0 - open)).child(content);
    ui.render(scene, text_system, layer, full);
}

// the passcode pad with the profile, six dots, a number pad and what the last try said
fn passcode_pad<'a>(shell: &mut Shell, ui: &mut Ui, profiles: &[Profile], asked: &str) -> El<'a> {
    // the keyboard types into the pad while it shows, digits, backspace and escape
    ui.focus(id("pin-input"));
    for op in std::mem::take(&mut ui.input.text_ops) {
        match op {
            TextOp::Insert(typed) => {
                for c in typed.chars().filter(char::is_ascii_digit) {
                    shell.pin_digit(c);
                }
            }
            TextOp::Backspace { .. } => {
                if !shell.profiles.checking {
                    shell.profiles.pin.pop();
                }
            }
            TextOp::Delete { .. }
            | TextOp::MoveLeft { .. }
            | TextOp::MoveRight { .. }
            | TextOp::MoveHome { .. }
            | TextOp::MoveEnd { .. } => {}
        }
    }
    if ui.clicked(id("pin-del")) && !shell.profiles.checking {
        shell.profiles.pin.pop();
    }
    for d in 0..10 {
        if ui.clicked(id_at("pin-key", d)) {
            shell.pin_digit(char::from(b'0' + d as u8));
        }
    }
    if ui.clicked(id("pin-cancel")) || ui.input.escape {
        shell.profiles.asking = None;
        shell.profiles.pin.clear();
        shell.profiles.note = None;
    }
    let Some(p) = profiles.iter().find(|p| p.id == asked) else { return col() };
    let filled = shell.profiles.pin.len();
    // a wrong code shakes the dots, settling on a spring over half a second
    let since = shell.clock_at - shell.profiles.shake_at;
    let shake = if since < 0.5 { (since * 40.0).sin() * 12.0 * (1.0 - since / 0.5) } else { 0.0 };
    if since < 0.5 {
        ui.keep_moving();
    }
    let mut dots = row().gap(14.0).offset(shake, 0.0);
    for i in 0..PASSCODE_LENGTH {
        let on = ui.anim(sub(id("pin-dot"), i as u64), if i < filled { 1.0 } else { 0.0 }, 0.18, Curve::Ios);
        dots = dots.child(div().size(14.0, 14.0).radius(7.0).stroke(1.5, Color::WHITE.with_alpha(0.6)).child(div().size(14.0, 14.0).radius(7.0).bg(Color::WHITE).scale(on).opacity(on)));
    }
    let key = |ui: &mut Ui, me: Id, label: &'static str| {
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.04, 0.9);
        row().id(me).size(72.0, 72.0).radius(36.0).center().bg(Color::WHITE.with_alpha(0.1 + 0.1 * lit)).scale(press).child(text(label, bold(26.0, text_color())))
    };
    const LABELS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
    let mut pad = col().gap(16.0);
    for line in [[1, 2, 3], [4, 5, 6], [7, 8, 9]] {
        let mut r = row().gap(22.0);
        for d in line {
            r = r.child(key(ui, id_at("pin-key", d), LABELS[d]));
        }
        pad = pad.child(r);
    }
    let del_lit = hover(ui, id("pin-del"));
    pad = pad.child(
        row()
            .gap(22.0)
            .child(div().size(72.0, 72.0))
            .child(key(ui, id_at("pin-key", 0), "0"))
            .child(row().id(id("pin-del")).size(72.0, 72.0).radius(36.0).center().bg(Color::WHITE.with_alpha(0.06 * del_lit)).child(icon("arrowLeft", 20.0, text_color()))),
    );
    let note = shell.profiles.note.clone().unwrap_or_else(|| if shell.profiles.checking { "Checking...".into() } else { format!("Enter {}'s passcode", p.name) });
    let cancel_lit = hover(ui, id("pin-cancel"));
    col()
        .gap(22.0)
        .align_center()
        .child(avatar(p, 88.0))
        .child(text(crate::i18n::tr(note.into()), font(15.0, if shell.profiles.note.is_some() { Color::hex(0xff8a80) } else { text_secondary() })))
        .child(dots)
        .child(pad.margin(10.0, 0.0, 0.0, 0.0))
        .child(row().id(id("pin-cancel")).px(16.0).py(8.0).radius(999.0).bg(Color::WHITE.with_alpha(0.06 * cancel_lit)).child(text("Back", bold(14.0, text_secondary()))))
}

fn apply_profile_name(shell: &mut Shell, me: Option<&Profile>, name: String, dirty: &mut bool) {
    if let Some(p) = me {
        shell.backend.profile(ProfileEdit::Rename { id: p.id.clone(), name: name.clone() });
    }
    shell.settings.profile_name = name.clone();
    set_pref(&mut shell.settings, &["profile", "name"], json!(name.clone()));
    shell.home.set_greeting_name(&name);
    shell.profiles.rename = None;
    *dirty = true;
}

// the profiles page in settings with the 2.5D Spatial Listening Card, switching, names, passcodes and adding someone
pub(super) fn settings_page<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    let mut settings_dirty = ensure_profile_card_meta(&mut shell.settings);
    if let Some(picked) = shell.profiles.picked_avatar.take() {
        set_pref(&mut shell.settings, &["profile", "avatarPath"], json!(picked));
        set_pref(&mut shell.settings, &["profile", "avatarSynced"], json!(false));
        settings_dirty = true;
    }
    if (ui.clicked(id("pf-card-avatar")) || ui.clicked(id("pf-card-photo-btn"))) && shell.profiles.avatar_rx.is_none() {
        let (tx, rx) = mpsc::channel();
        let wake = shell.wake.clone();
        shell.profiles.avatar_rx = Some(rx);
        std::thread::spawn(move || {
            let picked = crate::system::pick_file_now("Choose profile picture", "Images", &["png", "jpg", "jpeg", "webp"]);
            let _ = tx.send(picked);
            wake();
        });
    }

    let first_phone = shell.link_state.as_ref().and_then(|s| s.devices.iter().find(|d| !d.only_calls())).map(|d| (d.id.clone(), d.name.clone()));
    if let Some((dev_id, dev_name)) = &first_phone {
        if ui.clicked(id("pf-sync-phone")) {
            shell.backend.link_sync(dev_id.clone());
            shell.toast(format!("Syncing from {dev_name}..."));
        }
    }

    let reg = shell.profiles.registry.clone();
    let active = reg.active.clone();
    let me_profile = reg.profiles.iter().find(|p| p.id == active).cloned();
    let card_name = {
        let saved = profile_name(&shell.settings);
        if !saved.is_empty() {
            saved
        } else {
            me_profile.as_ref().map(|p| p.name.clone()).unwrap_or_default()
        }
    };
    let card_number = profile_card_number(&shell.settings);
    let joined_label = profile_joined_label(&shell.settings);
    let anim = animations_enabled(&shell.settings);
    let greeting_name = if card_name.trim().is_empty() { "friend".to_string() } else { card_name.trim().to_string() };
    let stats = (shell.liked_ids.len(), shell.downloads.ids.len(), shell.local.tracks.len());
    let locked = me_profile.as_ref().is_some_and(Profile::locked);

    if ui.clicked(id("pf-card-edit-name")) {
        shell.profiles.editing_name = Some(card_name.clone());
        ui.focus(id("pf-card-name-input"));
    }

    let mut editing_name = shell.profiles.editing_name.take();
    let (card_el, card_edits) = id_card(
        ui,
        IdCardProps {
            card_id: id("pf-spatial-card"),
            name: card_name,
            card_number,
            joined_label,
            avatar: shell.profiles.avatar_tex,
            avatar_blur: shell.profiles.avatar_blur_tex,
            avatar_tint: shell.profiles.avatar_tint,
            avatar_click_id: Some(id("pf-card-avatar")),
            stats: Some(stats),
            locked,
            silver: false,
            show_edit_hint: true,
            edit_name: editing_name.as_mut(),
            width: 440.0,
            anim,
        },
    );

    if let Some(next_name) = card_edits.save_name {
        if !next_name.is_empty() {
            apply_profile_name(shell, me_profile.as_ref(), next_name, &mut settings_dirty);
            shell.toast("Updated profile name.".into());
            editing_name = None;
        }
    } else if card_edits.cancel_name {
        editing_name = None;
    }
    shell.profiles.editing_name = editing_name;

    let sync_action = first_phone.as_ref().map(|(_, dev_name)| {
        row()
            .w_full()
            .justify_center()
            .child(action_pill(ui, id("pf-sync-phone"), crate::i18n::tr(format!("Sync from {dev_name}").into()).into_owned(), false, false))
    });

    // clean ambient Obsidian/Matugen stage matching the blurred avatar tint (replaces legacy dotted Mochy backdrop)
    let stage_glow = shell.profiles.avatar_tint.unwrap_or_else(accent);
    let stage_bg = panel();
    let stage_backdrop = paint(move |p: &mut Painter<'_>, r: Rect| {
        let radius = 24.0;
        p.scene.fill(r, radius, stage_bg);
        p.scene.push_clip(r, radius);
        p.scene.fill(
            r,
            radius,
            Fill::Linear {
                from: (r.x, r.y),
                to: (r.right(), r.bottom()),
                start: stage_glow.with_alpha(0.11),
                end: Color::TRANSPARENT,
            },
        );
        p.scene.pop_clip();
    })
    .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0));

    let showcase = col()
        .w_full()
        .radius(24.0)
        .clip()
        .pad(22.0, 22.0, 18.0, 22.0)
        .gap(10.0)
        .margin(0.0, 0.0, 18.0, 0.0)
        .stroke(1.0, border_subtle())
        .child(stage_backdrop)
        .child(
            row()
                .w_full()
                .align_center()
                .gap(10.0)
                .child(crate::widgets::logo(48.0, 1.0))
                .child(text(crate::i18n::tr(format!("Hey, {greeting_name}!").into()), bold(22.0, text_color()).tracking(-0.02).lines(1)).grow(1.0).min_w(0.0)),
        )
        .child(row().w_full().justify_center().child(card_el))
        .child_opt(sync_action);

    let mut list = card_group();
    for (i, p) in reg.profiles.iter().enumerate() {
        let here = p.id == active;
        let switch = id_at("pf-switch", i);
        let delete = id_at("pf-delete", i);
        if ui.clicked(switch) {
            shell.settings_ui.close(&shell.backend);
            shell.profiles.gate = true;
            shell.choose_profile(p.id.clone());
        }
        if ui.clicked(delete) {
            if shell.profiles.delete_armed.as_deref() == Some(p.id.as_str()) {
                shell.backend.profile(ProfileEdit::Delete(p.id.clone()));
            } else {
                shell.profiles.delete_armed = Some(p.id.clone());
            }
        }
        if i > 0 {
            list = list.child(row_divider());
        }
        let status = match (here, p.locked()) {
            (true, true) => "This profile · Passcode on",
            (true, false) => "This profile",
            (false, true) => "Passcode on",
            (false, false) => "",
        };
        let armed = shell.profiles.delete_armed.as_deref() == Some(p.id.as_str());
        let mut r = row()
            .w_full()
            .px(14.0)
            .py(12.0)
            .gap(14.0)
            .align_center()
            .child(avatar(p, 40.0))
            .child(col().grow(1.0).min_w(0.0).gap(2.0).child(text(p.name.clone(), bold(14.5, text_color()).lines(1))).child_if(!status.is_empty(), || text(status, font(12.5, text_secondary()))));
        if !here {
            r = r.child(action_pill(ui, switch, "Switch", false, false));
            if p.id != natki_core::profiles::PRIMARY {
                r = r.child(action_pill(ui, delete, if armed { "Press again to delete" } else { "Delete" }, true, false));
            }
        }
        list = list.child(r);
    }

    // the open profile's name and passcode
    let mut mine = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(12.0);
    if let Some(p) = &me_profile {
        let name = shell.profiles.rename.get_or_insert_with(|| p.name.clone());
        let (field, _, submitted) = text_field(ui, id("pf-name"), name, TextFieldOpts { placeholder: "Name", max_len: 32, ..TextFieldOpts::default() });
        let save = id("pf-name-save");
        let changed = shell.profiles.rename.as_deref().is_some_and(|n| n.trim() != p.name && !n.trim().is_empty());
        if (ui.clicked(save) || submitted) && changed {
            let trimmed = shell.profiles.rename.clone().unwrap_or_default().trim().to_string();
            apply_profile_name(shell, Some(p), trimmed, &mut settings_dirty);
        }
        mine = mine.child(row().gap(10.0).child(div().grow(1.0).min_w(0.0).child(field)).child_if(changed, || action_pill(ui, save, "Save", false, true)));

        let (set, clear) = (id("pf-pass-set"), id("pf-pass-clear"));
        if ui.clicked(set) {
            shell.profiles.setup = Some(Setup::First);
            shell.profiles.setup_pin.clear();
        }
        if ui.clicked(clear) {
            shell.backend.profile(ProfileEdit::Passcode { id: p.id.clone(), code: None });
        }
        match shell.profiles.setup.clone() {
            None => {
                let mut actions = row().gap(10.0).child(action_pill(ui, set, if p.locked() { "Change passcode" } else { "Add a passcode" }, false, false));
                if p.locked() {
                    actions = actions.child(action_pill(ui, clear, "Remove passcode", true, false));
                }
                mine = mine.child(actions);
            }
            Some(stage) => {
                let placeholder = if stage == Setup::First { "New six-digit passcode" } else { "Type it again" };
                let (field, _, _) = text_field(ui, id("pf-pass"), &mut shell.profiles.setup_pin, TextFieldOpts { placeholder, max_len: PASSCODE_LENGTH, digits_only: true, ..TextFieldOpts::default() });
                if shell.profiles.setup_pin.len() == PASSCODE_LENGTH {
                    let code = std::mem::take(&mut shell.profiles.setup_pin);
                    match stage {
                        Setup::First => shell.profiles.setup = Some(Setup::Again(code)),
                        Setup::Again(first) if first == code => {
                            shell.backend.profile(ProfileEdit::Passcode { id: p.id.clone(), code: Some(code) });
                            shell.toast("Passcode set. It's asked for whenever Natki opens as you.".into());
                        }
                        Setup::Again(_) => {
                            shell.profiles.setup = Some(Setup::First);
                            shell.toast("Those didn't match. Try once more.".into());
                        }
                    }
                }
                mine = mine.child(field);
            }
        }
    }

    if settings_dirty {
        shell.backend.update_settings(shell.settings.clone());
    }

    // someone new
    let create = id("pf-create");
    let (field, _, submitted) = text_field(ui, id("pf-new"), &mut shell.profiles.new_name, TextFieldOpts { placeholder: "Their name", max_len: 32, ..TextFieldOpts::default() });
    let ready = !shell.profiles.new_name.trim().is_empty();
    if (ui.clicked(create) || submitted) && ready {
        shell.backend.profile(ProfileEdit::Create(shell.profiles.new_name.trim().to_string()));
    }
    let add = card_group().pad(14.0, 14.0, 14.0, 14.0).child(row().gap(10.0).child(div().grow(1.0).min_w(0.0).child(field)).child(action_pill(ui, create, "Add", false, ready)));

    col()
        .w_full()
        .child(page_title("Profiles"))
        .child(showcase)
        .child(list)
        .child(section_title("You"))
        .child(mine)
        .child(section_title("Add someone"))
        .child(add)
        .child(text("Each profile has its own library, settings, logins and paired devices.", font(12.5, text_tertiary())).margin(10.0, 0.0, 0.0, 8.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_pointer_centers_clamps_and_resets_outside() {
        let r = Rect::new(100.0, 50.0, 200.0, 100.0);
        assert_eq!(normalize_pointer(r, None), (0.0, 0.0, 0.0));
        assert_eq!(normalize_pointer(r, Some((10.0, 10.0))), (0.0, 0.0, 0.0));
        assert_eq!(normalize_pointer(r, Some((200.0, 100.0))), (0.0, 0.0, 1.0));
        assert_eq!(normalize_pointer(r, Some((100.0, 50.0))), (-1.0, -1.0, 1.0));
        let (rx, ry, lift) = normalize_pointer(r, Some((299.0, 149.0)));
        assert!(rx > 0.98 && ry > 0.97 && lift == 1.0);
        assert_eq!(normalize_pointer(r, Some((300.0, 150.0))), (0.0, 0.0, 0.0));
    }

    #[test]
    fn rasterize_avatar_blur_outputs_64_square_and_vibrant_tint() {
        let img = image::RgbaImage::from_pixel(128, 128, image::Rgba([40, 120, 220, 255]));
        let (rgba, tint) = rasterize_avatar_blur(&img);
        assert_eq!(rgba.len(), 64 * 64 * 4);
        assert!(tint.b > tint.r, "expected blue-dominant tint from blue avatar, got {tint:?}");
    }
}
