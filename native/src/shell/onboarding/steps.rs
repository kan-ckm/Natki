// what each step of the first run says and asks: the hello under the planet, the rest on the left with something alive beside them

use super::{main_button, phone_coming_soon, quiet_button, stage, FollowUp, PhoneModal, Spot, Step};
use crate::gfx::{Align, Color, Fill, Rect, Scene, TextSystem};
use crate::shell::profiles::{id_card, IdCardProps};
use crate::shell::settings::{choice_pills, set_language};
use crate::shell::settings_prefs::{follows_cover, player_bar_position, profile_card_number, profile_joined_label, set_pref, theme_mode};
use crate::planet;
use crate::shell::Shell;
use crate::theme::{accent, accent_ink, bg, bold, border_glass, border_subtle, display, font, palette, pill_active, surface, surface_hover, text_color, text_secondary, text_tertiary, Palette};
use crate::ui::{col, div, droplet, icon, id, id_at, row, sub, text, Curve, DropletStyle, El, Id, Spring, Ui};
use crate::widgets::{bounce, coming_soon_pill, hover, text_field, TextFieldOpts};
use serde_json::json;
use std::sync::mpsc;

const SOON_ALPHA: f32 = 0.55;
const CARD_W: f32 = 468.0;
// how tall the listener card comes out at that width
pub(super) const CARD_H: f32 = 253.0;
// how long a key stays down in the picture of it
const KEY_SECS: f32 = 0.24;

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, spot: &Spot) {
    let step = shell.onboarding.step;
    if step == Step::Music && spot.wide {
        source_tile(shell, ui, scene, text_system, spot);
    }
    if step == Step::Profile && spot.wide {
        let card = card(shell, ui, spot, spot.side().w.min(CARD_W));
        ui.render(scene, text_system, row().w_full().h_full().center().child(spot.enter(card, 5)), spot.side());
    }

    let words = match step {
        Step::Hello => hello(shell, ui, spot),
        Step::Look => look(shell, ui, spot),
        Step::Music => music(shell, ui, spot),
        Step::Profile => profile(shell, ui, spot),
        Step::Keys => keys(shell, ui, spot),
    };
    // centred while it fits, and it scrolls once a short window can't hold it
    let foot = if step == Step::Hello { 40.0 } else { FOOT_ROOM };
    // room beside the column for a step to slide off without being cut
    let side = 32.0;
    let page = col()
        .w_full()
        .h_full()
        .scroll_y(id_at("ob-scroll", step.index()))
        .no_scrollbar()
        .child(div().grow(1.0))
        .child(row().w_full().no_shrink().px(side).child(words.w(spot.col_w).no_shrink()))
        .child(div().grow(1.0));
    let at = Rect::new(spot.left - side, 48.0, spot.col_w + side * 2.0, (spot.h - 48.0 - foot).max(120.0));
    ui.render(scene, text_system, page, at);
    // more waits below, so the last of it fades instead of being cut off
    let me = id_at("ob-scroll", step.index());
    let more = ((ui.scroll_max(me) - ui.scroll_offset(me)) / FADE_H).clamp(0.0, 1.0);
    if more > 0.0 {
        let fade = Rect::new(at.x, at.bottom() - FADE_H, at.w, FADE_H);
        scene.fill(fade, 0.0, Fill::Linear { from: (0.0, fade.y), to: (0.0, fade.bottom()), start: bg().with_alpha(0.0), end: bg().with_alpha(more) });
    }
}

// clear of the footer's buttons
const FOOT_ROOM: f32 = 108.0;
const FADE_H: f32 = 56.0;

fn title<'a>(spot: &Spot, words: &'static str) -> El<'a> {
    // two storeys of vietnamese accents need more air between lines than the display voice leaves
    spot.enter(text(words, display(if spot.wide { 44.0 } else { 34.0 }, text_color()).line_height(1.16)), 0)
}

fn lead<'a>(spot: &Spot, words: &'static str) -> El<'a> {
    spot.enter(text(words, font(16.0, text_secondary()).line_height(1.45)).margin(12.0, 0.0, 0.0, 0.0), 1)
}

fn group<'a>(words: &'static str) -> El<'a> {
    text(words, bold(13.0, text_secondary()).lines(1)).margin(0.0, 0.0, 8.0, 2.0)
}

