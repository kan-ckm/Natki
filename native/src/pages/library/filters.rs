// how the lists in the library are narrowed and ordered

use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArtistFilter {
    #[default]
    All,
    Pinned,
}

impl ArtistFilter {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Pinned => "Pinned",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArtistSort {
    #[default]
    Recent,
    Name,
    MostPlayed,
}

impl ArtistSort {
    pub const ALL: [Self; 3] = [Self::Recent, Self::Name, Self::MostPlayed];

    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "Recent",
            Self::Name => "A–Z",
            Self::MostPlayed => "Most played",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlaylistFilter {
    #[default]
    All,
    Local,
    YoutubeMusic,
    Spotify,
    AppleMusic,
    Devices,
    Pinned,
    Albums,
}

impl PlaylistFilter {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Local => "Local",
            Self::YoutubeMusic => "YouTube Music",
            Self::Spotify => "Spotify",
            Self::AppleMusic => "Apple Music",
            Self::Devices => "From devices",
            Self::Pinned => "Pinned",
            Self::Albums => "Albums",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LikedSongFilter {
    #[default]
    All,
    Downloaded,
    NotDownloaded,
}

impl LikedSongFilter {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Downloaded => "Downloaded",
            Self::NotDownloaded => "Not downloaded",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OfflineSongFilter {
    #[default]
    All,
    Manual,
    Smart,
}

impl OfflineSongFilter {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Manual => "Manual",
            Self::Smart => "Smart",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlaylistSort {
    #[default]
    Recent,
    Name,
    MostSongs,
}

impl PlaylistSort {
    pub const ALL: [Self; 3] = [Self::Recent, Self::Name, Self::MostSongs];

    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "Recent",
            Self::Name => "A–Z",
            Self::MostSongs => "Most songs",
        }
    }
}

pub(super) fn artist_play_counts(snap: &LibrarySnapshot) -> HashMap<String, usize> {
    let mut map = HashMap::new();
    for entry in &snap.insights.all_time.top_artists {
        if let Some(id) = entry.id.as_deref().filter(|s| !s.is_empty()) {
            map.insert(id.to_string(), entry.plays);
        }
        map.entry(entry.name.to_lowercase()).or_insert(entry.plays);
    }
    map
}

pub(super) fn filter_and_sort_artists(
    artists: &[FollowedArtist],
    play_counts: &HashMap<String, usize>,
    query_folded: &str,
    filter: ArtistFilter,
    sort: ArtistSort,
    desc: bool,
) -> Vec<usize> {
    let mut indices: Vec<usize> = artists
        .iter()
        .enumerate()
        .filter(|(_, a)| {
            if filter == ArtistFilter::Pinned && !a.is_pinned {
                return false;
            }
            if query_folded.is_empty() {
                return true;
            }
            fold_phrase(&a.name).contains(query_folded)
                || a.subscribers.as_deref().is_some_and(|s| fold_phrase(s).contains(query_folded))
        })
        .map(|(i, _)| i)
        .collect();
    let plays_of = |a: &FollowedArtist| {
        play_counts
            .get(&a.id)
            .copied()
            .or_else(|| play_counts.get(&a.name.to_lowercase()).copied())
            .unwrap_or(0)
    };
    match sort {
        ArtistSort::Recent => {
            indices.sort_by(|&a, &b| {
                let (aa, ab) = (&artists[a], &artists[b]);
                if desc {
                    aa.followed_at.cmp(&ab.followed_at).then_with(|| aa.name.cmp(&ab.name))
                } else {
                    ab.is_pinned
                        .cmp(&aa.is_pinned)
                        .then_with(|| ab.followed_at.cmp(&aa.followed_at))
                        .then_with(|| aa.name.cmp(&ab.name))
                }
            });
        }
        ArtistSort::Name => {
            indices.sort_by(|&a, &b| {
                let ord = fold_phrase(&artists[a].name).cmp(&fold_phrase(&artists[b].name));
                if desc { ord.reverse() } else { ord }
            });
        }
        ArtistSort::MostPlayed => {
            indices.sort_by(|&a, &b| {
                let ord = plays_of(&artists[b]).cmp(&plays_of(&artists[a])).then_with(|| fold_phrase(&artists[a].name).cmp(&fold_phrase(&artists[b].name)));
                if desc { ord.reverse() } else { ord }
            });
        }
    }
    indices
}

pub(super) fn playlist_matches_query(p: &PlaylistSummary, query_folded: &str) -> bool {
    if query_folded.is_empty() {
        return true;
    }
    if fold_phrase(&p.name).contains(query_folded) {
        return true;
    }
    if p.description.as_deref().is_some_and(|d| fold_phrase(d).contains(query_folded)) {
        return true;
    }
    p.device_name.as_deref().is_some_and(|d| fold_phrase(d).contains(query_folded))
}

pub(super) fn saved_matches_query(s: &SavedCollection, query_folded: &str) -> bool {
    if query_folded.is_empty() {
        return true;
    }
    if fold_phrase(&s.title).contains(query_folded) {
        return true;
    }
    s.subtitle.as_deref().is_some_and(|sub| fold_phrase(sub).contains(query_folded))
}

pub(super) fn saved_indices_empty_check(saved: &[SavedCollection], query_folded: &str, filter: PlaylistFilter) -> bool {
    let (_, _, saved_idx) = filter_and_sort_playlists(&[], &[], saved, query_folded, filter, PlaylistSort::Recent, false);
    saved_idx.is_empty()
}

pub(super) fn filter_and_sort_liked(
    songs: &[SongItem],
    query_folded: &str,
    filter: LikedSongFilter,
    sort: SongSort,
    desc: bool,
    offline_ids: &HashSet<String>,
) -> Vec<usize> {
    let mut indices: Vec<usize> = songs
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            filter_bar::song_matches_query(s, query_folded)
                && match filter {
                    LikedSongFilter::All => true,
                    LikedSongFilter::Downloaded => offline_ids.contains(&s.id),
                    LikedSongFilter::NotDownloaded => s.source.is_none() && !offline_ids.contains(&s.id),
                }
        })
        .map(|(i, _)| i)
        .collect();
    filter_bar::sort_song_indices(songs, &mut indices, sort, desc);
    indices
}

pub(super) fn filter_and_sort_offline(
    songs: &[SongItem],
    smart_ids: &HashSet<String>,
    query_folded: &str,
    filter: OfflineSongFilter,
    sort: SongSort,
    desc: bool,
) -> Vec<usize> {
    let mut indices: Vec<usize> = songs
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            filter_bar::song_matches_query(s, query_folded)
                && match filter {
                    OfflineSongFilter::All => true,
                    OfflineSongFilter::Manual => !smart_ids.contains(&s.id),
                    OfflineSongFilter::Smart => smart_ids.contains(&s.id),
                }
        })
        .map(|(i, _)| i)
        .collect();
    filter_bar::sort_song_indices(songs, &mut indices, sort, desc);
    indices
}

