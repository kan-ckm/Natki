// covers fetched, kept, cropped and decoded off the main thread

use super::*;

#[derive(Default)]
pub(super) struct ImageBytesCache {
    pub(super) entries: HashMap<String, Vec<u8>>,
    pub(super) order: std::collections::VecDeque<String>,
    pub(super) total_bytes: usize,
}

impl ImageBytesCache {
    fn get(&self, url: &str) -> Option<Vec<u8>> {
        self.entries.get(url).cloned()
    }

    fn insert(&mut self, url: String, bytes: Vec<u8>) {
        let len = bytes.len();
        if len == 0 || len > IMAGE_BYTES_CACHE_MAX_BYTES / 2 {
            return;
        }
        if let Some(prev) = self.entries.remove(&url) {
            self.total_bytes = self.total_bytes.saturating_sub(prev.len());
            self.order.retain(|k| k != &url);
        }
        while self.entries.len() >= IMAGE_BYTES_CACHE_MAX_ENTRIES
            || self.total_bytes.saturating_add(len) > IMAGE_BYTES_CACHE_MAX_BYTES
        {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(removed) = self.entries.remove(&oldest) {
                self.total_bytes = self.total_bytes.saturating_sub(removed.len());
            }
        }
        self.total_bytes = self.total_bytes.saturating_add(len);
        self.order.push_back(url.clone());
        self.entries.insert(url, bytes);
    }
}

// a cover kept inside a song file on this computer, on a paired phone, or on a remote media server
pub(super) async fn own_art(
    link: &LinkHub,
    local: &LocalMusic,
    remote_sources: &natki_core::sources::RemoteSources,
    url: &str,
) -> Option<Option<Vec<u8>>> {
    if url.starts_with(natki_core::sources::REMOTE_COVER_PREFIX) {
        return Some(remote_sources.fetch_cover(url).await);
    }
    if let Some(id) = url.strip_prefix("local-art:") {
        return Some(local.art(id).await.map(|(bytes, _)| bytes));
    }
    if let Some(rest) = url.strip_prefix("link-playlist-art:") {
        let (device, pid) = rest.split_once(':')?;
        for ep in [format!("/playlist-cover/{pid}"), format!("/cover/playlist/{pid}")] {
            let Some(signed) = link.file_url(device, &ep).await else { return Some(None) };
            if let Some(answer) = link.stream_client().get(signed).timeout(IMAGE_TIMEOUT).send().await.ok().and_then(|r| r.error_for_status().ok()) {
                if let Ok(bytes) = answer.bytes().await {
                    if !bytes.is_empty() {
                        return Some(Some(bytes.to_vec()));
                    }
                }
            }
        }
        return Some(None);
    }
    let (device, song) = url.strip_prefix("link-art:")?.split_once(':')?;
    let Some(signed) = link.file_url(device, &format!("/cover/{song}")).await else { return Some(None) };
    let answer = link.stream_client().get(signed).timeout(IMAGE_TIMEOUT).send().await.ok().and_then(|r| r.error_for_status().ok());
    let Some(answer) = answer else { return Some(None) };
    Some(answer.bytes().await.ok().map(|b| b.to_vec()))
}

pub(super) fn image_fallback_urls(url: &str) -> Vec<String> {
    let mut out = vec![url.to_string()];
    let (base, query) = url.split_once('?').unwrap_or((url, ""));
    if base.contains("i.ytimg.com/vi/") || base.contains("i.ytimg.com/vi_webp/") {
        let normalized = base.replace("i.ytimg.com/vi_webp/", "i.ytimg.com/vi/");
        if normalized.ends_with("/maxresdefault.jpg") || normalized.ends_with("/hq720.jpg") {
            if let Some(cut) = normalized.rfind('/') {
                let prefix = &normalized[..cut];
                for file in ["sddefault.jpg", "hqdefault.jpg", "mqdefault.jpg"] {
                    let cand = format!("{prefix}/{file}");
                    if !out.contains(&cand) {
                        out.push(cand);
                    }
                }
            }
        }
    } else if query.is_empty()
        && (base.contains("googleusercontent.com") || base.contains("ggpht.com"))
    {
        if let Some(cut) = base.rfind('=') {
            let suffix = &base[cut + 1..];
            if (suffix.starts_with('w') || suffix.starts_with('s')) && suffix != "w544-h544-l90-rj" {
                let cand = format!("{}=w544-h544-l90-rj", &base[..cut]);
                if !out.contains(&cand) {
                    out.push(cand);
                }
            }
        }
    }
    out
}

