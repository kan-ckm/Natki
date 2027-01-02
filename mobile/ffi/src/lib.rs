// the phone's way into natki-core: youtube, lyrics, and songs from other services
// the library, downloads, playback and everything on screen stay in the app itself

mod accounts;
mod convert;
mod http;
mod links;
mod partner;
mod people;
mod player;
mod proof;
mod shelf;
mod taste;
mod versions;

use accounts::{Account, AccountArtist, AccountSong, AccountSongs, Accounts, Brought, MusicService, SignInPage};
use convert::{CollectionPage, Found, HomeShelf, IpChoice, Item, LyricsSheet, MoodGroup, MoreSongs, SearchHints, SearchKind, Song, Stream, StreamError, Video};
use http::HttpSender;
use links::{LinkedList, LinkedTrack, MatchListener};
use people::{ArtistPage, InfoListener, Mix, SongCredits};
use player::PlayerPage;
use proof::ProofPage;
use natki_core::ai_filter::is_ai_generated_text;
use natki_core::integrations::apple_music::AppleMusicStore;
use natki_core::integrations::matcher::SharedMatchCache;
use natki_core::lyrics::models::{LyricsProvider, LyricsQuery, IMPORTED_LYRICS_NAME};
use natki_core::lyrics::parser::LyricsParser;
use natki_core::lyrics::service::LyricsService;
use natki_core::moving_covers::lookup_apple_canvas_url;
use natki_core::recommend::Recommender;
use natki_core::youtube::innertube::InnerTube;
use natki_core::youtube::models::WatchEndpoint;
use natki_core::youtube::session::{YouTubeLocale, YouTubeNetworkConfig};
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, RwLock};
use taste::{Habits, HomeFile, KeptHome};
use tokio::runtime::Runtime;
use tokio::task::JoinHandle;

uniffi::setup_scaffolding!();

// never dropped, the core lives as long as the app's process
static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("natki-core")
        .enable_all()
        .build()
        .expect("the phone can start two threads")
});

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum CoreError {
    // not called message, kotlin's Throwable already has one
    #[error("{detail}")]
    Failed { detail: String },
}

impl From<String> for CoreError {
    fn from(detail: String) -> Self {
        Self::Failed { detail }
    }
}

// work whose answer nobody waits for any more is stopped
struct StopOnDrop<T>(JoinHandle<T>);

impl<T> Drop for StopOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn cancellable<T: Send + 'static>(work: impl Future<Output = T> + Send + 'static) -> Result<T, CoreError> {
    let mut task = StopOnDrop(RUNTIME.spawn(work));
    (&mut task.0).await.map_err(|e| CoreError::from(e.to_string()))
}

// for work that changes the connection halfway and has to put it back, even when the caller left
async fn to_the_end<T: Send + 'static>(work: impl Future<Output = T> + Send + 'static) -> Result<T, CoreError> {
    RUNTIME.spawn(work).await.map_err(|e| CoreError::from(e.to_string()))
}

// whose lyrics are wanted, and whether the first one that has some beats one that has better ones
struct AskedSources {
    order: Vec<LyricsProvider>,
    order_first: bool,
}

#[derive(uniffi::Object)]
pub struct NatkiCore {
    innertube: Arc<InnerTube>,
    lyrics: Arc<LyricsService>,
    asked: RwLock<AskedSources>,
    apple: AppleMusicStore,
    accounts: Accounts,
    // youtube is told who is listening, which not everyone signed in wants
    plays_signed_in: Arc<AtomicBool>,
    matches: SharedMatchCache,
    recommender: Arc<Recommender>,
    last_home: Arc<HomeFile>,
}

#[uniffi::export]
impl NatkiCore {
    // locale like vi_VN, android has no LANG for the core to read it from
    // seal is the 32 bytes sign-ins are kept with, empty when the phone has no safe place for them
    #[uniffi::constructor]
    pub fn new(data_dir: String, locale: String, utc_offset_minutes: i32, seal: Vec<u8>, sender: Arc<dyn HttpSender>) -> Result<Arc<Self>, CoreError> {
        accounts::seal_with(&seal);
        let dir = PathBuf::from(data_dir);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let _inside = RUNTIME.enter();
        let innertube = InnerTube::for_phone(http::through(sender));
        innertube.set_locale(YouTubeLocale::parse(&locale, utc_offset_minutes));
        RUNTIME.block_on(innertube.attach_session_store(&dir));
        let lyrics = LyricsService::new(innertube.clone());
        let asked = RwLock::new(AskedSources { order: LyricsProvider::DEFAULT_ORDER.to_vec(), order_first: false });
        let accounts = Accounts::open(&dir);
        Ok(Arc::new(Self {
            apple: accounts.apple.clone(),
            accounts,
            plays_signed_in: Arc::default(),
            recommender: Recommender::new(innertube.clone()),
            innertube,
            lyrics,
            asked,
            matches: SharedMatchCache::open(&dir),
            last_home: Arc::new(HomeFile::open(&dir)),
        }))
    }

