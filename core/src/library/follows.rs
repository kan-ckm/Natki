// followed artists, their new releases and saved collections

use super::*;

impl Library {
    // follows or unfollows an artist locally; returns true when now followed
    pub async fn toggle_follow_artist(
        &self,
        id: String,
        name: String,
        thumbnail: Option<String>,
        subscribers: Option<String>,
    ) -> bool {
        let id = id.trim().to_string();
        if id.is_empty() {
            return false;
        }
        let name = name.trim().to_string();
        let thumbnail = thumbnail.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let subscribers = subscribers.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let mut store = self.data.write().await;
        if let Some(pos) = store.followed_artists.iter().position(|a| a.id == id) {
            store.followed_artists.remove(pos);
            self.save(&store).await;
            false
        } else {
            store.followed_artists.push(FollowedArtist {
                id,
                name,
                thumbnail,
                subscribers,
                is_pinned: false,
                followed_at: Self::now_ms(),
                latest_release: None,
                last_checked_at: None,
                has_unseen_release: false,
            });
            self.save(&store).await;
            true
        }
    }

    pub async fn toggle_pin_artist(&self, id: &str) -> Option<bool> {
        let mut store = self.data.write().await;
        let artist = store.followed_artists.iter_mut().find(|a| a.id == id)?;
        artist.is_pinned = !artist.is_pinned;
        let pinned = artist.is_pinned;
        self.save(&store).await;
        Some(pinned)
    }