fn hello<'a>(shell: &mut Shell, ui: &mut Ui, spot: &Spot) -> El<'a> {
    // the computer's own language is already the picked one, so it isn't offered as a choice here
    let langs = &crate::i18n::CHOICES[1..];
    let names: Vec<&'static str> = langs.iter().map(|(_, name)| *name).collect();
    let (pills, picked) = choice_pills(ui, "ob-lang", &names, (crate::i18n::active() as usize).checked_sub(1));
    if let Some(i) = picked {
        set_language(shell, langs[i].0);
        shell.backend.update_settings(shell.settings.clone());
    }
    let actions = row().w_full().center().gap(8.0).margin(26.0, 0.0, 0.0, 0.0).child(main_button(ui, id("ob-next"), "Get started")).child(quiet_button(ui, id("ob-skip"), "Skip setup"));
    let big = display(if spot.wide { 48.0 } else { 38.0 }, text_color()).line_height(1.16).align(Align::Center);
    let small = font(16.5, text_secondary()).line_height(1.45).align(Align::Center);
    // two even lines in every language, not one with a word left over
    let lead_w = spot.col_w.min(440.0);
    let lead = text("YouTube Music, your own files and your own servers, together in one quiet player.", small);
    // the planet fills about two thirds of its own box
    col()
        .child(div().id(id("ob-planet-room")).w_full().no_shrink().h(spot.hello_planet() * 0.68))
        .child(spot.enter(text("Welcome to Natki", big).w_full(), 0).margin(12.0, 0.0, 0.0, 0.0))
        .child(spot.enter(row().w_full().center().child(lead.w(lead_w)), 1).margin(10.0, 0.0, 0.0, 0.0))
        .child(spot.enter(actions, 2))
        .child(spot.enter(row().w_full().center().margin(30.0, 0.0, 0.0, 0.0).child(pills), 4))
}

struct LookCard {
    value: &'static str,
    name: &'static str,
    note: &'static str,
    pal: Palette,
}

// a theme as four of its own colours, lit up when it's the one in use
fn look_card<'a>(ui: &mut Ui, me: Id, card: &LookCard, on: bool, drawn: bool) -> El<'a> {
    let h = hover(ui, me);
    let s = bounce(ui, me, 1.0, 0.97);
    let t = ui.active_t(me, on);
    let pal = card.pal;
    let swatch = div()
        .w_full()
        .h(58.0)
        .radius(12.0)
        .clip()
        .bg(pal.bg)
        .child(div().w(20.0).h_full().bg(pal.panel).absolute(Some(0.0), None, None, Some(0.0)))
        .child(div().w(46.0).h(7.0).radius(3.5).bg(pal.text).absolute(Some(12.0), None, None, Some(30.0)))
        .child(div().w(30.0).h(7.0).radius(3.5).bg(pal.surface_hover).absolute(Some(25.0), None, None, Some(30.0)))
        .child(row().size(20.0, 20.0).radius(10.0).center().bg(pal.accent).child(icon("play", 9.0, pal.accent_ink)).absolute(None, Some(9.0), Some(9.0), None))
        .child(div().w_full().h_full().radius(12.0).stroke(1.0, pal.border_glass).absolute(Some(0.0), None, None, Some(0.0)));
    let rest = if on && !drawn { pill_active() } else if on { Color::TRANSPARENT } else { surface_hover().with_alpha(0.6 * h) };
    col()
        .id(me)
        .grow(1.0)
        .w(0.0)
        .p(8.0)
        .gap(9.0)
        .radius(20.0)
        .bg(rest)
        .scale(s)
        .child(swatch)
        .child(
            col()
                .pad(0.0, 4.0, 3.0, 4.0)
                .gap(2.0)
                .child(text(card.name, bold(14.0, text_secondary().lerp(text_color(), t.max(h))).lines(1)))
                .child(text(card.note, font(12.0, text_tertiary()).line_height(1.3))),
        )
}