    pub fn version(&self) -> String {
        natki_core::VERSION.to_string()
    }

    pub async fn set_ip_family(&self, choice: IpChoice) -> Result<(), CoreError> {
        let innertube = self.innertube.clone();
        let config = YouTubeNetworkConfig { ip_family: choice.into(), ..Default::default() };
        to_the_end(async move { innertube.apply_network_config(config).await }).await??;
        Ok(())
    }

    // what connections use right now, which on automatic may be one the core switched to by itself
    pub fn current_ip_family(&self) -> String {
        self.innertube.current_ip_family_label().to_string()
    }

    pub async fn reset_session(&self) -> Result<(), CoreError> {
        let innertube = self.innertube.clone();
        to_the_end(async move {
            innertube.reset_session().await;
            innertube.clear_stream_cache().await;
            innertube.clear_bot_cooldown();
        })
        .await
    }

    pub fn classify_error(&self, raw: String) -> StreamError {
        convert::stream_error(&raw, self.innertube.both_ip_families_blocked())
    }

    // home and the page after it, the first alone is too short for a visitor who isn't signed in
    pub async fn home(&self) -> Result<Vec<HomeShelf>, CoreError> {
        let (innertube, last) = (self.innertube.clone(), self.last_home.clone());
        cancellable(async move {
            let first = innertube.home(None).await?;
            let mut sections = first.sections;
            if let Some(token) = first.continuation {
                if let Ok(next) = innertube.home_continuation(&token).await {
                    sections.extend(next.sections);
                }
            }
            if !sections.is_empty() {
                last.keep_youtube(&sections);
            }
            Ok(convert::shelves(sections))
        })
        .await?
    }

    // home as it was the last time, to look at while the new one is on its way or there is no connection
    pub fn kept_home(&self) -> KeptHome {
        self.last_home.read()
    }

    // home's own rows, grown from what someone plays. asks youtube some thirty times, so not on every start
    pub async fn home_for(&self, habits: Habits) -> Result<Vec<HomeShelf>, CoreError> {
        let (recommender, last) = (self.recommender.clone(), self.last_home.clone());
        cancellable(async move {
            let rows = taste::rows(&recommender, habits).await;
            if !rows.is_empty() {
                last.keep_yours(&rows);
            }
            convert::own_shelves(rows)
        })
        .await
    }

    // a pasted youtube link gives the one thing it points at
    pub async fn search(&self, query: String, kind: SearchKind) -> Result<Found, CoreError> {
        let query = query.trim().to_string();
        if query.is_empty() {
            return Ok(Found { items: Vec::new(), more: None });
        }
        let innertube = self.innertube.clone();
        cancellable(async move { Ok(innertube.search(&query, kind.filter()).await?.into()) }).await?
    }

    pub async fn search_more(&self, token: String) -> Result<Found, CoreError> {
        let innertube = self.innertube.clone();
        cancellable(async move { Ok(innertube.search_continuation(&token).await?.into()) }).await?
    }

    // while someone is still typing
    pub async fn search_hints(&self, typed: String) -> Result<SearchHints, CoreError> {
        let innertube = self.innertube.clone();
        cancellable(async move { Ok(innertube.search_suggestions(typed.trim()).await?.into()) }).await?
    }

    pub async fn moods(&self) -> Result<Vec<MoodGroup>, CoreError> {
        let innertube = self.innertube.clone();
        cancellable(async move { Ok(innertube.moods_and_genres().await?.into_iter().map(MoodGroup::from).collect()) }).await?
    }

    pub async fn mood(&self, browse_id: String, params: Option<String>) -> Result<Vec<Item>, CoreError> {
        let innertube = self.innertube.clone();
        cancellable(async move { Ok(convert::mood_items(innertube.browse_section(&browse_id, params.as_deref()).await?)) }).await?
    }

    pub async fn playlist(&self, id: String) -> Result<CollectionPage, CoreError> {
        let innertube = self.innertube.clone();
        cancellable(async move { Ok(innertube.playlist(&id).await?.into()) }).await?
    }

    pub async fn playlist_more(&self, token: String) -> Result<MoreSongs, CoreError> {
        let innertube = self.innertube.clone();
        cancellable(async move {
            let (songs, more) = innertube.playlist_continuation(&token).await?;
            Ok(MoreSongs { songs: songs.into_iter().map(Song::from).collect(), more })
        })
        .await?
    }

    pub async fn album(&self, id: String) -> Result<CollectionPage, CoreError> {
        let innertube = self.innertube.clone();
        cancellable(async move { Ok(innertube.album(&id).await?.into()) }).await?
    }

