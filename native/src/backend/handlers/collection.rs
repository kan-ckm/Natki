// the listener's own playlists, likes and song edits

use super::super::*;

impl Ctx {
    pub(in crate::backend) async fn set_song_tuning(self, song_id: String, tuning: Option<natki_core::library::SongTuning>) -> Option<Reply> {
        let Ctx { library, lib_outgoing, wake, .. } = self;
        library.set_song_tuning(&song_id, tuning).await;
        if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
            wake();
        }
        None
    }

    pub(in crate::backend) async fn set_song_edit(self, song_id: String, edit: Option<natki_core::library::SongEdit>) -> Option<Reply> {
        let Ctx { library, lib_outgoing, wake, .. } = self;
        library.set_song_edit(&song_id, edit).await;
        if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
            wake();
        }
        None
    }

    pub(in crate::backend) async fn mark_ai_artists(self, entries: Vec<(String, String)>) -> Option<Reply> {
        let Ctx { library, lib_outgoing, wake, .. } = self;
        let added = library.mark_ai_artists(entries).await;
        if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
            wake();
        }
        if added > 0 {
            Some(Reply::Toast("Marked artist as AI-generated.".into()))
        } else {
            None
        }
    }

    pub(in crate::backend) async fn unmark_ai_artist(self, key: String) -> Option<Reply> {
        let Ctx { library, lib_outgoing, wake, .. } = self;
        library.unmark_ai_artist(&key).await;
        if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
            wake();
        }
        None
    }

    pub(in crate::backend) async fn pick_cover_image(self, song_id: String) -> Option<Reply> {
        let picked = crate::system::pick_file("Choose cover image", "Images", &["png", "jpg", "jpeg", "webp"]).await;
        picked.map(|path| Reply::PickedCoverImage { song_id, path })
    }

    pub(in crate::backend) async fn collection(self, id: CollectionId) -> Option<Reply> {
        let Ctx { innertube, library, local, offline, remote_sources, .. } = self;
        let result = load_collection(&innertube, &library, &remote_sources, &local, &offline, &id).await;
        Some(Reply::Collection { id, result })
    }

    pub(in crate::backend) async fn library(self) -> Option<Reply> {
        let Ctx { library, lib_outgoing, wake, .. } = self;
        library.reload().await;
        if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
            wake();
        }
        None
    }

    pub(in crate::backend) async fn set_playlist_cover(self, playlist_id: String, cover: Option<String>) -> Option<Reply> {
        let Ctx { library, lib_outgoing, wake, .. } = self;
        library.reload().await;
        library.set_playlist_cover(&playlist_id, cover).await;
        if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
            wake();
        }
        None
    }

    pub(in crate::backend) async fn pick_picture(self) -> Option<Reply> {
        let picked = crate::system::pick_file("Choose a playlist cover", "Pictures", &["png", "jpg", "jpeg", "webp"]).await;
        picked.map(Reply::PickedPicture)
    }

    pub(in crate::backend) async fn pick_playlist_cover(self, playlist_id: String) -> Option<Reply> {
        let Ctx { library, lib_outgoing, wake, .. } = self;
        pick_and_save_cover(&library, &playlist_id, &lib_outgoing, &wake).await;
        None
    }

    pub(in crate::backend) async fn playlist(self, edit: PlaylistEdit) -> Option<Reply> {
        let Ctx { library, lib_outgoing, wake, .. } = self;
        let (emit, note) = match edit {
            PlaylistEdit::AddAll { songs, playlist_id, name } => {
                let count = songs.len();
                if playlist_id == LOCAL_LIKED_ID {
                    library.like_songs_batch(songs).await;
                    (true, Some(if count == 1 { format!("Added to {name}.") } else { format!("Added {count} songs to {name}.") }))
                } else {
                    let rep = library.add_all_to_playlist_report(songs, &playlist_id).await;
                    let note = if rep.added == 0 && rep.skipped_duplicates > 0 {
                        if count == 1 {
                            format!("Already in {name}.")
                        } else {
                            format!("All songs are already in {name}.")
                        }
                    } else if rep.skipped_duplicates > 0 {
                        format!("Added {} to {name} ({} duplicates skipped).", rep.added, rep.skipped_duplicates)
                    } else if rep.added == 1 {
                        format!("Added to {name}.")
                    } else {
                        format!("Added {} songs to {name}.", rep.added)
                    };
                    (rep.added > 0, Some(note))
                }
            }
            PlaylistEdit::Remove { song_id, playlist_id } => {
                library.remove_from_playlist(&song_id, &playlist_id).await;
                (true, Some("Taken out of the playlist.".to_string()))
            }
            PlaylistEdit::Move { playlist_id, song_id, onto } => {
                if playlist_id == LOCAL_LIKED_ID {
                    library.move_in_liked(&song_id, &onto).await;
                } else {
                    library.move_in_playlist(&playlist_id, &song_id, &onto).await;
                }
                (true, None)
            }
            PlaylistEdit::MovePlaylist { playlist_id, onto } => {
                let moved = library.move_playlist(&playlist_id, &onto).await;
                (moved, None)
            }
            PlaylistEdit::CreateFolder { id, name, playlist_ids } => {
                let created = library.create_folder(id, name, playlist_ids).await;
                (created, created.then(|| "Folder created.".to_string()))
            }
            PlaylistEdit::RenameFolder { id, name } => {
                let renamed = library.rename_folder(&id, name).await;
                (renamed, renamed.then(|| "Folder renamed.".to_string()))
            }
            PlaylistEdit::DeleteFolder(id) => {
                let deleted = library.delete_folder(&id).await;
                (deleted, deleted.then(|| "Folder ungrouped.".to_string()))
            }
            PlaylistEdit::ToggleFolderCollapsed(id) => {
                (library.toggle_folder_collapsed(&id).await, None)
            }
            PlaylistEdit::SetFolderCollapsed { id, collapsed } => {
                (library.set_folder_collapsed(&id, collapsed).await, None)
            }
            PlaylistEdit::MovePlaylistToFolder { playlist_id, folder_id, onto, after } => {
                let moved = library.move_playlist_to_folder(&playlist_id, folder_id.as_deref(), onto.as_deref(), after).await;
                (moved, None)
            }
            PlaylistEdit::GroupPlaylistsIntoFolder { id, name, first_id, second_id } => {
                let created = library.group_playlists_into_folder(id, name, first_id, second_id).await;
                (created, created.then(|| "Folder created.".to_string()))
            }
            PlaylistEdit::MoveFolder { folder_id, onto } => {
                (library.move_folder(&folder_id, &onto).await, None)
            }
            PlaylistEdit::Edit { id, name, description, cover } => {
                library.edit_playlist(&id, name, description).await;
                let trouble = match cover {
                    Some(pick) => apply_cover(&library, &id, pick).await,
                    None => None,
                };
                (true, trouble)
            }
            PlaylistEdit::Create { id, name, description, cover, songs } => {
                library.create_playlist(id.clone(), name.clone(), description, None).await;
                if !songs.is_empty() {
                    library.add_all_to_playlist(songs, &id).await;
                }
                let trouble = match cover {
                    Some(pick) => apply_cover(&library, &id, pick).await,
                    None => None,
                };
                (true, trouble.or_else(|| Some(format!("Made \u{201c}{name}\u{201d}."))))
            }
            PlaylistEdit::Delete { id, everywhere } => {
                library.delete_playlist(&id, everywhere).await;
                (true, Some("Playlist deleted.".to_string()))
            }
            PlaylistEdit::Restore(id) => {
                let name = library.restore_playlist(&id).await;
                (name.is_some(), name.map(|name| format!("\u{201c}{name}\u{201d} is back.")))
            }
            PlaylistEdit::TogglePin(id) => {
                library.toggle_pin(&id).await;
                (true, None)
            }
            PlaylistEdit::ToggleInMine(id) => (true, Some(if library.toggle_in_my_playlists(&id).await {
                "Added to your playlists.".to_string()
            } else {
                "Removed from your playlists. It stays in From devices.".to_string()
            })),
            PlaylistEdit::ToggleSavedCollection { id, kind, title, subtitle, cover } => {
                let saved = library.toggle_saved_collection(id, kind, title, subtitle, cover).await;
                let noun = match kind {
                    SavedCollectionKind::Album => "album",
                    SavedCollectionKind::Playlist => "playlist",
                };
                (true, Some(if saved {
                    format!("Saved {noun} to your library.")
                } else {
                    format!("Removed {noun} from your library.")
                }))
            }
            PlaylistEdit::RemoveSavedCollection { id, kind } => {
                let removed = library.remove_saved_collection(kind, &id).await;
                (true, removed.then(|| "Removed from your library.".to_string()))
            }
            PlaylistEdit::ToggleFollowArtist { id, name, thumbnail, subscribers } => {
                let label = if name.trim().is_empty() { "artist".to_string() } else { name.trim().to_string() };
                let followed = library.toggle_follow_artist(id, name, thumbnail, subscribers).await;
                (true, Some(if followed {
                    format!("Following {label}.")
                } else {
                    format!("Unfollowed {label}.")
                }))
            }
            PlaylistEdit::TogglePinArtist(id) => {
                let note = library.toggle_pin_artist(&id).await.map(|pinned| {
                    if pinned { "Pinned artist." } else { "Unpinned artist." }.to_string()
                });
                (note.is_some(), note)
            }
            PlaylistEdit::RefreshFollowedArtist { id, name, thumbnail, subscribers, latest_release } => {
                let meta_changed = library.update_followed_artist_meta(&id, name, thumbnail, subscribers).await;
                let rel_changed = if let Some(album) = latest_release {
                    let rel = ArtistRelease::from_album(&album, Library::now_ms());
                    library.record_artist_release(&id, Some(rel), true).await.0
                } else {
                    library.mark_artist_release_seen(&id).await
                };
                (meta_changed || rel_changed, None)
            }
            PlaylistEdit::MarkArtistReleaseSeen(id) => {
                (library.mark_artist_release_seen(&id).await, None)
            }
            PlaylistEdit::MarkAllReleasesSeen => {
                (library.mark_all_releases_seen().await, None)
            }
        };
        if emit && lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
            wake();
        }
        note.map(Reply::Toast)
    }

    pub(in crate::backend) async fn toggle_like(self, song: SongItem) -> Option<Reply> {
        let Ctx { library, lib_outgoing, wake, .. } = self;
        library.toggle_like(song).await;
        if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
            wake();
        }
        None
    }

    pub(in crate::backend) async fn diagnose_library(self) -> Option<Reply> {
        let Ctx { library, .. } = self;
        Some(Reply::LibraryDoctor(library.diagnose_library().await))
    }

    pub(in crate::backend) async fn repair_library(self) -> Option<Reply> {
        let Ctx { library, lib_outgoing, .. } = self;
        let report = library.repair_library().await;
        let snap = library.snapshot().await;
        let _ = lib_outgoing.send(LibraryReply::Snapshot(snap));
        Some(Reply::LibraryDoctorFixed(report))
    }
}
