// home's rows in the order the phone deals them (HomeScreen.kt's homeSections), worked out once when the feed or the library changes, never per frame

// the home page picks these up as its rows get ported, so some sit unused for now
#![allow(dead_code)]

use natki_core::youtube::models::{AlbumItem, FeedSection, PlaylistItem, SongItem, YTItem};
use std::collections::HashSet;

// how much of each the phone's rows take (HomeViewModel.kt)
const RECENT_SONGS: usize = 8;
const RECENT_ALBUMS: usize = 6;
const RECENT_PLAYLISTS: usize = 6;
const RECENT_MAX: usize = 15;
const MOST_PLAYED_MAX: usize = 20;
const HISTORY_MAX: usize = 15;
const FORGOTTEN_MAX: usize = 20;
const VIDEO_ROW_MAX: usize = 16;

// a recommendation row left with fewer cards than this, once repeats are taken out, isn't worth a row
const CATEGORY_MIN: usize = 4;

// youtube's music video kinds, the same three shelves.rs draws as videos, and plain audio tracks are atv
const VIDEO_TYPES: [&str; 3] = ["MUSIC_VIDEO_TYPE_OMV", "MUSIC_VIDEO_TYPE_UGC", "MUSIC_VIDEO_TYPE_OFFICIAL_SOURCE_MUSIC"];

// shelf titles come in the listener's language, so these are the phone's words for live and music videos, and cjk has no spaces round words so those match anywhere
const LIVE_WORDS: [&str; 5] = ["live", "langsung", "konser", "concert", "concerts"];
const LIVE_PAIRS: [(&str, &str); 5] = [("en", "vivo"), ("ao", "vivo"), ("en", "directo"), ("en", "direct"), ("dal", "vivo")];
const LIVE_CJK: [&str; 4] = ["라이브", "ライブ", "现场", "現場"];
const VIDEO_WORDS: [&str; 13] = ["video", "videos", "vídeo", "vídeos", "vidéo", "vidéos", "videoclip", "videoclips", "clipes", "musikvideo", "musikvideos", "mv", "mvs"];
const VIDEO_CJK: [&str; 5] = ["뮤직비디오", "뮤직 비디오", "ミュージックビデオ", "音乐视频", "音樂影片"];

// which of home's rows this is, so the page can key its scroll and know where more goes
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    RecentlyPlayed,
    Pinned,
    MostPlayed,
    Community,
    History,
    LiveShows,
    YourPlaylists,
    DontForget,
    MusicVideos,
    AllTimeHits,
    // a recommendation row, by its place in the list it was handed in
    Category(usize),
    // one of youtube's own shelves, by its place in the home page
    Feed(usize),
}

// how a row asks to be drawn, auto leaves it to shelves.rs which picks from what's in it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Auto,
    Covers,
    Tracks,
    Ranked,
    Videos,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub kind: Kind,
    pub look: Look,
    pub section: FeedSection,
}

// the rows home builds itself from this computer's library and its own picks, and an empty list keeps its row away
#[derive(Default)]
pub struct Own<'a> {
    // newest first, each kind on its own, dealt in turn
    pub recent_songs: &'a [SongItem],
    pub recent_albums: &'a [AlbumItem],
    pub recent_playlists: &'a [PlaylistItem],
    // liked songs as a card when they were played in the last week, leading recently played
    pub liked: Option<&'a PlaylistItem>,
    pub pinned: &'a [YTItem],
    // the month's most played, most first
    pub most_played: &'a [SongItem],
    pub history: &'a [SongItem],
    pub community: &'a [YTItem],
    // the recommendation rows, already put in order by categories
    pub categories: &'a [FeedSection],
    pub your_playlists: &'a [YTItem],
    pub forgotten: &'a [SongItem],
    pub all_time_hits: &'a [YTItem],
    // home's own video picks, with youtube's live and music video shelves folded in
    pub live_shows: &'a [SongItem],
    pub music_videos: &'a [SongItem],
    pub hide_explicit: bool,
    // the hero has a speed dial card of its own, so youtube's speed dial shelf would only repeat it
    pub speed_dial_in_hero: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VideoShelf {
    Live,
    MusicVideos,
    Other,
}

