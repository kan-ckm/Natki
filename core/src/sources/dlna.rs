// DLNA / UPnP MediaServer client (MiniDLNA, ReadyMedia, NAS, router media servers)
// Zero-auth LAN discovery via SSDP M-SEARCH + SOAP ContentDirectory:1 Browse + DIDL-Lite XML parsing

use super::{
    cover_uri, encode_remote_collection_id, source_tag, DiscoveredServer, RemoteAccount,
    RemoteBrowseResult, RemoteCollection, RemoteStreamInfo, RemoteTestResult, ServerKind,
};
use crate::youtube::models::{AlbumItem, AlbumRef, ArtistRef, SongItem};
use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

const SSDP_MULTICAST: &str = "239.255.255.250:1900";
const CONTENT_DIR_URN: &str = "urn:schemas-upnp-org:service:ContentDirectory:1";
const DISCOVER_WINDOW: Duration = Duration::from_secs(2);

#[derive(Clone, Debug)]
struct CachedTrack {
    url: String,
    mime: String,
    size: Option<u64>,
    duration_secs: Option<f64>,
    cover_url: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct DlnaCache {
    control_url: Option<String>,
    tracks: HashMap<String, CachedTrack>,
    covers: HashMap<String, String>,
    container_titles: HashMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DidlItem {
    id: String,
    title: String,
    artist: String,
    album: String,
    is_container: bool,
    res_url: Option<String>,
    mime: String,
    size: Option<u64>,
    duration_secs: Option<i64>,
    art_url: Option<String>,
}

pub fn extract_ssdp_location(packet: &str) -> Option<String> {
    for line in packet.lines() {
        let trimmed = line.trim();
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.trim().eq_ignore_ascii_case("location") {
                let loc = v.trim();
                if loc.starts_with("http://") || loc.starts_with("https://") {
                    return Some(loc.to_string());
                }
            }
        }
    }
    None
}

pub fn parse_device_xml(xml: &str, base_url: &str) -> Option<(String, String, String)> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let friendly_name = doc
        .descendants()
        .find(|n| n.tag_name().name() == "friendlyName")
        .and_then(|n| n.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("DLNA Server")
        .to_string();
    let manufacturer = doc
        .descendants()
        .find(|n| n.tag_name().name() == "manufacturer")
        .and_then(|n| n.text())
        .map(str::trim)
        .unwrap_or("");
    let model = doc
        .descendants()
        .find(|n| n.tag_name().name() == "modelName")
        .and_then(|n| n.text())
        .map(str::trim)
        .unwrap_or("");
    let detail = match (manufacturer.is_empty(), model.is_empty()) {
        (false, false) => format!("{manufacturer} · {model}"),
        (false, true) => manufacturer.to_string(),
        (true, false) => model.to_string(),
        _ => "UPnP MediaServer".to_string(),
    };
    let control_rel = doc
        .descendants()
        .filter(|n| n.tag_name().name() == "service")
        .find(|svc| {
            svc.descendants()
                .find(|n| n.tag_name().name() == "serviceType")
                .and_then(|n| n.text())
                .is_some_and(|t| t.contains("ContentDirectory:1"))
        })
        .and_then(|svc| {
            svc.descendants()
                .find(|n| n.tag_name().name() == "controlURL")
                .and_then(|n| n.text())
                .map(str::trim)
        })?;
    let base = url::Url::parse(base_url).ok()?;
    let control_url = base.join(control_rel).ok()?.into();
    Some((friendly_name, detail, control_url))
}

pub async fn discover_lan(client: &reqwest::Client) -> Vec<DiscoveredServer> {
    let Ok(socket) = tokio::net::UdpSocket::bind("0.0.0.0:0").await else {
        return Vec::new();
    };
    let _ = socket.set_broadcast(true);
    let target: SocketAddr = match SSDP_MULTICAST.parse() {
        Ok(addr) => addr,
        Err(_) => return Vec::new(),
    };
    let msg = format!(
        "M-SEARCH * HTTP/1.1\r\nHOST: {SSDP_MULTICAST}\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: urn:schemas-upnp-org:device:MediaServer:1\r\n\r\n"
    );
    if socket.send_to(msg.as_bytes(), target).await.is_err() {
        return Vec::new();
    }

    let mut locations = HashSet::new();
    let mut buf = [0u8; 4096];
    let deadline = tokio::time::Instant::now() + DISCOVER_WINDOW;
    loop {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            break;
        }
        let remain = deadline - now;
        match tokio::time::timeout(remain, socket.recv_from(&mut buf)).await {
            Ok(Ok((n, _))) => {
                if let Ok(text) = std::str::from_utf8(&buf[..n]) {
                    if let Some(loc) = extract_ssdp_location(text) {
                        locations.insert(loc);
                    }
                }
            }
            _ => break,
        }
    }