    // refreshes cached metadata on an already-followed artist without redundant disk writes
    pub async fn update_followed_artist_meta(
        &self,
        id: &str,
        name: Option<String>,
        thumbnail: Option<String>,
        subscribers: Option<String>,
    ) -> bool {
        let mut store = self.data.write().await;
        let Some(artist) = store.followed_artists.iter_mut().find(|a| a.id == id) else {
            return false;
        };
        let mut changed = false;
        if let Some(n) = name.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
            if artist.name != n {
                artist.name = n;
                changed = true;
            }
        }
        if let Some(t) = thumbnail.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
            if artist.thumbnail.as_deref() != Some(t.as_str()) {
                artist.thumbnail = Some(t);
                changed = true;
            }
        }
        if let Some(sub) = subscribers.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
            if artist.subscribers.as_deref() != Some(sub.as_str()) {
                artist.subscribers = Some(sub);
                changed = true;
            }
        }
        if changed {
            self.save(&store).await;
        }
        changed
    }

    // follows multiple artists in one atomic write, deduplicating by trimmed id
    pub async fn follow_artists_batch(
        &self,
        artists: Vec<(String, String, Option<String>, Option<String>)>,
    ) -> usize {
        if artists.is_empty() {
            return 0;
        }
        let now = Self::now_ms();
        let mut store = self.data.write().await;
        let mut seen: HashSet<String> = store.followed_artists.iter().map(|a| a.id.clone()).collect();
        let mut added = 0usize;
        for (raw_id, raw_name, raw_thumb, raw_subs) in artists {
            let id = raw_id.trim().to_string();
            let name = raw_name.trim().to_string();
            if id.is_empty() || name.is_empty() || !seen.insert(id.clone()) {
                continue;
            }
            let thumbnail = raw_thumb.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            let subscribers = raw_subs.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            store.followed_artists.push(FollowedArtist {
                id,
                name,
                thumbnail,
                subscribers,
                is_pinned: false,
                followed_at: now,
                latest_release: None,
                last_checked_at: None,
                has_unseen_release: false,
            });
            added += 1;
        }
        if added > 0 {
            self.save(&store).await;
        }
        added
    }

    // returns followed YouTube channel artists due for a Release Radar check (pinned first, oldest checked first)
    pub async fn due_release_check_artists(&self, min_interval_ms: i64, max_batch: usize) -> Vec<FollowedArtist> {
        let now = Self::now_ms();
        let store = self.data.read().await;
        let mut due: Vec<FollowedArtist> = store
            .followed_artists
            .iter()
            .filter(|a| {
                a.id.starts_with("UC")
                    && (min_interval_ms <= 0
                        || a.last_checked_at.is_none_or(|ts| now.saturating_sub(ts) >= min_interval_ms))
            })
            .cloned()
            .collect();
        due.sort_by(|a, b| {
            b.is_pinned
                .cmp(&a.is_pinned)
                .then_with(|| a.last_checked_at.unwrap_or(0).cmp(&b.last_checked_at.unwrap_or(0)))
        });
        due.truncate(max_batch);
        due
    }

    // records a release check result; first discovery sets a quiet baseline (has_unseen_release = false)
    pub async fn record_artist_release(
        &self,
        artist_id: &str,
        release: Option<ArtistRelease>,
        mark_seen: bool,
    ) -> (bool, bool) {
        let now = Self::now_ms();
        let mut store = self.data.write().await;
        let Some(artist) = store.followed_artists.iter_mut().find(|a| a.id == artist_id) else {
            return (false, false);
        };
        artist.last_checked_at = Some(now);
        let changed = true;
        let mut newly_unseen = false;
        match release {
            Some(rel) => match artist.latest_release.as_mut() {
                None => {
                    artist.latest_release = Some(rel);
                    artist.has_unseen_release = false;
                }
                Some(existing) if existing.browse_id != rel.browse_id => {
                    artist.latest_release = Some(rel);
                    artist.has_unseen_release = !mark_seen;
                    newly_unseen = !mark_seen;
                }
                Some(existing) => {
                    if existing.cover.is_none() && rel.cover.is_some() {
                        existing.cover = rel.cover;
                    }
                    if existing.year.is_none() && rel.year.is_some() {
                        existing.year = rel.year;
                    }
                    if existing.playlist_id.is_none() && rel.playlist_id.is_some() {
                        existing.playlist_id = rel.playlist_id;
                    }
                    if mark_seen && artist.has_unseen_release {
                        artist.has_unseen_release = false;
                    }
                }
            },
            None => {
                if mark_seen && artist.has_unseen_release {
                    artist.has_unseen_release = false;
                }
            }
        }
        if changed {
            self.save(&store).await;
        }
        (changed, newly_unseen)
    }

    pub async fn mark_artist_release_seen(&self, artist_id: &str) -> bool {
        let mut store = self.data.write().await;
        let Some(artist) = store.followed_artists.iter_mut().find(|a| a.id == artist_id) else {
            return false;
        };
        if !artist.has_unseen_release {
            return false;
        }
        artist.has_unseen_release = false;
        self.save(&store).await;
        true
    }

    pub async fn mark_all_releases_seen(&self) -> bool {
        let mut store = self.data.write().await;
        let mut changed = false;
        for artist in &mut store.followed_artists {
            if artist.has_unseen_release {
                artist.has_unseen_release = false;
                changed = true;
            }
        }
        if changed {
            self.save(&store).await;
        }
        changed
    }

    // bookmarks or unbookmarks an external playlist or album; returns true when saved
    pub async fn toggle_saved_collection(
        &self,
        id: String,
        kind: SavedCollectionKind,
        title: String,
        subtitle: Option<String>,
        cover: Option<String>,
    ) -> bool {
        let removed_cover = {
            let mut store = self.data.write().await;
            if let Some(pos) = store.saved_collections.iter().position(|c| c.kind == kind && c.id == id) {
                let removed = store.saved_collections.remove(pos);
                prune_playlist_from_folders(&mut store, &id);
                self.save(&store).await;
                removed.custom_cover
            } else if kind == SavedCollectionKind::Playlist && store.playlists.iter().any(|p| p.id == id) {
                return false;
            } else {
                store.saved_collections.push(SavedCollection {
                    id,
                    kind,
                    title,
                    subtitle: subtitle.filter(|s| !s.trim().is_empty()),
                    cover: cover.filter(|s| !s.trim().is_empty()),
                    is_pinned: false,
                    custom_cover: None,
                    saved_at: Self::now_ms(),
                });
                self.save(&store).await;
                return true;
            }
        };
        self.remove_managed_cover(removed_cover.as_deref());
        false
    }

    pub async fn remove_saved_collection(&self, kind: SavedCollectionKind, id: &str) -> bool {
        let removed_cover = {
            let mut store = self.data.write().await;
            let Some(pos) = store.saved_collections.iter().position(|c| c.kind == kind && c.id == id) else {
                return false;
            };
            let removed = store.saved_collections.remove(pos);
            prune_playlist_from_folders(&mut store, id);
            self.save(&store).await;
            removed.custom_cover
        };
        self.remove_managed_cover(removed_cover.as_deref());
        true
    }

    pub async fn saved_custom_cover(&self, kind: SavedCollectionKind, id: &str) -> Option<String> {
        let store = self.data.read().await;
        store
            .saved_collections
            .iter()
            .find(|c| c.kind == kind && c.id == id)
            .and_then(|c| c.custom_cover.clone())
    }
}
