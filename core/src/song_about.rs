// song facts, about notes, artist portraits and store links ported from the phone loaders

use crate::youtube::innertube::InnerTube;
use crate::youtube::models::SongItem;
use crate::youtube::search::without_guests;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

const UA: &str = "Natki (+https://github.com/kan-ckm/Natki)";
const GENIUS_API: &str = "https://genius.com/api";
const WIKIDATA_API: &str = "https://www.wikidata.org/w/api.php";
const MUSIXMATCH_API: &str = "https://apic.musixmatch.com/ws/1.1/";
const MUSIXMATCH_APP_ID: &str = "android-player-v1.0";
const REQ_TIMEOUT: Duration = Duration::from_secs(10);

// wikidata item kinds for songs, singles and musical compositions
const SONG_KINDS: &[&str] = &["Q7366", "Q134556", "Q2188189", "Q105543609", "Q55850593"];

static ABOUT_CACHE: OnceLock<Mutex<HashMap<String, SongAbout>>> = OnceLock::new();
static AVATAR_CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
static MXM_TOKEN: OnceLock<tokio::sync::Mutex<Option<String>>> = OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AboutSource {
    Genius,
    Wikipedia,
    Musixmatch,
    YouTube,
}

impl AboutSource {
    pub const ALL: [AboutSource; 4] = [
        AboutSource::Genius,
        AboutSource::Wikipedia,
        AboutSource::Musixmatch,
        AboutSource::YouTube,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Genius => "genius",
            Self::Wikipedia => "wikipedia",
            Self::Musixmatch => "musixmatch",
            Self::YouTube => "youtube",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Genius => "Genius",
            Self::Wikipedia => "Wikipedia",
            Self::Musixmatch => "Musixmatch",
            Self::YouTube => "YouTube",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s {
            "wikipedia" => Self::Wikipedia,
            "musixmatch" => Self::Musixmatch,
            "youtube" => Self::YouTube,
            _ => Self::Genius,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreKind {
    Spotify,
    YouTubeMusic,
    AppleMusic,
    Tidal,
}

impl StoreKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Spotify => "Spotify",
            Self::YouTubeMusic => "YouTube Music",
            Self::AppleMusic => "Apple Music",
            Self::Tidal => "TIDAL",
        }
    }
}

#[derive(Clone, Debug)]
pub struct AboutArtist {
    pub id: Option<String>,
    pub name: String,
    pub image_url: Option<String>,
}

#[derive(Clone, Debug)]
pub struct StoreLink {
    pub kind: StoreKind,
    pub url: String,
}

#[derive(Clone, Debug, Default)]
pub struct SongAbout {
    pub song_id: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub length_secs: Option<i64>,
    pub genre: Option<String>,
    // 2014-03-17, 2020-11 or 2019, readable_date and the phone turn it into words
    pub released: Option<String>,
    pub written_by: Option<String>,
    pub produced_by: Option<String>,
    pub label: Option<String>,
    pub genius_done: bool,
    pub genius_about: Option<String>,
    pub genius_url: Option<String>,
    pub wiki_done: bool,
    pub wiki_about: Option<String>,
    pub wiki_url: Option<String>,
    pub musixmatch_done: bool,
    pub musixmatch_about: Option<String>,
    pub musixmatch_url: Option<String>,
    pub youtube_done: bool,
    pub youtube_about: Option<String>,
    pub artists: Vec<AboutArtist>,
    pub links: Vec<StoreLink>,
}

impl SongAbout {
    // instant baseline before any network lookup answers, using what the song item already knows
    pub fn initial(song: &SongItem) -> Self {
        let avatars = AVATAR_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
        let guard = avatars.lock().ok();
        let artists: Vec<AboutArtist> = song
            .artists
            .iter()
            .map(|a| {
                let cached = a.id.as_ref().and_then(|id| guard.as_ref().and_then(|m| m.get(id).cloned()));
                AboutArtist { id: a.id.clone(), name: a.name.clone(), image_url: cached }
            })
            .collect();
        drop(guard);
        let artist_str = song.artist_names();
        Self {
            song_id: song.id.clone(),
            artist: (!artist_str.is_empty()).then_some(artist_str),
            album: song.album.as_ref().map(|a| a.name.clone()),
            length_secs: song.duration.filter(|&d| d > 0),
            artists,
            links: build_links(song, None, None),
            ..Self::default()
        }
    }

    pub fn facts_done(&self) -> bool {
        self.genius_done && self.wiki_done && self.musixmatch_done
    }