    pub async fn stream(&self, video_id: String, high_quality: bool) -> Result<Stream, CoreError> {
        let (innertube, accounts, plays_signed_in) = (self.innertube.clone(), self.accounts.clone(), self.plays_signed_in.clone());
        to_the_end(async move {
            let mut found = innertube.stream(&video_id, high_quality).await;
            // the account was turned away, so the music goes on without it
            if innertube.take_auth_expired() {
                accounts.youtube.mark_needs_reconnect();
                sign_playback_in(&innertube, &accounts, &plays_signed_in).await;
                if found.is_err() {
                    found = innertube.stream(&video_id, high_quality).await;
                }
            }
            Ok(found?.into())
        })
        .await?
    }

    // where new spotify tokens come from, given once before anything else
    pub fn lend_player_page(&self, page: Arc<dyn PlayerPage>) {
        self.accounts.spotify.use_player(player::opener(page));
    }

    // songs are asked for as the youtube music account, which has its better sound and what it may hear
    pub async fn play_with_account(&self, is_on: bool, page: Arc<dyn ProofPage>) -> Result<(), CoreError> {
        let (innertube, accounts, plays_signed_in) = (self.innertube.clone(), self.accounts.clone(), self.plays_signed_in.clone());
        to_the_end(async move {
            if is_on {
                innertube.set_builtin_potoken_provider(proof::maker(page));
            }
            plays_signed_in.store(is_on, Ordering::Release);
            sign_playback_in(&innertube, &accounts, &plays_signed_in).await;
        })
        .await
    }

    // the same recording under other ids, without the ones that are gone
    pub async fn stand_ins(&self, song: Song, gone: Vec<String>) -> Result<Vec<Song>, CoreError> {
        let innertube = self.innertube.clone();
        cancellable(async move { Ok(versions::stand_ins(&innertube, &song, &gone).await?) }).await?
    }

    // everything that could be this song, to choose from by hand
    pub async fn versions(&self, song: Song) -> Result<Vec<Song>, CoreError> {
        let innertube = self.innertube.clone();
        cancellable(async move { versions::all(&innertube, &song).await }).await
    }

    // songs that go on from this one, without it
    pub async fn radio(&self, video_id: String) -> Result<Vec<Song>, CoreError> {
        let innertube = self.innertube.clone();
        cancellable(async move {
            let found = innertube.next(WatchEndpoint::radio(&video_id), None).await?.items;
            Ok(found.into_iter().filter(|song| song.id != video_id).map(Song::from).collect())
        })
        .await?
    }

    // everything of an artist that youtube shows on one page
    pub async fn artist(&self, id: String) -> Result<ArtistPage, CoreError> {
        let innertube = self.innertube.clone();
        cancellable(async move { Ok(innertube.artist(&id).await?.into()) }).await?
    }

    // the songs behind an artist's shuffle and radio buttons
    pub async fn mix(&self, mix: Mix) -> Result<Vec<Song>, CoreError> {
        let innertube = self.innertube.clone();
        cancellable(async move { Ok(innertube.next(mix.into(), None).await?.items.into_iter().map(Song::from).collect()) }).await?
    }

    // the pages a song belongs to, which the library doesn't keep
    pub async fn song_credits(&self, video_id: String) -> Result<SongCredits, CoreError> {
        let innertube = self.innertube.clone();
        cancellable(async move { Ok(people::find_song(&innertube, &video_id).await?.into()) }).await?
    }

    // tells more with every source that answers, and is over once all of them have
    pub async fn song_info(&self, song: Song, listener: Arc<dyn InfoListener>) -> Result<(), CoreError> {
        let innertube = self.innertube.clone();
        cancellable(async move { people::tell_about(&innertube, song.into(), listener).await }).await
    }

    // by its title or whoever made it
    pub fn looks_ai_made(&self, title: String, by: String) -> bool {
        is_ai_generated_text(&title) || is_ai_generated_text(&by)
    }

    // for a link that stopped working, the next stream() asks youtube for a new one
    pub async fn forget_stream(&self, video_id: String) {
        self.innertube.invalidate_stream(&video_id).await;
    }

    // the song's own music video without its sound, none when it has no real one
    pub async fn video(&self, song: Song, high_quality: bool) -> Result<Option<Video>, CoreError> {
        let innertube = self.innertube.clone();
        let Some(id) = cancellable(async move { innertube.find_music_video_id(&song.into()).await }).await? else {
            return Ok(None);
        };
        let innertube = self.innertube.clone();
        to_the_end(async move { Ok(Some(innertube.video_stream(&id, high_quality).await?.into())) }).await?
    }

    // a short clip without an end that apple music has for the cover, to be played in a loop. none for most songs
    pub async fn moving_cover(&self, song: Song) -> Result<Option<String>, CoreError> {
        let http = self.innertube.http.clone();
        cancellable(async move {
            let album = Some(song.album.trim()).filter(|a| !a.is_empty());
            lookup_apple_canvas_url(&http, &song.title, &song.artist, album, song.duration_secs).await
        })
        .await
    }