// every row home shows top to bottom, its own rows with the recommendation rows dealt between them, then youtube's shelves
pub fn arrange(feed: &[FeedSection], own: &Own<'_>) -> Vec<Row> {
    let hide = own.hide_explicit;
    let mut shelves = Vec::new();
    let (mut live, mut videos) = (Vec::new(), Vec::new());
    for (index, section) in feed.iter().enumerate() {
        let Some(section) = cleaned(section, hide) else { continue };
        if own.speed_dial_in_hero && is_speed_dial(&section) {
            continue;
        }
        match video_shelf(&section) {
            Some(VideoShelf::Live) => live.push(section),
            Some(VideoShelf::MusicVideos) => videos.push(section),
            Some(VideoShelf::Other) => shelves.push(Row { kind: Kind::Feed(index), look: Look::Videos, section }),
            None => shelves.push(Row { kind: Kind::Feed(index), look: Look::Auto, section }),
        }
    }

    let songs = |list: &[SongItem], max: usize| tidy(list.iter().cloned().map(YTItem::Song), hide, max);
    let items = |list: &[YTItem]| tidy(list.iter().cloned(), hide, usize::MAX);
    let mut recommended = own.categories.iter().enumerate();
    let mut rows = Vec::new();

    rows.extend(own_row(Kind::RecentlyPlayed, Look::Covers, "Recently played", recently_played(own)));
    rows.extend(own_row(Kind::Pinned, Look::Covers, "Pinned", items(own.pinned)));
    rows.extend(own_row(Kind::MostPlayed, Look::Ranked, "Most played", songs(own.most_played, MOST_PLAYED_MAX)));
    deal(&mut rows, &mut recommended, 1, hide);
    rows.extend(own_row(Kind::Community, Look::Auto, "From the community", items(own.community)));
    rows.extend(own_row(Kind::History, Look::Tracks, "History", songs(own.history, HISTORY_MAX)));
    deal(&mut rows, &mut recommended, 1, hide);
    // the two video rows sit apart, so the big frames break the page up instead of piling together
    rows.extend(video_row(Kind::LiveShows, "Live shows", own.live_shows, &live, hide));
    deal(&mut rows, &mut recommended, 1, hide);
    // the phone's artist list goes here, its artist and songs cards have no match here yet
    deal(&mut rows, &mut recommended, 1, hide);
    rows.extend(own_row(Kind::YourPlaylists, Look::Covers, "Your playlists", items(own.your_playlists)));
    deal(&mut rows, &mut recommended, 1, hide);
    rows.extend(own_row(Kind::DontForget, Look::Tracks, "Don't forget these songs", songs(own.forgotten, FORGOTTEN_MAX)));
    deal(&mut rows, &mut recommended, 1, hide);
    rows.extend(video_row(Kind::MusicVideos, "Music videos for you", own.music_videos, &videos, hide));
    deal(&mut rows, &mut recommended, usize::MAX, hide);

    // youtube's first shelf, then the all time hits, then the rest of youtube's
    let mut shelves = shelves.into_iter();
    rows.extend(shelves.next());
    rows.extend(own_row(Kind::AllTimeHits, Look::Covers, "All time hits", items(own.all_time_hits)));
    rows.extend(shelves);
    rows
}

// the recommendation rows in the phone's order (HomeRecommender.arrange), because you like, more like and your genre in turn, new releases after the first round, new genres last
pub fn categories(because: &[FeedSection], more_like: &[FeedSection], genre: &[FeedSection], new_releases: &[FeedSection], new_genres: &[FeedSection]) -> Vec<FeedSection> {
    let rounds = because.len().max(more_like.len()).max(genre.len());
    let mut ordered: Vec<&FeedSection> = Vec::new();
    for i in 0..rounds {
        ordered.extend([because.get(i), more_like.get(i), genre.get(i)].into_iter().flatten());
        if i == 0 {
            ordered.extend(new_releases);
        }
    }
    if rounds == 0 {
        ordered.extend(new_releases);
    }
    ordered.extend(new_genres);
    // a card only shows in the first row that has it, which can leave a later row too thin to keep
    let mut seen = HashSet::new();
    ordered
        .into_iter()
        .filter_map(|section| {
            let items: Vec<YTItem> = section.items.iter().filter(|i| seen.insert(i.id())).cloned().collect();
            (items.len() >= CATEGORY_MIN).then(|| with_items(section, items))
        })
        .collect()
}

