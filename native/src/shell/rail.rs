// the docked matte left rail, compact 60px by default and expandable to 216px with labels and pinned playlists

use super::profiles::RAIL_AVATAR;
use super::{Shell, Tab};
use crate::backend::{CollectionId, PlaylistEdit};
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::pages::Opened;
use crate::theme::{
    accent, bg, bold, border_subtle, font, mono, panel, panel_radius, pill_active, surface, surface_hover, text_color, text_secondary, text_tertiary,
};
use crate::ui::{col, div, droplet, icon, id, id_at, image, row, text, text_raw, DropletStyle, El, Id, Ui};
use crate::widgets::{bounce, hover, text_field, TextFieldOpts};
use natki_core::library::{PlaylistFolder, SavedCollectionKind};
use natki_core::youtube::models::YTItem;
use std::collections::HashSet;

// the natki mark at the top. the planet only fills the middle of its square, so it needs most of the 60px
pub(super) const MARK: f32 = 48.0;

#[derive(Default)]
pub(crate) struct RailFolderUi {
    pub creating: bool,
    pub renaming_id: Option<String>,
    pub draft: String,
    pub pending_playlist_id: Option<String>,
    pub focus_input: bool,
}

impl RailFolderUi {
    pub fn start_create(&mut self, initial_playlist_id: Option<String>) {
        self.creating = true;
        self.renaming_id = None;
        self.draft.clear();
        self.pending_playlist_id = initial_playlist_id;
        self.focus_input = true;
    }

    pub fn start_rename(&mut self, folder_id: String, current_name: String) {
        self.creating = false;
        self.pending_playlist_id = None;
        self.renaming_id = Some(folder_id);
        self.draft = current_name;
        self.focus_input = true;
    }

    pub fn cancel(&mut self) {
        self.creating = false;
        self.renaming_id = None;
        self.draft.clear();
        self.pending_playlist_id = None;
        self.focus_input = false;
    }
}