    pub async fn forget_video(&self, video_id: String) {
        self.innertube.forget_video_stream(&video_id).await;
    }

    // why the last song was turned away, client by client, for the log
    pub fn take_refusal_detail(&self) -> Option<String> {
        self.innertube.take_last_playability()
    }

    // the sources someone can pick by hand, by the name lyrics come back under
    pub fn lyrics_sources(&self) -> Vec<String> {
        LyricsProvider::DEFAULT_ORDER.iter().map(|p| p.display_name().to_string()).collect()
    }

    // the sources to ask from now on, by the names lyrics_sources gives. naming none asks all of them, lyrics can't be turned off this way
    pub async fn set_lyrics_sources(&self, names: Vec<String>, order_first: bool) -> Result<(), CoreError> {
        let mut order: Vec<LyricsProvider> =
            names.iter().filter_map(|name| LyricsProvider::DEFAULT_ORDER.into_iter().find(|p| p.display_name() == name)).collect();
        if order.is_empty() {
            order = LyricsProvider::DEFAULT_ORDER.to_vec();
        }
        *self.asked.write().unwrap_or_else(|e| e.into_inner()) = AskedSources { order, order_first };
        let service = self.lyrics.clone();
        cancellable(async move { service.clear_cache().await }).await?;
        Ok(())
    }

    // from one source when it is named, otherwise the best any of them has
    pub async fn lyrics(&self, song: Song, source: Option<String>) -> Result<Option<LyricsSheet>, CoreError> {
        let query = LyricsQuery::from_song(&song.into(), None, None);
        let service = self.lyrics.clone();
        let (order, order_first) = {
            let asked = self.asked.read().unwrap_or_else(|e| e.into_inner());
            (asked.order.clone(), asked.order_first)
        };
        cancellable(async move {
            let Some(name) = source else {
                return service.lyrics(query, &order, order_first).await.best.map(LyricsSheet::from);
            };
            let one = LyricsProvider::DEFAULT_ORDER.into_iter().find(|p| p.display_name() == name)?;
            service.all_candidates(query, &[one]).await.into_iter().next().map(|c| c.lyrics.into())
        })
        .await
    }

    // a spotify or apple music link, youtube's own are answered by search
    pub fn is_other_service_link(&self, text: String) -> bool {
        links::is_link(&text)
    }

    pub async fn open_link(&self, url: String) -> Result<LinkedList, CoreError> {
        let (innertube, apple) = (self.innertube.clone(), self.apple.clone());
        cancellable(async move { Ok(links::open(&innertube, &apple, &url).await?) }).await?
    }

    // finds the songs on youtube one after another, false when it had to stop early
    pub async fn find_linked_songs(&self, tracks: Vec<LinkedTrack>, listener: Arc<dyn MatchListener>) -> Result<bool, CoreError> {
        cancellable(links::find_all(self.innertube.clone(), self.matches.clone(), tracks, listener)).await
    }

    // what a song from another service may be, to choose from by hand
    pub async fn candidates(&self, track: links::LinkedTrack) -> Result<Vec<Song>, CoreError> {
        let innertube = self.innertube.clone();
        cancellable(async move { links::candidates(&innertube, track).await }).await
    }

    // the next import takes this one without looking
    pub fn choose_match(&self, track: links::LinkedTrack, song: Song) {
        self.matches.pin(&track.into(), song.into());
    }

    // all of these read and write small files

    pub fn account(&self, service: MusicService) -> Account {
        self.accounts.account(service)
    }

    pub async fn sign_out(&self, service: MusicService) -> Result<(), CoreError> {
        let (innertube, accounts, plays_signed_in) = (self.innertube.clone(), self.accounts.clone(), self.plays_signed_in.clone());
        to_the_end(async move {
            accounts.sign_out(service);
            sign_playback_in(&innertube, &accounts, &plays_signed_in).await;
        })
        .await
    }

    // from now on these songs of the list are not brought over, and those are again
    pub fn leave_out(&self, service: MusicService, list: String, out: Vec<String>, back: Vec<String>) {
        self.accounts.leave_out(service, &list, out, back);
    }

    pub fn choose_lists(&self, service: MusicService, ids: Vec<String>) {
        self.accounts.choose(service, ids);
    }

    pub fn set_auto_import(&self, service: MusicService, is_on: bool) {
        self.accounts.set_auto_import(service, is_on);
    }

    pub fn is_import_due(&self, service: MusicService) -> bool {
        self.accounts.is_due(service)
    }

    pub fn brought_list(&self, service: MusicService, list: String, playlist_id: String) {
        self.accounts.brought_list(service, &list, playlist_id);
    }

    pub fn import_ended(&self, service: MusicService, brought: Brought) {
        self.accounts.import_ended(service, brought);
    }