    let mut found = Vec::new();
    for loc in locations {
        let Ok(resp) = client
            .get(&loc)
            .timeout(Duration::from_secs(3))
            .send()
            .await
        else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(xml) = resp.text().await else {
            continue;
        };
        if let Some((name, detail, _control_url)) = parse_device_xml(&xml, &loc) {
            found.push(DiscoveredServer {
                kind: ServerKind::Dlna,
                name,
                base_url: loc,
                detail,
            });
        }
    }
    found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    found
}

async fn ensure_control_url(
    client: &reqwest::Client,
    account: &RemoteAccount,
    cache: &mut DlnaCache,
) -> Result<(String, String), String> {
    if let Some(ctrl) = &cache.control_url {
        return Ok((account.name.clone(), ctrl.clone()));
    }
    let resp = client
        .get(&account.base_url)
        .send()
        .await
        .map_err(|e| format!("Couldn't reach server: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Server returned HTTP {}.", resp.status().as_u16()));
    }
    let xml = resp.text().await.map_err(|e| format!("Invalid DLNA XML: {e}"))?;
    let (name, _detail, ctrl) = parse_device_xml(&xml, &account.base_url)
        .ok_or_else(|| "DLNA device does not expose ContentDirectory:1.".to_string())?;
    cache.control_url = Some(ctrl.clone());
    Ok((name, ctrl))
}

pub async fn test_connection(
    client: &reqwest::Client,
    account: &RemoteAccount,
) -> Result<RemoteTestResult, String> {
    let started = Instant::now();
    let resp = client
        .get(&account.base_url)
        .send()
        .await
        .map_err(|e| format!("Couldn't reach server: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Server returned HTTP {}.", resp.status().as_u16()));
    }
    let xml = resp.text().await.map_err(|e| format!("Invalid DLNA XML: {e}"))?;
    let (name, detail, _ctrl) = parse_device_xml(&xml, &account.base_url)
        .ok_or_else(|| "DLNA device does not expose ContentDirectory:1.".to_string())?;
    Ok(RemoteTestResult {
        server_name: name,
        server_version: detail,
        extensions: Vec::new(),
        auth_mode: "LAN discovery".into(),
        latency_ms: started.elapsed().as_millis() as u64,
        access_token: None,
        user_id: None,
    })
}

async fn soap_browse(
    client: &reqwest::Client,
    control_url: &str,
    object_id: &str,
    browse_flag: &str,
    requested_count: usize,
) -> Result<Vec<DidlItem>, String> {
    let escaped_id = xml_escape(object_id);
    let envelope = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/"><s:Body><u:Browse xmlns:u="{CONTENT_DIR_URN}"><ObjectID>{escaped_id}</ObjectID><BrowseFlag>{browse_flag}</BrowseFlag><Filter>*</Filter><StartingIndex>0</StartingIndex><RequestedCount>{requested_count}</RequestedCount><SortCriteria></SortCriteria></u:Browse></s:Body></s:Envelope>"#
    );
    let resp = client
        .post(control_url)
        .header("Content-Type", "text/xml; charset=\"utf-8\"")
        .header("SOAPACTION", format!("\"{CONTENT_DIR_URN}#Browse\""))
        .body(envelope)
        .send()
        .await
        .map_err(|e| format!("Couldn't reach server: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Server returned HTTP {}.", resp.status().as_u16()));
    }
    let soap_xml = resp.text().await.map_err(|e| format!("Invalid SOAP response: {e}"))?;
    let doc = roxmltree::Document::parse(&soap_xml).map_err(|e| format!("Invalid SOAP XML: {e}"))?;
    let result_xml = doc
        .descendants()
        .find(|n| n.tag_name().name() == "Result")
        .and_then(|n| n.text())
        .unwrap_or("");
    if result_xml.trim().is_empty() {
        return Ok(Vec::new());
    }
    parse_didl_lite(result_xml)
}

