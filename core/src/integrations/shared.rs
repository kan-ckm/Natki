// what two devices of one listener tell each other about accounts elsewhere: which list became which playlist, which songs
// are left out, and, when both allow it, the sign-in itself, so that nobody signs in twice or gets a playlist twice

use crate::integrations::apple_music::{AppleMusicStore, SyncedApplePlaylist};
use crate::integrations::sign_in::Service;
use crate::integrations::spotify::{SpotifyStore, SyncedPlaylist};
use crate::integrations::youtube_music::{SyncedYtMusicPlaylist, YouTubeMusicStore};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

// a list of the service, and the playlist it became in the library the two share
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct KnownList {
    pub id: String,
    pub playlist: String,
    pub name: String,
    pub snapshot: String,
    pub cover: Option<String>,
    pub at: i64,
}

// whoever can read this can use the account
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SignedIn {
    pub at: i64,
    pub name: Option<String>,
    // as the service's sign-in page gave it away
    pub session: Value,
}

impl std::fmt::Debug for SignedIn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SignedIn {{ at: {} }}", self.at)
    }
}

// songs of the service that are never brought over, as of when that was last changed
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LeftOut {
    pub at: i64,
    pub songs: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AccountCard {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signed_in: Option<SignedIn>,
    pub lists: Vec<KnownList>,
    pub left_out: LeftOut,
    // when someone signed out here, which is this device's own business
    #[serde(skip)]
    pub signed_out_at: i64,
}

impl AccountCard {
    // the parts of theirs that are newer than what is known here. here is every playlist this device has
    fn news(&self, theirs: AccountCard, here: &HashSet<String>) -> AccountCard {
        let signed_in = theirs.signed_in.filter(|t| match &self.signed_in {
            Some(mine) => t.at > mine.at,
            // signing out counts until someone signs in again, and a sign-in from before times were kept counts as old
            None => self.signed_out_at == 0 || t.at > self.signed_out_at,
        });
        let lists = theirs
            .lists
            .into_iter()
            .filter(|t| here.contains(&t.playlist))
            .filter(|t| self.lists.iter().find(|m| m.id == t.id).is_none_or(|m| t != m && (t.at > m.at || !here.contains(&m.playlist))))
            .collect();
        let has_newer = theirs.left_out.at > self.left_out.at || (self.left_out.at == 0 && self.left_out.songs.is_empty());
        let left_out = if has_newer && theirs.left_out != self.left_out { theirs.left_out } else { LeftOut::default() };
        AccountCard { signed_in, lists, left_out, signed_out_at: 0 }
    }
}

// one service's store, as far as another device is concerned
pub(crate) trait Shares {
    fn card(&self) -> AccountCard;
    // all of it is newer than what is there. a session that can't be read is not taken
    fn take(&self, news: AccountCard);
}

macro_rules! known_list {
    ($entry:ident, $id:ident) => {
        impl From<$entry> for KnownList {
            fn from(e: $entry) -> Self {
                Self { id: e.$id, playlist: e.local_playlist_id, name: e.name, snapshot: e.snapshot_id, cover: e.cover_url, at: e.last_synced_at }
            }
        }

        impl From<KnownList> for $entry {
            fn from(l: KnownList) -> Self {
                Self { $id: l.id, local_playlist_id: l.playlist, name: l.name, snapshot_id: l.snapshot, cover_url: l.cover, last_synced_at: l.at }
            }
        }
    };
}

known_list!(SyncedPlaylist, spotify_id);
known_list!(SyncedApplePlaylist, apple_id);
known_list!(SyncedYtMusicPlaylist, playlist_id);

// what one device tells the other in a call, and what it is answered
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AccountsTold {
    // whoever uses this device lets sign-ins go to the other one and come from it
    pub shares_sign_ins: bool,
    pub spotify: AccountCard,
    pub apple_music: AccountCard,
    pub youtube_music: AccountCard,
}

// every account store of this device
#[derive(Clone)]
pub struct Accounts {
    pub spotify: SpotifyStore,
    pub apple: AppleMusicStore,
    pub youtube: Arc<YouTubeMusicStore>,
}

impl Accounts {
    pub fn open(dir: &Path) -> Self {
        Self { spotify: SpotifyStore::open(dir), apple: AppleMusicStore::open(dir), youtube: YouTubeMusicStore::open(dir) }
    }

    fn of(&self, service: Service) -> &dyn Shares {
        match service {
            Service::Spotify => &self.spotify,
            Service::AppleMusic => &self.apple,
            Service::YouTubeMusic => self.youtube.as_ref(),
        }
    }

    // a sign-in is only in it when both devices share those
    pub fn tell(&self, here: &HashSet<String>, shares_sign_ins: bool) -> AccountsTold {
        let card = |service| {
            let mut card = self.of(service).card();
            card.lists.retain(|l| here.contains(&l.playlist));
            card.signed_in = card.signed_in.filter(|_| shares_sign_ins);
            card
        };
        AccountsTold {
            shares_sign_ins,
            spotify: card(Service::Spotify),
            apple_music: card(Service::AppleMusic),
            youtube_music: card(Service::YouTubeMusic),
        }
    }

    // returns the services this device is signed in to because of it
    pub fn take(&self, theirs: AccountsTold, here: &HashSet<String>, shares_sign_ins: bool) -> Vec<Service> {
        let is_shared = shares_sign_ins && theirs.shares_sign_ins;
        [(Service::Spotify, theirs.spotify), (Service::AppleMusic, theirs.apple_music), (Service::YouTubeMusic, theirs.youtube_music)]
            .into_iter()
            .filter_map(|(service, card)| {
                let store = self.of(service);
                let before = store.card();
                let mut news = before.news(card, here);
                news.signed_in = news.signed_in.filter(|_| is_shared);
                if news == AccountCard::default() {
                    return None;
                }
                store.take(news);
                (store.card().signed_in != before.signed_in).then_some(service)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::integrations::spotify::WebSessionCapture;
    use crate::integrations::youtube_music::YtMusicSessionCapture;

    fn accounts(tag: &str) -> Accounts {
        let dir = std::env::temp_dir().join(format!("natki-shared-{tag}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        Accounts::open(&dir)
    }

    fn here(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    fn spotify(cookie: &str) -> WebSessionCapture {
        WebSessionCapture { sp_dc: Some(cookie.repeat(20)), ..Default::default() }
    }

    fn entry(list: &str, playlist: &str, at: i64) -> SyncedPlaylist {
        SyncedPlaylist { spotify_id: list.into(), local_playlist_id: playlist.into(), snapshot_id: format!("s{at}"), last_synced_at: at, ..Default::default() }
    }

    // one call, the way the phone asks and the computer answers
    fn meet(phone: &Accounts, computer: &Accounts, here: &HashSet<String>, allowed: (bool, bool)) -> (Vec<Service>, Vec<Service>) {
        let told = phone.tell(here, allowed.0);
        let to_computer = computer.take(told.clone(), here, allowed.1);
        let to_phone = phone.take(computer.tell(here, allowed.1 && told.shares_sign_ins), here, allowed.0);
        (to_phone, to_computer)
    }

    #[test]
    fn a_sign_in_goes_over_only_when_both_allow_it() {
        let (phone, computer) = (accounts("phone"), accounts("computer"));
        computer.spotify.set_web_session(spotify("c"), Some("Mai".into()));
        phone.youtube.set_web_session(YtMusicSessionCapture { cookie: Some("SAPISID=abc".into()), ..Default::default() }, None);
        for allowed in [(false, false), (true, false), (false, true)] {
            assert_eq!(meet(&phone, &computer, &here(&[]), allowed), (vec![], vec![]), "{allowed:?}");
            assert!(!phone.spotify.snapshot().connected && !computer.youtube.snapshot().connected);
        }
        assert_eq!(meet(&phone, &computer, &here(&[]), (true, true)), (vec![Service::Spotify], vec![Service::YouTubeMusic]));
        let there = phone.spotify.snapshot();
        assert!(there.connected);
        assert_eq!((there.display_name.as_deref(), phone.spotify.web_session().sp_dc), (Some("Mai"), Some("c".repeat(20))));
        assert!(computer.youtube.cookie_header().is_some());
        assert_eq!(meet(&phone, &computer, &here(&[]), (true, true)), (vec![], vec![]), "nothing is new the second time");
    }

    #[test]
    fn signing_out_stays_on_this_device_until_someone_signs_in_again() {
        let (phone, computer) = (accounts("out-phone"), accounts("out-computer"));
        computer.spotify.set_web_session(spotify("a"), None);
        meet(&phone, &computer, &here(&[]), (true, true));
        phone.spotify.disconnect();
        assert_eq!(meet(&phone, &computer, &here(&[]), (true, true)), (vec![], vec![]));
        assert!(computer.spotify.snapshot().connected && !phone.spotify.snapshot().connected);

        let mut later = computer.spotify.card();
        later.signed_in.as_mut().unwrap().at += 60;
        computer.spotify.take(AccountCard { signed_in: later.signed_in, ..Default::default() });
        assert_eq!(meet(&phone, &computer, &here(&[]), (true, true)), (vec![Service::Spotify], vec![]));
    }

    #[test]
    fn a_list_brought_over_on_one_is_known_on_the_other() {
        let (phone, computer) = (accounts("lists-phone"), accounts("lists-computer"));
        computer.spotify.put_playlist(entry("rain", "p1", 10));
        computer.spotify.put_playlist(entry("gone", "p9", 10));
        phone.spotify.put_playlist(entry("sun", "p2", 20));
        meet(&phone, &computer, &here(&["p1", "p2"]), (false, false));
        assert_eq!(phone.spotify.playlist_entry("rain").unwrap().local_playlist_id, "p1");
        assert_eq!(computer.spotify.playlist_entry("sun").unwrap().snapshot_id, "s20");
        assert!(phone.spotify.playlist_entry("gone").is_none(), "its playlist isn't here");

        // brought over on both before they knew of each other: the later one counts, unless it is the one that was deleted
        phone.spotify.put_playlist(entry("rain", "p3", 30));
        meet(&phone, &computer, &here(&["p1", "p2", "p3"]), (false, false));
        assert_eq!(computer.spotify.playlist_entry("rain").unwrap().local_playlist_id, "p3");
        phone.spotify.put_playlist(entry("rain", "deleted", 40));
        meet(&phone, &computer, &here(&["p2", "p3"]), (false, false));
        assert_eq!(phone.spotify.playlist_entry("rain").unwrap().local_playlist_id, "p3");
    }

    #[test]
    fn songs_left_out_follow_the_last_change() {
        let (phone, computer) = (accounts("skip-phone"), accounts("skip-computer"));
        let leave_out = |a: &Accounts, songs: &[&str]| {
            let config = a.spotify.config();
            a.spotify.save_config(crate::integrations::spotify::SpotifyConfig { excluded_tracks: songs.iter().map(|s| s.to_string()).collect(), ..config });
        };
        leave_out(&computer, &["a"]);
        meet(&phone, &computer, &here(&[]), (false, false));
        assert_eq!(phone.spotify.config().excluded_tracks, ["a"]);
        let card = phone.spotify.card();
        phone.spotify.take(AccountCard { left_out: LeftOut { at: card.left_out.at + 5, songs: vec![] }, ..Default::default() });
        meet(&phone, &computer, &here(&[]), (false, false));
        assert!(computer.spotify.config().excluded_tracks.is_empty(), "taken back in on the phone");
    }

    #[test]
    fn a_sign_in_is_never_written_to_a_log() {
        let accounts = accounts("log");
        accounts.spotify.set_web_session(spotify("s"), None);
        assert!(!format!("{:?}", accounts.tell(&here(&[]), true)).contains("ssss"));
    }
}
