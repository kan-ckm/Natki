// the phone half of the first run: connect, syncing and all set. locked behind the same switch as Device integration in settings

use super::{PhoneModal, Step};
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::shell::Shell;
use crate::theme::{accent, accent_ink, bold, border_glass, border_subtle, font, panel, surface, surface_hover, text_color, text_secondary, text_tertiary};
use crate::ui::{col, div, icon, id, image, paint, row, text, Curve, El, Painter, Ui};
use crate::widgets::{bounce, hover, logo, text_field, toggle_switch, TextFieldOpts};

// moves the timed screens along, and notices a phone that paired from its own side
pub(super) fn advance(shell: &mut Shell, ui: &mut Ui, time: f32) {
    if shell.onboarding.phone_modal == PhoneModal::Closed {
        return;
    }
    ui.keep_moving();
    // syncing gives way once the sync is done and the bar has had a beat to fill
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
            shell.onboarding.go(Step::Keys, time);
        }
    }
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
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, full: Rect, time: f32, anim: bool) {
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
        .child(logo(32.0, 1.0))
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