fn look<'a>(shell: &mut Shell, ui: &mut Ui, spot: &Spot) -> El<'a> {
    // the cover look's own card changes with the songs in the picture beside it
    let played = if spot.anim { shell.onboarding.demo.played } else { STILL_AT };
    let mut cards = vec![
        LookCard { value: "monochrome", name: "Monochrome", note: "Pure black and white", pal: Palette::MONOCHROME },
        LookCard { value: "cover", name: "Cover colors", note: "Changes with every song", pal: song_look(Palette::OBSIDIAN, played, true) },
    ];
    if let Some(own) = shell.theme.desktop.palette() {
        cards.push(LookCard { value: "native", name: "Native", note: "From your desktop", pal: own });
    }
    let mode = theme_mode(&shell.settings).to_string();
    let mut changed = false;
    let active = cards.iter().position(|c| c.value == mode).map(|i| id_at("ob-theme", i));
    let style = DropletStyle { fill: pill_active().lerp(surface(), 0.35), stroke: Some(accent().with_alpha(0.50)), gloss: 0.7, radius: 20.0 };
    let drop = droplet(ui, id("ob-theme-drop"), active, None, style);
    let drawn = drop.active_drawn;
    let mut themes = row().w_full().gap(10.0).align_start().child(drop.layer);
    for (i, card) in cards.iter().enumerate() {
        let me = id_at("ob-theme", i);
        if ui.clicked(me) && card.value != mode {
            set_pref(&mut shell.settings, &["appearance", "themeMode"], json!(card.value));
            changed = true;
        }
        themes = themes.child(look_card(ui, me, card, card.value == mode, drawn));
    }

    const BARS: [(&str, &str); 4] = [("bottom", "Bottom"), ("bottom-left", "Bottom left"), ("bottom-right", "Bottom right"), ("top", "Top")];
    let bar = player_bar_position(&shell.settings);
    let (bars, picked) = choice_pills(ui, "ob-bar", &BARS.map(|(_, name)| name), BARS.iter().position(|(value, _)| *value == bar));
    if let Some(i) = picked {
        set_pref(&mut shell.settings, &["appearance", "playerBarPosition"], json!(BARS[i].0));
        changed = true;
    }
    if changed {
        shell.backend.update_settings(shell.settings.clone());
    }
    col()
        .child(title(spot, "Pick your look"))
        .child(lead(spot, "Try things out. You can change all of it later in Settings."))
        .child(spot.enter(themes, 2).margin(26.0, 0.0, 14.0, 0.0))
        .child(spot.enter(col().child(group("Player bar")).child(row().child(bars)), 3).margin(14.0, 0.0, 0.0, 0.0))
}

#[derive(Clone, Copy)]
struct Source {
    me: Id,
    glyph: &'static str,
    name: &'static str,
    note: &'static str,
}

fn source_row<'a>(ui: &mut Ui, source: Source, fill: Option<Color>, mark: Option<El<'a>>) -> El<'a> {
    let h = hover(ui, source.me);
    let s = bounce(ui, source.me, 1.0, 0.98);
    row()
        .id(source.me)
        .w_full()
        .h(58.0)
        .no_shrink()
        .pad(0.0, 16.0, 0.0, 10.0)
        .gap(13.0)
        .radius(18.0)
        .bg(fill.unwrap_or_else(|| surface_hover().with_alpha(0.7 * h)))
        .scale(s)
        .child(row().size(38.0, 38.0).radius(12.0).center().no_shrink().bg(surface().lerp(surface_hover(), 0.4)).stroke(1.0, border_subtle()).child(icon(source.glyph, 18.0, text_color())))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text(source.name, bold(14.5, text_color()).lines(1)))
                .child(text(source.note, font(12.5, text_secondary()).lines(1))),
        )
        .child_opt(mark)
}

fn check<'a>(t: f32) -> El<'a> {
    row()
        .size(22.0, 22.0)
        .radius(11.0)
        .center()
        .no_shrink()
        .bg(accent().with_alpha(t))
        .stroke(1.5, text_tertiary().lerp(accent(), t))
        .child(icon("check", 11.0, accent_ink().with_alpha(t)))
}

const SERVICES: [(FollowUp, &str, &str); 3] = [
    (FollowUp::Spotify, "Spotify", "Bring your playlists and liked songs"),
    (FollowUp::AppleMusic, "Apple Music", "Bring your library and playlists"),
    (FollowUp::Server, "Your music server", "Navidrome, Jellyfin, Plex and more"),
];

