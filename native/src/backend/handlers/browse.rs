// what youtube music has to look through, from home to an artist's page

use super::super::*;

impl Ctx {
    pub(in crate::backend) async fn home(self) -> Option<Reply> {
        let Ctx { innertube, .. } = self;
        Some(Reply::Home(innertube.home(None).await))
    }

    pub(in crate::backend) async fn recommend(self, hide_explicit: bool) -> Option<Reply> {
        let Ctx { recommender, library, outgoing, wake, .. } = self;
        recommend(&recommender, &library, hide_explicit, &outgoing, &wake).await;
        None
    }

    pub(in crate::backend) async fn image(self, key: String, url: String, width: u32, height: u32, blur: f32, fit: bool) -> Option<Reply> {
        let Ctx { innertube, local, link, image_gate, image_bytes_cache, offline, remote_sources, .. } = self;
        let _permit = image_gate.acquire_owned().await.ok();
        let pixels = match own_art(&link, &local, &remote_sources, &url).await {
            Some(Some(bytes)) => tokio::task::spawn_blocking(move || cover_pixels(&bytes, width, height, blur, false, fit)).await.ok().flatten(),
            Some(None) => None,
            None => {
                let from_offline = if offline.has_cover_url(&url) {
                    let off_img = offline.clone();
                    let url_for_off = url.clone();
                    tokio::task::spawn_blocking(move || {
                        let bytes = off_img.cover_bytes_for_url(&url_for_off)?;
                        let is_ytimg = url_for_off.contains("i.ytimg.com/");
                        cover_pixels(&bytes, width, height, blur, is_ytimg && !fit, fit)
                    })
                    .await
                    .ok()
                    .flatten()
                } else {
                    None
                };
                match from_offline {
                    Some(p) => Some(p),
                    None => fetch_image(&innertube, &image_bytes_cache, url, width, height, blur, fit).await,
                }
            }
        };
        Some(Reply::Image { key, pixels })
    }

    pub(in crate::backend) async fn search(self, query: String, filter: Option<String>, hide_explicit: bool) -> Option<Reply> {
        let Ctx { innertube, shared_matches, apple, .. } = self;
        let result = match filter.as_deref() {
            None => {
                let trimmed_q = query.trim();
                let am_link = apple_music::parse_apple_music_url(trimmed_q);
                let is_sp_short = trimmed_q.contains("spoti.fi/") || trimmed_q.contains("spotify.link/");
                let sp_link = spotify::parse_spotify_link(trimmed_q);
                if let Some((kind, _, _)) = am_link {
                    if kind != AppleMusicLinkKind::Song {
                        Err("Use Settings → Music Sync → Quick import for playlists and albums.".to_string())
                    } else {
                        match apple_music::fetch_public_link(&innertube.http, &apple, trimmed_q).await {
                            Ok((_, _, _, tracks)) if !tracks.is_empty() => {
                                resolve_external_song_search(&innertube, &shared_matches, &tracks[0], hide_explicit).await
                            }
                            Ok(_) => Err("Couldn't find that track at the pasted link.".to_string()),
                            Err(e) => Err(e),
                        }
                    }
                } else if sp_link.is_some() || is_sp_short {
                    if matches!(sp_link, Some((k, _)) if k != SpotifyLinkKind::Track) {
                        Err("Use Settings → Music Sync → Quick import for playlists and albums.".to_string())
                    } else {
                        match spotify::fetch_public_link(&innertube.http, trimmed_q).await {
                            Ok((kind, _, _, tracks)) if kind == SpotifyLinkKind::Track && !tracks.is_empty() => {
                                resolve_external_song_search(&innertube, &shared_matches, &tracks[0], hide_explicit).await
                            }
                            Ok((kind, _, _, _)) if kind != SpotifyLinkKind::Track => {
                                Err("Use Settings → Music Sync → Quick import for playlists and albums.".to_string())
                            }
                            Ok(_) => Err("Couldn't find that track at the pasted link.".to_string()),
                            Err(e) => Err(e),
                        }
                    }
                } else {
                    innertube.search_summary(&query).await.map(|s| {
                        let top = s.top.filter(|item| !hide_explicit || !is_explicit_item(item));
                        let sections = s
                            .sections
                            .into_iter()
                            .filter_map(|mut sec| {
                                sec.items = strip_explicit(sec.items, hide_explicit);
                                (!sec.items.is_empty()).then_some(sec)
                            })
                            .collect();
                        SearchOutcome {
                            top,
                            sections,
                            items: Vec::new(),
                            corrected_query: s.corrected_query,
                            did_you_mean: s.did_you_mean,
                            continuation: None,
                        }
                    })
                    .map_err(|_| "Couldn't search right now. Check your connection and try again.".to_string())
                }
            }
            Some(f) => innertube.search(&query, f).await.map(|r| SearchOutcome {
                items: strip_explicit(r.items, hide_explicit),
                continuation: r.continuation,
                ..SearchOutcome::default()
            })
            .map_err(|_| "Couldn't search right now. Check your connection and try again.".to_string()),
        };
        Some(Reply::Search { query, filter, result })
    }

