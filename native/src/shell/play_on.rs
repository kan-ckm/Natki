// the device output page in the song menu, the volume, where the song plays, this computer or a paired phone it hands the song over to, and which speaker here

use super::settings_prefs::{pref_str, set_pref};
use super::sheet::{head};
use super::{volume, Shell};
use crate::audio::OutputChoice;
use crate::gfx::Color;
use crate::theme::{bold, font, surface, surface_hover, text_color};
use crate::ui::{col, icon, id, id_at, row, text, El, Id, Ui};
use crate::widgets::hover;
use natki_core::link::DeviceView;

const MUTED: Color = Color::WHITE.with_alpha(0.56);
const ROW_H: f32 = 50.0;
// the speaker list is asked for again this often while the page stays open, so one plugged in shows up
const OUTPUTS_EVERY: f32 = 4.0;

// the speakers this computer has, as the backend last listed them
#[derive(Default)]
pub(crate) struct PlayOnUi {
    outputs: Vec<OutputChoice>,
    asked_at: Option<f32>,
}

impl Shell {
    pub(crate) fn accept_outputs(&mut self, outputs: Vec<OutputChoice>) {
        self.play_on.outputs = outputs;
    }
}

// the speaker picked on this page, none while it follows the system's default
pub(super) fn picked_output(shell: &Shell) -> Option<String> {
    let id = pref_str(&shell.settings, &["playback", "outputDevice"], "");
    (!id.is_empty()).then(|| id.to_string())
}

// keeps the pick with the settings and moves the song onto that speaker straight away
fn pick_output(shell: &mut Shell, id: Option<String>) {
    set_pref(&mut shell.settings, &["playback", "outputDevice"], serde_json::json!(id.clone().unwrap_or_default()));
    shell.backend.update_settings(shell.settings.clone());
    shell.player.set_output(id);
}

// the paired devices this computer can play on, a tv only ever follows its own phone so it's left out
fn targets(shell: &Shell) -> Vec<DeviceView> {
    let Some(state) = shell.link_state.as_ref() else { return Vec::new() };
    state.devices.iter().filter(|d| d.kind != "tv" && !d.only_calls() && d.remote_control).cloned().collect()
}

pub(super) fn clicks(shell: &mut Shell, ui: &Ui) {
    if ui.clicked(id("sheet-back")) {
        shell.sheet.step_back();
        return;
    }
    if ui.clicked(id("po-out-auto")) {
        pick_output(shell, None);
        return;
    }
    if let Some(choice) = shell.play_on.outputs.iter().enumerate().find(|(i, _)| ui.clicked(id_at("po-out", *i))).map(|(_, c)| c.id.clone()) {
        pick_output(shell, Some(choice));
        return;
    }
    let steering = shell.steered().map(|r| r.id.clone());
    if ui.clicked(id("po-here")) {
        if steering.is_some() {
            shell.backend.link_remote_stop();
            shell.toast("Back to playing on this computer.".into());
        }
        return;
    }
    let Some(device) = targets(shell).into_iter().enumerate().find(|(i, _)| ui.clicked(id_at("po-device", *i))).map(|(_, d)| d) else { return };
    if steering.as_deref() == Some(device.id.as_str()) {
        return;
    }
    if !device.live {
        shell.toast(format!("{} isn't around. Open Natki there and try again.", device.name));
        return;
    }
    hand_over(shell, &device);
}

// what plays here moves over from the same spot in the same song, and the player steers that device from then on
fn hand_over(shell: &mut Shell, device: &DeviceView) {
    let songs = if shell.current.is_some() { shell.queue.clone() } else { Vec::new() };
    shell.backend.link_hand_over(device.id.clone(), songs, shell.index, shell.position());
    shell.toast(format!("Playing on {}.", device.name));
}