fn music<'a>(shell: &mut Shell, ui: &mut Ui, spot: &Spot) -> El<'a> {
    let ready = row()
        .id(id("ob-src-youtube"))
        .w_full()
        .h(66.0)
        .pad(0.0, 16.0, 0.0, 10.0)
        .gap(13.0)
        .radius(20.0)
        .bg(surface())
        .stroke(1.0, border_glass())
        .child(row().size(38.0, 38.0).radius(12.0).center().no_shrink().bg(pill_active()).child(icon("youtubeMusic", 20.0, text_color())))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text("YouTube Music", bold(14.5, text_color()).lines(1)))
                .child(text("Ready now, no sign-in needed", font(12.5, text_secondary()).lines(1))),
        )
        .child(check(1.0));

    let picked = shell.onboarding.follow_up;
    let active = SERVICES.iter().position(|(s, ..)| Some(*s) == picked).map(|i| id_at("ob-src", i));
    let drop = droplet(ui, id("ob-src-drop"), active, Some(id_at("ob-scroll", Step::Music.index())), DropletStyle::pill(18.0));
    let mut services = col().w_full().gap(2.0).child(drop.layer);
    for (i, (service, name, note)) in SERVICES.into_iter().enumerate() {
        let me = id_at("ob-src", i);
        let on = picked == Some(service);
        if ui.clicked(me) {
            shell.onboarding.follow_up = if on { None } else { Some(service) };
        }
        let t = ui.active_t(sub(me, 1), on);
        let fill = on.then(|| if drop.active_drawn { Color::TRANSPARENT } else { pill_active() });
        services = services.child(source_row(ui, Source { me, glyph: service.glyph(), name, note }, fill, Some(check(t))));
    }

    let folder = id("ob-src-folder");
    if ui.clicked(folder) {
        shell.backend.pick_music_folder();
    }
    let added = shell.settings.shared_folders.len() > shell.onboarding.folders_before;
    let added_t = ui.active_t(sub(folder, 1), added);
    let backup = id("ob-src-backup");
    if ui.clicked(backup) {
        shell.backend.import_user_data();
    }
    let chevron = || icon("chevron", 13.0, text_tertiary());
    let folder_note = if added { "Folder added" } else { "Plays files where they are, nothing is copied" };
    let here = col()
        .w_full()
        .gap(2.0)
        .child(source_row(ui, Source { me: folder, glyph: "folder", name: "Music folder", note: folder_note }, None, Some(if added_t > 0.01 { check(added_t) } else { chevron() })))
        .child(source_row(ui, Source { me: backup, glyph: "library", name: "Natki backup", note: "Bring everything back from a saved file" }, None, Some(chevron())))
        .child(phone_row(shell, ui, spot));

    col()
        .child(title(spot, "Bring your music"))
        .child(lead(spot, "Pick a service to connect when you're done here, or add nothing at all."))
        .child(spot.enter(ready, 2).margin(22.0, 0.0, 12.0, 0.0))
        .child(spot.enter(services, 3))
        .child(spot.enter(div().w_full().h(1.0).bg(border_subtle()), 4).margin(8.0, 0.0, 8.0, 0.0))
        .child(spot.enter(here, 4))
}

fn phone_row<'a>(shell: &mut Shell, ui: &mut Ui, spot: &Spot) -> El<'a> {
    let me = id("ob-src-phone");
    let source = Source { me, glyph: "phone", name: "Android phone", note: "Sync over Wi-Fi" };
    if !phone_coming_soon() {
        if ui.clicked(me) {
            shell.onboarding.known_devices = shell.link_state.as_ref().map(|s| s.devices.len()).unwrap_or(0);
            shell.backend.link_open_pairing();
            shell.onboarding.open_modal(PhoneModal::Connect, spot.time);
        }
        return source_row(ui, source, None, Some(icon("chevron", 13.0, text_tertiary())));
    }
    // locked, so it doesn't answer the pointer at all
    row()
        .w_full()
        .h(50.0)
        .no_shrink()
        .pad(0.0, 16.0, 0.0, 10.0)
        .gap(13.0)
        .child(row().size(38.0, 38.0).center().no_shrink().opacity(SOON_ALPHA).child(icon(source.glyph, 18.0, text_color())))
        .child(text(source.name, bold(14.5, text_secondary()).lines(1)).grow(1.0).min_w(0.0))
        .child(coming_soon_pill())
}