// songs, albums and playlists dealt in turn, liked songs leading when they were played this week (loadRecentlyPlayed)
fn recently_played(own: &Own<'_>) -> Vec<YTItem> {
    let songs = &own.recent_songs[..own.recent_songs.len().min(RECENT_SONGS)];
    let albums = &own.recent_albums[..own.recent_albums.len().min(RECENT_ALBUMS)];
    let playlists = &own.recent_playlists[..own.recent_playlists.len().min(RECENT_PLAYLISTS)];
    let rounds = songs.len().max(albums.len()).max(playlists.len());
    let dealt = (0..rounds).flat_map(|i| {
        let song = songs.get(i).cloned().map(YTItem::Song);
        let album = albums.get(i).cloned().map(YTItem::Album);
        let playlist = playlists.get(i).cloned().map(YTItem::Playlist);
        [song, album, playlist].into_iter().flatten()
    });
    let liked = own.liked.cloned().map(YTItem::Playlist);
    tidy(liked.into_iter().chain(dealt), own.hide_explicit, RECENT_MAX)
}

// home's own picks first in each pair, then youtube's from its shelves of that kind, without repeats (ArtistVideos.merge)
fn video_row(kind: Kind, title: &str, mine: &[SongItem], shelves: &[FeedSection], hide: bool) -> Option<Row> {
    let theirs: Vec<&SongItem> = shelves.iter().flat_map(|s| s.items.iter().filter_map(YTItem::song)).collect();
    let rounds = mine.len().max(theirs.len());
    let dealt = (0..rounds).flat_map(|i| [mine.get(i), theirs.get(i).copied()].into_iter().flatten()).take(VIDEO_ROW_MAX * 2);
    let mut row = own_row(kind, Look::Videos, title, tidy(dealt.cloned().map(YTItem::Song), hide, VIDEO_ROW_MAX))?;
    // youtube's own shelf is where more goes, since there's no page of home's picks to open
    if let Some(first) = shelves.first() {
        row.section.more_browse_id = first.more_browse_id.clone();
        row.section.more_params = first.more_params.clone();
    }
    Some(row)
}

// hands out the next count recommendation rows, skipping any the explicit filter emptied
fn deal<'s>(rows: &mut Vec<Row>, recommended: &mut impl Iterator<Item = (usize, &'s FeedSection)>, count: usize, hide: bool) {
    for _ in 0..count {
        let next = recommended.find_map(|(index, section)| {
            let items = tidy(section.items.iter().cloned(), hide, usize::MAX);
            (!items.is_empty()).then(|| Row { kind: Kind::Category(index), look: Look::Covers, section: with_items(section, items) })
        });
        let Some(row) = next else { return };
        rows.push(row);
    }
}

fn own_row(kind: Kind, look: Look, title: &str, items: Vec<YTItem>) -> Option<Row> {
    if items.is_empty() {
        return None;
    }
    let section = FeedSection { title: title.to_string(), label: None, thumbnail: None, more_browse_id: None, more_params: None, items };
    Some(Row { kind, look, section })
}

// a youtube shelf kept the phone's way, trending and community shelves go since home has its own, and so does a shelf the filter emptied
fn cleaned(section: &FeedSection, hide: bool) -> Option<FeedSection> {
    let title = section.title.to_lowercase();
    if title.contains("trending") || title.contains("community") {
        return None;
    }
    let items = tidy(section.items.iter().cloned(), hide, usize::MAX);
    (!items.is_empty()).then(|| with_items(section, items))
}

// repeats always go and explicit things go when asked, keeping at most max
fn tidy(items: impl IntoIterator<Item = YTItem>, hide_explicit: bool, max: usize) -> Vec<YTItem> {
    let mut seen = HashSet::new();
    items.into_iter().filter(|i| !(hide_explicit && explicit(i)) && seen.insert(i.id())).take(max).collect()
}

fn explicit(item: &YTItem) -> bool {
    match item {
        YTItem::Song(s) => s.explicit,
        YTItem::Album(a) => a.explicit,
        _ => false,
    }
}

fn with_items(section: &FeedSection, items: Vec<YTItem>) -> FeedSection {
    FeedSection {
        title: section.title.clone(),
        label: section.label.clone(),
        thumbnail: section.thumbnail.clone(),
        more_browse_id: section.more_browse_id.clone(),
        more_params: section.more_params.clone(),
        items,
    }
}

// the phone also knows it by its three-row grid under your avatar, which the core crate doesn't keep, so the title it is
fn is_speed_dial(section: &FeedSection) -> bool {
    section.title.trim().eq_ignore_ascii_case("speed dial")
}

