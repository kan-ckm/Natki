// a spotify or apple music link someone pasted, and the same songs found on youtube

use crate::convert::Song;
use natki_core::integrations::apple_music::{self, AppleMusicLinkKind, AppleMusicStore};
use natki_core::integrations::matcher::pace::{match_patiently, pacing_delay, MatchFailure, ERROR_LIMIT};
use natki_core::integrations::matcher::{find_candidates, is_valid_cached_match, SharedMatchCache, SpotifyTrack, UnmatchedTrack};
use natki_core::integrations::spotify::{self, SpotifyLinkKind};
use natki_core::youtube::innertube::InnerTube;
use std::sync::Arc;

const FLUSH_EVERY: usize = 12;
// spotify's public page ends here without saying so
const SPOTIFY_PUBLIC_LIMIT: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LinkedTrack {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: i64,
    pub isrc: Option<String>,
}

impl From<SpotifyTrack> for LinkedTrack {
    fn from(t: SpotifyTrack) -> Self {
        Self { id: t.source_id, title: t.title, artist: t.artist, album: t.album, duration_ms: t.duration_ms, isrc: t.isrc }
    }
}

impl From<LinkedTrack> for SpotifyTrack {
    fn from(t: LinkedTrack) -> Self {
        Self {
            source_id: t.id,
            title: t.title,
            artist: t.artist,
            album: t.album,
            duration_ms: t.duration_ms,
            added_at_ms: None,
            isrc: t.isrc,
            cover_url: None,
        }
    }
}

impl From<LinkedTrack> for UnmatchedTrack {
    fn from(t: LinkedTrack) -> Self {
        Self { source_id: t.id, title: t.title, artist: t.artist, album: t.album, duration_ms: t.duration_ms, isrc: t.isrc, ..Default::default() }
    }
}

// what the song may be on youtube, the likeliest first, for someone to choose from
pub(crate) async fn candidates(innertube: &InnerTube, track: LinkedTrack) -> Vec<Song> {
    find_candidates(innertube, &track.into()).await.into_iter().map(Song::from).collect()
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct LinkedList {
    // the same list by another spelling of its link gets the same key
    pub key: String,
    pub title: String,
    pub tracks: Vec<LinkedTrack>,
    // a link to one song, not to a list that happens to hold one
    pub one_song: bool,
    // there may be more songs than the service shows without an account
    pub cut_short: bool,
}

pub(crate) fn is_link(text: &str) -> bool {
    let text = text.trim();
    spotify::parse_spotify_link(text).is_some()
        || apple_music::parse_apple_music_url(text).is_some()
        || text.contains("spotify.link/")
        || text.contains("spoti.fi/")
}

pub(crate) async fn open(innertube: &InnerTube, apple: &AppleMusicStore, url: &str) -> Result<LinkedList, String> {
    let url = url.trim();
    if let Some((_, _, id)) = apple_music::parse_apple_music_url(url) {
        let (kind, title, _, tracks) = apple_music::fetch_public_link(&innertube.http, apple, url).await?;
        return Ok(LinkedList {
            key: format!("apple:{id}"),
            title,
            tracks: tracks.into_iter().map(LinkedTrack::from).collect(),
            one_song: kind == AppleMusicLinkKind::Song,
            cut_short: false,
        });
    }
    let (kind, title, _, tracks) = spotify::fetch_public_link(&innertube.http, url).await?;
    // a short link only says what it points at once it is followed, until then it is its own key
    let key = spotify::parse_spotify_link(url).map_or_else(|| url.to_string(), |(_, id)| id);
    Ok(LinkedList {
        cut_short: tracks.len() >= SPOTIFY_PUBLIC_LIMIT,
        key: format!("spotify:{key}"),
        title,
        tracks: tracks.into_iter().map(LinkedTrack::from).collect(),
        one_song: kind == SpotifyLinkKind::Track,
    })
}

#[derive(Clone, Debug, uniffi::Enum)]
pub enum MatchStep {
    // sure is false when the best there is may be another version
    Found { song: Song, sure: bool },
    Missing { track: LinkedTrack },
    // youtube refuses for now, the same song is tried again after this
    Waiting { secs: u64 },
}

#[uniffi::export(with_foreign)]
pub trait MatchListener: Send + Sync {
    fn step(&self, step: MatchStep);
}

// true when every song was looked up, false when youtube kept refusing and the rest was left
pub(crate) async fn find_all(
    innertube: Arc<InnerTube>,
    known: SharedMatchCache,
    tracks: Vec<LinkedTrack>,
    listener: Arc<dyn MatchListener>,
) -> bool {
    let total = tracks.len();
    let (mut failed_in_a_row, mut unsaved) = (0, 0);
    let mut complete = true;
    for (done, linked) in tracks.into_iter().enumerate() {
        let track = SpotifyTrack::from(linked.clone());
        if let Some(hit) = known.get(&track).filter(|hit| is_valid_cached_match(&track, hit)) {
            listener.step(MatchStep::Found { song: hit.song.into(), sure: true });
            continue;
        }
        let found = match_patiently(&innertube, &track, |_, wait| {
            if let Some(secs) = wait {
                listener.step(MatchStep::Waiting { secs });
            }
        })
        .await;
        match found {
            Ok(Some(outcome)) => {
                failed_in_a_row = 0;
                let sure = outcome.review_reason.is_none();
                // a doubtful one is looked up again next time instead of coming back as certain
                if sure {
                    known.put_deferred(&track, outcome.matched.clone());
                    unsaved += 1;
                }
                listener.step(MatchStep::Found { song: outcome.matched.song.into(), sure });
            }
            Ok(None) => {
                failed_in_a_row = 0;
                listener.step(MatchStep::Missing { track: linked });
            }
            Err(MatchFailure::Failed(_)) if failed_in_a_row + 1 < ERROR_LIMIT => {
                failed_in_a_row += 1;
                listener.step(MatchStep::Missing { track: linked });
            }
            Err(_) => {
                complete = false;
                break;
            }
        }
        if unsaved >= FLUSH_EVERY {
            known.flush();
            unsaved = 0;
        }
        if done + 1 < total {
            tokio::time::sleep(pacing_delay(done)).await;
        }
    }
    if unsaved > 0 {
        known.flush();
    }
    complete
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_links_to_other_services_are_taken() {
        for link in [
            "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M?si=abc",
            " https://open.spotify.com/intl-vi/album/4aawyAB9vmqN3uQ7FjRGTy ",
            "https://music.apple.com/vn/album/x/1440857781?i=1440857786",
            "https://spotify.link/abc",
        ] {
            assert!(is_link(link), "{link}");
        }
        for text in ["son tung", "https://music.youtube.com/playlist?list=PL123", "https://youtu.be/xTvyyoF_LZY"] {
            assert!(!is_link(text), "{text}");
        }
    }
}
