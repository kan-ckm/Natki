// the docked matte left rail, compact 60px by default and expandable to 216px with labels and pinned playlists

use super::{Shell, Tab};
use crate::backend::CollectionId;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::pages::Opened;
use crate::theme::{
    bold, font, border_subtle, panel, panel_radius, pill_active, surface, surface_hover, text_color, text_secondary, text_tertiary,
};
use crate::ui::{col, div, droplet, icon, id, id_at, image, row, text, text_raw, DropletStyle, El, Id, Ui};
use crate::widgets::{bounce, hover};
use natki_core::library::SavedCollectionKind;
use natki_core::youtube::models::YTItem;

pub(super) fn sidebar(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, rect: Rect, expand_t: f32) {
    let expanded = expand_t >= 0.35;
    let label_alpha = ((expand_t - 0.25) / 0.75).clamp(0.0, 1.0);
    let top_pad = if shell.mac { 36.0 } else { 12.0 };

    let logo = id("corner-logo");
    let toggle = id("corner-toggle");
    let toggle_lit = hover(ui, toggle);
    let toggle_press = bounce(ui, toggle, 1.0, 0.94);
    let toggle_icon = if shell.sidebar_open { "sidebar" } else { "sidebarExpand" };

    let logo_el = row()
        .id(logo)
        .h(32.0)
        .gap(8.0)
        .px(if expanded { 6.0 } else { 0.0 })
        .align_center()
        .justify_center()
        .child(
            div()
                .size(22.0, 22.0)
                .no_shrink()
                .sensor(id("corner-logo-mark"))
                .child_if(!shell.launch_splash.hides_corner_logo(), || icon("natki", 22.0, Color::WHITE.with_alpha(0.94))),
        )
        .child_if(label_alpha > 0.02, || text("Natki", bold(15.0, text_color()).lines(1)).opacity(label_alpha));

    let toggle_el = row()
        .id(toggle)
        .size(32.0, 32.0)
        .radius(8.0)
        .center()
        .no_shrink()
        .bg(surface_hover().with_alpha(toggle_lit))
        .scale(toggle_press)
        .child(icon(toggle_icon, 16.0, text_secondary().lerp(text_color(), toggle_lit)));

    let header = if expanded {
        row().w_full().justify_between().align_center().child(logo_el).child(toggle_el)
    } else {
        col().w_full().align_center().gap(6.0).child(logo_el).child(toggle_el)
    };

    let active_nav_id = match shell.tab {
        Tab::Home => id("nav-home"),
        Tab::Search => id("nav-search"),
        Tab::Library => id("nav-library"),
        Tab::Local => id("nav-local"),
    };
    let nav_drop = droplet(ui, id("rail-nav-drop"), Some(active_nav_id), None, DropletStyle::subtle(10.0));
    let nav = col()
        .w_full()
        .gap(4.0)
        .child(nav_drop.layer)
        .child(nav_row(ui, id("nav-home"), "Home", if shell.tab == Tab::Home { "homeFilled" } else { "home" }, shell.tab == Tab::Home, nav_drop.active_drawn, expanded, label_alpha))
        .child(nav_row(ui, id("nav-search"), "Search", if shell.tab == Tab::Search { "searchFilled" } else { "search" }, shell.tab == Tab::Search, nav_drop.active_drawn, expanded, label_alpha))
        .child(nav_row(ui, id("nav-library"), "Library", if shell.tab == Tab::Library { "libraryFilled" } else { "library" }, shell.tab == Tab::Library, nav_drop.active_drawn, expanded, label_alpha))
        .child(nav_row(ui, id("nav-local"), "Local", if shell.tab == Tab::Local { "folderFilled" } else { "folder" }, shell.tab == Tab::Local, nav_drop.active_drawn, expanded, label_alpha));

    let showing = shell.route.as_ref().map(|r| &r.opened.id).cloned();
    let entries = rail_playlists(shell);
    let active_pl_id = entries.iter().position(|e| showing.as_ref() == Some(&e.collection_id)).map(|i| id_at("rail-playlist", i));
    let pl_drop = droplet(ui, id("rail-pl-drop"), active_pl_id, Some(id("rail-scroll")), DropletStyle::subtle(10.0));

    let mut playlists = col()
        .scroll_y(id("rail-scroll"))
        .no_scrollbar()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(4.0)
        .pad(2.0, 0.0, 2.0, 0.0)
        .child(liked_button(ui, expanded, label_alpha));

    let mut to_open = None;
    for (i, entry) in entries.into_iter().enumerate() {
        let me = id_at("rail-playlist", i);
        if ui.clicked(me) {
            to_open = Some(Opened {
                id: entry.collection_id.clone(),
                title: entry.name.clone(),
                cover: entry.art.clone(),
            });
        }
        if ui.context_clicked(me) {
            super::sheet::open_item(shell, entry.menu_item.clone(), me, None);
        }
        let art = entry.art.as_deref().and_then(|u| shell.covers(scene.scale()).get(u, 34.0, 34.0));
        playlists = playlists.child(playlist_button(ui, me, &entry, art, showing.as_ref() == Some(&entry.collection_id), pl_drop.active_drawn, expanded, label_alpha));
    }
    let playlists = col().grow(1.0).min_h(0.0).w_full().clip().child(pl_drop.layer).child(playlists.child(new_button(ui, expanded, label_alpha)));
    if let Some(opened) = to_open {
        shell.open(opened, None);
    }

    let sync = id("rail-sync");
    let guide = id("rail-guide");
    let gear = id("rail-settings");
    let cmd = id("rail-cmd");
    let sync_on = shell.sync_page_open();
    let sync_busy = shell.any_sync_active();
    let guide_on = shell.guide.open || (shell.tab == Tab::Home && shell.route.is_none() && shell.artist.is_none() && !shell.settings_ui.open && shell.show_quick_guide());
    let gear_on = shell.settings_ui.open;
    let cmd_on = shell.palette_ui.open;
    let active_footer_id = if cmd_on {
        Some(cmd)
    } else if gear_on {
        Some(gear)
    } else if sync_on {
        Some(sync)
    } else if guide_on {
        Some(guide)
    } else {
        None
    };
    let foot_drop = droplet(ui, id("rail-foot-drop"), active_footer_id, None, DropletStyle::subtle(10.0));
    let foot_bg = |me: Id, on: bool, lit: f32, on_t: f32| {
        let owned_by_drop = foot_drop.active_drawn && active_footer_id == Some(me);
        if on && !owned_by_drop {
            pill_active()
        } else if on {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha(lit * (1.0 - on_t))
        }
    };

    let sync_lit = hover(ui, sync);
    let sync_on_t = ui.active_t(sync, sync_on);
    let sync_press = bounce(ui, sync, 1.0, 0.95);
    let sync_fg = if sync_busy { text_color() } else { text_secondary().lerp(text_color(), sync_on_t.max(sync_lit)) };
    let sync_btn = row()
        .id(sync)
        .w_full()
        .h(36.0)
        .px(if expanded { 10.0 } else { 0.0 })
        .gap(10.0)
        .radius(10.0)
        .align_center()
        .justify_center()
        .no_shrink()
        .bg(foot_bg(sync, sync_on, sync_lit, sync_on_t))
        .scale(sync_press)
        .child(row().size(20.0, 20.0).center().no_shrink().child(icon("update", 16.0, sync_fg)))
        .child_if(expanded, || {
            text(if sync_busy { "Syncing..." } else { "Sync" }, font(13.0, sync_fg).lines(1))
                .grow(1.0)
                .min_w(0.0)
                .opacity(label_alpha)
        })
        .child_if(expanded && sync_busy, || div().size(6.0, 6.0).radius(3.0).no_shrink().bg(Color::WHITE).opacity(label_alpha));

    let guide_lit = hover(ui, guide);
    let guide_on_t = ui.active_t(guide, guide_on);
    let guide_press = bounce(ui, guide, 1.0, 0.95);
    let guide_fg = text_secondary().lerp(text_color(), guide_on_t.max(guide_lit));
    let guide_btn = footer_row(
        guide,
        expanded,
        label_alpha,
        foot_bg(guide, guide_on, guide_lit, guide_on_t),
        guide_press,
        icon("info", 16.0, guide_fg),
        "Guide",
        guide_fg,
    );

    let gear_lit = hover(ui, gear);
    let gear_on_t = ui.active_t(gear, gear_on);
    let gear_press = bounce(ui, gear, 1.0, 0.95);
    let gear_fg = text_secondary().lerp(text_color(), gear_on_t.max(gear_lit));
    let gear_btn = footer_row(
        gear,
        expanded,
        label_alpha,
        foot_bg(gear, gear_on, gear_lit, gear_on_t),
        gear_press,
        icon("settings", 16.0, gear_fg),
        "Settings",
        gear_fg,
    );

    let profile = id("rail-profile");
    let profile_lit = hover(ui, profile);
    let profile_press = bounce(ui, profile, 1.0, 0.95);
    let profile_name = super::settings_prefs::profile_name(&shell.settings);
    let profile_label = if profile_name.is_empty() { "Profile".to_string() } else { profile_name };
    let avatar = match shell.profiles.avatar_tex {
        Some(tex) => image(tex).size(26.0, 26.0).radius(13.0),
        None => row()
            .size(26.0, 26.0)
            .radius(13.0)
            .center()
            .bg(surface())
            .stroke(1.0, border_subtle())
            .child(icon("profile", 13.0, text_color())),
    };
    let profile_btn = row()
        .id(profile)
        .w_full()
        .h(36.0)
        .px(if expanded { 9.0 } else { 0.0 })
        .gap(10.0)
        .radius(10.0)
        .align_center()
        .justify_center()
        .no_shrink()
        .bg(surface_hover().with_alpha(profile_lit))
        .scale(profile_press)
        .child(avatar)
        .child_if(expanded, || text_raw(profile_label, font(13.0, text_secondary().lerp(text_color(), profile_lit)).lines(1)).grow(1.0).min_w(0.0).opacity(label_alpha));

    let cmd_lit = hover(ui, cmd);
    let cmd_on_t = ui.active_t(cmd, cmd_on);
    let cmd_press = bounce(ui, cmd, 1.0, 0.95);
    let cmd_fg = text_secondary().lerp(text_color(), cmd_on_t.max(cmd_lit));
    let cmd_btn = footer_row(
        cmd,
        expanded,
        label_alpha,
        foot_bg(cmd, cmd_on, cmd_lit, cmd_on_t),
        cmd_press,
        icon("search", 16.0, cmd_fg),
        "Commands (Ctrl+K)",
        cmd_fg,
    );

    let footer = col().w_full().gap(4.0).child(foot_drop.layer).child(cmd_btn).child(sync_btn).child(guide_btn).child(gear_btn).child(profile_btn);

    let rail = col()
        .w_full()
        .h_full()
        .pad(top_pad, 8.0, 10.0, 8.0)
        .radius(panel_radius())
        .bg(panel())
        .stroke(1.0, border_subtle())
        .clip()
        .child(header)
        .child(divider())
        .child(nav)
        .child(divider())
        .child(playlists)
        .child(divider())
        .child(footer);
    ui.render(scene, text_system, rail, rect);
}