pub(super) fn sidebar(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, rect: Rect, expand_t: f32, seamless: bool) {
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
                .size(MARK, MARK)
                .no_shrink()
                .sensor(id("corner-logo-mark"))
                .child_if(!shell.launch_splash.hides_corner_logo() && !shell.onboarding.flying(), || crate::widgets::logo(MARK, 1.0)),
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
    let lib_drop_here = shell.song_drag.is_target_id(id("nav-library"));
    let lib_dwell = shell.song_drag.library_dwell_progress(ui.time());
    let mut lib_row = nav_row(ui, id("nav-library"), "Library", if shell.tab == Tab::Library { "libraryFilled" } else { "library" }, shell.tab == Tab::Library, nav_drop.active_drawn, RailLook { expanded, label_alpha });
    if lib_drop_here {
        lib_row = lib_row
            .stroke(1.5, crate::theme::accent())
            .child_if(lib_dwell > 0.01, || {
                div()
                    .absolute(None, None, Some(2.0), Some(6.0))
                    .h(2.5)
                    .w(((if expanded { 188.0 } else { 32.0 }) * lib_dwell).max(2.0))
                    .radius(2.0)
                    .bg(crate::theme::accent())
            });
    }
    let nav = col()
        .w_full()
        .gap(4.0)
        .child(nav_drop.layer)
        .child(nav_row(ui, id("nav-home"), "Home", if shell.tab == Tab::Home { "homeFilled" } else { "home" }, shell.tab == Tab::Home, nav_drop.active_drawn, RailLook { expanded, label_alpha }))
        .child(nav_row(ui, id("nav-search"), "Search", if shell.tab == Tab::Search { "searchFilled" } else { "search" }, shell.tab == Tab::Search, nav_drop.active_drawn, RailLook { expanded, label_alpha }))
        .child(lib_row)
        .child(nav_row(ui, id("nav-local"), "Local", if shell.tab == Tab::Local { "folderFilled" } else { "folder" }, shell.tab == Tab::Local, nav_drop.active_drawn, RailLook { expanded, label_alpha }));

    let showing = shell.pages.collection.get().map(|r| &r.opened.id).cloned();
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
        .child(liked_button(ui, expanded, label_alpha, shell.song_drag.is_target_id(id("rail-liked"))));

    if shell.song_drag.is_song_active() {
        shell.song_drag.register_target(id("nav-library"), super::song_drag::DropTarget::RailNavLibrary);
        shell.song_drag.register_target(id("rail-liked"), super::song_drag::DropTarget::RailLiked);
        shell.song_drag.register_target(id("rail-new"), super::song_drag::DropTarget::RailNewPlaylist);
    }

    let dragging_pl_id = shell.song_drag.dragged_playlist_id().map(str::to_string);
    let dragging_pl_reorderable = shell.song_drag.is_dragged_playlist_reorderable();
    let dragging_folder_id = shell.song_drag.dragged_folder_id().map(str::to_string);
    let dragging_song = shell.song_drag.is_song_active();
    let folders: Vec<PlaylistFolder> = shell
        .library
        .snapshot()
        .map(|s| s.playlist_folders.clone())
        .unwrap_or_default();

    let mut assigned: HashSet<String> = HashSet::new();
    let mut folder_members: Vec<(PlaylistFolder, Vec<(usize, &RailPlaylist)>)> = Vec::with_capacity(folders.len());
    for folder in folders {
        let mut members = Vec::new();
        for pid in &folder.playlist_ids {
            if let Some((idx, entry)) = entries.iter().enumerate().find(|(_, e)| &e.playlist_id == pid) {
                if assigned.insert(pid.clone()) {
                    members.push((idx, entry));
                }
            }
        }
        folder_members.push((folder, members));
    }
    let root_entries: Vec<(usize, &RailPlaylist)> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| !assigned.contains(&e.playlist_id))
        .collect();

    let mut to_open: Option<Opened> = None;
    let mut pending_edit: Option<PlaylistEdit> = None;
    let mut pending_folder_menu: Option<(String, String, Id)> = None;
    let mut pending_item_menu: Option<(YTItem, Id)> = None;
    let mut submit_rename: Option<(String, String)> = None;
    let mut submit_create: Option<(String, Option<String>)> = None;
    let mut cancel_folder_ui = false;
    let focus_input = std::mem::take(&mut shell.rail_folders.focus_input);
    let renaming_id_now = shell.rail_folders.renaming_id.clone();
    let creating_now = shell.rail_folders.creating;
    let pending_pl_now = shell.rail_folders.pending_playlist_id.clone();

    if (creating_now || renaming_id_now.is_some()) && ui.input.escape {
        cancel_folder_ui = true;
    }

    // Zen Browser-style collapsible playlist folders
    for (fi, (folder, members)) in folder_members.iter().enumerate() {
        let f_id = id_at("rail-folder", fi);
        let is_renaming = expanded && renaming_id_now.as_deref() == Some(folder.id.as_str());
        if !is_renaming {
            ui.register_folder_drag(f_id, &folder.id, &folder.name, members.len());
            if dragging_folder_id.is_some() && dragging_folder_id.as_deref() != Some(folder.id.as_str()) {
                shell.song_drag.register_target(
                    f_id,
                    super::song_drag::DropTarget::ReorderFolder {
                        onto_folder_id: folder.id.clone(),
                        tile_id: f_id,
                    },
                );
            } else if dragging_pl_reorderable || (dragging_song && folder.collapsed) {
                shell.song_drag.register_target(
                    f_id,
                    super::song_drag::DropTarget::FolderHeader {
                        folder_id: folder.id.clone(),
                        name: folder.name.clone(),
                        tile_id: f_id,
                        collapsed: folder.collapsed,
                    },
                );
            }
            if ui.clicked(f_id) {
                pending_edit = Some(PlaylistEdit::ToggleFolderCollapsed(folder.id.clone()));
            }
            if ui.context_clicked(f_id) {
                pending_folder_menu = Some((folder.id.clone(), folder.name.clone(), f_id));
            }
        }

        let open_t = ui.flag(
            id_at("rail-folder-open", fi),
            !folder.collapsed,
            if !folder.collapsed { 0.30 } else { 0.22 },
        );
        let folder_header = if is_renaming {
            let input_id = id("rail-folder-rename-input");
            if focus_input {
                ui.focus(input_id);
            }
            let (field, _edited, submitted) = text_field(
                ui,
                input_id,
                &mut shell.rail_folders.draft,
                TextFieldOpts {
                    placeholder: "Folder name...",
                    max_len: 48,
                    height: 36.0,
                    radius: 10.0,
                    px: 10.0,
                    font_size: 12.5,
                    icon: Some("folder"),
                    ..Default::default()
                },
            );
            if submitted {
                let name = shell.rail_folders.draft.trim().to_string();
                if !name.is_empty() {
                    submit_rename = Some((folder.id.clone(), name));
                } else {
                    cancel_folder_ui = true;
                }
            }
            field
        } else {
            let f_drop = shell.song_drag.is_target_id(f_id);
            let f_reorder = f_drop && dragging_folder_id.is_some();
            let f_accept = f_drop && !f_reorder;
            let f_dwell = shell.song_drag.folder_dwell_progress(&folder.id, ui.time());
            let mosaic: Vec<Option<crate::gfx::ImageId>> = if open_t < 0.999 && !members.is_empty() {
                members
                    .iter()
                    .take(4)
                    .map(|(_, e)| e.art.as_deref().and_then(|u| shell.covers(scene.scale()).get(u, 18.0, 18.0)))
                    .collect()
            } else {
                Vec::new()
            };
            folder_header_row(ui, f_id, FolderHeader {
                    name: &folder.name,
                    count: members.len(),
                    open_t,
                    accept_here: f_accept,
                    reorder_here: f_reorder,
                    dwell: f_dwell,
                    mosaic,
                }, RailLook { expanded, label_alpha })
        };

        let f_drop = shell.song_drag.is_target_id(f_id);
        let f_accept = f_drop && dragging_folder_id.is_none();
        let cap_bg = surface();
        let cap_border = border_subtle();
        let mut capsule = col()
            .w_full()
            .pad(3.0 * open_t, 2.0 * open_t, 4.0 * open_t, 2.0 * open_t)
            .gap(4.0 * open_t)
            .radius(10.0 + 4.0 * open_t)
            .bg(cap_bg.with_alpha(cap_bg.a * open_t))
            .stroke(
                if open_t > 0.01 || f_accept { 1.0 } else { 0.0 },
                if f_accept { accent() } else { cap_border.with_alpha(cap_border.a * open_t) },
            )
            .child(folder_header);

        if open_t > 0.001 {
            let mut members_col = col().w_full().gap(4.0);
            let content_h = if members.is_empty() {
                if expanded {
                    members_col = members_col.child(
                        row()
                            .h(30.0)
                            .px(10.0)
                            .align_center()
                            .child(text("Drop playlists here", font(11.5, text_tertiary()).lines(1)).opacity(label_alpha)),
                    );
                    30.0
                } else {
                    0.0
                }
            } else {
                for (i, entry) in members {
                    let me = id_at("rail-playlist", *i);
                    if !folder.collapsed {
                        ui.register_playlist_drag(me, &entry.playlist_id, &entry.name, entry.art.as_deref(), entry.reorderable);
                        if dragging_song {
                            if let Some(pid) = &entry.writable_playlist_id {
                                shell.song_drag.register_target(
                                    me,
                                    super::song_drag::DropTarget::RailPlaylist {
                                        playlist_id: pid.clone(),
                                        name: entry.name.clone(),
                                        tile_id: me,
                                    },
                                );
                            }
                        } else if dragging_pl_reorderable && entry.reorderable && dragging_pl_id.as_deref() != Some(entry.playlist_id.as_str()) {
                            let frac = pointer_fraction_y(ui, me);
                            shell.song_drag.register_target(
                                me,
                                super::song_drag::DropTarget::SidebarPlaylistSlot {
                                    onto_id: entry.playlist_id.clone(),
                                    folder_id: Some(folder.id.clone()),
                                    after: frac >= 0.50,
                                    tile_id: me,
                                },
                            );
                        }
                        if ui.clicked(me) {
                            to_open = Some(Opened {
                                id: entry.collection_id.clone(),
                                title: entry.name.clone(),
                                cover: entry.art.clone(),
                            });
                        }
                        if ui.context_clicked(me) {
                            pending_item_menu = Some((entry.menu_item.clone(), me));
                        }
                    }
                    let art = entry.art.as_deref().and_then(|u| shell.covers(scene.scale()).get(u, 34.0, 34.0));
                    let drop_vis = if folder.collapsed {
                        super::song_drag::SidebarDropVisual::None
                    } else {
                        shell.song_drag.sidebar_drop_visual(me)
                    };
                    members_col = members_col.child(playlist_button(ui, me, PlaylistButton { p: entry, art, open: showing.as_ref() == Some(&entry.collection_id), drop_drawn: pl_drop.active_drawn, drop_vis }, RailLook { expanded, label_alpha }));
                }
                members.len() as f32 * 42.0 + members.len().saturating_sub(1) as f32 * 4.0
            };
            if content_h > 0.0 {
                capsule = capsule.child(
                    div()
                        .w_full()
                        .h(content_h * open_t)
                        .clip()
                        .opacity(open_t)
                        .child(members_col.offset(0.0, -8.0 * (1.0 - open_t))),
                );
            }
        }
        playlists = playlists.child(capsule);
    }

    // ungrouped root playlists (Discord 3-zone drag: top edge = insert above, center = group into new folder, bottom edge = insert below)
    for (i, entry) in root_entries {
        let me = id_at("rail-playlist", i);
        ui.register_playlist_drag(me, &entry.playlist_id, &entry.name, entry.art.as_deref(), entry.reorderable);
        if dragging_song {
            if let Some(pid) = &entry.writable_playlist_id {
                shell.song_drag.register_target(
                    me,
                    super::song_drag::DropTarget::RailPlaylist {
                        playlist_id: pid.clone(),
                        name: entry.name.clone(),
                        tile_id: me,
                    },
                );
            }
        } else if dragging_pl_reorderable && entry.reorderable && dragging_pl_id.as_deref() != Some(entry.playlist_id.as_str()) {
            let frac = pointer_fraction_y(ui, me);
            let target = if frac < 0.28 {
                super::song_drag::DropTarget::SidebarPlaylistSlot {
                    onto_id: entry.playlist_id.clone(),
                    folder_id: None,
                    after: false,
                    tile_id: me,
                }
            } else if frac > 0.72 {
                super::song_drag::DropTarget::SidebarPlaylistSlot {
                    onto_id: entry.playlist_id.clone(),
                    folder_id: None,
                    after: true,
                    tile_id: me,
                }
            } else {
                super::song_drag::DropTarget::GroupIntoNewFolder {
                    with_id: entry.playlist_id.clone(),
                    tile_id: me,
                }
            };
            shell.song_drag.register_target(me, target);
        }
        if ui.clicked(me) {
            to_open = Some(Opened {
                id: entry.collection_id.clone(),
                title: entry.name.clone(),
                cover: entry.art.clone(),
            });
        }
        if ui.context_clicked(me) {
            pending_item_menu = Some((entry.menu_item.clone(), me));
        }
        let art = entry.art.as_deref().and_then(|u| shell.covers(scene.scale()).get(u, 34.0, 34.0));
        let drop_vis = shell.song_drag.sidebar_drop_visual(me);
        playlists = playlists.child(playlist_button(ui, me, PlaylistButton { p: entry, art, open: showing.as_ref() == Some(&entry.collection_id), drop_drawn: pl_drop.active_drawn, drop_vis }, RailLook { expanded, label_alpha }));
    }

    if creating_now && expanded {
        let input_id = id("rail-folder-create-input");
        if focus_input {
            ui.focus(input_id);
        }
        let (field, _edited, submitted) = text_field(
            ui,
            input_id,
            &mut shell.rail_folders.draft,
            TextFieldOpts {
                placeholder: "Folder name...",
                max_len: 48,
                height: 36.0,
                radius: 10.0,
                px: 10.0,
                font_size: 12.5,
                icon: Some("folder"),
                ..Default::default()
            },
        );
        if submitted {
            let name = shell.rail_folders.draft.trim().to_string();
            if !name.is_empty() {
                submit_create = Some((name, pending_pl_now));
            } else {
                cancel_folder_ui = true;
            }
        }
        playlists = playlists.child(field);
    }

    let playlists = col().grow(1.0).min_h(0.0).w_full().clip().child(pl_drop.layer).child(
        playlists.child(new_button(ui, expanded, label_alpha, shell.song_drag.is_target_id(id("rail-new"))).w_full()),
    );

    if cancel_folder_ui {
        shell.rail_folders.cancel();
    }
    if let Some((fid, name)) = submit_rename {
        shell.rail_folders.cancel();
        shell.backend.playlist(PlaylistEdit::RenameFolder { id: fid, name });
    }
    if let Some((name, init_pid)) = submit_create {
        shell.rail_folders.cancel();
        let folder_id = natki_core::library::new_playlist_id();
        let playlist_ids = init_pid.into_iter().collect();
        shell.backend.playlist(PlaylistEdit::CreateFolder { id: folder_id, name, playlist_ids });
    }
    if let Some(edit) = pending_edit {
        shell.backend.playlist(edit);
    }
    if let Some((fid, fname, anchor)) = pending_folder_menu {
        super::sheet::open_folder(shell, fid, fname, anchor);
    }
    if let Some((item, anchor)) = pending_item_menu {
        super::sheet::open_item(shell, item, anchor, None);
    }
    if let Some(opened) = to_open {
        shell.open(opened, None);
    }

    let sync = id("rail-sync");
    let whats_new = id("rail-whats-new");
    let gear = id("rail-settings");
    let cmd = id("rail-cmd");
    let sync_on = shell.sync_page_open();
    let sync_busy = shell.accounts.syncing();
    let whats_new_on = shell.tour.tour_open;
    let gear_on = shell.settings_ui.open;
    let cmd_on = shell.palette_ui.open;
    let active_footer_id = if cmd_on {
        Some(cmd)
    } else if gear_on {
        Some(gear)
    } else if sync_on {
        Some(sync)
    } else if whats_new_on {
        Some(whats_new)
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
        .child_if(expanded && sync_busy, || div().size(6.0, 6.0).radius(3.0).no_shrink().bg(accent()).opacity(label_alpha));

    let whats_new_lit = hover(ui, whats_new);
    let whats_new_on_t = ui.active_t(whats_new, whats_new_on);
    let whats_new_press = bounce(ui, whats_new, 1.0, 0.95);
    let whats_new_fg = text_secondary().lerp(text_color(), whats_new_on_t.max(whats_new_lit));
    let whats_new_btn = footer_row(whats_new, RailLook { expanded, label_alpha }, foot_bg(whats_new, whats_new_on, whats_new_lit, whats_new_on_t), whats_new_press, icon("info", 16.0, whats_new_fg), "What's new", whats_new_fg);

    let gear_lit = hover(ui, gear);
    let gear_on_t = ui.active_t(gear, gear_on);
    let gear_press = bounce(ui, gear, 1.0, 0.95);
    let gear_fg = text_secondary().lerp(text_color(), gear_on_t.max(gear_lit));
    let gear_btn = footer_row(gear, RailLook { expanded, label_alpha }, foot_bg(gear, gear_on, gear_lit, gear_on_t), gear_press, icon("settings", 16.0, gear_fg), "Settings", gear_fg);

    let profile = id("rail-profile");
    let profile_lit = hover(ui, profile);
    let profile_press = bounce(ui, profile, 1.0, 0.95);
    let profile_name = super::settings_prefs::profile_name(&shell.settings);
    let profile_label = if profile_name.is_empty() { crate::i18n::tr_str("Profile").to_string() } else { profile_name };
    let avatar = match shell.profiles.avatar_small_tex {
        Some(tex) => image(tex).size(RAIL_AVATAR, RAIL_AVATAR).radius(RAIL_AVATAR / 2.0),
        None => row()
            .size(RAIL_AVATAR, RAIL_AVATAR)
            .radius(RAIL_AVATAR / 2.0)
            .center()
            .bg(surface())
            .stroke(1.0, border_subtle())
            .child(icon("profile", 13.0, text_color())),
    };
    let profile_btn = row()
        .id(profile)
        .w_full()
        .h(36.0)
        // the photo's middle and the name line up with the icons and labels above
        .px(if expanded { 6.0 } else { 0.0 })
        .gap(6.0)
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
    let cmd_btn = footer_row(cmd, RailLook { expanded, label_alpha }, foot_bg(cmd, cmd_on, cmd_lit, cmd_on_t), cmd_press, icon("search", 16.0, cmd_fg), "Commands", cmd_fg);

    let footer = col().w_full().gap(4.0).child(foot_drop.layer).child(cmd_btn).child(sync_btn).child(whats_new_btn).child(gear_btn).child(profile_btn);

    let mut rail = col()
        .w_full()
        .h_full()
        .pad(top_pad, 8.0, 10.0, 8.0)
        .radius(if seamless { 0.0 } else { panel_radius() })
        .bg(if seamless { bg().lerp(panel(), 0.45) } else { panel() })
        .clip()
        .child(header)
        .child(divider())
        .child(nav)
        .child(divider())
        .child(playlists)
        .child(divider())
        .child(footer);
    if !seamless {
        rail = rail.stroke(1.0, border_subtle());
    }
    ui.render(scene, text_system, rail, rect);
    if seamless {
        scene.fill(Rect::new(rect.right() - 1.0, rect.y, 1.0, rect.h), 0.0, border_subtle());
    }
}

