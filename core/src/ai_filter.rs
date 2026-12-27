// filters AI-generated music out of online feeds and radio using title/artist/album tags plus user-marked artists

use crate::youtube::models::{SongItem, YTItem};
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

// "suno" alone is a common Hindi word in real song titles, so it only counts next to ai, a version tag, brackets, or a hashtag
static AI_GENERATED_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(ai[\s-]*(covers?|generated|made|music|songs?|remix|version|voice|vocals?|singer|sung)|a\.i\.\s*(covers?|generated|music|songs?)|suno\s*(ai|v\d+)|udio|riffusion|mubert|(made|created|generated|produced|composed|sung)\s*(with|by|using|in)\s*(ai|suno|udio))\b|[(\[【]\s*(ai|suno|udio)\s*[)\]】]|#(ai|aimusic|aisongs?|aicovers?|aigenerated|suno|sunoai|udio)\b|\bai\s*(カバー|歌ってみた|翻唱|커버)",
    )
    .expect("valid AI_GENERATED_PATTERN regex")
});

pub fn is_ai_generated_text(text: &str) -> bool {
    !text.is_empty() && AI_GENERATED_PATTERN.is_match(text)
}

// canonical key used to store user-marked AI artists in Library.json
pub fn artist_mark_key(id: Option<&str>, name: &str) -> String {
    if let Some(clean_id) = id.map(str::trim).filter(|s| !s.is_empty()) {
        clean_id.to_string()
    } else {
        format!("name:{}", name.trim().to_lowercase())
    }
}

pub fn is_artist_marked(id: Option<&str>, name: &str, marked: &HashMap<String, String>) -> bool {
    if marked.is_empty() {
        return false;
    }
    if let Some(clean_id) = id.map(str::trim).filter(|s| !s.is_empty()) {
        if marked.contains_key(clean_id) {
            return true;
        }
    }
    let name_key = format!("name:{}", name.trim().to_lowercase());
    marked.contains_key(&name_key)
}

// local tracks belong to the listener and are never filtered out as AI
pub fn looks_ai_song(song: &SongItem, marked: &HashMap<String, String>) -> bool {
    if song.id.starts_with("LOCAL_") {
        return false;
    }
    if is_ai_generated_text(&song.title) {
        return true;
    }
    if song.album.as_ref().is_some_and(|a| is_ai_generated_text(&a.name)) {
        return true;
    }
    song.artists
        .iter()
        .any(|a| is_ai_generated_text(&a.name) || is_artist_marked(a.id.as_deref(), &a.name, marked))
}

pub fn looks_ai_item(item: &YTItem, marked: &HashMap<String, String>) -> bool {
    match item {
        YTItem::Song(song) => looks_ai_song(song, marked),
        YTItem::Album(album) => {
            is_ai_generated_text(&album.title)
                || album
                    .artists
                    .iter()
                    .any(|a| is_ai_generated_text(&a.name) || is_artist_marked(a.id.as_deref(), &a.name, marked))
        }
        YTItem::Playlist(playlist) => {
            is_ai_generated_text(&playlist.title)
                || playlist
                    .author
                    .as_deref()
                    .is_some_and(|a| is_ai_generated_text(a) || is_artist_marked(None, a, marked))
        }
        YTItem::Artist(artist) => is_ai_generated_text(&artist.title) || is_artist_marked(Some(&artist.id), &artist.title, marked),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youtube::models::{AlbumRef, ArtistRef};

    fn sample_song(id: &str, title: &str, artist_id: Option<&str>, artist_name: &str, album: Option<&str>) -> SongItem {
        SongItem {
            id: id.into(),
            title: title.into(),
            artists: vec![ArtistRef {
                name: artist_name.into(),
                id: artist_id.map(str::to_string),
            }],
            album: album.map(|n| AlbumRef { name: n.into(), id: "alb".into() }),
            duration: Some(180),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        }
    }

    #[test]
    fn matches_known_ai_tags_and_avoids_false_positives() {
        assert!(is_ai_generated_text("Midnight Drive (AI Cover)"));
        assert!(is_ai_generated_text("Chill Beats [Suno]"));
        assert!(is_ai_generated_text("Generated with Suno v4"));
        assert!(is_ai_generated_text("Lo-fi dream #aimusic"));
        assert!(is_ai_generated_text("Created by Udio"));
        assert!(is_ai_generated_text("Night Song AI カバー"));
        assert!(is_ai_generated_text("Ballad AI 커버"));

        assert!(!is_ai_generated_text("Suno Na Sangemarmar"));
        assert!(!is_ai_generated_text("Bohemian Rhapsody"));
        assert!(!is_ai_generated_text("Main Theme"));
    }

    #[test]
    fn local_tracks_are_never_flagged_and_marked_artists_match() {
        let mut marked = HashMap::new();
        marked.insert(artist_mark_key(Some("UCai123"), "SynthBot"), "SynthBot".into());
        marked.insert(artist_mark_key(None, "Ghost Producer"), "Ghost Producer".into());

        let local = sample_song("LOCAL_abc", "AI Cover Test", None, "SynthBot", None);
        assert!(!looks_ai_song(&local, &marked));

        let by_id = sample_song("yt1", "Normal Title", Some("UCai123"), "Renamed", None);
        assert!(looks_ai_song(&by_id, &marked));

        let by_name = sample_song("yt2", "Normal Title", None, " ghost producer ", None);
        assert!(looks_ai_song(&by_name, &marked));

        let clean = sample_song("yt3", "Real Song", Some("UCreal"), "Real Band", Some("First Album"));
        assert!(!looks_ai_song(&clean, &marked));
    }
}