// the service under the pointer, or the picked one, rides the ring where the note was, each at its own place
fn source_tile(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, spot: &Spot) {
    let pointed = [("ob-src-youtube", "youtubeMusic"), ("ob-src-folder", "folder"), ("ob-src-backup", "library")].into_iter().find(|(name, _)| ui.hovered(id(name))).map(|(_, glyph)| glyph);
    let service = (0..SERVICES.len()).find(|i| ui.hovered(id_at("ob-src", *i))).map(|i| SERVICES[i].0.glyph());
    let want = pointed.or(service).or(shell.onboarding.follow_up.map(FollowUp::glyph)).unwrap_or("youtubeMusic");
    // one glyph fades out before the next fades in
    let same = shell.onboarding.source_glyph == want;
    let shown = ui.flag(id("ob-src-glyph"), same, if spot.anim { 0.12 } else { 0.0 });
    if !same && shown < 0.01 {
        shell.onboarding.source_glyph = want;
    }
    let at = shell.onboarding.sky.note();
    let tile = row()
        .size(at.w, at.h)
        .radius(at.w * 0.28)
        .center()
        .bg(surface().lerp(surface_hover(), 0.5))
        .stroke(1.0, border_glass())
        .shadow(10.0, 30.0, Color::BLACK.with_alpha(0.50))
        .child(icon(shell.onboarding.source_glyph, at.w * 0.42, text_color()).opacity(shown).scale(0.86 + 0.14 * shown));
    ui.render(scene, text_system, spot.enter(tile, 2), at);
}

fn card<'a>(shell: &mut Shell, ui: &mut Ui, spot: &Spot, width: f32) -> El<'a> {
    let typed = shell.onboarding.username.trim();
    let name = if typed.is_empty() { crate::i18n::tr_str("Your name").to_string() } else { typed.to_string() };
    let props = IdCardProps {
        card_id: id("ob-spatial-card"),
        name,
        card_number: profile_card_number(&shell.settings),
        joined_label: profile_joined_label(&shell.settings),
        avatar: shell.onboarding.avatar_tex,
        avatar_blur: shell.onboarding.avatar_blur_tex,
        avatar_tint: shell.onboarding.avatar_tint,
        avatar_click_id: Some(id("ob-prof-avatar")),
        stats: None,
        locked: false,
        silver: false,
        show_edit_hint: false,
        edit_name: None,
        width: width - 24.0,
        anim: spot.anim,
    };
    id_card(ui, props).0
}

fn profile<'a>(shell: &mut Shell, ui: &mut Ui, spot: &Spot) -> El<'a> {
    let photo = id("ob-prof-photo");
    if (ui.clicked(photo) || ui.clicked(id("ob-prof-avatar"))) && shell.onboarding.avatar_rx.is_none() {
        let (tx, rx) = mpsc::channel();
        let wake = shell.wake.clone();
        shell.onboarding.avatar_rx = Some(rx);
        std::thread::spawn(move || {
            let picked = crate::system::pick_file_now("Choose profile picture", "Images", &["png", "jpg", "jpeg", "webp"]);
            let _ = tx.send(picked);
            wake();
        });
    }
    let opts = TextFieldOpts { placeholder: "Your name", max_len: 32, height: 56.0, radius: 20.0, px: 20.0, font_size: 18.0, ..TextFieldOpts::default() };
    let (field, _, submitted) = text_field(ui, id("ob-prof-name"), &mut shell.onboarding.username, opts);
    if submitted {
        shell.onboarding.go(Step::Keys, spot.time);
    }
    let h = hover(ui, photo);
    let s = bounce(ui, photo, 1.0, 0.96);
    let photo_label = if shell.onboarding.avatar_tex.is_some() { "Change photo" } else { "Add a photo" };
    let photo_button = row()
        .id(photo)
        .h(40.0)
        .px(16.0)
        .gap(8.0)
        .radius(20.0)
        .bg(surface().lerp(surface_hover(), h))
        .stroke(1.0, border_subtle())
        .scale(s)
        .child(icon("profile", 14.0, text_color()))
        .child(text(photo_label, bold(13.5, text_color()).lines(1)));
    let mut words = col()
        .child(title(spot, "What should we call you?"))
        .child(lead(spot, "Home greets you by name. Leave it empty if you'd rather not say."))
        .child(spot.enter(field, 2).margin(28.0, 0.0, 12.0, 0.0))
        .child(spot.enter(row().child(photo_button), 3));
    if !spot.wide {
        let card = card(shell, ui, spot, spot.col_w.min(456.0));
        words = words.child(spot.enter(card, 4).margin(20.0, 0.0, 0.0, 0.0));
    }
    words
}