// how far open the rail is, the same for every row in it
#[derive(Clone, Copy)]
struct RailLook {
    expanded: bool,
    label_alpha: f32,
}

fn nav_row<'a>(ui: &mut Ui, me: Id, label: &'static str, glyph: &'static str, selected: bool, drop_drawn: bool, rail: RailLook) -> El<'a> {
    let RailLook { expanded, label_alpha } = rail;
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

fn footer_row<'a>(me: Id, rail: RailLook, bg: Color, scale: f32, glyph: El<'a>, label: &'static str, fg: Color) -> El<'a> {
    let RailLook { expanded, label_alpha } = rail;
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
    pub playlist_id: String,
    pub name: String,
    pub art: Option<String>,
    pub writable_playlist_id: Option<String>,
    pub reorderable: bool,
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
                playlist_id: p.id.clone(),
                name: p.name.clone(),
                art: picked.or_else(|| p.covers.first().cloned()),
                writable_playlist_id: p.device_id.is_none().then(|| p.id.clone()),
                reorderable: p.device_id.is_none(),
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
            playlist_id: c.id.clone(),
            name: c.title.clone(),
            art: picked.or_else(|| c.cover.clone()),
            writable_playlist_id: None,
            reorderable: true,
            menu_item: crate::pages::library::saved_item(c),
        }
    }));
    list
}