#[allow(clippy::too_many_arguments)]
fn nav_row<'a>(ui: &mut Ui, me: Id, label: &'static str, glyph: &'static str, selected: bool, drop_drawn: bool, expanded: bool, label_alpha: f32) -> El<'a> {
    let h = hover(ui, me);
    let on_t = ui.active_t(me, selected);
    let press = bounce(ui, me, 1.0, 0.96);
    let bg = if selected && !drop_drawn {
        pill_active()
    } else if selected {
        Color::TRANSPARENT
    } else {
        surface_hover().with_alpha(h * (1.0 - on_t))
    };
    let fg = text_secondary().lerp(text_color(), on_t.max(h));
    row()
        .id(me)
        .w_full()
        .h(36.0)
        .px(if expanded { 10.0 } else { 0.0 })
        .gap(10.0)
        .radius(10.0)
        .align_center()
        .justify_center()
        .no_shrink()
        .bg(bg)
        .scale(press)
        .child(row().size(20.0, 20.0).center().no_shrink().child(icon(glyph, 17.0, fg)))
        .child_if(expanded, || text(label, bold(13.0, fg).lines(1)).grow(1.0).min_w(0.0).opacity(label_alpha))
}

#[allow(clippy::too_many_arguments)]
fn footer_row<'a>(me: Id, expanded: bool, label_alpha: f32, bg: Color, scale: f32, glyph: El<'a>, label: &'static str, fg: Color) -> El<'a> {
    row()
        .id(me)
        .w_full()
        .h(36.0)
        .px(if expanded { 10.0 } else { 0.0 })
        .gap(10.0)
        .radius(10.0)
        .align_center()
        .justify_center()
        .no_shrink()
        .bg(bg)
        .scale(scale)
        .child(row().size(20.0, 20.0).center().no_shrink().child(glyph))
        .child_if(expanded, || text(label, font(13.0, fg).lines(1)).grow(1.0).min_w(0.0).opacity(label_alpha))
}

