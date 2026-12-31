// sets a page up for a saved frame

use super::*;

impl Shell {
    pub fn fake_word_timing(&mut self) {
        lyrics::fake_word_timing(&mut self.lyrics);
    }

    pub fn feed_ready(&self) -> bool {
        matches!(self.home.feed, Feed::Ready(_))
    }

    pub fn set_hero(&mut self, index: usize, time: f32) {
        self.home.hero.go_to(index, time);
    }

    // the first album or playlist on the home page, for snapshots of that page
    pub fn open_first(&mut self) -> bool {
        let Feed::Ready(page) = &self.home.feed else { return false };
        let first = page.sections.iter().flat_map(|s| s.items.iter()).find_map(crate::pages::opens);
        match first {
            Some(opened) => {
                self.open(opened, None);
                true
            }
            None => false,
        }
    }

    // drops the open album or playlist at once, without shrinking back
    pub fn leave_route(&mut self) {
        self.pages.collection = Default::default();
    }

    // plays the open album or playlist from its first song, for snapshots when the home page has no songs of its own
    pub fn play_route(&mut self) -> bool {
        let songs = self.pages.collection.get().map(|r| r.songs().to_vec()).unwrap_or_default();
        if songs.is_empty() {
            return false;
        }
        self.play_list(songs, 0);
        true
    }

    // snapshots only, types a search so the results page can be looked at
    // one of the library's playlists opened on its page, for snapshots
    pub fn snapshot_open_playlist(&mut self, id: &str) {
        let title = self.library.snapshot().and_then(|s| s.playlists.iter().chain(&s.device_playlists).find(|p| p.id == id).map(|p| p.name.clone())).unwrap_or_default();
        self.open(crate::pages::Opened { id: CollectionId::Playlist(id.to_string()), title, cover: None }, None);
        self.pages.pinned = Some(1.0);
    }

    // the library on one of its tabs, for snapshots
    pub fn snapshot_library_filter(&mut self, filter: usize) {
        let _ = self.library.handle(LibraryAction::Filter(filter), &self.backend);
    }

    pub fn snapshot_search(&mut self, query: &str) {
        self.tab = Tab::Search;
        self.search.query = query.to_string();
        self.search.loading = true;
        self.backend.search(query, None, self.settings.hide_explicit);
    }

    // snapshots only, plays the first song the search found
    pub fn snapshot_play_result(&mut self) -> bool {
        let found = match &self.search.results {
            Some(Ok(r)) => r.top.iter().chain(r.sections.iter().flat_map(|s| s.items.iter())).find_map(|i| match i {
                natki_core::youtube::models::YTItem::Song(s) => Some(s.clone()),
                _ => None,
            }),
            _ => None,
        };
        found.map(|song| self.pick(song)).is_some()
    }

    // snapshots only, opens the first artist the search found
    pub fn snapshot_open_artist(&mut self) -> bool {
        let found = match &self.search.results {
            Some(Ok(r)) => r.top.iter().chain(r.sections.iter().flat_map(|s| s.items.iter())).find_map(|i| match i {
                natki_core::youtube::models::YTItem::Artist(a) => Some((a.id.clone(), a.title.clone())),
                _ => None,
            }),
            _ => None,
        };
        match found {
            Some((id, name)) => {
                self.open_artist(id, name, None);
                self.pages.pinned = Some(1.0);
                true
            }
            None => false,
        }
    }
}