    pub(in crate::backend) async fn search_more(self, query: String, filter: String, token: String, hide_explicit: bool) -> Option<Reply> {
        let Ctx { innertube, .. } = self;
        let result = innertube
            .search_continuation(&token)
            .await
            .map(|r| (strip_explicit(r.items, hide_explicit), r.continuation))
            .map_err(|_| "Couldn't load more results right now.".to_string());
        Some(Reply::SearchMore { query, filter, result })
    }

    pub(in crate::backend) async fn search_suggestions(self, query: String, hide_explicit: bool) -> Option<Reply> {
        let Ctx { innertube, .. } = self;
        match innertube.search_suggestions(&query).await {
            Ok(mut suggestions) => {
                suggestions.items = strip_explicit(suggestions.items, hide_explicit);
                Some(Reply::SearchSuggestions { query, suggestions })
            }
            Err(_) => None,
        }
    }

    pub(in crate::backend) async fn moods(self) -> Option<Reply> {
        let Ctx { innertube, .. } = self;
        Some(Reply::Moods(innertube.moods_and_genres().await.map_err(|_| "Couldn't load the categories.".to_string())))
    }

    pub(in crate::backend) async fn category(self, browse_id: String, params: Option<String>) -> Option<Reply> {
        let Ctx { innertube, .. } = self;
        let result = innertube.browse_section(&browse_id, params.as_deref()).await.map_err(|_| "Couldn't open this category. Try again.".to_string());
        Some(Reply::Category { browse_id, result })
    }

    pub(in crate::backend) async fn mood_covers(self, browse_id: String, params: Option<String>) -> Option<Reply> {
        let Ctx { innertube, mood_gate, .. } = self;
        let _permit = mood_gate.acquire_owned().await.ok();
        let covers = match innertube.browse_section(&browse_id, params.as_deref()).await {
            Ok(items) => pick_mood_covers(&items),
            Err(_) => Vec::new(),
        };
        Some(Reply::MoodCovers { browse_id, params, covers })
    }

    pub(in crate::backend) async fn artist(self, id: String) -> Option<Reply> {
        let Ctx { innertube, outgoing, wake, .. } = self;
        let result = match innertube.artist(&id).await {
            Ok(page) => {
                // publish apple music editorial immediately for logo, still and bio before any fallback video lookup
                let http = innertube.http.clone();
                let artist_name = page.artist.title.clone();
                let top_songs = crate::pages::artist::artist_songs(&page);
                let out = outgoing.clone();
                let wk = wake.clone();
                let aid = id.clone();
                tokio::spawn(async move {
                    let mut apple = natki_core::moving_covers::lookup_artist_editorial(&http, &artist_name).await;
                    if apple.is_some() && out.send(Reply::ArtistEditorial { id: aid.clone(), apple: apple.clone() }).is_ok() {
                        wk();
                    }
                    let has_video = apple.as_ref().and_then(|a| a.preferred_video()).is_some();
                    if !has_video {
                        if let Some(fb) = natki_core::moving_covers::lookup_artist_fallback_video(&http, &artist_name, &top_songs).await {
                            apple.get_or_insert_with(Default::default).video = Some(fb);
                            if out.send(Reply::ArtistEditorial { id: aid, apple }).is_ok() {
                                wk();
                            }
                        }
                    }
                });
                Ok(ArtistData { page, apple: None })
            }
            Err(_) => Err("Couldn't open this artist. Check your connection and try again.".to_string()),
        };
        Some(Reply::Artist { id, result })
    }

