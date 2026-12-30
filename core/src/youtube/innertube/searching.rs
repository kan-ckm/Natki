// searching songs, videos and links, and picking the best match

use super::*;

impl InnerTube {
    pub async fn search_suggestions(&self, input: &str) -> Result<SearchSuggestions, String> {
        self.ensure_visitor_data().await;
        if let Some(parsed) = search::parse_youtube_url(input) {
            let items = self.resolve_url(&parsed).await.into_iter().collect();
            return Ok(SearchSuggestions {
                queries: Vec::new(),
                items,
            });
        }
        let response = self
            .post(
                "music/get_search_suggestions",
                &YouTubeClient::WEB_REMIX,
                json!({ "input": input }),
                &[],
            )
            .await?;
        let groups: Vec<&Json> = response
            .get("contents")
            .array()
            .iter()
            .map(|g| g.get("searchSuggestionsSectionRenderer").get("contents"))
            .collect();
        let mut seen_q: HashSet<String> = HashSet::new();
        let queries: Vec<String> = groups
            .iter()
            .flat_map(|g| g.children("searchSuggestionRenderer"))
            .filter_map(|r| r.get("suggestion").text())
            .filter(|q| !q.trim().is_empty() && seen_q.insert(q.to_lowercase()))
            .collect();
        let raw_items: Vec<YTItem> = groups
            .iter()
            .flat_map(|g| g.children("musicResponsiveListItemRenderer"))
            .filter_map(|r| renderers::list_item(&r, None))
            .collect();
        Ok(SearchSuggestions {
            queries,
            items: search::dedup_items(raw_items),
        })
    }

