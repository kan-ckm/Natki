// what the library remembers about single songs, mirrored here so a frame never asks for it

use natki_core::library::{LibrarySnapshot, SongEdit, SongTuning};
use natki_core::youtube::models::SongItem;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(crate) struct SongNotes {
    // lyrics timing offsets in milliseconds
    lyrics_offsets: HashMap<String, i32>,
    tunings: HashMap<String, SongTuning>,
    edits: HashMap<String, SongEdit>,
    // artists marked as ai by hand
    pub(crate) ai_artists: HashMap<String, String>,
    // music videos whose lyrics were already timed by themselves since the app started
    timed_videos: HashSet<String>,
}

fn put<T>(notes: &mut HashMap<String, T>, song_id: &str, note: Option<T>) {
    match note {
        Some(note) => {
            notes.insert(song_id.to_string(), note);
        }
        None => {
            notes.remove(song_id);
        }
    }
}

impl SongNotes {
    pub(super) fn accept(&mut self, snapshot: &LibrarySnapshot) {
        self.lyrics_offsets = snapshot.lyrics_offsets.clone();
        self.tunings = snapshot.song_tunings.clone();
        self.edits = snapshot.song_edits.clone();
        self.ai_artists = snapshot.ai_artists.clone();
    }

    pub(crate) fn lyrics_offset(&self, song_id: &str) -> i32 {
        self.lyrics_offsets.get(song_id).copied().unwrap_or(0)
    }

    pub(crate) fn set_lyrics_offset(&mut self, song_id: &str, ms: i32) {
        put(&mut self.lyrics_offsets, song_id, (ms != 0).then_some(ms));
    }

    pub(crate) fn tuning(&self, song_id: &str) -> Option<&SongTuning> {
        self.tunings.get(song_id)
    }

    pub(super) fn set_tuning(&mut self, song_id: &str, tuning: Option<SongTuning>) {
        put(&mut self.tunings, song_id, tuning);
    }

    pub(crate) fn edit(&self, song_id: &str) -> Option<&SongEdit> {
        self.edits.get(song_id)
    }

    pub(super) fn set_edit(&mut self, song_id: &str, edit: Option<SongEdit>) {
        put(&mut self.edits, song_id, edit);
    }

    // shows a song under the title, artist, album and cover it was given by hand
    pub(super) fn dress(&self, song: &mut SongItem) {
        if let Some(edit) = self.edits.get(&song.id) {
            edit.apply_to(song);
        }
    }

    // true the first time only
    pub(super) fn first_timing(&mut self, song_id: &str) -> bool {
        self.timed_videos.insert(song_id.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_song_wears_its_edit_until_that_is_taken_back() {
        let mut notes = SongNotes::default();
        let plain = SongItem { id: "a".into(), title: "Old".into(), ..SongItem::default() };
        notes.set_edit("a", Some(SongEdit { title: Some("New".into()), ..SongEdit::default() }));
        let mut song = plain.clone();
        notes.dress(&mut song);
        assert_eq!((song.id.as_str(), song.title.as_str()), ("a", "New"));

        notes.set_edit("a", None);
        let mut song = plain.clone();
        notes.dress(&mut song);
        assert_eq!(song, plain);
    }

    #[test]
    fn an_offset_of_nothing_is_not_kept() {
        let mut notes = SongNotes::default();
        notes.set_lyrics_offset("a", 250);
        assert_eq!((notes.lyrics_offset("a"), notes.lyrics_offset("b")), (250, 0));
        notes.set_lyrics_offset("a", 0);
        assert!(notes.lyrics_offsets.is_empty());
    }

    #[test]
    fn a_video_is_timed_by_itself_once() {
        let mut notes = SongNotes::default();
        assert!(notes.first_timing("a") && !notes.first_timing("a"));
    }
}