    pub(in crate::backend) async fn artist_editorial(self, id: String, name: String) -> Option<Reply> {
        let Ctx { innertube, .. } = self;
        let apple = natki_core::moving_covers::lookup_artist_editorial(&innertube.http, &name).await;
        apple.map(|a| Reply::ArtistEditorial { id, apple: Some(a) })
    }

    pub(in crate::backend) async fn artist_clip(self, id: String, url: String, high_quality: bool) -> Option<Reply> {
        let Ctx { innertube, .. } = self;
        let tier = if high_quality { "hq" } else { "lq" };
        let side = if high_quality { 1080 } else { 540 };
        let clip = crate::canvas::save_clip(&innertube.http, format!("{tier}_artist_{id}"), url, side, 28).await;
        Some(Reply::ArtistClip { id, clip })
    }

    pub(in crate::backend) async fn song_about(self, song: SongItem) -> Option<Reply> {
        let Ctx { innertube, library, outgoing, wake, .. } = self;
        let song_id = song.id.clone();
        let out = outgoing.clone();
        let wk = wake.clone();
        let lib_for_genre = library.clone();
        let rt_handle = tokio::runtime::Handle::current();
        natki_core::song_about::load(&innertube, &song, move |about| {
            if let Some(first_genre) = about.genre.as_deref().map(str::trim).filter(|g| !g.is_empty()).map(str::to_string) {
                let lib = lib_for_genre.clone();
                let sid = song_id.clone();
                rt_handle.spawn(async move {
                    lib.record_song_genres(vec![(sid, first_genre)]).await;
                });
            }
            if out.send(Reply::SongAbout { song_id: song_id.clone(), about }).is_ok() {
                wk();
            }
        })
        .await;
        None
    }

    pub(in crate::backend) async fn check_artist_releases(self) -> Option<Reply> {
        run_release_radar_pass(true, &self).await;
        None
    }
}

// every recommendation row at once, each kind sent home the moment it lands, with the artist pages fetched once for all the rows that use them
async fn recommend(recommender: &Recommender, library: &Library, hide_explicit: bool, out: &mpsc::Sender<Reply>, wake: &Wake) {
    let send = |reply: Reply| {
        if out.send(reply).is_ok() {
            wake();
        }
    };
    let taste = Taste::new(&library.listening().await);
    let songs = async {
        send(Reply::Recommended(RowKind::BecauseYouLike, recommender.because_you_like(&taste, hide_explicit).await));
    };
    let genres = async {
        let (yours, fresh) = recommender.genres(&taste, hide_explicit).await;
        send(Reply::Recommended(RowKind::YourGenre, yours));
        send(Reply::Recommended(RowKind::NewGenre, fresh));
    };
    let artists = async {
        let pages = recommender.artist_pages(&taste).await;
        let (live, music) = recommend::artist_videos(&pages, hide_explicit);
        send(Reply::ArtistVideos { live, music });
        send(Reply::Recommended(RowKind::NewFromArtists, recommend::new_from_artists(&pages, hide_explicit).into_iter().collect()));
        send(Reply::Recommended(RowKind::MoreLike, recommender.more_like(&taste, &pages, hide_explicit).await));
    };
    tokio::join!(songs, genres, artists);
}