    pub fn all_done(&self) -> bool {
        self.facts_done() && self.youtube_done
    }

    pub fn text_for(&self, source: AboutSource) -> Option<&str> {
        match source {
            AboutSource::Genius => self.genius_about.as_deref(),
            AboutSource::Wikipedia => self.wiki_about.as_deref(),
            AboutSource::Musixmatch => self.musixmatch_about.as_deref(),
            AboutSource::YouTube => self.youtube_about.as_deref(),
        }
    }

    pub fn done_for(&self, source: AboutSource) -> bool {
        match source {
            AboutSource::Genius => self.genius_done,
            AboutSource::Wikipedia => self.wiki_done,
            AboutSource::Musixmatch => self.musixmatch_done,
            AboutSource::YouTube => self.youtube_done,
        }
    }

    pub fn url_for(&self, source: AboutSource) -> Option<&str> {
        match source {
            AboutSource::Genius => self.genius_url.as_deref(),
            AboutSource::Wikipedia => self.wiki_url.as_deref(),
            AboutSource::Musixmatch => self.musixmatch_url.as_deref(),
            AboutSource::YouTube => None,
        }
    }

    // keeps the chosen source while loading or when it has text, else falls back to the first one that does
    pub fn preview_source(&self, picked: AboutSource) -> AboutSource {
        if !self.done_for(picked) || self.text_for(picked).is_some() {
            return picked;
        }
        AboutSource::ALL
            .into_iter()
            .find(|&s| self.text_for(s).is_some())
            .unwrap_or(picked)
    }

    pub fn first_other_with_text(&self, current: AboutSource) -> Option<AboutSource> {
        AboutSource::ALL
            .into_iter()
            .find(|&s| s != current && self.text_for(s).is_some())
    }
}