fn parse_didl_lite(xml: &str) -> Result<Vec<DidlItem>, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("Invalid DIDL-Lite XML: {e}"))?;
    let mut out = Vec::new();
    for node in doc.root_element().children().filter(|n| n.is_element()) {
        let tag = node.tag_name().name();
        let is_container = tag == "container";
        if !is_container && tag != "item" {
            continue;
        }
        let Some(id) = node.attribute("id").filter(|s| !s.is_empty()).map(str::to_string) else {
            continue;
        };
        let title = node
            .descendants()
            .find(|n| n.tag_name().name() == "title")
            .and_then(|n| n.text())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Untitled")
            .to_string();
        let artist = node
            .descendants()
            .find(|n| matches!(n.tag_name().name(), "artist" | "creator"))
            .and_then(|n| n.text())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        let album = node
            .descendants()
            .find(|n| n.tag_name().name() == "album")
            .and_then(|n| n.text())
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        let art_url = node
            .descendants()
            .find(|n| n.tag_name().name() == "albumArtURI")
            .and_then(|n| n.text())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let res_node = node.descendants().find(|n| n.tag_name().name() == "res");
        let res_url = res_node
            .and_then(|n| n.text())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let mime = res_node
            .and_then(|n| n.attribute("protocolInfo"))
            .and_then(|info| info.split(':').nth(2))
            .filter(|m| !m.is_empty() && *m != "*")
            .unwrap_or("audio/mpeg")
            .to_string();
        let size = res_node
            .and_then(|n| n.attribute("size"))
            .and_then(|s| s.parse::<u64>().ok());
        let duration_secs = res_node
            .and_then(|n| n.attribute("duration"))
            .and_then(parse_dlna_duration);
        out.push(DidlItem {
            id,
            title,
            artist,
            album,
            is_container,
            res_url,
            mime,
            size,
            duration_secs,
            art_url,
        });
    }
    Ok(out)
}