pub(super) fn filter_and_sort_playlists(
    playlists: &[PlaylistSummary],
    device_playlists: &[PlaylistSummary],
    saved_collections: &[SavedCollection],
    query_folded: &str,
    filter: PlaylistFilter,
    sort: PlaylistSort,
    desc: bool,
) -> (Vec<usize>, Vec<usize>, Vec<usize>) {
    let mut pl_idx: Vec<usize> = match filter {
        PlaylistFilter::All => playlists.iter().enumerate().filter(|(_, p)| playlist_matches_query(p, query_folded)).map(|(i, _)| i).collect(),
        PlaylistFilter::Local => playlists.iter().enumerate().filter(|(_, p)| p.source == PlaylistSource::Local && playlist_matches_query(p, query_folded)).map(|(i, _)| i).collect(),
        PlaylistFilter::YoutubeMusic => playlists.iter().enumerate().filter(|(_, p)| p.source == PlaylistSource::YoutubeMusic && playlist_matches_query(p, query_folded)).map(|(i, _)| i).collect(),
        PlaylistFilter::Spotify => playlists.iter().enumerate().filter(|(_, p)| p.source == PlaylistSource::Spotify && playlist_matches_query(p, query_folded)).map(|(i, _)| i).collect(),
        PlaylistFilter::AppleMusic => playlists.iter().enumerate().filter(|(_, p)| p.source == PlaylistSource::AppleMusic && playlist_matches_query(p, query_folded)).map(|(i, _)| i).collect(),
        PlaylistFilter::Pinned => playlists.iter().enumerate().filter(|(_, p)| p.is_pinned && playlist_matches_query(p, query_folded)).map(|(i, _)| i).collect(),
        PlaylistFilter::Albums | PlaylistFilter::Devices => Vec::new(),
    };
    let mut dev_idx: Vec<usize> = match filter {
        PlaylistFilter::All => device_playlists.iter().enumerate().filter(|(_, p)| p.in_my_playlists && playlist_matches_query(p, query_folded)).map(|(i, _)| i).collect(),
        PlaylistFilter::Devices => device_playlists.iter().enumerate().filter(|(_, p)| playlist_matches_query(p, query_folded)).map(|(i, _)| i).collect(),
        PlaylistFilter::Local | PlaylistFilter::YoutubeMusic | PlaylistFilter::Spotify | PlaylistFilter::AppleMusic | PlaylistFilter::Pinned | PlaylistFilter::Albums => Vec::new(),
    };
    let mut saved_idx: Vec<usize> = match filter {
        PlaylistFilter::All => saved_collections.iter().enumerate().filter(|(_, c)| saved_matches_query(c, query_folded)).map(|(i, _)| i).collect(),
        PlaylistFilter::YoutubeMusic => saved_collections
            .iter()
            .enumerate()
            .filter(|(_, c)| c.kind == SavedCollectionKind::Playlist && saved_matches_query(c, query_folded))
            .map(|(i, _)| i)
            .collect(),
        PlaylistFilter::Albums => saved_collections
            .iter()
            .enumerate()
            .filter(|(_, c)| c.kind == SavedCollectionKind::Album && saved_matches_query(c, query_folded))
            .map(|(i, _)| i)
            .collect(),
        PlaylistFilter::Pinned => saved_collections.iter().enumerate().filter(|(_, c)| c.is_pinned && saved_matches_query(c, query_folded)).map(|(i, _)| i).collect(),
        PlaylistFilter::Local | PlaylistFilter::Spotify | PlaylistFilter::AppleMusic | PlaylistFilter::Devices => Vec::new(),
    };

    let sort_summaries = |indices: &mut Vec<usize>, list: &[PlaylistSummary]| {
        match sort {
            PlaylistSort::Recent => indices.sort_by(|&a, &b| list[b].created_at.cmp(&list[a].created_at)),
            PlaylistSort::Name => indices.sort_by(|&a, &b| fold_phrase(&list[a].name).cmp(&fold_phrase(&list[b].name))),
            PlaylistSort::MostSongs => indices.sort_by(|&a, &b| {
                list[b]
                    .song_ids
                    .len()
                    .cmp(&list[a].song_ids.len())
                    .then_with(|| fold_phrase(&list[a].name).cmp(&fold_phrase(&list[b].name)))
            }),
        }
        if desc {
            indices.reverse();
        }
    };
    sort_summaries(&mut pl_idx, playlists);
    sort_summaries(&mut dev_idx, device_playlists);

    match sort {
        PlaylistSort::Recent => saved_idx.sort_by(|&a, &b| saved_collections[b].saved_at.cmp(&saved_collections[a].saved_at)),
        PlaylistSort::Name | PlaylistSort::MostSongs => {
            saved_idx.sort_by(|&a, &b| fold_phrase(&saved_collections[a].title).cmp(&fold_phrase(&saved_collections[b].title)))
        }
    }
    if desc {
        saved_idx.reverse();
    }

    (pl_idx, dev_idx, saved_idx)
}

