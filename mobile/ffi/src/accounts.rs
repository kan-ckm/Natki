// spotify, apple music and youtube music accounts: signing in on their own page, what is in them, and what was brought over

use crate::convert::Song;
use crate::links::LinkedTrack;
use natki_core::integrations::apple_music::{self, AppleMusicStore, SyncedApplePlaylist};
use natki_core::integrations::matcher::SharedMatchCache;
use natki_core::integrations::sign_in::{Capture, Service, SignIn, Step};
use natki_core::integrations::spotify::{self, SpotifyStore, SyncedPlaylist, UndoBatch};
use natki_core::integrations::youtube_music::{self, SyncedYtMusicPlaylist, YouTubeMusicStore};
use natki_core::youtube::innertube::InnerTube;
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

static KEY: OnceLock<[u8; 32]> = OnceLock::new();

// seals the sign-ins on disk. only android can keep this key from other apps, and so it hands it in. has to come before the stores open
pub(crate) fn seal_with(key: &[u8]) {
    if let Ok(key) = <[u8; 32]>::try_from(key) {
        let _ = KEY.set(key);
        natki_core::secrets::use_key_from(|_| KEY.get().copied());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum MusicService {
    Spotify,
    AppleMusic,
    YouTubeMusic,
}

impl From<MusicService> for Service {
    fn from(service: MusicService) -> Self {
        match service {
            MusicService::Spotify => Self::Spotify,
            MusicService::AppleMusic => Self::AppleMusic,
            MusicService::YouTubeMusic => Self::YouTubeMusic,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SignInStep {
    Wait,
    // to be opened as on a computer
    Open { url: String },
    Done,
}

#[derive(uniffi::Object)]
pub struct SignInPage {
    service: MusicService,
    state: Mutex<SignIn>,
}

impl SignInPage {
    fn state(&self) -> MutexGuard<'_, SignIn> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[uniffi::export]
impl SignInPage {
    #[uniffi::constructor]
    pub fn new(service: MusicService) -> Self {
        Self { service, state: Mutex::new(SignIn::on_phone(service.into())) }
    }

    pub fn start_url(&self) -> String {
        Service::from(self.service).start_url().to_string()
    }

    pub fn script(&self) -> String {
        Service::from(self.service).script().to_string()
    }

    pub fn player_origin(&self) -> String {
        Service::from(self.service).player_origin().to_string()
    }

    pub fn heard(&self, message: String) {
        self.state().heard(&message);
    }

    pub fn cookies_wanted(&self) -> Vec<String> {
        self.state().cookies_wanted().iter().map(|url| url.to_string()).collect()
    }

    // cookies are whole headers, one for each page that was asked for
    pub fn look(&self, url: String, cookies: Vec<String>) -> SignInStep {
        let cookies: Vec<(String, String)> = cookies
            .iter()
            .flat_map(|header| header.split(';'))
            .filter_map(|pair| pair.trim().split_once('='))
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        match self.state().look(&url, &cookies) {
            Step::Wait => SignInStep::Wait,
            Step::Open(url) => SignInStep::Open { url: url.to_string() },
            Step::Done => SignInStep::Done,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct Account {
    pub service: MusicService,
    pub is_connected: bool,
    // it was signed in, but the service no longer takes that
    pub has_expired: bool,
    pub name: Option<String>,
    pub imported_at_secs: Option<i64>,
    pub auto_import: bool,
    pub can_undo: bool,
    // the liked songs first, then the playlists as they were last read
    pub lists: Vec<AccountList>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct AccountList {
    pub id: String,
    // the playlist a list becomes, the same one its link would
    pub key: String,
    pub title: String,
    pub cover: Option<String>,
    // 0 when the service doesn't say
    pub songs: u32,
    pub is_liked: bool,
    pub is_chosen: bool,
    // where it was brought to before
    pub playlist_id: Option<String>,
    // false when nothing changed in it since then
    pub is_new: bool,
}

#[derive(Clone, Debug, uniffi::Enum)]
pub enum AccountSongs {
    // another service's songs, still to be found on youtube
    ToFind { tracks: Vec<LinkedTrack> },
    Found { songs: Vec<Song> },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct AddedSongs {
    pub playlist_id: String,
    pub songs: Vec<String>,
}

// what an import put into the library, so that it can be taken out again
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct Brought {
    pub liked: Vec<String>,
    pub created: Vec<String>,
    pub added: Vec<AddedSongs>,
}

impl From<Brought> for UndoBatch {
    fn from(brought: Brought) -> Self {
        Self {
            liked_ids: brought.liked,
            created_playlist_ids: brought.created,
            added_to_playlists: brought.added.into_iter().map(|a| (a.playlist_id, a.songs)).collect(),
        }
    }
}

impl From<UndoBatch> for Brought {
    fn from(undo: UndoBatch) -> Self {
        Self {
            liked: undo.liked_ids,
            created: undo.created_playlist_ids,
            added: undo.added_to_playlists.into_iter().map(|(playlist_id, songs)| AddedSongs { playlist_id, songs }).collect(),
        }
    }
}

// a playlist of any service, next to what it became here
struct Remote {
    id: String,
    name: String,
    snapshot_id: String,
    songs: usize,
    cover: Option<String>,
    // the playlist here and the snapshot it was made from
    before: Option<(String, String)>,
    is_chosen: bool,
}

impl Remote {
    fn into_list(self, prefix: &str) -> AccountList {
        let (playlist_id, last) = self.before.unzip();
        AccountList {
            key: format!("{prefix}:{}", self.id),
            id: self.id,
            title: self.name,
            cover: self.cover.filter(|url| url.starts_with("https://")),
            songs: self.songs as u32,
            is_liked: false,
            is_chosen: self.is_chosen,
            playlist_id,
            is_new: self.snapshot_id.is_empty() || last.is_none_or(|last| last != self.snapshot_id),
        }
    }
}

// not in the service's own list of playlists. its name is the app's to translate
fn liked(id: &str, is_chosen: bool) -> AccountList {
    AccountList { id: id.into(), key: id.into(), title: String::new(), cover: None, songs: 0, is_liked: true, is_chosen, playlist_id: None, is_new: true }
}

// none means all of them, those that are made later too
fn chosen_playlists<'l>(lists: &[AccountList], ids: &'l HashSet<String>) -> Option<Vec<String>> {
    let mut playlists = lists.iter().filter(|list| !list.is_liked);
    if playlists.clone().next().is_some() && playlists.all(|list| ids.contains(&list.id)) {
        return None;
    }
    let is_playlist = |id: &&'l String| !lists.iter().any(|list| list.is_liked && list.id == **id);
    let mut chosen: Vec<String> = ids.iter().filter(is_playlist).cloned().collect();
    chosen.sort();
    Some(chosen)
}

#[derive(Clone)]
pub(crate) struct Accounts {
    spotify: SpotifyStore,
    apple: AppleMusicStore,
    youtube: Arc<YouTubeMusicStore>,
}

impl Accounts {
    pub(crate) fn open(dir: &Path, apple: AppleMusicStore) -> Self {
        Self { spotify: SpotifyStore::open(dir), apple, youtube: YouTubeMusicStore::open(dir) }
    }

    pub(crate) fn account(&self, service: MusicService) -> Account {
        match service {
            MusicService::Spotify => {
                let s = self.spotify.snapshot();
                let playlists = s.cached_playlists.into_iter().map(|p| {
                    let before = self.spotify.playlist_entry(&p.id).map(|e| (e.local_playlist_id, e.snapshot_id));
                    let is_chosen = s.config.is_playlist_selected(&p.id);
                    Remote { id: p.id, name: p.name, snapshot_id: p.snapshot_id, songs: p.tracks_total, cover: p.cover_url, before, is_chosen }.into_list("spotify")
                });
                Account {
                    service,
                    is_connected: s.connected,
                    has_expired: s.needs_reconnect,
                    name: s.display_name,
                    imported_at_secs: s.last_synced_at,
                    auto_import: s.config.auto_sync_on_start,
                    can_undo: s.has_undo,
                    lists: std::iter::once(liked(spotify::LIKED_COLLECTION_ID, s.config.sync_liked)).chain(playlists).collect(),
                }
            }
            MusicService::AppleMusic => {
                let s = self.apple.snapshot();
                let playlists = s.cached_playlists.into_iter().map(|p| {
                    let before = self.apple.playlist_entry(&p.id).map(|e| (e.local_playlist_id, e.snapshot_id));
                    let is_chosen = s.config.is_playlist_selected(&p.id);
                    Remote { id: p.id, name: p.name, snapshot_id: p.snapshot_id, songs: p.tracks_total, cover: p.cover_url, before, is_chosen }.into_list("apple")
                });
                Account {
                    service,
                    is_connected: s.connected,
                    has_expired: s.needs_reconnect,
                    name: s.display_name,
                    imported_at_secs: s.last_synced_at,
                    auto_import: s.config.auto_sync_on_start,
                    can_undo: s.has_undo,
                    lists: std::iter::once(liked(apple_music::LIBRARY_SONGS_COLLECTION_ID, s.config.sync_library_songs)).chain(playlists).collect(),
                }
            }
            MusicService::YouTubeMusic => {
                let s = self.youtube.snapshot();
                let playlists = s.cached_playlists.into_iter().map(|p| {
                    let before = self.youtube.playlist_entry(&p.id).map(|e| (e.local_playlist_id, e.snapshot_id));
                    let is_chosen = s.config.is_playlist_selected(&p.id);
                    Remote { id: p.id, name: p.name, snapshot_id: p.snapshot_id, songs: p.tracks_total, cover: p.cover_url, before, is_chosen }.into_list("ytmusic")
                });
                Account {
                    service,
                    is_connected: s.connected,
                    has_expired: s.needs_reconnect,
                    name: s.display_name,
                    imported_at_secs: s.last_synced_at,
                    auto_import: s.config.auto_sync_on_start,
                    can_undo: s.has_undo,
                    lists: std::iter::once(liked(youtube_music::LIKED_COLLECTION_ID, s.config.sync_liked)).chain(playlists).collect(),
                }
            }
        }
    }

    pub(crate) async fn sign_in(&self, innertube: &InnerTube, page: &SignInPage) -> Result<Account, String> {
        let capture = page.state().capture();
        let nothing = || Err("the page gave no session away".to_string());
        // spotify and apple fall back on a name of their own when the service gives none
        match capture {
            Capture::Spotify(c) => {
                if c.sp_dc.is_none() && c.access_token.is_none() {
                    return nothing();
                }
                self.spotify.disconnect();
                self.spotify.set_web_session(c, None);
                spotify::verify_web_session(&innertube.http, &self.spotify).await?;
                let _ = spotify::discover_pathfinder_queries_from_web(&innertube.http, &self.spotify).await;
            }
            Capture::AppleMusic(c) => {
                if c.music_user_token.is_none() {
                    return nothing();
                }
                self.apple.disconnect();
                self.apple.set_web_session(c, None);
                apple_music::verify_session(&innertube.http, &self.apple).await?;
            }
            Capture::YouTubeMusic(c) => {
                if c.cookie.is_none() {
                    return nothing();
                }
                self.youtube.disconnect();
                self.youtube.set_web_session(c, None);
                youtube_music::verify_session(innertube, &self.youtube).await?;
            }
        }
        Ok(self.account(page.service))
    }

    pub(crate) fn sign_out(&self, service: MusicService) {
        match service {
            MusicService::Spotify => self.spotify.disconnect(),
            MusicService::AppleMusic => self.apple.disconnect(),
            MusicService::YouTubeMusic => self.youtube.disconnect(),
        }
    }

    // reads which playlists there are now
    pub(crate) async fn refresh(&self, innertube: &InnerTube, service: MusicService) -> Result<Account, String> {
        match service {
            MusicService::Spotify => self.spotify.set_cached_playlists(spotify::fetch_playlists_session(&innertube.http, &self.spotify).await?),
            MusicService::AppleMusic => self.apple.set_cached_playlists(apple_music::fetch_playlists_session(&innertube.http, &self.apple).await?),
            MusicService::YouTubeMusic => self.youtube.set_cached_playlists(youtube_music::fetch_playlists_session(innertube, &self.youtube).await?),
        }
        Ok(self.account(service))
    }

    pub(crate) fn choose(&self, service: MusicService, ids: Vec<String>) {
        let ids: HashSet<String> = ids.into_iter().collect();
        let lists = self.account(service).lists;
        let takes_liked = lists.iter().any(|list| list.is_liked && ids.contains(&list.id));
        let selected = chosen_playlists(&lists, &ids);
        match service {
            MusicService::Spotify => {
                let config = self.spotify.config();
                self.spotify.save_config(spotify::SpotifyConfig { sync_liked: takes_liked, sync_playlists: true, selected_playlists: selected, ..config });
            }
            MusicService::AppleMusic => {
                let config = self.apple.config();
                self.apple.save_config(apple_music::AppleMusicConfig { sync_library_songs: takes_liked, sync_playlists: true, selected_playlists: selected, ..config });
            }
            MusicService::YouTubeMusic => {
                let config = self.youtube.config();
                self.youtube.save_config(youtube_music::YouTubeMusicConfig { sync_liked: takes_liked, sync_playlists: true, selected_playlists: selected, ..config });
            }
        }
    }

    pub(crate) fn set_auto_import(&self, service: MusicService, is_on: bool) {
        match service {
            MusicService::Spotify => self.spotify.save_config(spotify::SpotifyConfig { auto_sync_on_start: is_on, ..self.spotify.config() }),
            MusicService::AppleMusic => self.apple.save_config(apple_music::AppleMusicConfig { auto_sync_on_start: is_on, ..self.apple.config() }),
            MusicService::YouTubeMusic => self.youtube.save_config(youtube_music::YouTubeMusicConfig { auto_sync_on_start: is_on, ..self.youtube.config() }),
        }
    }

    // wants it, and the last time is a while ago
    pub(crate) fn is_due(&self, service: MusicService) -> bool {
        let now = SpotifyStore::now_unix();
        match service {
            MusicService::Spotify => self.spotify.should_auto_sync(now),
            MusicService::AppleMusic => self.apple.should_auto_sync(now),
            MusicService::YouTubeMusic => self.youtube.should_auto_sync(now),
        }
    }

    pub(crate) async fn songs(&self, innertube: &InnerTube, known: &SharedMatchCache, service: MusicService, list: &str) -> Result<AccountSongs, String> {
        let (http, none) = (&innertube.http, HashSet::new());
        let tracks = match service {
            MusicService::Spotify if list == spotify::LIKED_COLLECTION_ID => spotify::fetch_liked_tracks_session(http, &self.spotify, &none, false).await?,
            MusicService::Spotify => spotify::fetch_playlist_tracks_session(http, &self.spotify, list).await?,
            MusicService::AppleMusic if list == apple_music::LIBRARY_SONGS_COLLECTION_ID => apple_music::fetch_library_songs_session(http, &self.apple, &none, false).await?,
            MusicService::AppleMusic => apple_music::fetch_playlist_tracks_session(http, &self.apple, list).await?,
            MusicService::YouTubeMusic => {
                let songs = if list == youtube_music::LIKED_COLLECTION_ID {
                    youtube_music::fetch_liked_songs_session(innertube, &self.youtube).await?
                } else {
                    youtube_music::fetch_playlist_tracks_session(innertube, &self.youtube, list).await?
                };
                // the same song on another service is then known without looking
                songs.iter().for_each(|song| known.seed_ytm_song(song));
                known.flush();
                return Ok(AccountSongs::Found { songs: songs.into_iter().map(Song::from).collect() });
            }
        };
        Ok(AccountSongs::ToFind { tracks: tracks.into_iter().map(LinkedTrack::from).collect() })
    }

    // all of this list is in that playlist now, so it is left alone until it changes
    pub(crate) fn brought_list(&self, service: MusicService, list: &str, playlist_id: String) {
        let now = SpotifyStore::now_unix();
        match service {
            MusicService::Spotify => {
                let Some(p) = self.spotify.snapshot().cached_playlists.into_iter().find(|p| p.id == list) else { return };
                self.spotify.put_playlist(SyncedPlaylist { spotify_id: p.id, local_playlist_id: playlist_id, name: p.name, snapshot_id: p.snapshot_id, cover_url: p.cover_url, last_synced_at: now });
            }
            MusicService::AppleMusic => {
                let Some(p) = self.apple.snapshot().cached_playlists.into_iter().find(|p| p.id == list) else { return };
                self.apple.put_playlist(SyncedApplePlaylist { apple_id: p.id, local_playlist_id: playlist_id, name: p.name, snapshot_id: p.snapshot_id, cover_url: p.cover_url, last_synced_at: now });
            }
            MusicService::YouTubeMusic => {
                let Some(p) = self.youtube.snapshot().cached_playlists.into_iter().find(|p| p.id == list) else { return };
                self.youtube.put_playlist(SyncedYtMusicPlaylist { playlist_id: p.id, local_playlist_id: playlist_id, name: p.name, snapshot_id: p.snapshot_id, cover_url: p.cover_url, last_synced_at: now });
            }
        }
    }

    pub(crate) fn import_ended(&self, service: MusicService, brought: Brought) {
        let (now, undo) = (SpotifyStore::now_unix(), Some(UndoBatch::from(brought)));
        match service {
            MusicService::Spotify => self.spotify.record_sync_result(Vec::new(), undo, now),
            MusicService::AppleMusic => self.apple.record_sync_result(Vec::new(), undo, now),
            MusicService::YouTubeMusic => self.youtube.record_sync_result(0, undo, now),
        }
    }

    pub(crate) fn take_back(&self, service: MusicService) -> Option<Brought> {
        match service {
            MusicService::Spotify => self.spotify.take_undo(),
            MusicService::AppleMusic => self.apple.take_undo(),
            MusicService::YouTubeMusic => self.youtube.take_undo(),
        }
        .map(Brought::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use natki_core::integrations::spotify::SpotifyPlaylistMeta;

    fn accounts(tag: &str) -> Accounts {
        let dir = std::env::temp_dir().join(format!("natki-ffi-accounts-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let accounts = Accounts::open(&dir, AppleMusicStore::open(&dir));
        let playlist = |id: &str, snapshot: &str| SpotifyPlaylistMeta { id: id.into(), name: id.to_uppercase(), snapshot_id: snapshot.into(), tracks_total: 3, cover_url: None };
        accounts.spotify.set_cached_playlists(vec![playlist("a", "1"), playlist("b", "1")]);
        accounts
    }

    fn list(accounts: &Accounts, id: &str) -> AccountList {
        accounts.account(MusicService::Spotify).lists.into_iter().find(|l| l.id == id).unwrap()
    }

    #[test]
    fn a_choice_is_kept_and_all_of_them_means_later_ones_too() {
        let accounts = accounts("choice");
        let choose = |ids: &[&str]| accounts.choose(MusicService::Spotify, ids.iter().map(|id| id.to_string()).collect());
        let chosen = || accounts.account(MusicService::Spotify).lists.into_iter().filter(|l| l.is_chosen).map(|l| l.id).collect::<Vec<_>>();
        assert_eq!(chosen(), [spotify::LIKED_COLLECTION_ID, "a", "b"]);
        choose(&["b"]);
        assert_eq!(chosen(), ["b"]);
        assert_eq!(accounts.spotify.config().selected_playlists, Some(vec!["b".to_string()]));
        choose(&[spotify::LIKED_COLLECTION_ID]);
        assert_eq!(chosen(), [spotify::LIKED_COLLECTION_ID]);
        choose(&["a", "b"]);
        assert_eq!(accounts.spotify.config().selected_playlists, None);
    }

    #[test]
    fn a_list_is_new_until_it_is_brought_over_and_again_once_it_changes() {
        let accounts = accounts("new");
        assert!(list(&accounts, "a").is_new);
        accounts.brought_list(MusicService::Spotify, "a", "here".into());
        let (a, b) = (list(&accounts, "a"), list(&accounts, "b"));
        assert_eq!((a.is_new, a.playlist_id.as_deref(), a.key.as_str()), (false, Some("here"), "spotify:a"));
        assert!(b.is_new && b.playlist_id.is_none());
        let changed = SpotifyPlaylistMeta { id: "a".into(), name: "A".into(), snapshot_id: "2".into(), ..Default::default() };
        accounts.spotify.set_cached_playlists(vec![changed]);
        assert!(list(&accounts, "a").is_new);
    }

    #[test]
    fn the_last_import_can_be_taken_back_once() {
        let accounts = accounts("undo");
        accounts.brought_list(MusicService::Spotify, "a", "here".into());
        let brought = Brought {
            liked: vec!["x".into()],
            created: vec!["here".into()],
            added: vec![AddedSongs { playlist_id: "there".into(), songs: vec!["y".into()] }],
        };
        accounts.import_ended(MusicService::Spotify, brought.clone());
        // one that found nothing new doesn't take that away
        accounts.import_ended(MusicService::Spotify, Brought::default());
        assert!(accounts.account(MusicService::Spotify).can_undo);
        assert_eq!(accounts.take_back(MusicService::Spotify), Some(brought));
        assert_eq!(accounts.take_back(MusicService::Spotify), None);
        assert!(list(&accounts, "a").is_new, "its playlist went with it");
    }

    #[test]
    fn a_page_says_when_it_is_done() {
        let page = SignInPage::new(MusicService::YouTubeMusic);
        assert!(page.cookies_wanted().is_empty());
        page.heard(r#"{"kind":"logged_in","value":"1"}"#.into());
        page.heard(r#"{"kind":"auth_user","value":"0"}"#.into());
        page.heard(r#"{"kind":"visitor_data","value":"CgtabcdefghiJK"}"#.into());
        assert_eq!(page.look("https://music.youtube.com/".into(), vec!["YSC=1".into()]), SignInStep::Wait);
        assert_eq!(page.look("https://music.youtube.com/".into(), vec!["SID=a=b; SAPISID=c".into()]), SignInStep::Done);
        let Capture::YouTubeMusic(capture) = page.state().capture() else { panic!() };
        assert_eq!(capture.cookie.as_deref(), Some("SID=a=b; SAPISID=c"));
    }
}
