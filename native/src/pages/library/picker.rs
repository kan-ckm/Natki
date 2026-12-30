// the sheet a playlist's cover, pin and delete sit in

use super::*;

pub(super) fn cover_picker<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    args: CoverPickerArgs<'a>,
    action: &mut LibraryAction,
) -> El<'a> {
    let CoverPickerArgs { frame, item, choice, open, delete_armed } = args;
    let pin = id("cover-picker-pin");
    let delete = id("cover-picker-delete");
    if ui.clicked(pin) {
        *action = LibraryAction::TogglePin(item.id.to_string());
    }
    if ui.clicked(delete) {
        *action = match item.saved_kind {
            Some(kind) => LibraryAction::RemoveSaved { id: item.id.to_string(), kind },
            None => LibraryAction::Delete(item.id.to_string()),
        };
    }
    let scrim = id("cover-picker-scrim");
    let close = id("cover-picker-close");
    let pick_picture = id("cover-picker-file");
    let clear_cover = id("cover-picker-clear");

    if ui.clicked(scrim) || ui.clicked(close) {
        *action = LibraryAction::ClosePicker;
    }
    if ui.clicked(pick_picture) {
        *action = LibraryAction::PickPicture { playlist_id: item.id.to_string() };
    }
    if ui.clicked(clear_cover) {
        *action = LibraryAction::SetCover { playlist_id: item.id.to_string(), cover: None };
    }

    let anchor = ui.rect(item.anchor_more).or_else(|| ui.rect(item.anchor_tile));
    let bounds = ui.rect(id("library"));
    let view_w = bounds.map_or(frame.width, |r| r.w);
    let view_h = bounds.map_or(720.0, |r| r.h);
    let (left, top) = match anchor {
        Some(r) => {
            let x = (r.right() - PICKER_W).clamp(16.0, (view_w - PICKER_W - 16.0).max(16.0));
            let y = (r.bottom() + 8.0).clamp(84.0, (view_h - PICKER_EST_H - 20.0).max(84.0));
            (x, y)
        }
        None => (((view_w - PICKER_W) * 0.5).max(16.0), 120.0),
    };

    let heading_label = match item.saved_kind {
        Some(SavedCollectionKind::Album) => "Album cover",
        _ => "Playlist cover",
    };
    let close_h = hover(ui, close);
    let head = row()
        .justify_between()
        .gap(8.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(heading_label, bold(15.0, text_color()).lines(1)))
                .child(text_raw(item.title, font(12.0, text_secondary()).lines(1)).margin(1.0, 0.0, 0.0, 0.0)),
        )
        .child(
            row()
                .id(close)
                .size(28.0, 28.0)
                .radius(14.0)
                .center()
                .bg(surface().lerp(surface_hover(), close_h))
                .child(icon("close", 12.0, text_secondary().lerp(text_color(), close_h))),
        );

    let mut grid = row().wrap().gap(PREVIEW_GAP);
    for (s_idx, style) in CoverStyle::ALL.into_iter().enumerate() {
        let preview_id = id_at("cover-style", s_idx);
        let selected = matches!(choice, Some(CoverChoice::Generated(s)) if *s == style);
        let press = bounce(ui, preview_id, 1.02, 0.96);
        if ui.clicked(preview_id) {
            *action = LibraryAction::SetCover {
                playlist_id: item.id.to_string(),
                cover: Some(style.key().to_string()),
            };
        }
        let sel_t = ui.active_t(preview_id, selected);
        let art = Art::Generated { style, title: item.title, seed: item.id, artwork: item.top_art };
        let preview = artwork::artwork(covers, art, Shape::Rounded(12.0), PREVIEW_SIZE, PREVIEW_SIZE)
            .stroke(0.75 + 1.25 * sel_t, border_subtle().lerp(accent(), sel_t));
        grid = grid.child(
            col()
                .id(preview_id)
                .w(PREVIEW_SIZE)
                .gap(5.0)
                .scale(press)
                .child(preview)
                .child(text(style_label(style), font(11.5, text_secondary().lerp(text_color(), sel_t)).lines(1))),
        );
    }

    let using_picked = matches!(choice, Some(CoverChoice::Picked(_)));
    let using_default = choice.is_none();
    let default_label = if item.saved_kind.is_some() { "Use original cover" } else { "Use the songs' covers" };
    let remove_label = match (item.saved_kind, delete_armed) {
        (Some(_), true) => "Press again to remove",
        (Some(_), false) => "Remove from library",
        (None, true) => "Press again to delete",
        (None, false) => "Delete playlist",
    };
    let actions = col()
        .radius(14.0)
        .bg(surface())
        .clip()
        .child(picker_row(ui, pick_picture, "album", "Choose a picture…", using_picked))
        .child(div().h(1.0).w_full().bg(border_subtle()))
        .child(picker_row(ui, clear_cover, "music", default_label, using_default))
        .child(div().h(1.0).w_full().bg(border_subtle()))
        .child(picker_row(ui, pin, "pin", if item.is_pinned { "Unpin" } else { "Pin to the top" }, false))
        .child(div().h(1.0).w_full().bg(border_subtle()))
        .child(picker_row(ui, delete, "close", remove_label, delete_armed));

    let panel = col()
        .absolute(Some(top), None, None, Some(left))
        .w(PICKER_W)
        .p(PICKER_PAD)
        .gap(12.0)
        .radius(16.0)
        .bg(panel())
        .stroke(1.0, border_glass())
        .shadow(16.0, 40.0, Color::BLACK.with_alpha(0.5))
        .opacity(open)
        .scale(0.95 + 0.05 * open)
        .child(head)
        .child(grid)
        .child(actions);

    div()
        .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(div().id(scrim).absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).bg(Color::BLACK.with_alpha(0.32 * open)))
        .child(panel)
}

pub(super) fn picker_row<'a>(ui: &mut Ui, me: crate::ui::Id, glyph: &'static str, label: &'static str, active: bool) -> El<'a> {
    let lit = hover(ui, me);
    let act_t = ui.active_t(me, active);
    row()
        .id(me)
        .h(PICKER_ROW_H)
        .px(12.0)
        .gap(10.0)
        .align_center()
        .bg(surface_hover().with_alpha(lit).lerp(pill_active(), act_t))
        .child(icon(glyph, 16.0, text_secondary().lerp(text_color(), act_t.max(lit))))
        .child(text(label, font(13.5, text_color())).grow(1.0).min_w(0.0))
        .child_if(act_t > 0.01, || icon("check", 14.0, accent().with_alpha(act_t)))
}

pub(super) fn style_label(style: CoverStyle) -> &'static str {
    match style {
        CoverStyle::GradientTop => "Gradient",
        CoverStyle::GradientBottom => "Title below",
        CoverStyle::Bloom => "Bloom",
        CoverStyle::Backdrop => "Backdrop",
    }
}