fn pointer_fraction_y(ui: &Ui, me: Id) -> f32 {
    match (ui.input.pointer, ui.rect(me)) {
        (Some((_, py)), Some(r)) if r.h > 0.0 => ((py - r.y) / r.h).clamp(0.0, 1.0),
        _ => 0.5,
    }
}

// a playlist in the rail, and what a song held over it does to it
struct PlaylistButton<'s> {
    p: &'s RailPlaylist,
    art: Option<crate::gfx::ImageId>,
    open: bool,
    drop_drawn: bool,
    drop_vis: super::song_drag::SidebarDropVisual,
}

fn playlist_button<'a>(ui: &mut Ui, me: Id, row_state: PlaylistButton<'_>, rail: RailLook) -> El<'a> {
    let RailLook { expanded, label_alpha } = rail;
    let PlaylistButton { p, art, open, drop_drawn, drop_vis } = row_state;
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
    let lit_inside = matches!(drop_vis, super::song_drag::SidebarDropVisual::SongInside | super::song_drag::SidebarDropVisual::GroupFolder);
    let bg = if lit_inside || (open && !drop_drawn) {
        pill_active()
    } else if open {
        Color::TRANSPARENT
    } else {
        surface_hover().with_alpha(h * (1.0 - on_t))
    };
    let mut r = row()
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
        .scale(match drop_vis {
            super::song_drag::SidebarDropVisual::GroupFolder => 1.03,
            super::song_drag::SidebarDropVisual::SongInside => 1.02,
            _ => press,
        })
        .child(face)
        .child_if(expanded, || text_raw(p.name.clone(), font(13.0, text_secondary().lerp(text_color(), on_t.max(h))).lines(1)).grow(1.0).min_w(0.0).opacity(label_alpha));
    match drop_vis {
        super::song_drag::SidebarDropVisual::SongInside => r = r.stroke(1.5, accent()),
        super::song_drag::SidebarDropVisual::GroupFolder => r = r.stroke(2.0, accent()),
        super::song_drag::SidebarDropVisual::InsertAbove => {
            r = r.child(
                div()
                    .absolute(Some(0.0), Some(4.0), None, Some(4.0))
                    .h(2.5)
                    .radius(2.0)
                    .bg(accent()),
            );
        }
        super::song_drag::SidebarDropVisual::InsertBelow => {
            r = r.child(
                div()
                    .absolute(None, Some(4.0), Some(0.0), Some(4.0))
                    .h(2.5)
                    .radius(2.0)
                    .bg(accent()),
            );
        }
        super::song_drag::SidebarDropVisual::None => {}
    }
    r
}