    // what the last import brought, which is then forgotten
    pub fn take_back(&self, service: MusicService) -> Option<Brought> {
        self.accounts.take_back(service)
    }

    // once the page says it is done. the old session is gone by then, so it isn't left halfway
    pub async fn sign_in(&self, page: Arc<SignInPage>) -> Result<Account, CoreError> {
        let (innertube, accounts, plays_signed_in) = (self.innertube.clone(), self.accounts.clone(), self.plays_signed_in.clone());
        Ok(to_the_end(async move {
            let account = accounts.sign_in(&innertube, &page).await;
            sign_playback_in(&innertube, &accounts, &plays_signed_in).await;
            account
        })
        .await??)
    }

    pub async fn refresh_account(&self, service: MusicService) -> Result<Account, CoreError> {
        let (innertube, accounts) = (self.innertube.clone(), self.accounts.clone());
        Ok(cancellable(async move { accounts.refresh(&innertube, service).await }).await??)
    }

    pub async fn account_songs(&self, service: MusicService, list: String) -> Result<AccountSongs, CoreError> {
        let (innertube, accounts, known) = (self.innertube.clone(), self.accounts.clone(), self.matches.clone());
        Ok(cancellable(async move { accounts.songs(&innertube, &known, service, &list).await }).await??)
    }

    pub async fn list_songs(&self, service: MusicService, list: String) -> Result<Vec<AccountSong>, CoreError> {
        let (innertube, accounts) = (self.innertube.clone(), self.accounts.clone());
        Ok(cancellable(async move { accounts.list_songs(&innertube, service, &list).await }).await??)
    }

    // whoever is followed there, still to be found on youtube when they have no id
    pub async fn account_artists(&self, service: MusicService) -> Result<Vec<AccountArtist>, CoreError> {
        let (innertube, accounts) = (self.innertube.clone(), self.accounts.clone());
        Ok(cancellable(async move { accounts.artists(&innertube, service).await }).await??)
    }

    // step counts those looked for before this one. fails only when there is no use in going on
    pub async fn find_artist(&self, artist: AccountArtist, step: u32) -> Result<Option<AccountArtist>, CoreError> {
        let innertube = self.innertube.clone();
        Ok(cancellable(async move { accounts::find_artist(&innertube, artist, step).await }).await??)
    }

    // the picture a list has at its service
    pub async fn account_cover(&self, url: String) -> Result<Vec<u8>, CoreError> {
        let innertube = self.innertube.clone();
        Ok(cancellable(async move { accounts::cover(&innertube, &url).await }).await??)
    }

    // lyrics someone pasted or opened from a file
    pub fn parse_lyrics(&self, raw: String) -> Option<LyricsSheet> {
        let mut lyrics = LyricsParser::parse(&raw, LyricsProvider::Module)?;
        lyrics.provider_name = IMPORTED_LYRICS_NAME.to_string();
        Some(lyrics.into())
    }
}

// whether and as whom songs are asked for, after anything that changes it
pub(crate) async fn sign_playback_in(innertube: &Arc<InnerTube>, accounts: &Accounts, plays_signed_in: &AtomicBool) {
    let auth = accounts.youtube.to_session_auth(plays_signed_in.load(Ordering::Acquire), false);
    let is_on = auth.use_for_playback && auth.has_cookie();
    innertube.set_session_auth(auth).await;
    if is_on {
        // ready before the next song asks for it
        let innertube = innertube.clone();
        tokio::spawn(async move { innertube.warm_builtin_potoken().await });
    }
}

#[cfg(test)]
mod tests {
    use super::convert::ErrorKind;
    use super::*;

    fn core(tag: &str) -> Arc<NatkiCore> {
        let dir = std::env::temp_dir().join(format!("natki-ffi-{tag}-{}", std::process::id()));
        NatkiCore::new(dir.to_string_lossy().into_owned(), "vi_VN".into(), 420, Vec::new(), Arc::new(http::tests::Reqwest::default())).unwrap()
    }

    #[test]
    fn choosing_an_ip_family_and_resetting_work_without_a_network() {
        let core = core("ip");
        RUNTIME.block_on(async {
            core.set_ip_family(IpChoice::V4).await.unwrap();
            assert_eq!(core.current_ip_family(), "V4");
            core.set_ip_family(IpChoice::Auto).await.unwrap();
            assert_eq!(core.current_ip_family(), "Auto");
            core.reset_session().await.unwrap();
            assert!(core.search("   ".into(), SearchKind::Songs).await.unwrap().items.is_empty());
        });
    }

    #[test]
    fn lyrics_sources_follow_the_choice_and_never_run_out() {
        let core = core("sources");
        let asked = || core.asked.read().unwrap().order.iter().map(|p| p.display_name().to_string()).collect::<Vec<_>>();
        let all = core.lyrics_sources();
        let two = vec![all[3].clone(), all[0].clone()];
        RUNTIME.block_on(async {
            core.set_lyrics_sources([two.clone(), vec!["Gone".into()]].concat(), true).await.unwrap();
            assert_eq!(asked(), two);
            assert!(core.asked.read().unwrap().order_first);
            core.set_lyrics_sources(Vec::new(), false).await.unwrap();
            assert_eq!(asked(), all);
        });
    }

