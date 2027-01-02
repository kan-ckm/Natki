// other uploads of a song, for when its own is gone or the wrong one

use crate::convert::Song;
use natki_core::integrations::matcher::{self, SpotifyTrack, UnmatchedTrack};
use natki_core::youtube::innertube::InnerTube;

fn probe(song: &Song) -> SpotifyTrack {
    SpotifyTrack {
        source_id: format!("ytm:{}", song.id),
        title: song.title.clone(),
        artist: song.artist.clone(),
        album: song.album.clone(),
        duration_ms: song.duration_secs.unwrap_or(0) * 1000,
        ..Default::default()
    }
}

pub(crate) async fn stand_ins(innertube: &InnerTube, song: &Song, gone: &[String]) -> Result<Vec<Song>, String> {
    Ok(matcher::find_stand_ins(innertube, &probe(song), gone).await?.into_iter().map(Song::from).collect())
}

// someone chooses among these by hand, so near misses are in it too
pub(crate) async fn all(innertube: &InnerTube, song: &Song) -> Vec<Song> {
    let wanted = UnmatchedTrack {
        title: song.title.clone(),
        artist: song.artist.clone(),
        album: song.album.clone(),
        duration_ms: song.duration_secs.unwrap_or(0) * 1000,
        ..Default::default()
    };
    matcher::find_candidates(innertube, &wanted).await.into_iter().map(Song::from).collect()
}