pub(super) async fn fetch_image(
    innertube: &InnerTube,
    cache: &ImageBytesCacheHandle,
    url: String,
    width: u32,
    height: u32,
    blur: f32,
    fit: bool,
) -> Option<Pixels> {
    if let Some(path) = local_image_path(&url) {
        return tokio::task::spawn_blocking(move || {
            let bytes = std::fs::read(&path).ok()?;
            cover_pixels(&bytes, width, height, blur, false, fit)
        })
        .await
        .ok()?;
    }
    let is_ytimg = url.contains("i.ytimg.com/");
    let cached = cache.lock().ok().and_then(|c| c.get(&url));
    let bytes = match cached {
        Some(bytes) => bytes,
        None => {
            let mut found = None;
            let mut last_err: Option<String> = None;
            for cand in image_fallback_urls(&url) {
                if let Some(hit) = cache.lock().ok().and_then(|c| c.get(&cand)) {
                    found = Some(hit);
                    break;
                }
                match fetch_bytes(innertube, &cand).await {
                    Ok(bytes) => {
                        if let Ok(mut c) = cache.lock() {
                            c.insert(url.clone(), bytes.clone());
                        }
                        found = Some(bytes);
                        break;
                    }
                    Err(e) => {
                        last_err = Some(e);
                    }
                }
            }
            match found {
                Some(b) => b,
                None => {
                    crate::diag::log(&format!(
                        "[cover] failed {url} ({})",
                        last_err.as_deref().unwrap_or("unknown")
                    ));
                    return None;
                }
            }
        }
    };
    tokio::task::spawn_blocking(move || cover_pixels(&bytes, width, height, blur, is_ytimg && !fit, fit)).await.ok()?
}

type ImageBytesCacheHandle = Arc<std::sync::Mutex<ImageBytesCache>>;

// recognizes picked cover files on disk (plain paths or file uris) without touching network urls
pub(super) fn local_image_path(url: &str) -> Option<PathBuf> {
    if url.starts_with("http://") || url.starts_with("https://") {
        return None;
    }
    if let Some(rest) = url.strip_prefix("file://") {
        return (!rest.is_empty()).then(|| PathBuf::from(rest));
    }
    let path = Path::new(url);
    path.is_absolute().then(|| path.to_path_buf())
}

pub(super) struct ImageFetchErr {
    pub(super) reason: String,
    pub(super) retryable: bool,
}

pub(super) async fn try_fetch_image_bytes(client: &reqwest::Client, url: &str) -> Result<Vec<u8>, ImageFetchErr> {
    let sent = client
        .get(url)
        .header("User-Agent", natki_core::youtube::client::YouTubeClient::WEB_USER_AGENT)
        .header("Accept", "image/avif,image/webp,image/jpeg,image/*;q=0.8")
        .timeout(IMAGE_TIMEOUT)
        .send()
        .await;
    match sent {
        Ok(resp) => {
            let status = resp.status();
            if status.is_success() {
                match resp.bytes().await {
                    Ok(b) if !b.is_empty() => Ok(b.to_vec()),
                    Ok(_) => Err(ImageFetchErr {
                        reason: "empty body".into(),
                        retryable: true,
                    }),
                    Err(e) => Err(ImageFetchErr {
                        reason: describe_reqwest_error(&e),
                        retryable: true,
                    }),
                }
            } else {
                let retryable = status.as_u16() == 429 || status.is_server_error();
                Err(ImageFetchErr {
                    reason: format!("HTTP {}", status.as_u16()),
                    retryable,
                })
            }
        }
        Err(e) => Err(ImageFetchErr {
            reason: describe_reqwest_error(&e),
            retryable: true,
        }),
    }
}