// returns cached song info immediately when complete, else runs every source in parallel and reports each update
pub async fn load(innertube: &InnerTube, song: &SongItem, on_update: impl Fn(SongAbout) + Send + Sync) {
    let cache = ABOUT_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(cached) = cache.lock().ok().and_then(|m| m.get(&song.id).cloned()) {
        if cached.all_done() {
            on_update(cached);
            return;
        }
    }

    let state = Arc::new(Mutex::new(SongAbout::initial(song)));
    let spotify_id: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let apple_id: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let lead_artist = song.artists.first().map(|a| a.name.clone()).unwrap_or_default();
    let title = without_guests(&song.title);
    let duration = song.duration.filter(|&d| d > 0);

    // send the instant baseline first so cached artist avatars and links appear immediately
    if let Ok(cur) = state.lock() {
        on_update(cur.clone());
    }

    let publish = |mutate: &dyn Fn(&mut SongAbout)| {
        if let Ok(mut guard) = state.lock() {
            mutate(&mut guard);
            let sp = spotify_id.lock().ok().and_then(|s| s.clone());
            let ap = apple_id.lock().ok().and_then(|a| a.clone());
            guard.links = build_links(song, sp.as_deref(), ap.as_deref());
            let snap = guard.clone();
            drop(guard);
            if snap.all_done() {
                if let Ok(mut c) = cache.lock() {
                    if c.len() > 64 {
                        c.clear();
                    }
                    c.insert(song.id.clone(), snap.clone());
                }
            }
            on_update(snap);
        }
    };

    let yt_fut = async {
        let desc = if song.is_remote_or_local() || song.id.starts_with("LOCAL_") {
            None
        } else {
            innertube.media_description(&song.id).await
        };
        publish(&|a| {
            a.youtube_done = true;
            a.youtube_about = desc.clone();
        });
    };

    let genius_fut = async {
        let found = if lead_artist.is_empty() {
            None
        } else {
            fetch_genius(&innertube.http, &title, &lead_artist).await
        };
        if let Some(ref g) = found {
            if g.spotify_id.is_some() {
                if let Ok(mut s) = spotify_id.lock() {
                    if s.is_none() {
                        *s = g.spotify_id.clone();
                    }
                }
            }
            if g.apple_music_id.is_some() {
                if let Ok(mut a) = apple_id.lock() {
                    if a.is_none() {
                        *a = g.apple_music_id.clone();
                    }
                }
            }
        }
        publish(&|a| {
            a.genius_done = true;
            if let Some(ref g) = found {
                a.genius_about = g.about.clone();
                a.genius_url = (!g.page_url.is_empty()).then(|| g.page_url.clone());
                if a.album.is_none() {
                    a.album = g.album.clone();
                }
                if a.genre.is_none() && !g.genres.is_empty() {
                    a.genre = Some(join_genres(&g.genres));
                }
                if a.released.is_none() {
                    a.released = g.release_date.clone().filter(|d| readable_date(d).is_some());
                }
                if a.written_by.is_none() && !g.writers.is_empty() {
                    a.written_by = Some(g.writers.join(", "));
                }
                if a.produced_by.is_none() && !g.producers.is_empty() {
                    a.produced_by = Some(g.producers.join(", "));
                }
                if let (Some(lead), Some(img)) = (a.artists.first_mut(), g.artist_image_url.as_ref()) {
                    let g_lead = g.artist.split('(').next().unwrap_or("").trim();
                    if lead.image_url.is_none() && g_lead.eq_ignore_ascii_case(lead.name.trim()) {
                        lead.image_url = Some(img.clone());
                    }
                }
            }
        });
    };

    let wiki_fut = async {
        let found = if lead_artist.is_empty() {
            None
        } else {
            fetch_wikipedia(&innertube.http, &title, &lead_artist).await
        };
        publish(&|a| {
            a.wiki_done = true;
            if let Some(ref w) = found {
                a.wiki_about = w.about.clone();
                a.wiki_url = w.article_url.clone();
                if a.genre.is_none() && !w.genres.is_empty() {
                    a.genre = Some(join_genres(&w.genres));
                }
                if a.released.is_none() {
                    a.released = w.release_date.clone().filter(|d| readable_date(d).is_some());
                }
                if a.written_by.is_none() && !w.writers.is_empty() {
                    a.written_by = Some(w.writers.join(", "));
                }
                if a.produced_by.is_none() && !w.producers.is_empty() {
                    a.produced_by = Some(w.producers.join(", "));
                }
                if a.label.is_none() {
                    a.label = w.label.clone();
                }
            }
        });
    };

    let mxm_fut = async {
        let found = if lead_artist.is_empty() {
            None
        } else {
            fetch_musixmatch(&innertube.http, &title, &lead_artist, duration).await
        };
        if let Some(ref m) = found {
            if m.spotify_id.is_some() {
                if let Ok(mut s) = spotify_id.lock() {
                    *s = m.spotify_id.clone();
                }
            }
            if m.apple_music_id.is_some() {
                if let Ok(mut a) = apple_id.lock() {
                    *a = m.apple_music_id.clone();
                }
            }
        }
        publish(&|a| {
            a.musixmatch_done = true;
            if let Some(ref m) = found {
                a.musixmatch_about = m.meaning.clone();
                a.musixmatch_url = m.page_url.clone();
                if a.album.is_none() {
                    a.album = m.album.clone();
                }
                if !m.genres.is_empty() {
                    a.genre = Some(join_genres(&m.genres));
                }
                if let Some(date) = m.release_date.clone().filter(|d| readable_date(d).is_some()) {
                    a.released = Some(date);
                }
            }
        });
    };

    let avatars_fut = async {
        let ids: Vec<(String, String)> = song
            .artists
            .iter()
            .filter_map(|a| Some((a.id.clone()?, a.name.clone())))
            .filter(|(id, _)| !id.is_empty())
            .collect();
        if ids.is_empty() {
            return;
        }
        let mut fetched: Vec<(String, String)> = Vec::new();
        for (aid, _name) in &ids {
            let cached = AVATAR_CACHE
                .get_or_init(|| Mutex::new(HashMap::new()))
                .lock()
                .ok()
                .and_then(|m| m.get(aid).cloned());
            if let Some(url) = cached {
                fetched.push((aid.clone(), url));
                continue;
            }
            if let Ok(page) = innertube.artist(aid).await {
                if let Some(url) = page.artist.thumbnail.filter(|u| !u.is_empty()) {
                    if let Ok(mut m) = AVATAR_CACHE.get_or_init(|| Mutex::new(HashMap::new())).lock() {
                        if m.len() >= 256 {
                            m.clear();
                        }
                        m.insert(aid.clone(), url.clone());
                    }
                    fetched.push((aid.clone(), url));
                }
            }
        }
        if !fetched.is_empty() {
            publish(&|a| {
                for artist in &mut a.artists {
                    if let Some(id) = artist.id.as_deref() {
                        if let Some((_, url)) = fetched.iter().find(|(fid, _)| fid == id) {
                            artist.image_url = Some(url.clone());
                        }
                    }
                }
            });
        }
    };

    tokio::join!(yt_fut, genius_fut, wiki_fut, mxm_fut, avatars_fut);
}