fn divider<'a>() -> El<'a> {
    div().w_full().h(1.0).no_shrink().margin(10.0, 0.0, 10.0, 0.0).bg(border_subtle())
}

// one playlist or saved collection in the rail, its cover or a picked picture, else its first letter
pub(super) struct RailPlaylist {
    pub collection_id: CollectionId,
    pub name: String,
    pub art: Option<String>,
    menu_item: YTItem,
}

pub(super) fn rail_playlists(shell: &Shell) -> Vec<RailPlaylist> {
    let Some(snap) = shell.library.snapshot() else { return Vec::new() };
    let mine = snap.playlists.iter();
    let kept = snap.device_playlists.iter().filter(|p| p.in_my_playlists);
    let mut list: Vec<RailPlaylist> = mine
        .chain(kept)
        .map(|p| {
            // a picked picture is a path on disk; a drawn style key has no picture, so the songs' covers stand in
            let picked = p.cover.as_deref().filter(|c| std::path::Path::new(c).is_absolute()).map(str::to_string);
            RailPlaylist {
                collection_id: CollectionId::Playlist(p.id.clone()),
                name: p.name.clone(),
                art: picked.or_else(|| p.covers.first().cloned()),
                menu_item: crate::pages::library::playlist_item(&p.id, &p.name),
            }
        })
        .collect();
    list.extend(snap.saved_collections.iter().map(|c| {
        let picked = c.custom_cover.as_deref().filter(|p| std::path::Path::new(p).is_absolute()).map(str::to_string);
        RailPlaylist {
            collection_id: match c.kind {
                SavedCollectionKind::Playlist => CollectionId::Playlist(c.id.clone()),
                SavedCollectionKind::Album => CollectionId::Album(c.id.clone()),
            },
            name: c.title.clone(),
            art: picked.or_else(|| c.cover.clone()),
            menu_item: crate::pages::library::saved_item(c),
        }
    }));
    list
}