// a shelf at least three quarters videos is a video row, and its title says which (ArtistVideos.feedShelfKind)
fn video_shelf(section: &FeedSection) -> Option<VideoShelf> {
    let videos = section.items.iter().filter(|i| i.song().is_some_and(is_video)).count();
    if videos == 0 || videos * 4 < section.items.len() * 3 {
        return None;
    }
    Some(if says(&section.title, &LIVE_WORDS, &LIVE_PAIRS, &LIVE_CJK) {
        VideoShelf::Live
    } else if says(&section.title, &VIDEO_WORDS, &[], &VIDEO_CJK) {
        VideoShelf::MusicVideos
    } else {
        VideoShelf::Other
    })
}

fn is_video(song: &SongItem) -> bool {
    song.music_video_type.as_deref().is_some_and(|t| VIDEO_TYPES.contains(&t))
}

// whole words only so delivery never reads as live, and two word phrases match as neighbours
fn says(title: &str, words: &[&str], pairs: &[(&str, &str)], anywhere: &[&str]) -> bool {
    let lower = title.to_lowercase();
    let tokens: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    tokens.iter().any(|t| words.contains(t)) || tokens.windows(2).any(|w| pairs.contains(&(w[0], w[1]))) || anywhere.iter().any(|a| lower.contains(a))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> SongItem {
        SongItem { id: id.into(), title: id.into(), artists: vec![], album: None, duration: None, thumbnail: format!("https://covers/{id}"), explicit: false, music_video_type: None, source: None }
    }

    fn video(id: &str) -> SongItem {
        SongItem { music_video_type: Some("MUSIC_VIDEO_TYPE_OMV".into()), ..song(id) }
    }

    fn album(id: &str) -> AlbumItem {
        AlbumItem { browse_id: id.into(), playlist_id: None, title: id.into(), artists: vec![], year: None, thumbnail: String::new(), explicit: false }
    }

    fn playlist(id: &str) -> PlaylistItem {
        PlaylistItem { id: id.into(), title: id.into(), author: None, song_count_text: None, thumbnail: None }
    }

    fn shelf(title: &str, items: Vec<SongItem>) -> FeedSection {
        FeedSection { title: title.into(), label: None, thumbnail: None, more_browse_id: None, more_params: None, items: items.into_iter().map(YTItem::Song).collect() }
    }

    fn named(prefix: &str, n: usize, make: fn(&str) -> SongItem) -> Vec<SongItem> {
        (0..n).map(|i| make(&format!("{prefix}{i}"))).collect()
    }

    fn kinds(rows: &[Row]) -> Vec<Kind> {
        rows.iter().map(|r| r.kind).collect()
    }

    #[test]
    fn rows_come_in_the_phones_order() {
        let one = named("s", 1, song);
        let items: Vec<YTItem> = one.iter().cloned().map(YTItem::Song).collect();
        let categories: Vec<FeedSection> = (0..7).map(|i| shelf(&format!("because {i}"), named(&format!("c{i}-"), 4, song))).collect();
        let feed = vec![
            shelf("Listen again", named("f", 4, song)),
            shelf("Live performances", named("l", 4, video)),
            shelf("Music videos for you", named("m", 4, video)),
            shelf("Mixed for you", named("x", 4, song)),
        ];
        let own = Own {
            recent_songs: &one,
            pinned: &items,
            most_played: &one,
            history: &one,
            community: &items,
            categories: &categories,
            your_playlists: &items,
            forgotten: &one,
            all_time_hits: &items,
            ..Own::default()
        };
        use Kind::*;
        let expected = [
            RecentlyPlayed, Pinned, MostPlayed, Category(0), Community, History, Category(1), LiveShows, Category(2), Category(3), YourPlaylists,
            Category(4), DontForget, Category(5), MusicVideos, Category(6), Feed(0), AllTimeHits, Feed(3),
        ];
        assert_eq!(kinds(&arrange(&feed, &own)), expected);
    }

    #[test]
    fn recommendations_still_deal_one_at_a_time_without_home_rows() {
        let categories: Vec<FeedSection> = (0..3).map(|i| shelf("because", named(&format!("c{i}-"), 4, song))).collect();
        let feed = vec![shelf("Quick picks", named("q", 4, song)), shelf("Albums for you", named("a", 4, song))];
        let own = Own { categories: &categories, ..Own::default() };
        assert_eq!(kinds(&arrange(&feed, &own)), [Kind::Category(0), Kind::Category(1), Kind::Category(2), Kind::Feed(0), Kind::Feed(1)]);
    }

    #[test]
    fn youtube_shelves_are_tidied_like_the_phone() {
        let rude = SongItem { explicit: true, ..song("rude") };
        let feed = vec![
            shelf("Trending now", named("t", 4, song)),
            shelf("From the community", named("c", 4, song)),
            shelf("Only rude", vec![rude.clone()]),
            shelf("Mixed", vec![song("a"), rude, song("a"), song("b")]),
        ];
        let own = Own { hide_explicit: true, ..Own::default() };
        let rows = arrange(&feed, &own);
        assert_eq!(kinds(&rows), [Kind::Feed(3)]);
        assert_eq!(rows[0].section.items, vec![YTItem::Song(song("a")), YTItem::Song(song("b"))]);
        assert_eq!(rows[0].look, Look::Auto);
    }

    #[test]
    fn video_shelves_fold_into_home_rows() {
        let mine = named("own", 2, video);
        let feed = vec![shelf("Live performances", named("l", 3, video)), shelf("Covers and remixes", named("r", 4, video))];
        let own = Own { live_shows: &mine, ..Own::default() };
        let rows = arrange(&feed, &own);
        assert_eq!(kinds(&rows), [Kind::LiveShows, Kind::Feed(1)]);
        let ids: Vec<String> = rows[0].section.items.iter().map(YTItem::id).collect();
        assert_eq!(ids, ["song-own0", "song-l0", "song-own1", "song-l1", "song-l2"]);
        assert_eq!(rows[0].section.title, "Live shows");
        assert!(rows.iter().all(|r| r.look == Look::Videos));
    }

    #[test]
    fn recently_played_deals_each_kind_in_turn() {
        let songs = named("s", 10, song);
        let albums = vec![album("a0"), album("a1")];
        let playlists = vec![playlist("p0")];
        let liked = playlist("liked");
        let own = Own { recent_songs: &songs, recent_albums: &albums, recent_playlists: &playlists, liked: Some(&liked), ..Own::default() };
        let ids: Vec<String> = recently_played(&own).iter().map(YTItem::id).collect();
        assert_eq!(&ids[..7], ["playlist-liked", "song-s0", "album-a0", "playlist-p0", "song-s1", "album-a1", "song-s2"]);
        assert_eq!(ids.len(), 1 + RECENT_SONGS + 2 + 1);
    }

    #[test]
    fn speed_dial_only_goes_when_the_hero_has_it() {
        let feed = vec![shelf("Speed dial", named("d", 4, song))];
        assert_eq!(arrange(&feed, &Own::default()).len(), 1);
        assert!(arrange(&feed, &Own { speed_dial_in_hero: true, ..Own::default() }).is_empty());
    }

    #[test]
    fn video_shelf_titles_read_in_several_languages() {
        let kind = |title: &str| video_shelf(&shelf(title, named("v", 4, video)));
        assert_eq!(kind("Live performances"), Some(VideoShelf::Live));
        assert_eq!(kind("Presentaciones en vivo"), Some(VideoShelf::Live));
        assert_eq!(kind("ライブ映像"), Some(VideoShelf::Live));
        assert_eq!(kind("Music videos for you"), Some(VideoShelf::MusicVideos));
        assert_eq!(kind("Vidéos musicales"), Some(VideoShelf::MusicVideos));
        assert_eq!(kind("Delivery favourites"), Some(VideoShelf::Other));
        let mostly_songs = shelf("Live", [named("v", 2, video), named("s", 2, song)].concat());
        assert_eq!(video_shelf(&mostly_songs), None);
    }

    #[test]
    fn categories_take_turns_and_drop_thin_rows() {
        let row = |title: &str, ids: &[&str]| shelf(title, ids.iter().map(|id| song(id)).collect());
        let because = [row("b0", &["1", "2", "3", "4"]), row("b1", &["5", "6", "7", "8"])];
        let more_like = [row("m0", &["1", "9", "10", "11", "12"])];
        let fresh = [row("n0", &["20", "21", "22", "23"])];
        let genres = [row("g0", &["2", "3", "4", "30"])];
        let titles: Vec<String> = categories(&because, &more_like, &[], &fresh, &genres).into_iter().map(|s| s.title).collect();
        assert_eq!(titles, ["b0", "m0", "n0", "b1"]);
    }
}
