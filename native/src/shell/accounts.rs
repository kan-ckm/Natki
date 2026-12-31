// the music services signed in to, and how far each one's running sync has come

use natki_core::integrations::{apple_music::AppleMusicSnapshot, spotify::SpotifySnapshot, youtube_music::YouTubeMusicSnapshot};

#[derive(Clone)]
pub(crate) struct SyncProgress {
    pub stage: String,
    pub done: usize,
    pub total: usize,
    pub matched: usize,
    pub unmatched: usize,
}

#[derive(Default)]
pub(crate) struct Accounts {
    pub(crate) spotify: SpotifySnapshot,
    pub(crate) spotify_progress: Option<SyncProgress>,
    pub(crate) apple_music: AppleMusicSnapshot,
    pub(crate) apple_music_progress: Option<SyncProgress>,
    pub(crate) ytmusic: YouTubeMusicSnapshot,
    pub(crate) ytmusic_progress: Option<SyncProgress>,
}

impl Accounts {
    pub(crate) fn syncing(&self) -> bool {
        self.spotify_progress.is_some() || self.apple_music_progress.is_some() || self.ytmusic_progress.is_some()
    }
}