// store links to the song's exact page when known or that store's search otherwise
fn build_links(song: &SongItem, spotify_id: Option<&str>, apple_music_id: Option<&str>) -> Vec<StoreLink> {
    let lead = song.artists.first().map(|a| a.name.as_str()).unwrap_or("");
    let q = encode_uri(format!("{} {lead}", without_guests(&song.title)).trim());
    let mut out = vec![StoreLink {
        kind: StoreKind::Spotify,
        url: match spotify_id {
            Some(id) if !id.is_empty() => format!("https://open.spotify.com/track/{id}"),
            _ => format!("https://open.spotify.com/search/{q}"),
        },
    }];
    if !song.is_remote_or_local() && !song.id.starts_with("LOCAL_") {
        out.push(StoreLink {
            kind: StoreKind::YouTubeMusic,
            url: format!("https://music.youtube.com/watch?v={}", song.id),
        });
    }
    out.push(StoreLink {
        kind: StoreKind::AppleMusic,
        url: match apple_music_id {
            Some(id) if !id.is_empty() => format!("https://music.apple.com/song/{id}"),
            _ => format!("https://music.apple.com/search?term={q}"),
        },
    });
    out.push(StoreLink {
        kind: StoreKind::Tidal,
        url: format!("https://listen.tidal.com/search?q={q}"),
    });
    out
}

struct GeniusSong {
    artist: String,
    about: Option<String>,
    release_date: Option<String>,
    album: Option<String>,
    writers: Vec<String>,
    producers: Vec<String>,
    genres: Vec<String>,
    page_url: String,
    artist_image_url: Option<String>,
    spotify_id: Option<String>,
    apple_music_id: Option<String>,
}

// genius public website api, answers song facts and descriptions with no api key
async fn fetch_genius(http: &reqwest::Client, title: &str, artist: &str) -> Option<GeniusSong> {
    let lead = lead_name(artist);
    let q = encode_uri(&format!("{lead} {title}"));
    let search = get_json(http, &format!("{GENIUS_API}/search/multi?per_page=5&q={q}")).await?;
    let sections = search.pointer("/response/sections")?.as_array()?;
    let mut best: Option<(i32, i64)> = None;
    for sec in sections {
        if sec.get("type").and_then(Value::as_str) != Some("song") {
            continue;
        }
        for hit in sec.get("hits").and_then(Value::as_array).into_iter().flatten() {
            let Some(res) = hit.get("result") else { continue };
            let score = score_genius(res, title, &lead);
            if score >= 60 {
                if let Some(id) = res.get("id").and_then(Value::as_i64) {
                    if best.is_none_or(|(bs, _)| score > bs) {
                        best = Some((score, id));
                    }
                }
            }
        }
    }
    let (_, song_id) = best?;
    let detail = get_json(http, &format!("{GENIUS_API}/songs/{song_id}?text_format=plain")).await?;
    let song = detail.pointer("/response/song")?;
    let about = song
        .pointer("/description/plain")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "?")
        .map(str::to_string);
    let names = |key: &str| -> Vec<String> {
        song.get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.get("name").and_then(Value::as_str).map(str::trim))
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect()
    };
    let genres: Vec<String> = song
        .get("tags")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|v| v.get("primary").and_then(Value::as_bool) == Some(true))
        .filter_map(|v| v.get("name").and_then(Value::as_str).map(str::trim))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    let media_spotify = song
        .get("media")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|m| m.get("provider").and_then(Value::as_str) == Some("spotify"))
        .and_then(|m| m.get("url").and_then(Value::as_str))
        .and_then(|u| u.rsplit('/').next())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let artist_image = song
        .pointer("/primary_artist/image_url")
        .and_then(Value::as_str)
        .filter(|u| !u.is_empty() && !u.contains("default_avatar"))
        .map(str::to_string);
    Some(GeniusSong {
        artist: json_str(song.pointer("/primary_artist/name")).unwrap_or_default(),
        about,
        release_date: json_str(song.get("release_date")),
        album: json_str(song.pointer("/album/name")),
        writers: names("writer_artists"),
        producers: names("producer_artists"),
        genres,
        page_url: json_str(song.get("url")).unwrap_or_default(),
        artist_image_url: artist_image,
        spotify_id: json_str(song.get("spotify_uuid")).or(media_spotify),
        apple_music_id: json_str(song.get("apple_music_id")),
    })
}