fn keycap<'a>(label: &'static str, wide: f32, down: f32, lit: f32) -> El<'a> {
    // the cap sinks into its own base when pressed
    div()
        .w(wide)
        .h(46.0)
        .no_shrink()
        .child(div().w(wide).h(42.0).radius(12.0).bg(surface_hover().lerp(Color::BLACK, 0.45)).absolute(Some(4.0), None, None, Some(0.0)))
        .child(
            row()
                .w(wide)
                .h(42.0)
                .radius(12.0)
                .center()
                .bg(surface().lerp(surface_hover(), 0.55 + 0.45 * down))
                .stroke(1.0, border_glass().lerp(accent().with_alpha(0.75), lit.max(down)))
                .offset(0.0, 4.0 * down)
                .child(text(label, bold(14.0, text_color().lerp(accent(), lit * 0.9)).lines(1))),
        )
}

// the player bar with its cover lit, for the one thing here that's clicked and not pressed
fn barcap<'a>(shell: &Shell, spot: &Spot, down: f32, lit: f32) -> El<'a> {
    let played = if spot.anim { shell.onboarding.demo.played } else { STILL_AT };
    row()
        .w(120.0)
        .h(42.0)
        .no_shrink()
        .px(6.0)
        .gap(8.0)
        .radius(14.0)
        .bg(surface().lerp(surface_hover(), 0.55 + 0.45 * down))
        .stroke(1.0, border_glass().lerp(accent().with_alpha(0.75), lit.max(down)))
        .scale(1.0 - 0.05 * down)
        .child(stage::cover(stage::song_at(played), 30.0, 8.0))
        .child(col().gap(5.0).child(div().w(54.0).h(5.0).radius(2.5).bg(text_color().with_alpha(0.80))).child(div().w(34.0).h(5.0).radius(2.5).bg(text_color().with_alpha(0.30))))
}

// in the order the picture's own list of them has it
const KEYS: [(&str, &str); 4] = [
    ("Play or pause", "Anywhere in Natki, except while typing"),
    ("Find anything", "Playlists, artists and settings, or search for a song"),
    ("Show the lyrics", "Synced to the song, line by line"),
    ("Open the player", "Click the song in the player bar. Music videos play in there"),
];
// opening the player comes first, it's what everyone needs on their first day
const KEY_ORDER: [usize; 4] = [super::OPEN_PLAYER, 0, 1, 2];

fn keys<'a>(shell: &mut Shell, ui: &mut Ui, spot: &Spot) -> El<'a> {
    let cmd = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" };
    if ui.clicked(stage::dock_id()) || ui.clicked(stage::player_close_id()) {
        shell.onboarding.demo.press(super::OPEN_PLAYER, spot.time);
    }
    let mut rows = col().w_full().gap(4.0).margin(20.0, 0.0, 0.0, 0.0);
    for (at, i) in KEY_ORDER.into_iter().enumerate() {
        let (name, note) = KEYS[i];
        let me = id_at("ob-key", i);
        if ui.clicked(me) {
            shell.onboarding.demo.press(i, spot.time);
        }
        let since = spot.time - shell.onboarding.demo.pressed_at[i];
        let tapped = if spot.anim && (0.0..KEY_SECS).contains(&since) { (since / KEY_SECS * std::f32::consts::PI).sin() } else { 0.0 };
        if tapped > 0.0 {
            ui.keep_moving();
        }
        let down = if ui.pressed(me) { 1.0 } else { tapped };
        let lit = ui.active_t(sub(me, 1), shell.onboarding.demo.tried[i]);
        let h = hover(ui, me);
        let caps = match i {
            0 => row().child(keycap("Space", 120.0, down, lit)),
            super::OPEN_PLAYER => row().child(barcap(shell, spot, down, lit)),
            _ => row().gap(6.0).child(keycap(cmd, 66.0, down, lit)).child(keycap(if i == 1 { "K" } else { "L" }, 48.0, down, lit)),
        };
        rows = rows.child(spot.enter(
            row()
                .id(me)
                .w_full()
                .h(70.0)
                .pad(0.0, 16.0, 0.0, 14.0)
                .gap(18.0)
                .radius(20.0)
                .bg(surface_hover().with_alpha(0.6 * h))
                .child(caps)
                .child(col().grow(1.0).min_w(0.0).gap(2.0).child(text(name, bold(15.0, text_color()).lines(1))).child(text(note, font(12.5, text_secondary()).lines(2))))
                .child(check(lit)),
            2 + at,
        ));
    }
    let done = shell.onboarding.demo.tried.iter().all(|t| *t);
    let words = if done { "That's all you need. The rest you'll find as you listen." } else { "Try them now and watch what they do." };
    col().child(title(spot, "Get to know Natki")).child(lead(spot, words)).child(rows)
}

