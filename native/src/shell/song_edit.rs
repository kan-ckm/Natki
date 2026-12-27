// manual per-song metadata/cover/video override editor rendered inside the shared action sheet

use super::settings::toggle_row;
use super::Shell;
use crate::theme::{accent, accent_ink, bold, font, surface, surface_hover, text_color, text_secondary};
use crate::ui::{col, div, icon, id, row, text, El, Ui};
use crate::widgets::{bounce, hover, text_field, TextFieldOpts};
use natki_core::library::SongEdit;
use natki_core::youtube::models::SongItem;

#[derive(Default)]
pub(crate) struct SongEditDraft {
    pub song_id: Option<String>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover: String,
    pub video_id: String,
    pub no_video: bool,
}

impl SongEditDraft {
    pub fn prepare(&mut self, song: &SongItem, existing: Option<&SongEdit>) {
        if self.song_id.as_deref() == Some(song.id.as_str()) {
            return;
        }
        self.song_id = Some(song.id.clone());
        let ed = existing.cloned().unwrap_or_default();
        self.title = ed.title.unwrap_or_default();
        self.artist = ed.artist.unwrap_or_default();
        self.album = ed.album.unwrap_or_default();
        self.cover = ed.cover.unwrap_or_default();
        self.video_id = ed.video_id.unwrap_or_default();
        self.no_video = ed.no_video;
    }

    pub fn clear(&mut self) {
        self.song_id = None;
    }

    pub fn to_edit(&self) -> SongEdit {
        SongEdit {
            title: Some(self.title.clone()),
            artist: Some(self.artist.clone()),
            album: Some(self.album.clone()),
            cover: Some(self.cover.clone()),
            video_id: Some(self.video_id.clone()),
            no_video: self.no_video,
        }
        .normalized()
    }
}

pub(super) fn clicks(shell: &mut Shell, ui: &Ui, song: &SongItem) {
    if ui.clicked(id("sheet-back")) {
        shell.song_edit_ui.clear();
        shell.sheet.step_back();
        return;
    }
    if ui.clicked(id("se-browse")) {
        shell.backend.pick_cover_image(song.id.clone());
        return;
    }
    if ui.clicked(id("se-reset")) {
        shell.set_song_edit(song.id.clone(), None);
        shell.song_edit_ui.clear();
        shell.sheet.step_back();
        shell.toast("Reset song edits.".into());
        return;
    }
    if ui.clicked(id("se-save")) {
        let edit = shell.song_edit_ui.to_edit();
        let passed = if edit.is_empty() { None } else { Some(edit) };
        shell.set_song_edit(song.id.clone(), passed);
        shell.song_edit_ui.clear();
        shell.sheet.step_back();
        shell.toast("Saved song details.".into());
    }
}

pub(super) fn build<'a>(shell: &mut Shell, ui: &mut Ui, song: &SongItem) -> (Vec<El<'a>>, f32) {
    let existing = shell.song_edits.get(&song.id).cloned();
    shell.song_edit_ui.prepare(song, existing.as_ref());

    let head = row()
        .w_full()
        .h(40.0)
        .align_center()
        .gap(6.0)
        .child(
            row()
                .id(id("sheet-back"))
                .size(32.0, 32.0)
                .radius(16.0)
                .center()
                .bg(surface_hover().with_alpha(hover(ui, id("sheet-back"))))
                .scale(bounce(ui, id("sheet-back"), 1.0, 0.92))
                .child(icon("arrowLeft", 16.0, text_color())),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text("Edit song", bold(14.5, text_color()).lines(1)))
                .child(text(song.title.clone(), font(11.5, text_secondary()).lines(1))),
        );

    let field_opts = |placeholder: &'static str| TextFieldOpts {
        placeholder,
        max_len: 180,
        height: 34.0,
        radius: 10.0,
        font_size: 12.5,
        ..TextFieldOpts::default()
    };

    let (title_el, _, _) = text_field(ui, id("se-title"), &mut shell.song_edit_ui.title, field_opts("Keep original title"));
    let (artist_el, _, _) = text_field(ui, id("se-artist"), &mut shell.song_edit_ui.artist, field_opts("Keep original artist"));
    let (album_el, _, _) = text_field(ui, id("se-album"), &mut shell.song_edit_ui.album, field_opts("Keep original album"));
    let (cover_el, _, _) = text_field(ui, id("se-cover"), &mut shell.song_edit_ui.cover, field_opts("Image URL or file path"));
    let (vid_el, _, _) = text_field(ui, id("se-video"), &mut shell.song_edit_ui.video_id, field_opts("YouTube video ID"));

    let (no_vid_row, flip_no_vid) = toggle_row(ui, id("se-novid"), Some("play"), "Disable video", shell.song_edit_ui.no_video);
    if flip_no_vid {
        shell.song_edit_ui.no_video = !shell.song_edit_ui.no_video;
    }

    let browse_id = id("se-browse");
    let browse_btn = row()
        .id(browse_id)
        .h(34.0)
        .px(10.0)
        .radius(10.0)
        .center()
        .no_shrink()
        .bg(surface_hover().with_alpha(0.75 + 0.25 * hover(ui, browse_id)))
        .scale(bounce(ui, browse_id, 1.02, 0.95))
        .child(text("Browse", bold(11.5, text_color())));

    let labeled = |label: &'static str, input: El<'a>| -> El<'a> {
        col().w_full().gap(4.0).child(text(label, bold(11.5, text_secondary()))).child(input)
    };

    let fields = col()
        .w_full()
        .p(12.0)
        .gap(10.0)
        .radius(14.0)
        .bg(surface())
        .child(labeled("Title", title_el))
        .child(labeled("Artist", artist_el))
        .child(labeled("Album", album_el))
        .child(labeled("Cover art", row().w_full().gap(6.0).child(div().grow(1.0).min_w(0.0).child(cover_el)).child(browse_btn)))
        .child(labeled("Music video", vid_el).opacity(if shell.song_edit_ui.no_video { 0.4 } else { 1.0 }))
        .child(no_vid_row);

    let save_id = id("se-save");
    let reset_id = id("se-reset");
    let has_saved = existing.is_some();
    let actions = row()
        .w_full()
        .gap(8.0)
        .child(
            row()
                .id(reset_id)
                .grow(1.0)
                .h(36.0)
                .radius(12.0)
                .center()
                .bg(surface_hover().with_alpha(0.75 + 0.25 * hover(ui, reset_id)))
                .scale(bounce(ui, reset_id, 1.01, 0.96))
                .opacity(if has_saved { 1.0 } else { 0.45 })
                .child(text("Reset", bold(12.5, text_color()))),
        )
        .child(
            row()
                .id(save_id)
                .grow(1.0)
                .h(36.0)
                .radius(12.0)
                .center()
                .bg(accent().with_alpha(0.90 + 0.10 * hover(ui, save_id)))
                .scale(bounce(ui, save_id, 1.01, 0.96))
                .child(text("Save", bold(12.5, accent_ink()))),
        );

    (vec![head, fields, actions], 470.0)
}
