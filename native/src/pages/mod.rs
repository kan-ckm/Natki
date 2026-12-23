// the pages that fill the main area, one file each, and what they need to ask for covers while they build

pub mod artist;
pub mod artwork;
pub mod collection;
pub mod hero;
pub mod home;
pub mod library;
pub mod local;
pub mod search;
pub mod sections;
pub mod shelves;

use crate::backend::{Backend, CollectionId};
use crate::gfx::ImageId;
use crate::images::Images;
use natki_core::youtube::models::{SongItem, YTItem};

// handed to a page while it builds, covers on demand and the song someone clicked, if any
pub struct Covers<'c> {
    pub images: &'c mut Images,
    pub backend: &'c Backend,
    pub scale: f32,
    pub picked: Option<SongItem>,
    pub opened: Option<Opened>,
    // a song, album, playlist or artist someone right-clicked (or pressed its more button on), for its sheet
    pub menu: Option<YTItem>,
    // an artist someone clicked, their channel id and name
    pub artist: Option<(String, String)>,
    // a genre row's header someone clicked, its browse id, params and name
    pub category: Option<(String, Option<String>, String)>,
}

impl<'c> Covers<'c> {
    pub fn new(images: &'c mut Images, backend: &'c Backend, scale: f32) -> Self {
        Self { images, backend, scale, picked: None, opened: None, menu: None, artist: None, category: None }
    }

    // everything someone asked for while the page was built, handed back once it's drawn
    pub fn take(&mut self) -> Picks {
        Picks { picked: self.picked.take(), opened: self.opened.take(), menu: self.menu.take(), artist: self.artist.take(), category: self.category.take() }
    }

    // what an item does when clicked, songs play, albums and playlists open, artists open their page
    pub fn activate(&mut self, item: &YTItem) {
        match item {
            YTItem::Song(song) => self.picked = Some(song.clone()),
            YTItem::Artist(a) => self.artist = Some((a.id.clone(), a.title.clone())),
            other => self.opened = opens(other),
        }
    }

    pub fn get(&mut self, url: &str, w: f32, h: f32) -> Option<ImageId> {
        self.images.get(self.backend, url, w, h, self.scale)
    }

    pub fn get_fit(&mut self, url: &str, max_w: f32, max_h: f32) -> Option<(ImageId, f32)> {
        self.images.get_fit(self.backend, url, max_w, max_h, self.scale)
    }
}

// what the shell follows up on after a page is drawn
#[derive(Default)]
pub struct Picks {
    pub picked: Option<SongItem>,
    pub opened: Option<Opened>,
    pub menu: Option<YTItem>,
    pub artist: Option<(String, String)>,
    pub category: Option<(String, Option<String>, String)>,
}

impl Picks {
    pub fn any(&self) -> bool {
        self.picked.is_some() || self.opened.is_some() || self.artist.is_some() || self.category.is_some()
    }
}

// an album or playlist someone clicked, with what its page can show before the rest loads
#[derive(Clone, Debug)]
pub struct Opened {
    pub id: CollectionId,
    pub title: String,
    pub cover: Option<String>,
}

// what clicking an item opens, albums and playlists get a page while songs and artists go through the covers' activate
pub fn opens(item: &YTItem) -> Option<Opened> {
    match item {
        YTItem::Album(a) => Some(Opened { id: CollectionId::Album(a.browse_id.clone()), title: a.title.clone(), cover: Some(a.thumbnail.clone()) }),
        YTItem::Playlist(p) => Some(Opened { id: CollectionId::Playlist(p.id.clone()), title: p.title.clone(), cover: p.thumbnail.clone() }),
        _ => None,
    }
}
