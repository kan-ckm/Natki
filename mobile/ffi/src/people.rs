// who made a song, where it belongs, and what is known about it

use crate::convert::{items, Item};
use natki_core::song_about::{self, AboutSource, SongAbout};
use natki_core::youtube::innertube::InnerTube;
use natki_core::youtube::models::{self, AlbumRef, ArtistItem, ArtistRef, FeedSection, SongItem, WatchEndpoint};
use std::sync::Arc;

// what youtube writes under every song a label handed in, it only repeats what the facts say
const AUTO_TEXT: &str = "Provided to YouTube by";

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Artist {
    pub id: String,
    pub name: String,
    pub detail: String,
    pub photo: String,
}

impl From<ArtistItem> for Artist {
    fn from(artist: ArtistItem) -> Self {
        Self {
            id: artist.id,
            name: artist.title,
            detail: artist.subtitle.unwrap_or_default(),
            photo: artist.thumbnail.unwrap_or_default(),
        }
    }
}

// a name that leads to a page, unless youtube has none for it
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Credit {
    pub id: Option<String>,
    pub name: String,
}

impl From<ArtistRef> for Credit {
    fn from(artist: ArtistRef) -> Self {
        Self { id: artist.id.filter(|id| !id.is_empty()), name: artist.name }
    }
}

