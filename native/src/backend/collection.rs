// opening a playlist, album or the liked songs as one list, and the covers picked for them

use super::*;

pub(super) async fn load_collection(
    innertube: &InnerTube,
    library: &Library,
    remote_sources: &natki_core::sources::RemoteSources,
    local: &natki_core::local::LocalMusic,
    offline: &natki_core::offline::OfflineStore,
    id: &CollectionId,
) -> Result<Collection, String> {
    let sorry = |_| "Couldn't open this. Check your connection and try again.".to_string();
    match id {
        CollectionId::Album(browse_id) => {
            if let Some((account_id, item_id)) = natki_core::sources::parse_remote_collection_id(browse_id) {
                let col = remote_sources.album_tracks(account_id, item_id).await?;
                return Ok(Collection { title: col.title, subtitle: col.subtitle, cover: col.cover, songs: col.songs });
            }
            let page = innertube.album(browse_id).await.map_err(sorry)?;
            let artists = page.album.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
            let subtitle = match (artists.is_empty(), page.album.year) {
                (false, Some(y)) => format!("{artists} · {y}"),
                (false, None) => artists,
                (true, Some(y)) => y.to_string(),
                (true, None) => "Album".into(),
            };
            let picked = library.saved_custom_cover(SavedCollectionKind::Album, browse_id).await.filter(|c| local_image_path(c).is_some());
            Ok(Collection { title: page.album.title, subtitle, cover: picked.or(Some(page.album.thumbnail)), songs: page.songs })
        }
        CollectionId::Playlist(playlist_id) => {
            if let Some((account_id, item_id)) = natki_core::sources::parse_remote_collection_id(playlist_id) {
                let col = remote_sources.playlist_tracks(account_id, item_id).await?;
                return Ok(Collection { title: col.title, subtitle: col.subtitle, cover: col.cover, songs: col.songs });
            }
            if playlist_id == LOCAL_LIKED_ID {
                library.reload().await;
                let snap = library.snapshot().await;
                let cover = snap.liked_songs.first().map(|s| s.thumbnail.clone()).filter(|u| !u.is_empty());
                let subtitle = song_count_label(snap.liked_songs.len());
                return Ok(Collection { title: "Liked songs".into(), subtitle, cover, songs: snap.liked_songs });
            }
            if let Some(kind) = natki_core::library::SmartPlaylistKind::from_id(playlist_id) {
                let offline_ids: std::collections::HashSet<String> = offline
                    .snapshot()
                    .entries
                    .into_iter()
                    .filter(|e| e.status == natki_core::offline::OfflineStatus::Ready)
                    .map(|e| e.song.id)
                    .collect();
                let local_lossless: Vec<SongItem> = local
                    .all()
                    .await
                    .into_iter()
                    .filter(|t| {
                        let fmt = t.format.to_ascii_uppercase();
                        matches!(fmt.as_str(), "FLAC" | "ALAC" | "WAV" | "AIFF" | "WV" | "APE" | "DSD" | "DSF" | "DFF")
                    })
                    .map(|t| t.song())
                    .collect();
                let songs = library.smart_playlist_songs(kind, &offline_ids, &local_lossless).await;
                let cover = songs.first().map(|s| s.thumbnail.clone()).filter(|u| !u.is_empty());
                let subtitle = format!("{} · {}", crate::i18n::tr_str(kind.subtitle()), song_count_label(songs.len()));
                return Ok(Collection {
                    title: crate::i18n::tr_str(kind.title()).to_string(),
                    subtitle,
                    cover,
                    songs,
                });
            }
            if let Some((title, cover_choice, description, songs)) = library.playlist_songs(playlist_id).await {
                let picked = cover_choice.filter(|c| local_image_path(c).is_some() || c.starts_with("http://") || c.starts_with("https://") || c.starts_with("link-playlist-art:"));
                let cover = picked.or_else(|| songs.first().map(|s| s.thumbnail.clone()).filter(|u| !u.is_empty()));
                // what it's about leads, the way the phone puts the description under the title
                let count = song_count_label(songs.len());
                let subtitle = match description {
                    Some(about) => format!("{about} \u{b7} {count}"),
                    None => count,
                };
                return Ok(Collection { title, subtitle, cover, songs });
            }
            let page = innertube.playlist(playlist_id).await.map_err(sorry)?;
            let subtitle = page.playlist.author.clone().or(page.playlist.song_count_text.clone()).unwrap_or_else(|| "Playlist".into());
            let picked = library.saved_custom_cover(SavedCollectionKind::Playlist, playlist_id).await.filter(|c| local_image_path(c).is_some());
            Ok(Collection { title: page.playlist.title, subtitle, cover: picked.or(page.playlist.thumbnail), songs: page.songs })
        }
    }
}