// a source is only offered once something in the library came from it
pub(super) fn playlist_chips(snap: Option<&LibrarySnapshot>) -> Vec<PlaylistFilter> {
    let mut chips = vec![PlaylistFilter::All];
    let Some(snap) = snap else { return chips };
    let from = |source: PlaylistSource| snap.playlists.iter().any(|p| p.source == source);
    let saved = |kind: SavedCollectionKind| snap.saved_collections.iter().any(|c| c.kind == kind);
    let pinned = snap.playlists.iter().any(|p| p.is_pinned) || snap.saved_collections.iter().any(|c| c.is_pinned);
    for (offered, chip) in [
        (!snap.playlists.is_empty(), PlaylistFilter::Local),
        (from(PlaylistSource::YoutubeMusic) || saved(SavedCollectionKind::Playlist), PlaylistFilter::YoutubeMusic),
        (from(PlaylistSource::Spotify), PlaylistFilter::Spotify),
        (from(PlaylistSource::AppleMusic), PlaylistFilter::AppleMusic),
        (!snap.device_playlists.is_empty(), PlaylistFilter::Devices),
        (pinned, PlaylistFilter::Pinned),
        (saved(SavedCollectionKind::Album), PlaylistFilter::Albums),
    ] {
        if offered {
            chips.push(chip);
        }
    }
    chips
}