fn liked_button<'a>(ui: &mut Ui, expanded: bool, label_alpha: f32, drop_here: bool) -> El<'a> {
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
        .child(icon("heartFilled", 15.0, if drop_here { crate::theme::accent() } else { text_color() }));
    let mut r = row()
        .id(me)
        .w_full()
        .h(42.0)
        .px(if expanded { 5.0 } else { 0.0 })
        .gap(10.0)
        .radius(10.0)
        .align_center()
        .justify_center()
        .no_shrink()
        .bg(if drop_here { pill_active() } else { surface_hover().with_alpha(h) })
        .scale(if drop_here { 1.02 } else { press })
        .child(badge)
        .child_if(expanded, || text("Liked songs", font(13.0, text_secondary().lerp(text_color(), h)).lines(1)).grow(1.0).min_w(0.0).opacity(label_alpha));
    if drop_here {
        r = r.stroke(1.5, crate::theme::accent());
    }
    r
}

fn new_button<'a>(ui: &mut Ui, expanded: bool, label_alpha: f32, drop_here: bool) -> El<'a> {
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
        .child(icon("plus", 15.0, if drop_here { crate::theme::accent() } else { text_secondary().lerp(text_color(), h) }));
    let mut r = row()
        .id(me)
        .h(42.0)
        .px(if expanded { 5.0 } else { 0.0 })
        .gap(10.0)
        .radius(10.0)
        .align_center()
        .justify_center()
        .no_shrink()
        .bg(if drop_here { pill_active() } else { surface_hover().with_alpha(h) })
        .scale(if drop_here { 1.02 } else { press })
        .child(plus_box)
        .child_if(expanded, || text("New playlist", font(13.0, text_tertiary().lerp(text_color(), h)).lines(1)).grow(1.0).min_w(0.0).opacity(label_alpha));
    if drop_here {
        r = r.stroke(1.5, crate::theme::accent());
    }
    r
}