fn score_genius(result: &Value, title: &str, artist: &str) -> i32 {
    let artist_name = result.pointer("/primary_artist/name").and_then(Value::as_str).unwrap_or("");
    if artist_name.starts_with("Genius ") {
        return 0;
    }
    let wanted = normalize(title);
    let shown = result.get("title").and_then(Value::as_str).unwrap_or("");
    let before_paren = shown.split('(').next().unwrap_or("");
    let inside_paren = shown.split_once('(').and_then(|(_, r)| r.rsplit_once(')')).map(|(i, _)| i).unwrap_or("");
    let names: Vec<String> = [shown, before_paren, inside_paren]
        .into_iter()
        .map(normalize)
        .filter(|s| !s.is_empty())
        .collect();
    let mut score = if names.iter().any(|n| n == &wanted) {
        80
    } else if names.iter().any(|n| n.contains(&wanted) || wanted.contains(n.as_str())) {
        40
    } else {
        0
    };
    let wanted_artist = normalize(artist);
    let all_artists = [
        artist_name,
        artist_name.split('(').next().unwrap_or(""),
        result.get("artist_names").and_then(Value::as_str).unwrap_or(""),
    ];
    if !wanted_artist.is_empty()
        && all_artists
            .into_iter()
            .map(normalize)
            .any(|a| !a.is_empty() && (a == wanted_artist || a.contains(&wanted_artist)))
    {
        score += 40;
    }
    score
}

struct WikiSong {
    about: Option<String>,
    article_url: Option<String>,
    genres: Vec<String>,
    release_date: Option<String>,
    writers: Vec<String>,
    producers: Vec<String>,
    label: Option<String>,
}

// wikidata facts plus wikipedia opening summary, free and open with no bot check
async fn fetch_wikipedia(http: &reqwest::Client, title: &str, artist: &str) -> Option<WikiSong> {
    let lead = lead_name(artist);
    let langs = wiki_languages(title);
    let id = find_wiki_item(http, title, &lead, &langs).await?;
    let entity = get_json(http, &format!("{WIKIDATA_API}?action=wbgetentities&ids={id}&props=claims|sitelinks&format=json"))
        .await?
        .pointer(&format!("/entities/{id}"))?
        .clone();
    let claims = entity.get("claims");
    let genre_ids = claim_ids(claims, "P136");
    let mut writer_ids = claim_ids(claims, "P86");
    for w in claim_ids(claims, "P676") {
        if !writer_ids.contains(&w) {
            writer_ids.push(w);
        }
    }
    let producer_ids = claim_ids(claims, "P162");
    let label_ids = claim_ids(claims, "P264");
    let mut all_ids: Vec<String> = Vec::new();
    for id in genre_ids.iter().chain(&writer_ids).chain(&producer_ids).chain(&label_ids) {
        if !all_ids.contains(id) {
            all_ids.push(id.clone());
        }
    }
    let labels = wiki_labels(http, &all_ids, &langs).await;

    let mut article_title = None;
    let mut article_lang = None;
    if let Some(sitelinks) = entity.get("sitelinks") {
        for lang in &langs {
            if let Some(t) = json_str(sitelinks.get(format!("{lang}wiki")).and_then(|s| s.get("title"))) {
                article_title = Some(t);
                article_lang = Some(lang.clone());
                break;
            }
        }
    }
    let (about, article_url) = match (article_title, article_lang) {
        (Some(at), Some(al)) => {
            let extract = wiki_extract(http, &at, &al).await;
            let url = format!("https://{al}.wikipedia.org/wiki/{}", encode_uri(&at.replace(' ', "_")));
            (extract, Some(url))
        }
        _ => (None, None),
    };
    Some(WikiSong {
        about,
        article_url,
        genres: genre_ids.iter().filter_map(|i| labels.get(i).cloned()).collect(),
        release_date: wiki_release(claims),
        writers: writer_ids.iter().filter_map(|i| labels.get(i).cloned()).collect(),
        producers: producer_ids.iter().filter_map(|i| labels.get(i).cloned()).collect(),
        label: label_ids.iter().find_map(|i| labels.get(i).cloned()),
    })
}

fn wiki_languages(title: &str) -> Vec<String> {
    let mut out = vec!["en".to_string()];
    let script = if title.chars().any(|c| ('\u{3040}'..='\u{30ff}').contains(&c)) {
        Some("ja")
    } else if title.chars().any(|c| ('\u{ac00}'..='\u{d7af}').contains(&c)) {
        Some("ko")
    } else if title.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)) {
        Some("zh")
    } else {
        None
    };
    if let Some(s) = script {
        out.push(s.to_string());
    }
    out
}

