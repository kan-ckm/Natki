// subtitles turned into lyrics

use super::*;

impl InnerTube {
    pub async fn transcript(&self, video_id: &str) -> Result<Option<String>, String> {
        let mut raw = vec![0x0au8, 0x0bu8];
        raw.extend_from_slice(video_id.as_bytes());
        let params = base64::engine::general_purpose::STANDARD.encode(&raw);
        let response = self
            .post(
                "get_transcript",
                &YouTubeClient::WEB,
                json!({ "params": params }),
                &[],
            )
            .await?;
        let groups = response
            .get("actions")
            .at(0)
            .get("updateEngagementPanelAction")
            .get("content")
            .get("transcriptRenderer")
            .get("body")
            .get("transcriptBodyRenderer")
            .get("cueGroups")
            .array();
        let mut lines = Vec::new();
        for group in groups {
            let cue = group
                .get("transcriptCueGroupRenderer")
                .get("cues")
                .at(0)
                .get("transcriptCueRenderer");
            if let (Some(ms), Some(text)) = (
                cue.get("startOffsetMs").int(),
                cue.get("cue").get("simpleText").string(),
            ) {
                let clean = text.trim_matches(|c: char| c == '♪' || c.is_whitespace());
                if !clean.is_empty() {
                    lines.push(format!(
                        "[{:02}:{:02}.{:03}]{}",
                        ms / 60_000,
                        (ms / 1000) % 60,
                        ms % 1000,
                        clean
                    ));
                }
            }
        }
        if lines.is_empty() {
            Ok(None)
        } else {
            Ok(Some(lines.join("\n")))
        }
    }

    pub async fn subtitle_lyrics(&self, video_id: &str) -> Result<Option<String>, String> {
        if let Ok(Some(uploaded)) = self.caption_lyrics(video_id, true).await {
            return Ok(Some(uploaded));
        }
        Ok(self.transcript(video_id).await.ok().flatten())
    }

    pub async fn caption_lyrics(
        &self,
        video_id: &str,
        uploaded_only: bool,
    ) -> Result<Option<String>, String> {
        if self.bot_cooldown_remaining().is_some() {
            return Ok(None);
        }
        let clients = [
            YouTubeClient::VISION_OS,
            YouTubeClient::IPAD_OS,
            YouTubeClient::WEB_REMIX,
        ];
        for client in &clients {
            let Ok(response) = self
                .post(
                    "player",
                    client,
                    json!({
                        "videoId": video_id,
                        "contentCheckOk": true,
                        "racyCheckOk": true,
                    }),
                    &[],
                )
                .await
            else {
                continue;
            };
            let tracks = response
                .get("captions")
                .get("playerCaptionsTracklistRenderer")
                .get("captionTracks")
                .array();
            let Some(auto_track) = tracks.iter().find(|t| t.get("kind").str() == Some("asr"))
            else {
                continue;
            };
            let language = auto_track
                .get("languageCode")
                .string()
                .and_then(|l| l.split('-').next().map(|s| s.to_string()));
            let uploaded = tracks.iter().find(|t| {
                t.get("kind").str() != Some("asr")
                    && t.get("languageCode")
                        .string()
                        .and_then(|l| l.split('-').next().map(|s| s.to_string()))
                        == language
            });
            let track = if uploaded_only {
                uploaded
            } else {
                uploaded.or(Some(auto_track))
            };
            let Some(track) = track else {
                return Ok(None);
            };
            let Some(base_url) = track.get("baseUrl").string() else {
                continue;
            };
            let url = if base_url.contains("fmt=") {
                static FMT_RE: std::sync::LazyLock<Regex> =
                    std::sync::LazyLock::new(|| Regex::new(r"fmt=[^&]+").unwrap());
                FMT_RE.replace(&base_url, "fmt=json3").to_string()
            } else {
                format!("{}&fmt=json3", base_url)
            };
            let Ok(resp) = self
                .http
                .get(&url)
                .header("User-Agent", client.user_agent)
                .timeout(Duration::from_secs(10))
                .send()
                .await
            else {
                continue;
            };
            let Ok(bytes) = resp.bytes().await else {
                continue;
            };
            let Ok(json) = Json::from_slice(&bytes) else {
                continue;
            };
            if let Some(lrc) = Self::timed_text_to_lrc(&json) {
                if !lrc.is_empty() {
                    return Ok(Some(lrc));
                }
            }
        }
        Ok(None)
    }

    pub(super) fn timed_text_to_lrc(json: &Json) -> Option<String> {
        let mut lines = Vec::new();
        let mut previous: Option<String> = None;
        static BRACKET_RE: std::sync::LazyLock<Regex> =
            std::sync::LazyLock::new(|| Regex::new(r"\[[^\]]*\]").unwrap());
        static WS_RE: std::sync::LazyLock<Regex> =
            std::sync::LazyLock::new(|| Regex::new(r"\s+").unwrap());

        for event in json.get("events").array() {
            let Some(start) = event.get("tStartMs").int() else {
                continue;
            };
            let joined: String = event
                .get("segs")
                .array()
                .into_iter()
                .filter_map(|s| s.get("utf8").string())
                .collect();
            let step1 = BRACKET_RE.replace_all(&joined, " ");
            let step2 = step1.replace('♪', " ");
            let text = WS_RE.replace_all(&step2, " ").trim().to_string();
            if text.is_empty() || previous.as_deref() == Some(text.as_str()) {
                continue;
            }
            previous = Some(text.clone());
            lines.push(format!(
                "[{:02}:{:02}.{:03}]{}",
                start / 60_000,
                (start / 1000) % 60,
                start % 1000,
                text
            ));
        }
        if lines.is_empty() {
            None
        } else {
            Some(lines.join("\n"))
        }
    }
}
