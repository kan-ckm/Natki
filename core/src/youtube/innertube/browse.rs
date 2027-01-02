// home, albums, artists, playlists, moods and what comes next

use super::*;

impl InnerTube {
    pub async fn home(&self, params: Option<&str>) -> Result<HomePage, String> {
        self.ensure_visitor_data().await;
        let mut body = json!({ "browseId": "FEmusic_home" });
        if let Some(p) = params {
            body["params"] = json!(p);
        }
        let response = self
            .post("browse", &YouTubeClient::WEB_REMIX, body, &[])
            .await?;
        let section_list = response
            .get("contents")
            .get("singleColumnBrowseResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer");

        let chips = section_list
            .get("header")
            .get("chipCloudRenderer")
            .get("chips")
            .array()
            .into_iter()
            .filter_map(|chip| {
                let renderer = chip.get("chipCloudChipRenderer");
                let title = renderer.get("text").text()?;
                Some(HomeChip {
                    title,
                    params: renderer
                        .get("navigationEndpoint")
                        .get("browseEndpoint")
                        .get("params")
                        .string(),
                })
            })
            .collect();

        let sections = section_list
            .get("contents")
            .array()
            .iter()
            .filter_map(renderers::section)
            .collect();

        Ok(HomePage {
            chips,
            sections,
            continuation: section_list.continuation(),
        })
    }