async fn find_wiki_item(http: &reqwest::Client, title: &str, artist: &str, langs: &[String]) -> Option<String> {
    let wanted_artist = normalize(artist);
    if wanted_artist.is_empty() {
        return None;
    }
    let mut candidates: Vec<Value> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for lang in langs {
        let q = encode_uri(title);
        let url = format!("{WIKIDATA_API}?action=wbsearchentities&type=item&limit=10&format=json&language={lang}&uselang={lang}&search={q}");
        if let Some(res) = get_json(http, &url).await {
            for item in res.get("search").and_then(Value::as_array).into_iter().flatten() {
                if let Some(id) = json_str(item.get("id")) {
                    if !seen.contains(&id) {
                        seen.push(id);
                        candidates.push(item.clone());
                    }
                }
            }
        }
    }
    for c in &candidates {
        let desc = c.get("description").and_then(Value::as_str).unwrap_or("");
        if has_words(&normalize(desc), &wanted_artist) {
            return json_str(c.get("id"));
        }
    }
    let unsure: Vec<String> = candidates.iter().filter_map(|c| json_str(c.get("id"))).take(8).collect();
    if unsure.is_empty() {
        return None;
    }
    let entities = get_json(http, &format!("{WIKIDATA_API}?action=wbgetentities&ids={}&props=claims&format=json", unsure.join("|")))
        .await?
        .get("entities")?
        .clone();
    let song_like: Vec<(String, Value)> = unsure
        .into_iter()
        .filter_map(|id| {
            let claims = entities.get(&id)?.get("claims")?.clone();
            let is_song = claim_ids(Some(&claims), "P31").iter().any(|k| SONG_KINDS.contains(&k.as_str()));
            is_song.then_some((id, claims))
        })
        .collect();
    if song_like.is_empty() {
        return None;
    }
    let mut perf_ids: Vec<String> = Vec::new();
    for (_, claims) in &song_like {
        for p in claim_ids(Some(claims), "P175") {
            if !perf_ids.contains(&p) {
                perf_ids.push(p);
            }
        }
    }
    let performers = wiki_labels(http, &perf_ids, langs).await;
    song_like
        .into_iter()
        .find(|(_, claims)| {
            claim_ids(Some(claims), "P175")
                .iter()
                .any(|p| performers.get(p).is_some_and(|n| has_words(&normalize(n), &wanted_artist)))
        })
        .map(|(id, _)| id)
}

async fn wiki_labels(http: &reqwest::Client, ids: &[String], langs: &[String]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    if ids.is_empty() {
        return out;
    }
    let lang_param = langs.join("|");
    for chunk in ids.chunks(50) {
        let url = format!("{WIKIDATA_API}?action=wbgetentities&props=labels&format=json&languages={lang_param}&ids={}", chunk.join("|"));
        let Some(res) = get_json(http, &url).await else { continue };
        let Some(map) = res.get("entities").and_then(Value::as_object) else { continue };
        for (id, entity) in map {
            let Some(labels) = entity.get("labels") else { continue };
            for lang in langs {
                if let Some(val) = json_str(labels.get(lang).and_then(|l| l.get("value"))) {
                    out.insert(id.clone(), val);
                    break;
                }
            }
        }
    }
    out
}

async fn wiki_extract(http: &reqwest::Client, title: &str, lang: &str) -> Option<String> {
    let url = format!(
        "https://{lang}.wikipedia.org/w/api.php?action=query&prop=extracts&exintro=1&explaintext=1&redirects=1&format=json&titles={}",
        encode_uri(title)
    );
    let pages = get_json(http, &url).await?.pointer("/query/pages")?.as_object()?.clone();
    for page in pages.values() {
        if let Some(raw) = json_str(page.get("extract")) {
            let collapsed = raw
                .split("\n\n")
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join("\n\n");
            if !collapsed.is_empty() {
                return Some(collapsed);
            }
        }
    }
    None
}

fn claim_ids(claims: Option<&Value>, prop: &str) -> Vec<String> {
    claims
        .and_then(|c| c.get(prop))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| json_str(item.pointer("/mainsnak/datavalue/value/id")))
        .collect()
}

fn wiki_release(claims: Option<&Value>) -> Option<String> {
    let val = claims
        .and_then(|c| c.get("P577"))
        .and_then(Value::as_array)?
        .first()?
        .pointer("/mainsnak/datavalue/value")?;
    let time = val.get("time").and_then(Value::as_str)?.trim_start_matches('+');
    let precision = val.get("precision").and_then(Value::as_i64).unwrap_or(9);
    let take = if precision >= 11 { 10 } else if precision == 10 { 7 } else { 4 };
    (time.len() >= take).then(|| time[..take].to_string())
}