    #[test]
    fn imported_lyrics_keep_their_times_and_lose_their_markers() {
        let core = core("lrc");
        let sheet = core.parse_lyrics("[ar:Natki]\n[offset:500]\n[00:05.50]First line\n[00:10.25]Second line".into()).unwrap();
        assert!(sheet.is_synced);
        let lines: Vec<(i64, &str)> = sheet.lines.iter().map(|l| (l.time_ms, l.text.as_str())).collect();
        assert_eq!(lines, [(5_000, "First line"), (9_750, "Second line")]);

        let marked = core.parse_lyrics("[00:01.000]{agent:v1}<00:01.000>Hello <00:01.500>world\n[00:03.200]{bg}<00:03.200>Echo   line".into()).unwrap();
        assert_eq!(marked.lines[0].text, "Hello world");
        let words: Vec<(&str, i64)> = marked.lines[0].words.iter().map(|w| (w.text.trim(), w.start_ms)).collect();
        assert_eq!(words, [("Hello", 1_000), ("world", 1_500)]);
        assert!(sheet.lines[0].words.is_empty());

        let plain = core.parse_lyrics("Verse one\nVerse two".into()).unwrap();
        assert!(!plain.is_synced);
        assert_eq!(plain.lines.len(), 2);
        assert!(core.parse_lyrics("  \n ".into()).is_none());
    }

    #[test]
    fn refusals_are_sorted_the_way_the_app_explains_them() {
        let core = core("errors");
        let kind = |raw: &str| core.classify_error(raw.into()).kind;
        let bot = core.classify_error("Sign in to confirm you're not a bot. Wait 45s.".into());
        assert_eq!((bot.kind, bot.wait_secs), (ErrorKind::BotCheck, Some(45)));
        assert_eq!(kind("VISIONOS: HTTP 403 probe failed"), ErrorKind::CdnForbidden);
        assert_eq!(kind("Unable to resolve host \"music.youtube.com\""), ErrorKind::Network);
        assert_eq!(kind("Video unavailable"), ErrorKind::GeoOrUnavailable);
        assert_eq!(kind("something else"), ErrorKind::Other);
    }

    #[test]
    #[ignore = "talks to youtube"]
    fn live_a_song_that_is_gone_is_found_elsewhere() {
        let core = core("gone");
        let song = Song {
            id: "kXYiU_JCYtU".into(),
            title: "Numb".into(),
            artist: "Linkin Park".into(),
            album: String::new(),
            duration_secs: Some(187),
            thumbnail: String::new(),
            explicit: false,
        };
        RUNTIME.block_on(async {
            let others = core.stand_ins(song.clone(), vec![song.id.clone()]).await.unwrap();
            println!("{:?}", others.iter().map(|s| (&s.id, &s.title, &s.artist, s.duration_secs)).collect::<Vec<_>>());
            assert!(!others.is_empty() && others.iter().all(|s| s.id != song.id));
            core.stream(others[0].id.clone(), true).await.unwrap();
            assert!(core.versions(song).await.unwrap().len() > 1);
        });
    }

    #[test]
    #[ignore = "talks to YouTube and iTunes"]
    fn live_home_grows_from_what_was_played() {
        let core = core("taste");
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        let played = |id: &str, title: &str, artist: &str| taste::Played {
            song: Song { id: id.into(), title: title.into(), artist: artist.into(), album: String::new(), duration_secs: None, thumbnail: String::new(), explicit: false },
            at_ms: now,
        };
        let habits = Habits {
            plays: vec![played("fJ9rUzIMcZQ", "Bohemian Rhapsody", "Queen"), played("kXYiU_JCYtU", "Numb", "Linkin Park")],
            liked: Vec::new(),
            skips: Vec::new(),
            followed: Vec::new(),
            unwanted_songs: Vec::new(),
            unwanted_artists: Vec::new(),
        };
        let started = std::time::Instant::now();
        let rows = RUNTIME.block_on(core.home_for(habits)).unwrap();
        for row in &rows {
            println!("{:?} {} ({} cards)", row.reason, row.title, row.items.len());
        }
        println!("took {:?}", started.elapsed());
        assert!(rows.iter().any(|r| r.reason == Some(taste::ShelfReason::BecauseYouLike)));
        assert!(rows.iter().any(|r| r.reason == Some(taste::ShelfReason::MoreLike)));
        assert_eq!(core.kept_home().yours.len(), rows.len());
    }