    // fetches one song or video by id from the youtube music queue panel
    pub(super) async fn video_item(&self, id: &str) -> Option<SongItem> {
        let response = self
            .post(
                "next",
                &YouTubeClient::WEB_REMIX,
                json!({ "videoId": id }),
                &[],
            )
            .await
            .ok()?;
        let contents = response
            .get("contents")
            .get("singleColumnMusicWatchNextResultsRenderer")
            .get("tabbedRenderer")
            .get("watchNextTabbedResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("musicQueueRenderer")
            .get("content")
            .get("playlistPanelRenderer")
            .get("contents");
        let mut first = None;
        for content in contents.array() {
            let renderer = if content.get("playlistPanelVideoRenderer").exists() {
                content.get("playlistPanelVideoRenderer")
            } else {
                content
                    .get("playlistPanelVideoWrapperRenderer")
                    .get("primaryRenderer")
                    .get("playlistPanelVideoRenderer")
            };
            if let Some(song) = renderers::queue_item(&renderer) {
                if song.id == id {
                    return Some(song);
                }
                if first.is_none() {
                    first = Some(song);
                }
            }
        }
        first
    }

    // turns a pasted youtube or youtube music url directly into the matching song, album, artist or playlist
    pub async fn resolve_url(&self, parsed: &ParsedYouTubeUrl) -> Option<YTItem> {
        match parsed {
            ParsedYouTubeUrl::Video(id) => self.video_item(id).await.map(YTItem::Song),
            ParsedYouTubeUrl::Artist(id) => {
                self.artist(id).await.ok().map(|p| YTItem::Artist(p.artist))
            }
            ParsedYouTubeUrl::Album(id) => {
                self.album(id).await.ok().map(|p| YTItem::Album(p.album))
            }
            ParsedYouTubeUrl::Playlist(id) => self
                .playlist(id)
                .await
                .ok()
                .map(|p| YTItem::Playlist(p.playlist)),
        }
    }

    pub async fn search_summary(&self, query: &str) -> Result<SearchSummary, String> {
        self.ensure_visitor_data().await;
        if let Some(parsed) = search::parse_youtube_url(query) {
            let top = self.resolve_url(&parsed).await;
            return Ok(SearchSummary {
                top,
                sections: Vec::new(),
                corrected_query: None,
                did_you_mean: None,
            });
        }

        // fetch the summary and official studio songs together so songs carry full albums, durations and play counts
        let (summary_res, songs_res) = tokio::join!(
            self.post(
                "search",
                &YouTubeClient::WEB_REMIX,
                json!({ "query": query }),
                &[]
            ),
            self.search_filtered_candidates(query, "EgWKAQIIAWoKEAkQBRAKEAMQBA=="),
        );
        let response = summary_res?;
        let contents = response
            .get("contents")
            .get("tabbedSearchResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents");

        let mut corrected_query: Option<String> = None;
        let mut did_you_mean: Option<String> = None;
        let mut candidates: Vec<Candidate> = Vec::new();
        let mut order = 0usize;

        for content in contents.array() {
            let card = content.get("musicCardShelfRenderer");
            if card.exists() {
                let mut card_artist: Option<ArtistRef> = None;
                if let Some((top_item, pop)) = Self::top_result_with_pop(&card) {
                    if let YTItem::Artist(ref a) = top_item {
                        card_artist = Some(ArtistRef {
                            name: a.title.clone(),
                            id: Some(a.id.clone()),
                        });
                    }
                    candidates.push(Candidate {
                        item: top_item,
                        order,
                        from_card: true,
                        popularity: pop,
                    });
                    order += 1;
                }
                for item in card
                    .get("contents")
                    .children("musicResponsiveListItemRenderer")
                {
                    if let Some(parsed) =
                        renderers::list_item_with_artist(&item, None, card_artist.as_ref())
                    {
                        let pop = renderers::list_item_popularity(&item);
                        candidates.push(Candidate {
                            item: parsed,
                            order,
                            from_card: false,
                            popularity: pop,
                        });
                        order += 1;
                    }
                }
            } else if content.get("itemSectionRenderer").exists() {
                for entry in content.get("itemSectionRenderer").get("contents").array() {
                    if entry.get("showingResultsForRenderer").exists() {
                        corrected_query = entry
                            .get("showingResultsForRenderer")
                            .get("correctedQuery")
                            .text();
                    } else if entry.get("didYouMeanRenderer").exists() {
                        did_you_mean = entry.get("didYouMeanRenderer").get("correctedQuery").text();
                    } else if entry.get("musicResponsiveListItemRenderer").exists() {
                        let r = entry.get("musicResponsiveListItemRenderer");
                        if let Some(parsed) = renderers::list_item(&r, None) {
                            let pop = renderers::list_item_popularity(&r);
                            candidates.push(Candidate {
                                item: parsed,
                                order,
                                from_card: false,
                                popularity: pop,
                            });
                            order += 1;
                        }
                    }
                }
            } else if content.get("musicShelfRenderer").exists() {
                for r in content
                    .get("musicShelfRenderer")
                    .get("contents")
                    .children("musicResponsiveListItemRenderer")
                {
                    if let Some(parsed) = renderers::list_item(&r, None) {
                        let pop = renderers::list_item_popularity(&r);
                        candidates.push(Candidate {
                            item: parsed,
                            order,
                            from_card: false,
                            popularity: pop,
                        });
                        order += 1;
                    }
                }
            } else if let Some(sec) = renderers::section(&content) {
                for item in sec.items {
                    candidates.push(Candidate {
                        item,
                        order,
                        from_card: false,
                        popularity: 0,
                    });
                    order += 1;
                }
            }
        }

        // merge top filtered official studio songs to enrich album, duration and play counts without losing summary order
        if let Ok((song_cands, _)) = songs_res {
            for (i, mut sc) in song_cands.into_iter().take(12).enumerate() {
                sc.order = order + i;
                candidates.push(sc);
            }
        }

        let effective_query = corrected_query.as_deref().unwrap_or(query);
        let deduped = search::dedup_candidates(candidates);
        let top = search::pick_top_result(&deduped, effective_query);
        let remaining: Vec<Candidate> = deduped
            .into_iter()
            .filter(|c| {
                top.as_ref().is_none_or(|t| {
                    c.item.id() != t.id() && !search::is_same_song_edition(&c.item, t)
                })
            })
            .collect();
        let sections = Self::grouped_by_kind_ranked(remaining, effective_query);

        Ok(SearchSummary {
            top,
            sections,
            corrected_query,
            did_you_mean,
        })
    }

    pub(super) fn grouped_by_kind_ranked(items: Vec<Candidate>, query: &str) -> Vec<FeedSection> {
        let mut songs: Vec<Candidate> = Vec::new();
        let mut artists: Vec<Candidate> = Vec::new();
        let mut albums: Vec<Candidate> = Vec::new();
        let mut videos: Vec<Candidate> = Vec::new();
        let mut playlists: Vec<Candidate> = Vec::new();

        for c in items {
            match &c.item {
                YTItem::Song(s) if !s.is_video() => songs.push(c),
                YTItem::Song(_) => videos.push(c),
                YTItem::Artist(_) => artists.push(c),
                YTItem::Album(_) => albums.push(c),
                YTItem::Playlist(_) => playlists.push(c),
            }
        }

        // rank studio songs by relevance and play count so official tracks sit ahead of covers and remixes
        search::rank_songs(&mut songs, query);
        // keep artists with real audiences ahead of tiny homonym channels
        artists.sort_by(|a, b| {
            let a_real = a.popularity >= 1_000 || a.order <= 4;
            let b_real = b.popularity >= 1_000 || b.order <= 4;
            b_real
                .cmp(&a_real)
                .then_with(|| b.popularity.cmp(&a.popularity))
                .then_with(|| a.order.cmp(&b.order))
        });

        let mut sections = Vec::new();
        let mut push_sec = |title: &str, list: Vec<Candidate>| {
            if !list.is_empty() {
                sections.push(FeedSection {
                    title: title.to_string(),
                    label: None,
                    thumbnail: None,
                    more_browse_id: None,
                    more_params: None,
                    items: list.into_iter().map(|c| c.item).collect(),
                });
            }
        };
        push_sec("Songs", songs);
        push_sec("Artists", artists);
        push_sec("Albums", albums);
        push_sec("Videos", videos);
        push_sec("Playlists", playlists);
        sections
    }

    pub(super) async fn search_filtered_candidates(
        &self,
        query: &str,
        params: &str,
    ) -> Result<(Vec<Candidate>, Option<String>), String> {
        let response = self
            .post(
                "search",
                &YouTubeClient::WEB_REMIX,
                json!({ "query": query, "params": params }),
                &[],
            )
            .await?;
        let shelf = response
            .get("contents")
            .get("tabbedSearchResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents")
            .first_child("musicShelfRenderer");
        let mut out = Vec::new();
        for (order, r) in shelf
            .get("contents")
            .children("musicResponsiveListItemRenderer")
            .into_iter()
            .enumerate()
        {
            if let Some(item) = renderers::list_item(&r, None) {
                let popularity = renderers::list_item_popularity(&r);
                out.push(Candidate {
                    item,
                    order,
                    from_card: false,
                    popularity,
                });
            }
        }
        Ok((out, shelf.continuation()))
    }

    pub async fn search(&self, query: &str, filter: &str) -> Result<SearchResult, String> {
        self.ensure_visitor_data().await;
        if let Some(parsed) = search::parse_youtube_url(query) {
            let items = self.resolve_url(&parsed).await.into_iter().collect();
            return Ok(SearchResult {
                items,
                continuation: None,
            });
        }
        if filter == "playlists" {
            // combine youtube music featured playlists and community playlists under one playlists filter
            let (feat, comm) = tokio::join!(
                self.search_filtered_candidates(query, "EgeKAQQoADgBagwQDhAKEAMQBRAJEAQ="),
                self.search_filtered_candidates(query, "EgeKAQQoAEABagoQAxAEEAoQCRAF"),
            );
            let mut combined = Vec::new();
            let mut continuation = None;
            if let Ok((items, _)) = feat {
                combined.extend(items.into_iter().take(6).map(|c| c.item));
            }
            if let Ok((items, cont)) = comm {
                combined.extend(items.into_iter().map(|c| c.item));
                continuation = cont;
            }
            return Ok(SearchResult {
                items: search::dedup_items(combined),
                continuation,
            });
        }
        let params = match filter {
            "songs" => Some("EgWKAQIIAWoKEAkQBRAKEAMQBA=="),
            "videos" => Some("EgWKAQIQAWoKEAkQChAFEAMQBA=="),
            "albums" => Some("EgWKAQIYAWoKEAkQChAFEAMQBA=="),
            "artists" => Some("EgWKAQIgAWoKEAkQChAFEAMQBA=="),
            _ => None,
        };
        let Some(p) = params else {
            let sum = self.search_summary(query).await?;
            let mut items: Vec<YTItem> = sum.top.into_iter().collect();
            items.extend(sum.sections.into_iter().flat_map(|s| s.items));
            return Ok(SearchResult {
                items: search::dedup_items(items),
                continuation: None,
            });
        };
        let (mut cands, continuation) = self.search_filtered_candidates(query, p).await?;
        cands = search::dedup_candidates(cands);
        if filter == "songs" {
            search::rank_songs(&mut cands, query);
        }
        Ok(SearchResult {
            items: cands.into_iter().map(|c| c.item).collect(),
            continuation,
        })
    }

    pub async fn search_continuation(&self, token: &str) -> Result<SearchResult, String> {
        let response = self
            .post(
                "search",
                &YouTubeClient::WEB_REMIX,
                json!({}),
                &[("continuation", token), ("ctoken", token)],
            )
            .await?;
        let shelf = response
            .get("continuationContents")
            .get("musicShelfContinuation");
        let items: Vec<YTItem> = shelf
            .get("contents")
            .children("musicResponsiveListItemRenderer")
            .into_iter()
            .filter_map(|r| renderers::list_item(&r, None))
            .collect();
        let continuation = if items.is_empty() {
            None
        } else {
            shelf.continuation()
        };
        Ok(SearchResult {
            items,
            continuation,
        })
    }

    pub(super) fn top_result_with_pop(card: &Json) -> Option<(YTItem, u64)> {
        let title_runs = card.get("title").runs();
        let endpoint = title_runs
            .first()
            .map(|r| r.endpoint)
            .filter(|e| e.exists())
            .unwrap_or_else(|| card.get("onTap"));
        let title = card.get("title").text().unwrap_or_default();
        let subtitle = card.get("subtitle").runs();
        let thumbnail = card.get("thumbnail").thumbnail_url();
        let explicit = card.get("subtitleBadges").has_explicit_badge();
        let pop = subtitle
            .iter()
            .filter_map(|r| search::parse_popularity(&r.text))
            .max()
            .unwrap_or(0);

        if let Some(video_id) = endpoint.get("watchEndpoint").get("videoId").string() {
            let mut artists: Vec<ArtistRef> = subtitle
                .iter()
                .filter(|r| {
                    r.browse_id()
                        .as_deref()
                        .map(|id| id.starts_with("UC"))
                        .unwrap_or(false)
                })
                .map(|r| ArtistRef {
                    name: r.text.clone(),
                    id: r.browse_id(),
                })
                .collect();
            if artists.is_empty() {
                for part in renderers::split_by_separator(&subtitle) {
                    let clean: Vec<ArtistRef> = renderers::names_only(&part)
                        .into_iter()
                        .filter(|r| !search::is_meta_token(&r.text))
                        .map(|r| ArtistRef {
                            name: r.text.clone(),
                            id: r.browse_id(),
                        })
                        .collect();
                    if !clean.is_empty() {
                        artists = clean;
                        break;
                    }
                }
            }
            let album = subtitle
                .iter()
                .find(|r| {
                    r.browse_id()
                        .as_deref()
                        .map(|id| id.starts_with("MPREb_"))
                        .unwrap_or(false)
                })
                .and_then(|r| {
                    r.browse_id().map(|id| AlbumRef {
                        name: r.text.clone(),
                        id,
                    })
                });
            let item = YTItem::Song(SongItem {
                id: video_id,
                title,
                artists,
                album,
                duration: subtitle
                    .iter()
                    .rev()
                    .find_map(|r| renderers::parsed_duration(r.text.trim())),
                thumbnail: thumbnail.unwrap_or_default(),
                explicit,
                music_video_type: endpoint
                    .get("watchEndpoint")
                    .get("watchEndpointMusicSupportedConfigs")
                    .get("watchEndpointMusicConfig")
                    .get("musicVideoType")
                    .string(),
                source: None,
            });
            return Some((item, pop));
        }

        let browse_id = endpoint.get("browseEndpoint").get("browseId").string()?;
        let pt = endpoint.page_type().unwrap_or_default();
        if renderers::is_artist_page(&pt) {
            return Some((
                YTItem::Artist(ArtistItem {
                    id: browse_id,
                    title,
                    thumbnail,
                    subtitle: card.get("subtitle").text(),
                }),
                pop,
            ));
        }
        if renderers::is_album_page(&pt) {
            let playlist_id = card.get("buttons").array().into_iter().find_map(|b| {
                let cmd = b.get("buttonRenderer").get("command");
                cmd.get("watchPlaylistEndpoint")
                    .get("playlistId")
                    .string()
                    .or_else(|| cmd.get("watchEndpoint").get("playlistId").string())
            });
            let mut artists: Vec<ArtistRef> = subtitle
                .iter()
                .filter(|r| r.browse_id().is_some())
                .map(|r| ArtistRef {
                    name: r.text.clone(),
                    id: r.browse_id(),
                })
                .collect();
            if artists.is_empty() {
                for part in renderers::split_by_separator(&subtitle) {
                    let clean: Vec<ArtistRef> = renderers::names_only(&part)
                        .into_iter()
                        .filter(|r| !search::is_meta_token(&r.text))
                        .map(|r| ArtistRef {
                            name: r.text.clone(),
                            id: r.browse_id(),
                        })
                        .collect();
                    if !clean.is_empty() {
                        artists = clean;
                        break;
                    }
                }
            }
            let year = subtitle.iter().rev().find_map(|r| {
                r.text
                    .trim()
                    .parse::<i64>()
                    .ok()
                    .filter(|&y| (1900..=2100).contains(&y))
            });
            return Some((
                YTItem::Album(AlbumItem {
                    browse_id,
                    playlist_id,
                    title,
                    artists,
                    year,
                    thumbnail: thumbnail.unwrap_or_default(),
                    explicit,
                }),
                pop,
            ));
        }
        if pt == "MUSIC_PAGE_TYPE_PLAYLIST" {
            return Some((
                YTItem::Playlist(PlaylistItem {
                    id: browse_id
                        .strip_prefix("VL")
                        .unwrap_or(&browse_id)
                        .to_string(),
                    title,
                    author: subtitle.last().map(|r| r.text.clone()),
                    song_count_text: None,
                    thumbnail,
                }),
                pop,
            ));
        }
        None
    }
}