struct MxmSong {
    album: Option<String>,
    release_date: Option<String>,
    genres: Vec<String>,
    meaning: Option<String>,
    page_url: Option<String>,
    spotify_id: Option<String>,
    apple_music_id: Option<String>,
}

// musixmatch android api for genres, album, release date and store ids, plus plain page check for meaning
async fn fetch_musixmatch(http: &reqwest::Client, title: &str, artist: &str, duration: Option<i64>) -> Option<MxmSong> {
    let lead = lead_name(artist);
    let body = mxm_call(http, "track.search", &[("q_track", title), ("q_artist", &lead), ("page_size", "10"), ("s_track_rating", "desc")]).await?;
    let tracks: Vec<&Value> = body
        .get("track_list")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(|t| t.get("track"))
        .collect();
    let wanted_artist = normalize(&lead);
    let wanted_title = normalize(title);
    let best = tracks
        .into_iter()
        .filter(|t| same_words(&normalize(t.get("artist_name").and_then(Value::as_str).unwrap_or("")), &wanted_artist))
        .filter_map(|t| {
            let name = normalize(t.get("track_name").and_then(Value::as_str).unwrap_or(""));
            let same_len = duration.is_some_and(|d| t.get("track_length").and_then(Value::as_i64).is_some_and(|l| (l - d).abs() <= 3));
            let title_score = if name == wanted_title {
                3
            } else if same_words(&name, &wanted_title) {
                2
            } else if same_len {
                1
            } else {
                return None;
            };
            let own = normalize(t.get("artist_name").and_then(Value::as_str).unwrap_or("")) == wanted_artist;
            let analysed = t.get("has_lyrics_analysis").and_then(Value::as_i64) == Some(1);
            let score = title_score * 4 + if own { 2 } else { 0 } + if analysed { 2 } else { 0 } + if same_len { 1 } else { 0 };
            Some((score, t))
        })
        .max_by_key(|(score, _)| *score)?
        .1;

    let mut genres: Vec<String> = Vec::new();
    for key in ["primary_genres", "secondary_genres"] {
        for item in best.pointer(&format!("/{key}/music_genre_list")).and_then(Value::as_array).into_iter().flatten() {
            if let Some(g) = json_str(item.pointer("/music_genre/music_genre_name")) {
                if !genres.contains(&g) {
                    genres.push(g);
                }
            }
        }
    }
    let page_url = json_str(best.get("track_share_url"))
        .map(|u| u.split('?').next().unwrap_or(&u).to_string())
        .or_else(|| json_str(best.get("commontrack_vanity_id")).map(|v| format!("https://www.musixmatch.com/lyrics/{v}")));
    let spotify_id = json_str(best.get("track_spotify_id")).or_else(|| {
        best.get("commontrack_spotify_ids")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    });
    let apple_music_id = best
        .get("commontrack_itunes_ids")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let meaning = match page_url.as_deref() {
        Some(url) => fetch_mxm_page_meaning(http, url).await,
        None => None,
    };
    Some(MxmSong {
        album: json_str(best.get("album_name")),
        release_date: json_str(best.get("first_release_date")).map(|d| d.chars().take(10).collect()),
        genres,
        meaning,
        page_url,
        spotify_id,
        apple_music_id,
    })
}

async fn mxm_call(http: &reqwest::Client, method: &str, params: &[(&str, &str)]) -> Option<Value> {
    for attempt in 0..2 {
        let token = mxm_token(http, attempt > 0).await?;
        let resp = http
            .get(format!("{MUSIXMATCH_API}{method}"))
            .query(&[("app_id", MUSIXMATCH_APP_ID), ("format", "json"), ("usertoken", &token)])
            .query(params)
            .header("Accept", "application/json")
            .timeout(REQ_TIMEOUT)
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let msg = resp.json::<Value>().await.ok()?.get("message")?.clone();
        let status = msg.pointer("/header/status_code").and_then(Value::as_i64);
        if status == Some(200) {
            return Some(msg.get("body").cloned().unwrap_or(Value::Null));
        }
        if status != Some(401) {
            return None;
        }
    }
    None
}