    // the audio version of a song leads to its video, and a video to itself
    #[test]
    #[ignore = "talks to YouTube"]
    fn live_songs_find_their_videos() {
        let core = core("video");
        let song = |id: &str, title: &str, artist: &str| Song {
            id: id.into(),
            title: title.into(),
            artist: artist.into(),
            album: String::new(),
            duration_secs: None,
            thumbnail: String::new(),
            explicit: false,
        };
        RUNTIME.block_on(async {
            for (song, video) in [
                (song("lYBUbBu4W08", "Never Gonna Give You Up", "Rick Astley"), Some("dQw4w9WgXcQ")),
                (song("dQw4w9WgXcQ", "Never Gonna Give You Up", "Rick Astley"), Some("dQw4w9WgXcQ")),
                (song("RKvRLLQtDbg", "Lạc Trôi", "Sơn Tùng M-TP"), Some("Llw9Q6akRo4")),
            ] {
                let found = core.video(song.clone(), false).await.unwrap();
                println!("{} -> {:?}", song.id, found.as_ref().map(|v| (&v.id, v.width, v.height, v.is_hls)));
                assert_eq!(found.as_ref().map(|v| v.id.as_str()), video);
                assert!(found.is_none_or(|v| v.height <= 480));
            }
        });
    }

    // what the phone plays over the cover, and nothing for a song apple has no clip of
    #[test]
    #[ignore = "talks to Apple Music"]
    fn live_songs_find_their_moving_covers() {
        let core = core("moving");
        let song = |title: &str, artist: &str, album: &str, secs: i64| Song {
            id: "x".into(),
            title: title.into(),
            artist: artist.into(),
            album: album.into(),
            duration_secs: Some(secs),
            thumbnail: String::new(),
            explicit: false,
        };
        RUNTIME.block_on(async {
            let found = core.moving_cover(song("Blinding Lights", "The Weeknd", "After Hours", 200)).await.unwrap();
            println!("{found:?}");
            assert!(found.is_some_and(|url| url.starts_with("https://") && url.contains(".m3u8")));
            assert_eq!(core.moving_cover(song("Qzxv Nothing Like It", "Nobody Qzxv", "", 100)).await.unwrap(), None);
        });
    }

    // youtube hands out a hundred songs at a time, the count it gives has to be reached
    #[test]
    #[ignore = "talks to YouTube"]
    fn live_long_playlist_loads_to_the_end() {
        let core = core("long");
        RUNTIME.block_on(async {
            let mut long = None;
            for item in core.search("top 500 songs of all time".into(), SearchKind::Playlists).await.unwrap().items.into_iter().take(6) {
                let Item::Group { collection } = item else { continue };
                let page = core.playlist(collection.id).await.unwrap();
                if page.more.is_some() {
                    long = Some(page);
                    break;
                }
            }
            let page = long.expect("a playlist of more than a hundred songs");
            println!("{} | {} | first {}", page.title, page.subtitle, page.songs.len());
            // the second page can start over from the first song, so what matters is how many are new
            let mut seen: std::collections::HashSet<String> = page.songs.into_iter().map(|s| s.id).collect();
            let first = seen.len();
            let mut more = page.more;
            while let Some(token) = more {
                let next = core.playlist_more(token).await.unwrap();
                let (got, before) = (next.songs.len(), seen.len());
                seen.extend(next.songs.into_iter().map(|s| s.id));
                println!("  +{got}, {} new", seen.len() - before);
                more = next.more;
            }
            assert!(seen.len() > first);
        });
    }

    // songs of a public list from another service, and the first few of them on youtube
    #[test]
    #[ignore = "talks to Spotify, Apple Music and YouTube"]
    fn live_links_become_songs() {
        struct Print;
        impl MatchListener for Print {
            fn step(&self, step: links::MatchStep) {
                match step {
                    links::MatchStep::Found { song, sure } => println!("  {} - {} sure={sure}", song.title, song.artist),
                    other => println!("  {other:?}"),
                }
            }
        }
        let core = core("links");
        RUNTIME.block_on(async {
            for url in [
                "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M",
                "https://open.spotify.com/playlist/37i9dQZF1DWXRqgorJj26U",
                "https://music.apple.com/us/playlist/todays-hits/pl.f4d106fed2bd41149aaacabb233eb5eb",
            ] {
                let list = core.open_link(url.into()).await.unwrap();
                println!("{} | {} | {} songs", list.key, list.title, list.tracks.len());
                assert!(!list.tracks.is_empty() && !list.one_song);
                assert!(core.find_linked_songs(list.tracks.into_iter().take(4).collect(), Arc::new(Print)).await.unwrap());
            }
        });
    }