pub(super) fn build<'a>(shell: &mut Shell, ui: &mut Ui, show_back: bool) -> (Vec<El<'a>>, f32) {
    let steered = shell.steered().map(|r| (r.id.clone(), r.name.clone(), r.volume.is_some()));
    let here_name = shell.link_state.as_ref().map(|s| s.name.clone()).unwrap_or_else(|| "This computer".into());
    let output = shell.player.stats().and_then(|s| s.output_device);
    let devices = targets(shell);
    let now = ui.time();
    if shell.play_on.asked_at.is_none_or(|at| now - at > OUTPUTS_EVERY) {
        shell.play_on.asked_at = Some(now);
        shell.backend.outputs();
    }

    let mut body = Vec::new();
    if show_back {
        body.push(head(ui, "Device output"));
    }
    // a phone too old to say its volume can't be turned from here, so the bar only shows when it can do something
    let volume_owner = match &steered {
        Some((_, name, true)) => Some(name.clone()),
        Some((_, _, false)) => None,
        None => Some(here_name.clone()),
    };
    if let Some(owner) = volume_owner {
        body.push(section("Volume"));
        body.push(col().w_full().gap(10.0).pad(12.0, 14.0, 14.0, 14.0).radius(16.0).bg(surface()).child(text(owner, bold(13.5, text_color()))).child(volume::bar(shell, ui)));
    }

    body.push(section("Play on"));
    let here_detail = match (&steered, output) {
        (Some(_), _) => "Tap to play here again".to_string(),
        (None, Some(name)) => format!("{name} · Playing"),
        (None, None) => "Playing".to_string(),
    };
    let mut list = col().w_full().radius(16.0).bg(surface()).clip();
    list = list.child(place_row(ui, id("po-here"), "volume", here_name, here_detail, steered.is_none(), true));
    for (i, device) in devices.iter().enumerate() {
        let picked = steered.as_ref().is_some_and(|(sid, _, _)| *sid == device.id);
        let detail = if picked {
            "Playing there".to_string()
        } else if device.live {
            "Around, tap to play there".to_string()
        } else {
            "Not around right now".to_string()
        };
        let glyph = if device.kind == "desktop" { "link" } else { "phone" };
        list = list.child(place_row(ui, id_at("po-device", i), glyph, device.name.clone(), detail, picked, device.live));
    }
    body.push(list);
    if devices.is_empty() {
        body.push(text("Pair a phone in Settings > Device integration to play on it from here.", font(12.0, MUTED)).px(4.0));
    }
    // which of this computer's speakers it plays on, only while it plays here itself
    let speakers = steered.is_none() && !shell.play_on.outputs.is_empty();
    if speakers {
        body.push(section("Speakers"));
        body.push(speaker_list(shell, ui));
    }

    let volume_h = if steered.as_ref().is_some_and(|(_, _, says)| !says) { 0.0 } else { 96.0 };
    let speakers_h = if speakers { 30.0 + ROW_H * (shell.play_on.outputs.len() + 1) as f32 } else { 0.0 };
    let ph = 20.0 + if show_back { 48.0 } else { 0.0 } + volume_h + 30.0 + ROW_H * (devices.len() + 1) as f32 + if devices.is_empty() { 30.0 } else { 0.0 } + speakers_h;
    (body, ph)
}

// automatic first, then every speaker, with a check on the one picked
fn speaker_list<'a>(shell: &Shell, ui: &mut Ui) -> El<'a> {
    let picked = picked_output(shell);
    let in_use = shell.player.output_id();
    // a picked speaker that's unplugged isn't listed, and the default plays until it's back
    let unplugged = picked.as_ref().is_some_and(|p| !shell.play_on.outputs.iter().any(|c| c.id == *p));
    let auto_detail = if unplugged { "Your speaker is unplugged, so this plays until it's back" } else { "Whatever this computer uses" };
    let mut list = col().w_full().radius(16.0).bg(surface()).clip();
    list = list.child(place_row(ui, id("po-out-auto"), "volume", "Automatic".into(), auto_detail.into(), picked.is_none(), true));
    for (i, choice) in shell.play_on.outputs.iter().enumerate() {
        let detail = if in_use.as_deref() == Some(choice.id.as_str()) { "Playing" } else { "Tap to play here" };
        list = list.child(place_row(ui, id_at("po-out", i), "volume", choice.name.clone(), detail.into(), picked.as_deref() == Some(choice.id.as_str()), true));
    }
    list
}

fn section<'a>(title: &'static str) -> El<'a> {
    text(title, bold(12.0, MUTED)).px(4.0).margin(4.0, 0.0, 0.0, 0.0)
}

// one place the song can play, its icon, name and state, with a check on the one playing now
fn place_row<'a>(ui: &mut Ui, me: Id, glyph: &'static str, name: String, detail: String, picked: bool, reachable: bool) -> El<'a> {
    let lit = hover(ui, me);
    let fade = if reachable { 1.0 } else { 0.45 };
    row()
        .id(me)
        .w_full()
        .h(ROW_H)
        .px(14.0)
        .gap(12.0)
        .align_center()
        .bg(surface().lerp(surface_hover(), lit))
        .child(icon(glyph, 15.0, Color::WHITE.with_alpha(fade)))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(name, bold(13.5, text_color().with_alpha(fade))))
                .child(text(crate::i18n::tr(detail.into()), font(11.5, MUTED))),
        )
        .child_if(picked, || icon("check", 14.0, text_color()))
}