pub fn parse_dlna_duration(raw: &str) -> Option<i64> {
    let trimmed = raw.trim().split('.').next()?;
    let parts: Vec<i64> = trimmed
        .split(':')
        .map(|p| p.parse::<i64>().ok())
        .collect::<Option<Vec<_>>>()?;
    match parts.as_slice() {
        [h, m, s] => Some(h * 3600 + m * 60 + s),
        [m, s] => Some(m * 60 + s),
        [s] => Some(*s),
        _ => None,
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn codec_from_mime(mime: &str) -> String {
    let lower = mime.to_ascii_lowercase();
    if lower.contains("flac") {
        "FLAC".into()
    } else if lower.contains("mpeg") || lower.contains("mp3") {
        "MP3".into()
    } else if lower.contains("mp4") || lower.contains("aac") || lower.contains("m4a") {
        "AAC".into()
    } else if lower.contains("ogg") || lower.contains("opus") {
        "OGG".into()
    } else if lower.contains("wav") {
        "WAV".into()
    } else {
        "AUDIO".into()
    }
}

pub async fn browse(
    client: &reqwest::Client,
    account: &RemoteAccount,
    cache: &mut DlnaCache,
    query: Option<&str>,
) -> Result<RemoteBrowseResult, String> {
    let (_name, ctrl) = ensure_control_url(client, account, cache).await?;
    let root_items = soap_browse(client, &ctrl, "0", "BrowseDirectChildren", 100).await?;
    let mut albums = Vec::new();
    let mut songs = Vec::new();
    let needle = query.map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty());

    // Prefer jumping straight inside a top-level "Music" folder if present
    let items = if let Some(music_dir) = root_items.iter().find(|it| it.is_container && it.title.eq_ignore_ascii_case("music")) {
        soap_browse(client, &ctrl, &music_dir.id, "BrowseDirectChildren", 100)
            .await
            .unwrap_or(root_items)
    } else {
        root_items
    };

    for item in items {
        if item.is_container {
            cache.container_titles.insert(item.id.clone(), item.title.clone());
            if let Some(art) = &item.art_url {
                cache.covers.insert(item.id.clone(), art.clone());
            }
            if needle
                .as_deref()
                .is_none_or(|q| item.title.to_ascii_lowercase().contains(q))
            {
                albums.push(AlbumItem {
                    browse_id: encode_remote_collection_id(&account.id, &item.id),
                    playlist_id: None,
                    title: item.title,
                    artists: Vec::new(),
                    year: None,
                    thumbnail: if item.art_url.is_some() {
                        cover_uri(ServerKind::Dlna, &account.id, &item.id)
                    } else {
                        String::new()
                    },
                    explicit: false,
                });
            }
        } else if let Some(url) = item.res_url {
            if !item.mime.starts_with("audio/") && item.mime != "application/ogg" {
                continue;
            }
            if let Some(art) = &item.art_url {
                cache.covers.insert(item.id.clone(), art.clone());
            }
            cache.tracks.insert(
                item.id.clone(),
                CachedTrack {
                    url,
                    mime: item.mime,
                    size: item.size,
                    duration_secs: item.duration_secs.map(|d| d as f64),
                    cover_url: item.art_url,
                },
            );
            let match_ok = needle.as_deref().is_none_or(|q| {
                item.title.to_ascii_lowercase().contains(q)
                    || item.artist.to_ascii_lowercase().contains(q)
            });
            if match_ok {
                songs.push(map_song(&account.id, &item.id, item.title, item.artist, item.album, item.duration_secs, cache.covers.contains_key(&item.id)));
            }
        }
    }

    Ok(RemoteBrowseResult {
        account_id: account.id.clone(),
        albums,
        playlists: Vec::new(),
        songs,
    })
}

pub async fn container_tracks(
    client: &reqwest::Client,
    account: &RemoteAccount,
    cache: &mut DlnaCache,
    object_id: &str,
) -> Result<RemoteCollection, String> {
    let (_name, ctrl) = ensure_control_url(client, account, cache).await?;
    let items = soap_browse(client, &ctrl, object_id, "BrowseDirectChildren", 200).await?;
    let mut songs = Vec::new();
    for item in items {
        if item.is_container {
            continue;
        }
        let Some(url) = item.res_url else { continue };
        if !item.mime.starts_with("audio/") && item.mime != "application/ogg" {
            continue;
        }
        if let Some(art) = &item.art_url {
            cache.covers.insert(item.id.clone(), art.clone());
        }
        let has_art = item.art_url.is_some();
        cache.tracks.insert(
            item.id.clone(),
            CachedTrack {
                url,
                mime: item.mime,
                size: item.size,
                duration_secs: item.duration_secs.map(|d| d as f64),
                cover_url: item.art_url,
            },
        );
        songs.push(map_song(&account.id, &item.id, item.title, item.artist, item.album, item.duration_secs, has_art));
    }
    let title = cache
        .container_titles
        .get(object_id)
        .cloned()
        .unwrap_or_else(|| "Folder".to_string());
    let cover = cache
        .covers
        .contains_key(object_id)
        .then(|| cover_uri(ServerKind::Dlna, &account.id, object_id));
    Ok(RemoteCollection {
        title,
        subtitle: format!("{} · {} songs", account.name, songs.len()),
        cover,
        songs,
    })
}

pub async fn resolve_stream(
    client: &reqwest::Client,
    account: &RemoteAccount,
    cache: &mut DlnaCache,
    song: &SongItem,
) -> Result<RemoteStreamInfo, String> {
    if !cache.tracks.contains_key(&song.id) {
        let (_name, ctrl) = ensure_control_url(client, account, cache).await?;
        if let Ok(items) = soap_browse(client, &ctrl, &song.id, "BrowseMetadata", 1).await {
            if let Some(item) = items.into_iter().next() {
                if let Some(url) = item.res_url {
                    if let Some(art) = &item.art_url {
                        cache.covers.insert(item.id.clone(), art.clone());
                    }
                    cache.tracks.insert(
                        item.id,
                        CachedTrack {
                            url,
                            mime: item.mime,
                            size: item.size,
                            duration_secs: item.duration_secs.map(|d| d as f64),
                            cover_url: item.art_url,
                        },
                    );
                }
            }
        }
    }
    let track = cache
        .tracks
        .get(&song.id)
        .ok_or_else(|| "Track not found on DLNA server.".to_string())?;
    Ok(RemoteStreamInfo {
        url: track.url.clone(),
        headers: Vec::new(),
        codec: codec_from_mime(&track.mime),
        mime: Some(track.mime.clone()),
        bitrate_kbps: None,
        sample_rate: None,
        file_size: track.size,
        duration_secs: track.duration_secs.or_else(|| song.duration.map(|d| d as f64)),
        replay_gain: None,
        transcoded: false,
        live: false,
        allow_invalid_certs: account.allow_invalid_certs,
        provider_label: format!("{} ({})", account.name, ServerKind::Dlna.label()),
    })
}

pub async fn fetch_cover(
    client: &reqwest::Client,
    cache: &DlnaCache,
    item_id: &str,
) -> Option<Vec<u8>> {
    let url = cache
        .covers
        .get(item_id)
        .or_else(|| cache.tracks.get(item_id).and_then(|t| t.cover_url.as_ref()))?;
    let resp = client.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    (!bytes.is_empty()).then(|| bytes.to_vec())
}

fn map_song(
    account_id: &str,
    id: &str,
    title: String,
    artist: String,
    album: String,
    duration: Option<i64>,
    has_art: bool,
) -> SongItem {
    SongItem {
        id: id.to_string(),
        title,
        artists: if artist.is_empty() {
            Vec::new()
        } else {
            vec![ArtistRef { name: artist, id: None }]
        },
        album: if album.is_empty() {
            None
        } else {
            Some(AlbumRef { name: album, id: String::new() })
        },
        duration,
        thumbnail: if has_art {
            cover_uri(ServerKind::Dlna, account_id, id)
        } else {
            String::new()
        },
        explicit: false,
        music_video_type: None,
        source: Some(source_tag(ServerKind::Dlna, account_id)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_ssdp_location_and_parses_device_xml() {
        let pkt = "HTTP/1.1 200 OK\r\nST: urn:schemas-upnp-org:device:MediaServer:1\r\nLocation: http://192.168.1.50:8200/rootDesc.xml\r\n\r\n";
        assert_eq!(
            extract_ssdp_location(pkt).as_deref(),
            Some("http://192.168.1.50:8200/rootDesc.xml")
        );

        let desc = r#"<?xml version="1.0"?>
        <root xmlns="urn:schemas-upnp-org:device-1-0">
          <device>
            <friendlyName>Living Room NAS</friendlyName>
            <manufacturer>MiniDLNA</manufacturer>
            <modelName>ReadyMedia</modelName>
            <serviceList>
              <service>
                <serviceType>urn:schemas-upnp-org:service:ContentDirectory:1</serviceType>
                <controlURL>/ctl/ContentDir</controlURL>
              </service>
            </serviceList>
          </device>
        </root>"#;
        let (name, detail, ctrl) = parse_device_xml(desc, "http://192.168.1.50:8200/rootDesc.xml").unwrap();
        assert_eq!(name, "Living Room NAS");
        assert_eq!(detail, "MiniDLNA · ReadyMedia");
        assert_eq!(ctrl, "http://192.168.1.50:8200/ctl/ContentDir");
    }

    #[test]
    fn parses_didl_lite_and_durations() {
        let didl = r#"<DIDL-Lite xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/">
          <container id="64$1"><dc:title>Albums</dc:title></container>
          <item id="64$1$2">
            <dc:title>Blue Sky</dc:title>
            <upnp:artist>Aether</upnp:artist>
            <upnp:album>Clouds</upnp:album>
            <upnp:albumArtURI>http://192.168.1.50:8200/AlbumArt/2.jpg</upnp:albumArtURI>
            <res protocolInfo="http-get:*:audio/flac:*" size="18000000" duration="0:03:45.000">http://192.168.1.50:8200/MediaItems/2.flac</res>
          </item>
        </DIDL-Lite>"#;
        let items = parse_didl_lite(didl).unwrap();
        assert_eq!(items.len(), 2);
        assert!(items[0].is_container);
        assert_eq!(items[1].title, "Blue Sky");
        assert_eq!(items[1].artist, "Aether");
        assert_eq!(items[1].duration_secs, Some(225));
        assert_eq!(items[1].mime, "audio/flac");
        assert_eq!(parse_dlna_duration("1:02:03.500"), Some(3723));
        assert_eq!(parse_dlna_duration("04:12"), Some(252));
    }
}