// a folder in the rail, and what a playlist held over it does to it
struct FolderHeader<'s> {
    name: &'s str,
    count: usize,
    open_t: f32,
    accept_here: bool,
    reorder_here: bool,
    dwell: f32,
    mosaic: Vec<Option<crate::gfx::ImageId>>,
}

fn folder_header_row<'a>(ui: &mut Ui, me: Id, folder: FolderHeader<'_>, rail: RailLook) -> El<'a> {
    let RailLook { expanded, label_alpha } = rail;
    let FolderHeader { name, count, open_t, accept_here, reorder_here, dwell, mosaic } = folder;
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.96);
    let open_fg = text_secondary().lerp(accent(), open_t).lerp(text_color(), h * (1.0 - open_t));
    let badge = if !mosaic.is_empty() {
        let cell = |img: Option<crate::gfx::ImageId>| match img {
            Some(tex) => image(tex).size(13.0, 13.0).radius(3.5).no_shrink(),
            None => div().size(13.0, 13.0).radius(3.5).no_shrink().bg(surface_hover()),
        };
        let mut cells = mosaic.into_iter();
        let c0 = cells.next();
        let c1 = cells.next();
        let c2 = cells.next();
        let c3 = cells.next();
        let mosaic_layer = col()
            .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .p(3.0)
            .gap(2.0)
            .opacity(1.0 - open_t)
            .scale(0.82 + 0.18 * (1.0 - open_t))
            .child(
                row()
                    .gap(2.0)
                    .child_opt(c0.map(cell))
                    .child_opt(c1.map(cell)),
            )
            .child(
                row()
                    .gap(2.0)
                    .child_opt(c2.map(cell))
                    .child_opt(c3.map(cell)),
            );
        let folder_layer = row()
            .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .opacity(open_t)
            .scale(0.72 + 0.28 * open_t)
            .child(icon("folderFilled", 15.0, if accept_here { accent() } else { open_fg }));
        let badge_border = border_subtle();
        div()
            .size(34.0, 34.0)
            .radius(10.0)
            .no_shrink()
            .clip()
            .bg(surface().lerp(surface_hover(), open_t * 0.4))
            .stroke(1.0, badge_border.with_alpha(badge_border.a * (1.0 - open_t)))
            .child_if(open_t < 0.999, || mosaic_layer)
            .child_if(open_t > 0.001, || folder_layer)
    } else {
        let closed_layer = row()
            .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .opacity(1.0 - open_t)
            .child(icon("folder", 15.0, if accept_here { accent() } else { text_secondary().lerp(text_color(), h) }));
        let open_layer = row()
            .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .center()
            .opacity(open_t)
            .scale(0.82 + 0.18 * open_t)
            .child(icon("folderFilled", 15.0, accent()));
        let badge_border = border_subtle();
        div()
            .size(34.0, 34.0)
            .radius(10.0)
            .no_shrink()
            .bg(surface().lerp(surface_hover(), open_t * 0.4))
            .stroke(1.0, badge_border.with_alpha(badge_border.a * (1.0 - open_t)))
            .child_if(open_t < 0.999, || closed_layer)
            .child_if(open_t > 0.001, || open_layer)
    };
    let toggle_glyph = div()
        .size(14.0, 14.0)
        .no_shrink()
        .opacity(label_alpha)
        .child_if(open_t < 0.999, || {
            row()
                .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .opacity(1.0 - open_t)
                .child(icon("chevron", 12.0, text_tertiary().lerp(text_color(), h)))
        })
        .child_if(open_t > 0.001, || {
            row()
                .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .opacity(open_t)
                .child(icon("expand", 11.0, accent()))
        });
    let mut r = row()
        .id(me)
        .w_full()
        .h(42.0 - 4.0 * open_t)
        .px(if expanded { 5.0 } else { 0.0 })
        .gap(8.0)
        .radius(10.0)
        .align_center()
        .justify_center()
        .no_shrink()
        .bg(if accept_here { pill_active() } else { surface_hover().with_alpha(h) })
        .scale(if accept_here { 1.02 } else { press })
        .child(badge)
        .child_if(expanded, || {
            text_raw(name.to_string(), bold(12.5, text_color().lerp(accent(), if accept_here { 1.0 } else { 0.0 })).lines(1))
                .grow(1.0)
                .min_w(0.0)
                .opacity(label_alpha)
        })
        .child_if(expanded, || {
            row()
                .gap(4.0)
                .align_center()
                .no_shrink()
                .child(
                    text_raw(count.to_string(), mono(10.5, text_tertiary()).lines(1))
                        .no_shrink()
                        .opacity(label_alpha),
                )
                .child(toggle_glyph)
        });
    if accept_here {
        r = r.stroke(1.5, accent());
        if dwell > 0.01 {
            r = r.child(
                div()
                    .absolute(None, None, Some(2.0), Some(6.0))
                    .h(2.5)
                    .w(((if expanded { 188.0 } else { 32.0 }) * dwell).max(2.0))
                    .radius(2.0)
                    .bg(accent()),
            );
        }
    }
    if reorder_here {
        r = r.child(
            div()
                .absolute(Some(0.0), Some(4.0), None, Some(4.0))
                .h(2.5)
                .radius(2.0)
                .bg(accent()),
        );
    }
    r
}