    // from a song to who made it, on to everything else of theirs, and what is known about it
    #[test]
    #[ignore = "talks to YouTube, Genius, Wikipedia and Musixmatch"]
    fn live_a_song_leads_to_its_artist_and_album() {
        struct Print;
        impl InfoListener for Print {
            fn known(&self, info: people::SongInfo) {
                println!("  {info:?}");
            }
        }
        let core = core("people");
        RUNTIME.block_on(async {
            let found = core.search("bruno mars uptown funk".into(), SearchKind::Songs).await.unwrap();
            let song = found.items.into_iter().find_map(|i| if let Item::Track { song } = i { Some(song) } else { None }).unwrap();
            let credits = core.song_credits(song.id.clone()).await.unwrap();
            println!("{}: {credits:?}", song.title);
            let album = core.album(credits.album.unwrap().id.unwrap()).await.unwrap();
            println!("album {} by {:?}, {} songs", album.title, album.artists, album.songs.len());
            assert!(!album.artists.is_empty());
            core.song_info(song, Arc::new(Print)).await.unwrap();

            let found = core.search("son tung mtp".into(), SearchKind::Artists).await.unwrap();
            let Some(Item::Person { artist }) = found.items.into_iter().next() else { panic!("no artist") };
            println!("{artist:?}");
            let page = core.artist(artist.id).await.unwrap();
            println!("{} | {} | {} | about {} letters", page.name, page.audience, page.photo, page.about.len());
            for shelf in &page.shelves {
                println!("  {}: {} items, more {:?} {:?}", shelf.title, shelf.items.len(), shelf.more_id, shelf.more_params);
            }
            for shelf in page.shelves.iter().filter(|s| s.more_id.as_ref().is_some_and(|id| !id.starts_with("VL"))) {
                let more = core.mood(shelf.more_id.clone().unwrap(), shelf.more_params.clone()).await.unwrap();
                println!("  all of {}: {}", shelf.title, more.len());
            }
            for mix in [page.shuffle, page.radio].into_iter().flatten() {
                println!("  {mix:?}: {} songs", core.mix(mix.clone()).await.unwrap().len());
            }
        });
    }

    // the whole way a song takes on the phone, against the real youtube
    #[test]
    #[ignore = "talks to YouTube"]
    fn live_search_hints_further_pages_and_moods() {
        let core = core("live-search");
        RUNTIME.block_on(async {
            let hints = core.search_hints("son tung".into()).await.unwrap();
            println!("hints: {:?} and {} items", hints.queries, hints.items.len());
            assert!(!hints.queries.is_empty());
            for kind in [SearchKind::Songs, SearchKind::Albums, SearchKind::Playlists] {
                let first = core.search("lofi".into(), kind).await.unwrap();
                let next = core.search_more(first.more.clone().expect("a second page")).await.unwrap();
                println!("{kind:?}: {} then {}, more: {}", first.items.len(), next.items.len(), next.more.is_some());
                assert!(!next.items.is_empty());
            }
            let groups = core.moods().await.unwrap();
            for group in &groups {
                println!("{}: {:?}", group.title, group.moods.iter().map(|m| (m.title.as_str(), m.color)).collect::<Vec<_>>());
            }
            for mood in groups.iter().flat_map(|g| g.moods.iter().step_by(9)) {
                let items = core.mood(mood.browse_id.clone(), mood.params.clone()).await.unwrap();
                println!("{}: {} items", mood.title, items.len());
                assert!(!items.is_empty(), "{}", mood.title);
            }
        });
    }

    #[test]
    #[ignore = "talks to YouTube"]
    fn live_home_search_collection_stream_and_lyrics() {
        let core = core("live");
        RUNTIME.block_on(async {
            let shelves = core.home().await.unwrap();
            assert!(shelves.iter().any(|s| !s.items.is_empty()));
            let found = core.search("son tung mtp chung ta cua hien tai".into(), SearchKind::Songs).await.unwrap().items;
            let Some(Item::Track { song }) = found.first().cloned() else { panic!("no song: {found:?}") };
            assert!(!song.artist.is_empty() && song.duration_secs.is_some(), "{song:?}");
            for kind in [SearchKind::Albums, SearchKind::Playlists] {
                let items = core.search("son tung mtp".into(), kind).await.unwrap().items;
                let Some(Item::Group { collection }) = items.first().cloned() else { panic!("{kind:?}: {items:?}") };
                let page = if collection.is_album { core.album(collection.id).await } else { core.playlist(collection.id).await }.unwrap();
                assert!(!page.songs.is_empty(), "{kind:?} {}", page.title);
                println!("{kind:?}: {} | {} | {} songs", page.title, page.subtitle, page.songs.len());
            }
            let sheet = core.lyrics(song.clone(), None).await.unwrap().expect("lyrics");
            println!("lyrics: {} synced={} {} lines", sheet.source, sheet.is_synced, sheet.lines.len());
            match core.stream(song.id.clone(), true).await {
                Ok(s) => println!("stream: {} hls={} family={:?}", s.label, s.is_hls, s.ip_family),
                // an unsigned visitor is turned away now and then whatever the code does
                Err(e) => println!("stream turned away: {e} | {:?}", core.take_refusal_detail()),
            }
        });
    }
}