pub(super) fn song_count_label(count: usize) -> String {
    let words = match count {
        0 => "No songs yet".into(),
        1 => "1 song".into(),
        n => format!("{n} songs"),
    };
    crate::i18n::tr(words.into()).into_owned()
}

// asks the user for a picture, crops it to a 720px square in playlist_covers, and updates the library
pub(super) async fn pick_and_save_cover(library: &Library, playlist_id: &str, out: &mpsc::Sender<LibraryReply>, wake: &Wake) {
    let Some(source) = crate::system::pick_file("Choose a playlist cover", "Pictures", &["png", "jpg", "jpeg", "webp"]).await else { return };
    let covers_dir = library.covers_dir();
    let pid = playlist_id.to_string();
    let saved = tokio::task::spawn_blocking(move || save_picked_cover(&covers_dir, &pid, &source))
        .await
        .unwrap_or_else(|_| Err("Couldn't save that picture. Try again.".into()));
    match saved {
        Ok(path) => {
            library.reload().await;
            library.set_playlist_cover(playlist_id, Some(path)).await;
            if out.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
                wake();
            }
        }
        Err(message) => {
            if out.send(LibraryReply::CoverError(message)).is_ok() {
                wake();
            }
        }
    }
}

// sets a chosen cover, cropping and saving a picked picture first, and hands back what to tell the listener if the picture didn't work
pub(super) async fn apply_cover(library: &Library, playlist_id: &str, pick: CoverPick) -> Option<String> {
    let cover = match pick {
        CoverPick::Style(key) => key,
        CoverPick::Picture(source) => {
            let (covers_dir, pid) = (library.covers_dir(), playlist_id.to_string());
            let saved = tokio::task::spawn_blocking(move || save_picked_cover(&covers_dir, &pid, &source)).await;
            match saved.unwrap_or_else(|_| Err("Couldn't save that picture. Try again.".into())) {
                Ok(path) => path,
                Err(message) => return Some(message),
            }
        }
    };
    library.set_playlist_cover(playlist_id, Some(cover)).await;
    None
}

// center-crops a picked image to a 720px square jpeg under playlist_covers, matching the phone's export size
pub fn save_picked_cover(covers_dir: &Path, playlist_id: &str, source: &Path) -> Result<String, String> {
    let bytes = std::fs::read(source).map_err(|_| "Couldn't read that picture.".to_string())?;
    save_cover_bytes(covers_dir, playlist_id, "img", &bytes)
}

pub fn save_cover_bytes(covers_dir: &Path, playlist_id: &str, prefix: &str, bytes: &[u8]) -> Result<String, String> {
    let decoded = image::load_from_memory(bytes).map_err(|_| "Couldn't open that picture. Try a PNG, JPEG, or WebP image.".to_string())?;
    let square = decoded.resize_to_fill(PICKED_COVER_SIZE, PICKED_COVER_SIZE, image::imageops::FilterType::Lanczos3).to_rgb8();
    std::fs::create_dir_all(covers_dir).map_err(|_| "Couldn't create the covers folder.".to_string())?;
    let safe_id: String = playlist_id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let dest = covers_dir.join(format!("{prefix}.{safe_id}.{stamp}.jpg"));
    let mut out = std::fs::File::create(&dest).map_err(|_| "Couldn't save that picture.".to_string())?;
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, PICKED_COVER_QUALITY);
    encoder.encode_image(&square).map_err(|_| "Couldn't save that picture.".to_string())?;
    Ok(dest.to_string_lossy().into_owned())
}

pub(super) fn set_json_path(root: &mut Value, path: &[&str], value: Value) {
    if !root.is_object() {
        *root = json!({});
    }
    let mut cur = root;
    for key in &path[..path.len() - 1] {
        cur = cur.as_object_mut().unwrap().entry((*key).to_string()).or_insert_with(|| json!({}));
        if !cur.is_object() {
            *cur = json!({});
        }
    }
    cur.as_object_mut().unwrap().insert(path[path.len() - 1].to_string(), value);
}