// how much of the planet's ring is played: the song in the picture, the place of a service, or the name so far
pub(super) fn played(shell: &Shell, step: Step, spot: &Spot) -> f32 {
    let ob = &shell.onboarding;
    match step {
        // still until the words are in, so the opening lap ends where it set off
        Step::Hello if spot.anim => planet::REST + 0.10 * (spot.age * 0.4).sin(),
        Step::Hello => planet::REST,
        Step::Look | Step::Keys => stage::song_part(if spot.anim { ob.demo.played } else { STILL_AT }),
        Step::Music => {
            let i = MOONS.iter().position(|glyph| *glyph == ob.source_glyph).unwrap_or(0);
            0.24 + 0.13 * i as f32
        }
        Step::Profile => (0.12 + 0.07 * ob.username.trim().chars().count() as f32).min(0.92),
    }
}

// everything music can come from, in the order the step lists it
const MOONS: [&str; 6] = ["youtubeMusic", "spotify", "appleMusic", "link", "folder", "library"];
// how far into its songs a still picture is
const STILL_AT: f32 = 1.6;

pub(super) fn behind(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, spot: &Spot) {
    if matches!(shell.onboarding.step, Step::Look | Step::Keys) && spot.wide {
        preview(shell, ui, scene, text_system, spot);
    }
}

// a look wearing the colour of the picture's song, crossing over with it like the real one
fn song_look(base: Palette, played: f32, all: bool) -> Palette {
    let dyed = |song: usize| if all { base.with_cover(stage::song_color(song)) } else { base.with_cover_accent(stage::song_color(song)) };
    let now = stage::song_at(played);
    let from = if played < stage::SONG_SECS { base } else { dyed(stage::song_before(now)) };
    let into = |secs: f32| Curve::Ease.at(((played % stage::SONG_SECS) / secs).clamp(0.0, 1.0));
    from.cross(dyed(now), into(1.2), into(0.6))
}

// the small working natki beside the look and the keys, always wearing the colours in use
fn preview(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, spot: &Spot) {
    let demo = shell.onboarding.demo;
    if spot.anim && demo.playing {
        shell.onboarding.demo.played += ui.dt().min(0.05);
    }
    let played = if spot.anim { shell.onboarding.demo.played } else { STILL_AT };

    let (x, y) = match player_bar_position(&shell.settings) {
        "bottom-left" => (0.0, 0.0),
        "bottom-right" => (1.0, 0.0),
        "top" => (0.5, 1.0),
        _ => (0.5, 0.0),
    };
    let (mut across, mut up) = shell.onboarding.bar.unwrap_or((Spring::at(x), Spring::at(y)));
    if spot.anim {
        across.step(x, 210.0, 0.80, ui.dt());
        up.step(y, 210.0, 0.80, ui.dt());
        if !(across.settled(x) && up.settled(y)) {
            ui.keep_moving();
        }
    } else {
        (across, up) = (Spring::at(x), Spring::at(y));
    }
    shell.onboarding.bar = Some((across, up));

    let pal = match theme_mode(&shell.settings) {
        _ if !follows_cover(&shell.settings) => palette(),
        "native" => song_look(palette(), played, false),
        _ => song_look(Palette::OBSIDIAN, played, true),
    };
    let dur = |open: bool| if !spot.anim { 0.0 } else if open { 0.34 } else { 0.24 };
    let view = stage::View {
        pal,
        played,
        playing: demo.playing,
        bar: (across.x, up.x),
        finder: ui.flag(id("ob-demo-finder"), demo.finder, dur(demo.finder)),
        lyrics: ui.flag(id("ob-demo-lyrics"), demo.lyrics, dur(demo.lyrics)),
        player: ui.flag(id("ob-demo-player"), demo.player, if spot.anim { 0.42 } else { 0.0 }),
    };
    let side = spot.side();
    // late enough for the planet to be clear of it
    let window = spot.enter(stage::window(view, stage::fit(side)), 4);
    ui.render(scene, text_system, row().w_full().h_full().center().child(window), side);
}
