// tidying what searches and categories answer with

use super::*;

pub(super) fn is_explicit_item(item: &YTItem) -> bool {
    match item {
        YTItem::Song(s) => s.explicit,
        YTItem::Album(a) => a.explicit,
        _ => false,
    }
}

pub(super) async fn resolve_external_song_search(
    innertube: &InnerTube,
    shared_matches: &natki_core::integrations::matcher::SharedMatchCache,
    track: &SpotifyTrack,
    hide_explicit: bool,
) -> Result<SearchOutcome, String> {
    let (top_song, mut alts) = match shared_matches.get(track) {
        Some(hit) => {
            let probe = spotify::UnmatchedTrack {
                source_id: track.source_id.clone(),
                title: track.title.clone(),
                artist: track.artist.clone(),
                album: track.album.clone(),
                duration_ms: track.duration_ms,
                reason: String::new(),
                target_playlist_id: None,
                cover_url: track.cover_url.clone(),
                isrc: track.isrc.clone(),
                matched_video_id: None,
                matched_summary: None,
                confidence: None,
            };
            let found_alts = natki_core::integrations::matcher::find_candidates(innertube, &probe).await;
            (Some(hit.song), found_alts)
        }
        None => match natki_core::integrations::matcher::match_track_detailed(innertube, track).await? {
            Some(o) => (Some(o.matched.song), o.alternatives),
            None => (None, Vec::new()),
        },
    };
    if let Some(ref best) = top_song {
        alts.retain(|s| s.id != best.id);
    }
    let top = top_song.map(YTItem::Song).filter(|item| !hide_explicit || !is_explicit_item(item));
    let alt_items = strip_explicit(alts.into_iter().map(YTItem::Song).collect(), hide_explicit);
    let sections = if alt_items.is_empty() {
        Vec::new()
    } else {
        vec![natki_core::youtube::models::FeedSection {
            title: "Matching versions".into(),
            label: None,
            thumbnail: None,
            more_browse_id: None,
            more_params: None,
            items: alt_items,
        }]
    };
    Ok(SearchOutcome { top, sections, ..SearchOutcome::default() })
}

pub(super) fn strip_explicit(items: Vec<YTItem>, hide: bool) -> Vec<YTItem> {
    if !hide {
        return items;
    }
    items.into_iter().filter(|i| !is_explicit_item(i)).collect()
}

// picks up to 2 unique non-empty cover URLs from a mood category, prioritising playlists and songs first
pub(super) fn pick_mood_covers(items: &[YTItem]) -> Vec<String> {
    fn push_unique(out: &mut Vec<String>, url: Option<&str>) {
        if out.len() >= 2 {
            return;
        }
        if let Some(u) = url.map(str::trim).filter(|s| !s.is_empty()) {
            if !out.iter().any(|existing| existing == u) {
                out.push(u.to_string());
            }
        }
    }
    let mut out: Vec<String> = Vec::with_capacity(2);
    for item in items {
        if matches!(item, YTItem::Playlist(_) | YTItem::Song(_)) {
            push_unique(&mut out, item.thumbnail());
        }
        if out.len() >= 2 {
            return out;
        }
    }
    for item in items {
        if !matches!(item, YTItem::Playlist(_) | YTItem::Song(_)) {
            push_unique(&mut out, item.thumbnail());
        }
        if out.len() >= 2 {
            break;
        }
    }
    out
}