    pub async fn home_continuation(&self, token: &str) -> Result<HomePage, String> {
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({}),
                &[("continuation", token), ("ctoken", token)],
            )
            .await?;
        let list = response
            .get("continuationContents")
            .get("sectionListContinuation");
        let sections = list
            .get("contents")
            .array()
            .iter()
            .filter_map(renderers::section)
            .collect();
        Ok(HomePage {
            chips: Vec::new(),
            sections,
            continuation: list.continuation(),
        })
    }

    pub async fn album(&self, browse_id: &str) -> Result<AlbumPage, String> {
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({ "browseId": browse_id }),
                &[],
            )
            .await?;
        let columns = response
            .get("contents")
            .get("twoColumnBrowseResultsRenderer");
        let header = columns
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents")
            .first_child("musicResponsiveHeaderRenderer");
        let title = header
            .get("title")
            .text()
            .ok_or_else(|| "YouTube's answer was missing the album title.".to_string())?;

        let canonical = response
            .get("microformat")
            .get("microformatDataRenderer")
            .get("urlCanonical")
            .string();
        let playlist_id = canonical.and_then(|c| c.split("list=").nth(1).map(|s| s.to_string()));

        let album = AlbumItem {
            browse_id: browse_id.to_string(),
            playlist_id,
            title,
            artists: renderers::as_artists(&renderers::names_only(
                &header.get("straplineTextOne").runs(),
            )),
            year: header
                .get("subtitle")
                .runs()
                .last()
                .and_then(|r| r.text.parse::<i64>().ok()),
            thumbnail: header.get("thumbnail").thumbnail_url().unwrap_or_default(),
            explicit: false,
        };

        let secondary = columns
            .get("secondaryContents")
            .get("sectionListRenderer")
            .get("contents");
        let tracks = secondary
            .first_child("musicShelfRenderer")
            .get("contents")
            .children("musicResponsiveListItemRenderer");
        let songs = tracks
            .into_iter()
            .filter_map(|r| renderers::list_item(&r, Some(&album)).and_then(|i| i.song().cloned()))
            .collect();
        let other_versions = secondary
            .array()
            .iter()
            .find_map(renderers::section)
            .map(|s| s.items)
            .unwrap_or_default();

        Ok(AlbumPage {
            album,
            songs,
            other_versions,
            description: header
                .get("description")
                .get("musicDescriptionShelfRenderer")
                .get("description")
                .text(),
        })
    }

    pub async fn artist(&self, browse_id: &str) -> Result<ArtistPage, String> {
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({ "browseId": browse_id }),
                &[],
            )
            .await?;
        let header = if response
            .get("header")
            .get("musicImmersiveHeaderRenderer")
            .exists()
        {
            response.get("header").get("musicImmersiveHeaderRenderer")
        } else {
            response.get("header").get("musicVisualHeaderRenderer")
        };
        let name = header
            .get("title")
            .text()
            .ok_or_else(|| "YouTube's answer was missing the artist name.".to_string())?;
        let contents = response
            .get("contents")
            .get("singleColumnBrowseResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents");
        let subscribe = header
            .get("subscriptionButton")
            .get("subscribeButtonRenderer");

        Ok(ArtistPage {
            artist: ArtistItem {
                id: browse_id.to_string(),
                title: name,
                thumbnail: header
                    .get("thumbnail")
                    .thumbnail_url()
                    .or_else(|| header.get("foregroundThumbnail").thumbnail_url()),
                subtitle: None,
            },
            banner: header.get("thumbnail").thumbnail_url(),
            subscribers: subscribe
                .get("longSubscriberCountText")
                .text()
                .or_else(|| subscribe.get("shortSubscriberCountText").text()),
            monthly_listeners: header.get("monthlyListenerCount").text(),
            description: header.get("description").text().or_else(|| {
                contents
                    .first_child("musicDescriptionShelfRenderer")
                    .get("description")
                    .text()
            }),
            shuffle_endpoint: Self::watch_endpoint(
                &header
                    .get("playButton")
                    .get("buttonRenderer")
                    .get("navigationEndpoint"),
            ),
            radio_endpoint: Self::watch_endpoint(
                &header
                    .get("startRadioButton")
                    .get("buttonRenderer")
                    .get("navigationEndpoint"),
            ),
            sections: contents
                .array()
                .iter()
                .filter_map(renderers::section)
                .collect(),
        })
    }

    pub async fn playlist(&self, playlist_id: &str) -> Result<PlaylistPage, String> {
        let browse_id = if playlist_id.starts_with("VL") {
            playlist_id.to_string()
        } else {
            format!("VL{}", playlist_id)
        };
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({ "browseId": browse_id }),
                &[],
            )
            .await?;
        let columns = response
            .get("contents")
            .get("twoColumnBrowseResultsRenderer");
        let base = columns
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents")
            .at(0);
        let header = if base.get("musicResponsiveHeaderRenderer").exists() {
            base.get("musicResponsiveHeaderRenderer")
        } else {
            base.get("musicEditablePlaylistDetailHeaderRenderer")
                .get("header")
                .get("musicResponsiveHeaderRenderer")
        };
        let title = header
            .get("title")
            .text()
            .ok_or_else(|| "YouTube's answer was missing the playlist title.".to_string())?;
        let shelf = columns
            .get("secondaryContents")
            .get("sectionListRenderer")
            .get("contents")
            .at(0)
            .get("musicPlaylistShelfRenderer");

        let songs = shelf
            .get("contents")
            .children("musicResponsiveListItemRenderer")
            .into_iter()
            .filter_map(|r| renderers::list_item(&r, None).and_then(|i| i.song().cloned()))
            .collect();

        Ok(PlaylistPage {
            playlist: PlaylistItem {
                id: playlist_id.to_string(),
                title,
                author: header.get("straplineTextOne").text(),
                song_count_text: header
                    .get("secondSubtitle")
                    .runs()
                    .first()
                    .map(|r| r.text.clone()),
                thumbnail: header.get("thumbnail").thumbnail_url(),
            },
            songs,
            continuation: shelf
                .get("contents")
                .continuation()
                .or_else(|| shelf.continuation()),
        })
    }

    pub async fn playlist_continuation(
        &self,
        token: &str,
    ) -> Result<(Vec<SongItem>, Option<String>), String> {
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({}),
                &[("continuation", token), ("ctoken", token)],
            )
            .await?;
        let appended = response
            .get("onResponseReceivedActions")
            .at(0)
            .get("appendContinuationItemsAction")
            .get("continuationItems");
        if appended.exists() {
            let songs = appended
                .children("musicResponsiveListItemRenderer")
                .into_iter()
                .filter_map(|r| renderers::list_item(&r, None).and_then(|i| i.song().cloned()))
                .collect();
            return Ok((songs, appended.continuation()));
        }
        let shelf = response
            .get("continuationContents")
            .get("musicPlaylistShelfContinuation");
        let songs = shelf
            .get("contents")
            .children("musicResponsiveListItemRenderer")
            .into_iter()
            .filter_map(|r| renderers::list_item(&r, None).and_then(|i| i.song().cloned()))
            .collect();
        Ok((songs, shelf.continuation()))
    }

    pub async fn browse_section(
        &self,
        browse_id: &str,
        params: Option<&str>,
    ) -> Result<Vec<YTItem>, String> {
        let mut body = json!({ "browseId": browse_id });
        if let Some(p) = params {
            body["params"] = json!(p);
        }
        let response = self
            .post("browse", &YouTubeClient::WEB_REMIX, body, &[])
            .await?;
        let contents = response
            .get("contents")
            .get("singleColumnBrowseResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents");
        let mut items = Vec::new();
        for content in contents.array() {
            if let Some(sec) = renderers::section(&content) {
                items.extend(sec.items);
            }
            let grid = content.get("gridRenderer").get("items");
            for item in grid.array() {
                if item.get("musicTwoRowItemRenderer").exists() {
                    if let Some(parsed) =
                        renderers::two_row_item(&item.get("musicTwoRowItemRenderer"))
                    {
                        items.push(parsed);
                    }
                }
            }
        }
        Ok(items)
    }

    // the moods and genres page search opens on, each grid's title and its tiles
    pub async fn moods_and_genres(&self) -> Result<Vec<MoodSection>, String> {
        self.ensure_visitor_data().await;
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({ "browseId": "FEmusic_moods_and_genres" }),
                &[],
            )
            .await?;
        let contents = response
            .get("contents")
            .get("singleColumnBrowseResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents");
        let sections = contents
            .array()
            .into_iter()
            .filter_map(|content| {
                let grid = content.get("gridRenderer");
                let title = grid
                    .get("header")
                    .get("gridHeaderRenderer")
                    .get("title")
                    .text()?;
                let items: Vec<MoodItem> = grid
                    .get("items")
                    .children("musicNavigationButtonRenderer")
                    .into_iter()
                    .filter_map(|button| {
                        let endpoint = button.get("clickCommand").get("browseEndpoint");
                        Some(MoodItem {
                            title: button.get("buttonText").text()?,
                            stripe_color: button.get("solid").get("leftStripeColor").int(),
                            browse_id: endpoint.get("browseId").string()?,
                            params: endpoint.get("params").string(),
                        })
                    })
                    .collect();
                (!items.is_empty()).then_some(MoodSection { title, items })
            })
            .collect();
        Ok(sections)
    }

    pub fn next<'a>(
        &'a self,
        endpoint: WatchEndpoint,
        continuation: Option<String>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<NextResult, String>> + Send + 'a>>
    {
        Box::pin(async move {
            let mut body = json!({
                "enablePersistentPlaylistPanel": true,
                "isAudioOnly": true,
            });
            if let Some(ref v) = endpoint.video_id {
                body["videoId"] = json!(v);
            }
            if let Some(ref p) = endpoint.playlist_id {
                body["playlistId"] = json!(p);
            }
            if let Some(ref p) = endpoint.params {
                body["params"] = json!(p);
            }
            if let Some(idx) = endpoint.index {
                body["index"] = json!(idx);
            }
            if let Some(ref c) = continuation {
                body["continuation"] = json!(c);
            }

            let response = self
                .post("next", &YouTubeClient::WEB_REMIX, body, &[])
                .await?;
            let tabs = response
                .get("contents")
                .get("singleColumnMusicWatchNextResultsRenderer")
                .get("tabbedRenderer")
                .get("watchNextTabbedResultsRenderer")
                .get("tabs");
            let panel = if response
                .get("continuationContents")
                .get("playlistPanelContinuation")
                .exists()
            {
                response
                    .get("continuationContents")
                    .get("playlistPanelContinuation")
            } else {
                tabs.at(0)
                    .get("tabRenderer")
                    .get("content")
                    .get("musicQueueRenderer")
                    .get("content")
                    .get("playlistPanelRenderer")
            };

            let mut items = Vec::new();
            let mut current_index = None;
            for content in panel.get("contents").array() {
                let renderer = if content.get("playlistPanelVideoRenderer").exists() {
                    content.get("playlistPanelVideoRenderer")
                } else {
                    content
                        .get("playlistPanelVideoWrapperRenderer")
                        .get("primaryRenderer")
                        .get("playlistPanelVideoRenderer")
                };
                if let Some(song) = renderers::queue_item(&renderer) {
                    if renderer.get("selected").bool() == Some(true) {
                        current_index = Some(items.len());
                    }
                    items.push(song);
                }
            }

            let lyrics_browse_id = tab_page(&tabs, "MUSIC_PAGE_TYPE_TRACK_LYRICS");
            let related_browse_id = tab_page(&tabs, "MUSIC_PAGE_TYPE_TRACK_RELATED");

            let automix = panel
                .get("contents")
                .last()
                .get("automixPreviewVideoRenderer")
                .get("content")
                .get("automixPlaylistVideoRenderer")
                .get("navigationEndpoint")
                .get("watchPlaylistEndpoint");

            if continuation.is_none() {
                if let Some(playlist_id) = automix.get("playlistId").string() {
                    if let Ok(mix) = self
                        .next(
                            WatchEndpoint {
                                video_id: None,
                                playlist_id: Some(playlist_id),
                                params: automix.get("params").string(),
                                index: None,
                            },
                            None,
                        )
                        .await
                    {
                        let known: HashSet<String> = items.iter().map(|i| i.id.clone()).collect();
                        items.extend(mix.items.into_iter().filter(|i| !known.contains(&i.id)));
                        return Ok(NextResult {
                            items,
                            current_index,
                            continuation: mix.continuation,
                            lyrics_browse_id,
                            related_browse_id,
                        });
                    }
                }
            }

            Ok(NextResult {
                items,
                current_index,
                continuation: panel.continuation(),
                lyrics_browse_id,
                related_browse_id,
            })
        })
    }

    // the shelves on a song's related tab, songs, albums, artists and playlists like it
    pub async fn related(&self, browse_id: &str) -> Result<Vec<FeedSection>, String> {
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({ "browseId": browse_id }),
                &[],
            )
            .await?;
        Ok(response
            .get("contents")
            .get("sectionListRenderer")
            .get("contents")
            .array()
            .iter()
            .filter_map(renderers::section)
            .collect())
    }

    pub async fn lyrics(&self, browse_id: &str) -> Result<Option<String>, String> {
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({ "browseId": browse_id }),
                &[],
            )
            .await?;
        Ok(response
            .get("contents")
            .get("sectionListRenderer")
            .get("contents")
            .at(0)
            .get("musicDescriptionShelfRenderer")
            .get("description")
            .text())
    }
}