// retries once (preferring IPv4 on Auto dual-stack networks) so stalled IPv6 routes don't drop covers
pub(super) async fn fetch_bytes(innertube: &InnerTube, url: &str) -> Result<Vec<u8>, String> {
    let primary = innertube.image_http();
    let err = match try_fetch_image_bytes(&primary, url).await {
        Ok(bytes) => return Ok(bytes),
        Err(err) => err,
    };
    if !err.retryable {
        return Err(err.reason);
    }
    if let Some(v4) = innertube.image_http_v4() {
        return try_fetch_image_bytes(&v4, url).await.map_err(|v4_err| {
            if v4_err.reason == err.reason {
                format!("{} (v4 also failed)", err.reason)
            } else {
                format!("{}; v4: {}", err.reason, v4_err.reason)
            }
        });
    }
    tokio::time::sleep(Duration::from_millis(150)).await;
    try_fetch_image_bytes(&primary, url).await.map_err(|retry_err| retry_err.reason)
}

// decoded, cropped to fill covers or aspect fitted for transparent wordmarks, analysed and premultiplied off the main thread
pub(super) fn cover_pixels(bytes: &[u8], width: u32, height: u32, blur: f32, trim: bool, fit: bool) -> Option<Pixels> {
    let decoded = image::load_from_memory(bytes).ok()?;
    let image = if trim { trim_letterbox(decoded) } else { decoded };
    let (tw, th) = (width.max(1), height.max(1));
    let mut filled = if !fit && image.width() == tw && image.height() == th {
        image.into_rgba8()
    } else if fit {
        if image.width() == tw && image.height() == th {
            image.into_rgba8()
        } else {
            image.resize(tw, th, image::imageops::FilterType::Lanczos3).into_rgba8()
        }
    } else {
        image.resize_to_fill(tw, th, image::imageops::FilterType::CatmullRom).into_rgba8()
    };
    if blur > 0.0 {
        filled = image::imageops::blur(&filled, blur);
    }
    let (w, h) = (filled.width(), filled.height());
    let mut rgba = filled.into_raw();
    let sharp = blur <= 0.0;
    let grid = if fit { Vec::new() } else { crate::images::compute_grid(w, h, &rgba) };
    let glare = (sharp && !fit).then(|| crate::images::compute_glare(w, h, &rgba));
    let theme = (sharp && !fit && w == h).then(|| crate::images::compute_theme_rgb(w, h, &rgba));
    // premultiply in place on this worker thread so the main thread only calls write_texture
    for p in rgba.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a < 255 {
            p[0] = ((p[0] as u32 * a + 127) / 255) as u8;
            p[1] = ((p[1] as u32 * a + 127) / 255) as u8;
            p[2] = ((p[2] as u32 * a + 127) / 255) as u8;
        }
    }
    Some(Pixels { width: w, height: h, rgba, grid, glare, theme })
}

// video stills come 4 by 3 with black bars over and under the picture, cut off so a crop never shows them
pub(super) fn trim_letterbox(image: image::DynamicImage) -> image::DynamicImage {
    let gray = image.to_luma8();
    let (w, h) = gray.dimensions();
    let dark = |y: u32| (0..w).step_by(4).all(|x| gray.get_pixel(x, y)[0] < 20);
    let top = (0..h / 4).take_while(|&y| dark(y)).count() as u32;
    let bottom = (0..h / 4).take_while(|&y| dark(h - 1 - y)).count() as u32;
    // both bars or neither, so a cover that's simply dark along one edge keeps it
    if top < 4 || bottom < 4 {
        return image;
    }
    image.crop_imm(0, top, w, h - top - bottom)
}