impl From<AlbumRef> for Credit {
    fn from(album: AlbumRef) -> Self {
        Self { id: Some(album.id).filter(|id| !id.is_empty()), name: album.name }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SongCredits {
    pub artists: Vec<Credit>,
    pub album: Option<Credit>,
}

impl From<SongItem> for SongCredits {
    fn from(song: SongItem) -> Self {
        Self { artists: song.artists.into_iter().map(Credit::from).collect(), album: song.album.map(Credit::from) }
    }
}

// a list youtube puts together when it is asked to play it
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Mix {
    pub playlist_id: Option<String>,
    pub video_id: Option<String>,
    pub params: Option<String>,
}

impl From<WatchEndpoint> for Mix {
    fn from(endpoint: WatchEndpoint) -> Self {
        Self { playlist_id: endpoint.playlist_id, video_id: endpoint.video_id, params: endpoint.params }
    }
}

impl From<Mix> for WatchEndpoint {
    fn from(mix: Mix) -> Self {
        Self { playlist_id: mix.playlist_id, video_id: mix.video_id, params: mix.params, index: None }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct ArtistShelf {
    pub title: String,
    pub items: Vec<Item>,
    // opens the whole of it, a playlist when it starts with VL
    pub more_id: Option<String>,
    pub more_params: Option<String>,
}

impl From<FeedSection> for ArtistShelf {
    fn from(section: FeedSection) -> Self {
        Self { title: section.title, items: items(section.items), more_id: section.more_browse_id, more_params: section.more_params }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct ArtistPage {
    pub name: String,
    pub photo: String,
    // how many listen, in youtube's own words
    pub audience: String,
    pub about: String,
    pub shuffle: Option<Mix>,
    pub radio: Option<Mix>,
    pub shelves: Vec<ArtistShelf>,
}

impl From<models::ArtistPage> for ArtistPage {
    fn from(page: models::ArtistPage) -> Self {
        Self {
            name: page.artist.title,
            photo: page.banner.or(page.artist.thumbnail).unwrap_or_default(),
            audience: page.monthly_listeners.or(page.subscribers).unwrap_or_default(),
            about: page.description.unwrap_or_default(),
            shuffle: page.shuffle_endpoint.map(Mix::from),
            radio: page.radio_endpoint.map(Mix::from),
            shelves: page.sections.into_iter().map(ArtistShelf::from).collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CreditedArtist {
    pub id: Option<String>,
    pub name: String,
    pub photo: String,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct AboutText {
    pub text: String,
    pub source: String,
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SongInfo {
    pub artists: Vec<CreditedArtist>,
    pub album: Option<Credit>,
    pub genre: Option<String>,
    // 2014-03-17, 2020-11 or 2019
    pub released: Option<String>,
    pub written_by: Option<String>,
    pub produced_by: Option<String>,
    pub label: Option<String>,
    pub length_secs: Option<i64>,
    // the best one first
    pub about: Vec<AboutText>,
}

#[uniffi::export(with_foreign)]
pub trait InfoListener: Send + Sync {
    fn known(&self, info: SongInfo);
}

// none as long as a source that goes before them may still answer, or the first text would change while someone reads it
fn about_texts(about: &SongAbout) -> Vec<AboutText> {
    let mut texts = Vec::new();
    for source in AboutSource::ALL {
        if !about.done_for(source) && texts.is_empty() {
            break;
        }
        if let Some(text) = about.text_for(source).filter(|text| !text.starts_with(AUTO_TEXT)) {
            texts.push(AboutText { text: text.to_string(), source: source.label().to_string(), url: about.url_for(source).map(str::to_string) });
        }
    }
    texts
}

fn info(about: SongAbout, album: Option<&AlbumRef>) -> SongInfo {
    SongInfo {
        about: about_texts(&about),
        artists: about
            .artists
            .into_iter()
            .map(|a| CreditedArtist { id: a.id.filter(|id| !id.is_empty()), name: a.name, photo: a.image_url.unwrap_or_default() })
            .collect(),
        album: album.cloned().map(Credit::from).or_else(|| about.album.map(|name| Credit { id: None, name })),
        genre: about.genre,
        released: about.released,
        written_by: about.written_by,
        produced_by: about.produced_by,
        label: about.label,
        length_secs: about.length_secs,
    }
}

// the song as youtube's player lists it, which is where the ids of its artists and its album are
pub(crate) async fn find_song(innertube: &InnerTube, video_id: &str) -> Result<SongItem, String> {
    let found = innertube.next(WatchEndpoint::radio(video_id), None).await?.items;
    found.into_iter().find(|song| song.id == video_id).ok_or_else(|| "YouTube doesn't list this song.".to_string())
}

pub(crate) async fn tell_about(innertube: &InnerTube, mut song: SongItem, listener: Arc<dyn InfoListener>) {
    if let Ok(listed) = find_song(innertube, &song.id).await {
        song.artists = listed.artists;
        song.album = listed.album.or(song.album);
        song.duration = song.duration.or(listed.duration);
    }
    let album = song.album.clone();
    song_about::load(innertube, &song, move |about| listener.known(info(about, album.as_ref()))).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_waits_for_the_better_sources() {
        let mut about = SongAbout { wiki_done: true, wiki_about: Some("From Wikipedia".into()), ..SongAbout::default() };
        let sources = |about: &SongAbout| about_texts(about).into_iter().map(|t| t.source).collect::<Vec<_>>();
        assert!(sources(&about).is_empty());
        about.genius_done = true;
        assert_eq!(sources(&about), ["Wikipedia"]);
        about.genius_about = Some("From Genius".into());
        assert_eq!(sources(&about), ["Genius", "Wikipedia"]);
    }

    #[test]
    fn what_youtube_writes_by_itself_says_nothing() {
        let about = SongAbout {
            genius_done: true,
            wiki_done: true,
            musixmatch_done: true,
            youtube_done: true,
            youtube_about: Some("Provided to YouTube by A Label\n\nSong".into()),
            ..SongAbout::default()
        };
        assert!(about_texts(&about).is_empty());
    }

    #[test]
    fn a_name_without_a_page_has_no_id() {
        let song = SongItem {
            artists: vec![ArtistRef { name: "A".into(), id: Some("UC1".into()) }, ArtistRef { name: "B".into(), id: Some(String::new()) }],
            album: Some(AlbumRef { name: "C".into(), id: String::new() }),
            ..SongItem::default()
        };
        let credits = SongCredits::from(song);
        assert_eq!(credits.artists[0].id.as_deref(), Some("UC1"));
        assert_eq!(credits.artists[1].id, None);
        assert_eq!(credits.album.unwrap().id, None);
    }
}