// the page behind one of the tabs under a song, found by its kind as youtube puts new tabs in between
fn tab_page(tabs: &Json, kind: &str) -> Option<String> {
    tabs.array().iter().find_map(|tab| {
        let page = tab.get("tabRenderer").get("endpoint").get("browseEndpoint");
        let found = page.get("browseEndpointContextSupportedConfigs").get("browseEndpointContextMusicConfig").get("pageType").str();
        (found == Some(kind)).then(|| page.get("browseId").string()).flatten()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_tab_in_between_does_not_hide_the_related_page() {
        let tab = |title: &str, page: Option<(&str, &str)>| match page {
            None => json!({ "tabRenderer": { "title": title } }),
            Some((kind, id)) => json!({ "tabRenderer": { "title": title, "endpoint": { "browseEndpoint": {
                "browseId": id,
                "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": kind } },
            } } } }),
        };
        let tabs = json!([
            tab("Up next", None),
            tab("Lyrics", Some(("MUSIC_PAGE_TYPE_TRACK_LYRICS", "MPLYt_a"))),
            tab("Comments", None),
            tab("Related", Some(("MUSIC_PAGE_TYPE_TRACK_RELATED", "MPTRt_a"))),
        ]);
        let tabs = Json::from_str(&tabs.to_string()).unwrap();
        assert_eq!(tab_page(&tabs, "MUSIC_PAGE_TYPE_TRACK_RELATED").as_deref(), Some("MPTRt_a"));
        assert_eq!(tab_page(&tabs, "MUSIC_PAGE_TYPE_TRACK_LYRICS").as_deref(), Some("MPLYt_a"));
        assert_eq!(tab_page(&tabs, "MUSIC_PAGE_TYPE_ARTIST"), None);
    }
}