#[allow(clippy::too_many_arguments)]
fn playlist_button<'a>(ui: &mut Ui, me: Id, p: &RailPlaylist, art: Option<crate::gfx::ImageId>, open: bool, drop_drawn: bool, expanded: bool, label_alpha: f32) -> El<'a> {
    let h = hover(ui, me);
    let on_t = ui.active_t(me, open);
    let press = bounce(ui, me, 1.0, 0.96);
    let face = match art {
        Some(img) => image(img).size(34.0, 34.0).radius(8.0),
        None => {
            let letter: String = p.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into());
            row()
                .size(34.0, 34.0)
                .radius(8.0)
                .center()
                .bg(surface())
                .stroke(1.0, border_subtle())
                .child(text(letter, bold(13.0, Color::WHITE.with_alpha(0.84))))
        }
    };
    let face = face.stroke(1.5 * on_t, Color::WHITE.with_alpha(0.75 * on_t));
    let bg = if open && !drop_drawn {
        pill_active()
    } else if open {
        Color::TRANSPARENT
    } else {
        surface_hover().with_alpha(h * (1.0 - on_t))
    };
    row()
        .id(me)
        .w_full()
        .h(42.0)
        .px(if expanded { 5.0 } else { 0.0 })
        .gap(10.0)
        .radius(10.0)
        .align_center()
        .justify_center()
        .no_shrink()
        .bg(bg)
        .scale(press)
        .child(face)
        .child_if(expanded, || text_raw(p.name.clone(), font(13.0, text_secondary().lerp(text_color(), on_t.max(h))).lines(1)).grow(1.0).min_w(0.0).opacity(label_alpha))
}

fn liked_button<'a>(ui: &mut Ui, expanded: bool, label_alpha: f32) -> El<'a> {
    let me = id("rail-liked");
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.96);
    let badge = row()
        .size(34.0, 34.0)
        .radius(8.0)
        .center()
        .no_shrink()
        .bg(surface())
        .stroke(1.0, border_subtle())
        .child(icon("heartFilled", 15.0, text_color()));
    row()
        .id(me)
        .w_full()
        .h(42.0)
        .px(if expanded { 5.0 } else { 0.0 })
        .gap(10.0)
        .radius(10.0)
        .align_center()
        .justify_center()
        .no_shrink()
        .bg(surface_hover().with_alpha(h))
        .scale(press)
        .child(badge)
        .child_if(expanded, || text("Liked songs", font(13.0, text_secondary().lerp(text_color(), h)).lines(1)).grow(1.0).min_w(0.0).opacity(label_alpha))
}

fn new_button<'a>(ui: &mut Ui, expanded: bool, label_alpha: f32) -> El<'a> {
    let me = id("rail-new");
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.96);
    let plus_box = row()
        .size(34.0, 34.0)
        .radius(8.0)
        .center()
        .no_shrink()
        .bg(surface())
        .stroke(1.0, border_subtle())
        .child(icon("plus", 15.0, text_secondary().lerp(text_color(), h)));
    row()
        .id(me)
        .w_full()
        .h(42.0)
        .px(if expanded { 5.0 } else { 0.0 })
        .gap(10.0)
        .radius(10.0)
        .align_center()
        .justify_center()
        .no_shrink()
        .bg(surface_hover().with_alpha(h))
        .scale(press)
        .child(plus_box)
        .child_if(expanded, || text("New playlist", font(13.0, text_tertiary().lerp(text_color(), h)).lines(1)).grow(1.0).min_w(0.0).opacity(label_alpha))
}