async fn mxm_token(http: &reqwest::Client, fresh: bool) -> Option<String> {
    let lock = MXM_TOKEN.get_or_init(|| tokio::sync::Mutex::new(None));
    let mut guard = lock.lock().await;
    if !fresh {
        if let Some(tok) = guard.as_ref() {
            return Some(tok.clone());
        }
    }
    let resp = http
        .get(format!("{MUSIXMATCH_API}token.get"))
        .query(&[("app_id", MUSIXMATCH_APP_ID), ("format", "json")])
        .header("Accept", "application/json")
        .timeout(REQ_TIMEOUT)
        .send()
        .await
        .ok()?;
    let val: Value = resp.json().await.ok()?;
    let tok = json_str(val.pointer("/message/body/user_token"))?;
    if tok.chars().all(|c| c == '0') {
        return None;
    }
    *guard = Some(tok.clone());
    Some(tok)
}

async fn fetch_mxm_page_meaning(http: &reqwest::Client, url: &str) -> Option<String> {
    let resp = http
        .get(url)
        .header("User-Agent", UA)
        .header("Accept", "text/html,application/xhtml+xml")
        .timeout(Duration::from_secs(6))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() || resp.status().as_u16() == 202 || resp.headers().contains_key("x-amzn-waf-action") {
        return None;
    }
    let html = resp.text().await.ok()?;
    let marker = "<script id=\"__NEXT_DATA__\" type=\"application/json\">";
    let start = html.find(marker)? + marker.len();
    let end = html[start..].find("</script>")? + start;
    let data: Value = serde_json::from_str(&html[start..end]).ok()?;
    json_str(data.pointer("/props/pageProps/data/trackInfo/data/track/lens/meaning/explanation"))
}

async fn get_json(http: &reqwest::Client, url: &str) -> Option<Value> {
    let resp = http
        .get(url)
        .header("User-Agent", UA)
        .header("Accept", "application/json")
        .timeout(REQ_TIMEOUT)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.json::<Value>().await.ok()
}

fn json_str(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

fn lead_name(artist: &str) -> String {
    artist.split(',').next().unwrap_or(artist).split('&').next().unwrap_or(artist).trim().to_string()
}

fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for ch in s.chars().flat_map(char::to_lowercase) {
        if ch.is_alphanumeric() {
            out.push(ch);
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_string()
}

fn has_words(hay: &str, needle: &str) -> bool {
    !needle.is_empty() && format!(" {hay} ").contains(&format!(" {needle} "))
}

fn same_words(a: &str, b: &str) -> bool {
    !a.is_empty() && !b.is_empty() && (has_words(a, b) || has_words(b, a))
}

fn join_genres(genres: &[String]) -> String {
    genres
        .iter()
        .take(2)
        .map(|g| {
            let mut chars = g.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

// turns iso dates like 2014-03-17 into mar 17, 2014 or mar 2014 or 2014
pub fn readable_date(iso: &str) -> Option<String> {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let clean = iso.trim().get(..10).unwrap_or(iso.trim());
    let parts: Vec<&str> = clean.split('-').collect();
    if parts.len() >= 3 {
        let y: i32 = parts[0].parse().ok()?;
        let m: usize = parts[1].parse().ok()?;
        let d: u32 = parts[2].parse().ok()?;
        if (1..=12).contains(&m) && (1..=31).contains(&d) {
            return Some(format!("{} {d}, {y}", MONTHS[m - 1]));
        }
    }
    if parts.len() >= 2 {
        let y: i32 = parts[0].parse().ok()?;
        let m: usize = parts[1].parse().ok()?;
        if (1..=12).contains(&m) {
            return Some(format!("{} {y}", MONTHS[m - 1]));
        }
    }
    let year = clean.get(..4)?;
    (year.len() == 4 && year.chars().all(|c| c.is_ascii_digit())).then(|| year.to_string())
}

fn encode_uri(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push_str("%20"),
            other => {
                use std::fmt::Write;
                let _ = write!(&mut out, "%{other:02X}");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_iso_release_dates() {
        assert_eq!(readable_date("2014-03-17").as_deref(), Some("Mar 17, 2014"));
        assert_eq!(readable_date("2020-11").as_deref(), Some("Nov 2020"));
        assert_eq!(readable_date("2019").as_deref(), Some("2019"));
        assert_eq!(readable_date("bad"), None);
    }

    #[test]
    fn preview_source_falls_back_when_picked_has_nothing() {
        let about = SongAbout {
            genius_done: true,
            wiki_done: true,
            wiki_about: Some("A synth-pop song.".into()),
            ..SongAbout::default()
        };
        assert_eq!(about.preview_source(AboutSource::Genius), AboutSource::Wikipedia);
    }
}
