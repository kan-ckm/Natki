// saves animated covers and artist banners and plays them in a loop, natki-core finds them

use crate::backend::Wake;
use crate::gfx::{Gpu, ImageId, Renderer};
use crate::video::{self, FrameSlot, PureH264Loop, YuvScaler};
use natki_core::moving_covers::{lookup_album_canvas_url, lookup_canvas_url};
use natki_core::youtube::models::SongItem;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const FRAME_SIZE_HQ: u32 = 768;
pub const FRAME_SIZE_LQ: u32 = 512;
pub const BANNER_HQ: (u32, u32) = (1280, 720);
pub const BANNER_LQ: (u32, u32) = (854, 480);

// a song's animated cover as a clip on disk, one saved before needs no network at all, else it's looked up and saved
pub async fn song_clip(http: &reqwest::Client, song: &SongItem, high_quality: bool) -> Option<PathBuf> {
    let tier = if high_quality { "hq" } else { "lq" };
    let name = format!("{tier}_{}", song.id);
    if let Some(path) = cached_clip(&name) {
        return Some(path);
    }
    let album = song.album.as_ref().map(|a| a.name.as_str());
    let url = lookup_canvas_url(http, &song.title, &song.artist_names(), album, song.duration).await?;
    let side = if high_quality { 1080 } else { 480 };
    save_clip(http, name, url, side, 24).await
}

// an album or playlist's animated cover, using the album's own name and artist first and then its first song
pub async fn collection_clip(http: &reqwest::Client, key: &str, title: &str, artist: &str, is_album: bool, first_song: Option<&SongItem>, high_quality: bool) -> Option<PathBuf> {
    let tier = if high_quality { "hq" } else { "lq" };
    let name = format!("{tier}_col_{key}");
    if let Some(path) = cached_clip(&name) {
        return Some(path);
    }
    let mut url = if is_album { lookup_album_canvas_url(http, title, artist).await } else { None };
    if url.is_none() {
        if let Some(song) = first_song {
            let album = song.album.as_ref().map(|a| a.name.as_str());
            url = lookup_canvas_url(http, &song.title, &song.artist_names(), album, song.duration).await;
        }
    }
    let side = if high_quality { 1080 } else { 480 };
    save_clip(http, name, url?, side, 24).await
}

// downloads the smallest h.264 stream covering side pixels straight into a cached mp4 with pure rust, falling back to ffmpeg only for streams our decoder doesn't handle
pub async fn save_clip(http: &reqwest::Client, name: String, url: String, side: u32, seconds: u32) -> Option<PathBuf> {
    if let Some(path) = cached_clip(&name) {
        return Some(path);
    }
    let dest = clip_path(&name);
    if let Some(playable) = video::download_mp4(http, &url, &dest, side, seconds as f64).await {
        if playable {
            if let Some(dir) = dest.parent() {
                prune_cache(dir, 24);
            }
            return Some(dest);
        }
        // non-h.264 file landed on disk, keep it only when desktop ffmpeg is around to decode it
        if ffmpeg().is_some() {
            if let Some(dir) = dest.parent() {
                prune_cache(dir, 24);
            }
            return Some(dest);
        }
        let _ = std::fs::remove_file(&dest);
    }
    let variant = light_variant(http, &url, side).await;
    tokio::task::spawn_blocking(move || cache_clip_ffmpeg(&name, &variant, seconds)).await.ok().flatten()
}

fn cache_dir() -> PathBuf {
    if let Ok(data) = std::env::var("NATKI_DATA_DIR") {
        let p = PathBuf::from(data);
        if !p.as_os_str().is_empty() {
            return p.join("cache").join("canvas");
        }
    }
    std::env::temp_dir().join("natki-canvas")
}

fn clip_path(name: &str) -> PathBuf {
    let safe: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    cache_dir().join(format!("{safe}.mp4"))
}

fn cached_clip(name: &str) -> Option<PathBuf> {
    let path = clip_path(name);
    if !path.metadata().is_ok_and(|m| m.len() > 8192) {
        return None;
    }
    // if ffmpeg isn't installed, make sure an old non-h.264 cache file is refreshed instead of silently failing to decode
    let has_ffmpeg = ffmpeg().is_some();
    if !has_ffmpeg {
        let ok = std::fs::read(&path).ok().is_some_and(|b| video::Mp4Track::parse(&b).is_some());
        if !ok {
            let _ = std::fs::remove_file(&path);
            return None;
        }
    }
    Some(path)
}

async fn light_variant(http: &reqwest::Client, url: &str, side: u32) -> String {
    if !url.contains(".m3u8") {
        return url.to_string();
    }
    let list = match http.get(url).timeout(Duration::from_secs(8)).send().await {
        Ok(resp) if resp.status().is_success() => resp.text().await.unwrap_or_default(),
        _ => String::new(),
    };
    video::pick_variant(url, &list, side).unwrap_or_else(|| url.to_string())
}

// desktop fallback for rare non-h.264 or mpeg-ts streams when system ffmpeg happens to be installed
fn cache_clip_ffmpeg(name: &str, url: &str, seconds: u32) -> Option<PathBuf> {
    use std::process::{Command, Stdio};
    let ffmpeg = ffmpeg()?;
    let dest = clip_path(name);
    let dir = dest.parent()?.to_path_buf();
    let _ = std::fs::create_dir_all(&dir);
    let tmp = dest.with_extension("tmp.mp4");
    // a stalled read gives up after 15 seconds, or it holds one of the backend's few blocking threads for good, and those also look up every server's address
    let status = quiet(Command::new(ffmpeg))
        .args(["-y", "-loglevel", "error", "-rw_timeout", "15000000", "-i", url, "-t", &seconds.to_string(), "-an", "-c:v", "copy", "-movflags", "+faststart"])
        .arg(&tmp)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()?;
    if status.success() && tmp.metadata().is_ok_and(|m| m.len() > 8192) {
        let _ = std::fs::rename(&tmp, &dest);
        prune_cache(&dir, 24);
        return Some(dest);
    }
    let _ = std::fs::remove_file(&tmp);
    None
}

// optional desktop fallback for rare non-h.264 streams, never required for normal animated covers
pub fn ffmpeg() -> Option<&'static PathBuf> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND.get_or_init(find_ffmpeg).as_ref()
}

fn find_ffmpeg() -> Option<PathBuf> {
    let name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let mut places: Vec<PathBuf> = Vec::new();
    if let Some(own) = std::env::var_os("NATKI_FFMPEG") {
        places.push(PathBuf::from(own));
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(PathBuf::from)) {
        places.push(dir.join(name));
        places.push(dir.join("../Resources").join(name));
    }
    if let Some(path) = std::env::var_os("PATH") {
        places.extend(std::env::split_paths(&path).map(|d| d.join(name)));
    }
    for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/snap/bin", "/opt/local/bin"] {
        places.push(PathBuf::from(dir).join(name));
    }
    if cfg!(windows) {
        for var in ["LOCALAPPDATA", "USERPROFILE", "ProgramData", "ProgramFiles"] {
            if let Some(base) = std::env::var_os(var).map(PathBuf::from) {
                places.push(base.join("Microsoft/WinGet/Links").join(name));
                places.push(base.join("scoop/shims").join(name));
                places.push(base.join("chocolatey/bin").join(name));
                places.push(base.join("ffmpeg/bin").join(name));
            }
        }
        places.push(PathBuf::from("C:/ffmpeg/bin").join(name));
    }
    places.into_iter().find(|p| p.is_file())
}

// on windows a child program would flash a console window without this
#[cfg(windows)]
fn quiet(mut command: std::process::Command) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x0800_0000);
    command
}

#[cfg(not(windows))]
fn quiet(command: std::process::Command) -> std::process::Command {
    command
}

fn prune_cache(dir: &std::path::Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let m = e.metadata().ok()?;
            if m.is_file() { Some((m.modified().ok()?, p)) } else { None }
        })
        .collect();
    if files.len() <= keep {
        return;
    }
    files.sort_by_key(|(t, _)| *t);
    for (_, p) in files.iter().take(files.len() - keep) {
        let _ = std::fs::remove_file(p);
    }
}

// the soft copy mirrored behind the player, 128px and blurred like the phone's 96px reflection, made fresh every frame so it moves as smoothly as the cover
const BG_SIZE: u32 = 128;
const BG_BLUR: usize = 4;
const HIBERNATE_AFTER: Duration = Duration::from_secs(2);
const FFMPEG_FRAME_TIME: Duration = Duration::from_micros(41_667);

// plays the looping video as premultiplied rgba in one reused gpu texture using our pure rust h.264 decoder
pub struct CanvasPlayer {
    song_id: String,
    width: u32,
    height: u32,
    stop: Arc<AtomicBool>,
    visible: Arc<AtomicBool>,
    hibernate_now: Arc<AtomicBool>,
    background: Arc<AtomicBool>,
    latest: Arc<Mutex<FrameSlot>>,
    latest_bg: Arc<Mutex<FrameSlot>>,
    texture: Option<ImageId>,
    bg_texture: Option<ImageId>,
}

impl CanvasPlayer {
    pub fn start(song_id: String, clip_path: PathBuf, high_quality: bool, wake: Wake) -> Self {
        let side = if high_quality { FRAME_SIZE_HQ } else { FRAME_SIZE_LQ };
        Self::start_sized(song_id, clip_path, side, side, wake)
    }

    // any frame size, cropped from the middle like css object fit cover, with soft background reflection for square covers
    pub fn start_sized(song_id: String, clip_path: PathBuf, width: u32, height: u32, wake: Wake) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let visible = Arc::new(AtomicBool::new(true));
        let hibernate_now = Arc::new(AtomicBool::new(false));
        let background = Arc::new(AtomicBool::new(false));
        let latest = Arc::new(Mutex::new(FrameSlot::default()));
        let latest_bg = Arc::new(Mutex::new(FrameSlot::default()));
        let (stop_bg, visible_bg, hib_bg, wants_bg, frames, bgs) = (
            stop.clone(),
            visible.clone(),
            hibernate_now.clone(),
            background.clone(),
            latest.clone(),
            latest_bg.clone(),
        );
        let _ = std::thread::Builder::new().name("natki-canvas".into()).spawn(move || {
            if let Some(mut decoder) = PureH264Loop::open(&clip_path) {
                run_pure_h264(&mut decoder, FrameOut {
                        width,
                        height,
                        stop: &stop_bg,
                        visible: &visible_bg,
                        hibernate_now: &hib_bg,
                        wants_bg: &wants_bg,
                        frames: &frames,
                        bgs: &bgs,
                        wake: &wake,
                    });
                return;
            }
            run_ffmpeg_pipe(&clip_path, FrameOut {
                    width,
                    height,
                    stop: &stop_bg,
                    visible: &visible_bg,
                    hibernate_now: &hib_bg,
                    wants_bg: &wants_bg,
                    frames: &frames,
                    bgs: &bgs,
                    wake: &wake,
                });
        });
        Self { song_id, width, height, stop, visible, hibernate_now, background, latest, latest_bg, texture: None, bg_texture: None }
    }

    pub fn song_id(&self) -> &str {
        &self.song_id
    }

    // whether anything shows the canvas right now, the decoder rests while hidden
    pub fn set_visible(&self, on: bool) {
        if on {
            self.hibernate_now.store(false, Ordering::Relaxed);
        }
        self.visible.store(on, Ordering::Relaxed);
    }

    // whether the soft copy behind the player is wanted, no frame spends time on it while off
    pub fn set_background(&self, on: bool) {
        self.background.store(on, Ordering::Relaxed);
    }

    // drops gpu textures and cpu frame buffers right away when entering the background
    pub fn release_gpu(&mut self, renderer: &mut Renderer) {
        self.visible.store(false, Ordering::Relaxed);
        self.background.store(false, Ordering::Relaxed);
        self.hibernate_now.store(true, Ordering::Relaxed);
        if let Some(id) = self.texture.take() {
            renderer.remove_image(id);
        }
        if let Some(id) = self.bg_texture.take() {
            renderer.remove_image(id);
        }
        if let Ok(mut s) = self.latest.lock() {
            s.clear();
        }
        if let Ok(mut s) = self.latest_bg.lock() {
            s.clear();
        }
    }

    // stops decoding immediately and hands back any texture ids so the renderer can destroy them later
    pub fn stop_and_take_textures(&mut self) -> Vec<ImageId> {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(mut s) = self.latest.lock() {
            s.clear();
        }
        if let Ok(mut s) = self.latest_bg.lock() {
            s.clear();
        }
        let mut out = Vec::new();
        if let Some(id) = self.texture.take() {
            out.push(id);
        }
        if let Some(id) = self.bg_texture.take() {
            out.push(id);
        }
        out
    }

    // uploads any newly decoded frame into the single reused gpu texture and recycles the cpu buffer
    pub fn upload(&mut self, gpu: &Gpu, renderer: &mut Renderer) -> Option<ImageId> {
        let frame = self.latest.lock().ok().and_then(|mut s| s.take_ready());
        if let Some(rgba) = frame {
            match self.texture {
                Some(id) => {
                    renderer.update_image_premul(gpu, id, self.width, self.height, &rgba);
                }
                None => self.texture = Some(renderer.upload_image_premul(gpu, self.width, self.height, &rgba)),
            }
            if let Ok(mut s) = self.latest.lock() {
                s.recycle(rgba);
            }
        }
        self.texture
    }

    // uploads the blurred background copy in place and recycles its buffer
    pub fn upload_bg(&mut self, gpu: &Gpu, renderer: &mut Renderer) -> Option<ImageId> {
        let frame = self.latest_bg.lock().ok().and_then(|mut s| s.take_ready());
        if let Some(rgba) = frame {
            match self.bg_texture {
                Some(id) => {
                    renderer.update_image_premul(gpu, id, BG_SIZE, BG_SIZE, &rgba);
                }
                None => self.bg_texture = Some(renderer.upload_image_premul(gpu, BG_SIZE, BG_SIZE, &rgba)),
            }
            if let Ok(mut s) = self.latest_bg.lock() {
                s.recycle(rgba);
            }
        }
        self.bg_texture
    }

    pub fn dispose(mut self, renderer: &mut Renderer) {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(mut s) = self.latest.lock() {
            s.clear();
        }
        if let Ok(mut s) = self.latest_bg.lock() {
            s.clear();
        }
        if let Some(id) = self.texture.take() {
            renderer.remove_image(id);
        }
        if let Some(id) = self.bg_texture.take() {
            renderer.remove_image(id);
        }
    }
}

impl Drop for CanvasPlayer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

// where a decoder puts its frames and what tells it to hold on
#[derive(Clone, Copy)]
struct FrameOut<'s> {
    width: u32,
    height: u32,
    stop: &'s AtomicBool,
    visible: &'s AtomicBool,
    hibernate_now: &'s AtomicBool,
    wants_bg: &'s AtomicBool,
    frames: &'s Mutex<FrameSlot>,
    bgs: &'s Mutex<FrameSlot>,
    wake: &'s Wake,
}

fn run_pure_h264(decoder: &mut PureH264Loop, out: FrameOut<'_>) {
    let FrameOut { width, height, stop, visible, hibernate_now, wants_bg, frames, bgs, wake } = out;
    let square = width == height;
    let frame_bytes = (width * height * 4) as usize;
    let bg_bytes = if square { (BG_SIZE * BG_SIZE * 4) as usize } else { 0 };
    let frame_time = decoder.frame_time();
    let mut scaler = YuvScaler::default();
    let mut blur = SoftBlur::new(BG_SIZE as usize);
    let mut buf = vec![0u8; frame_bytes];
    let mut bg_buf = vec![0u8; bg_bytes];
    let mut bg_tick = 0u32;
    let mut hidden_since: Option<Instant> = None;
    let mut due = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        if !visible.load(Ordering::Relaxed) {
            let since = *hidden_since.get_or_insert_with(Instant::now);
            if hibernate_now.load(Ordering::Relaxed) || since.elapsed() >= HIBERNATE_AFTER {
                decoder.hibernate();
                if !buf.is_empty() {
                    buf = Vec::new();
                }
                if !bg_buf.is_empty() {
                    bg_buf = Vec::new();
                }
                scaler = YuvScaler::default();
                if let Ok(mut slot) = frames.lock() {
                    slot.clear();
                }
                if let Ok(mut slot) = bgs.lock() {
                    slot.clear();
                }
            }
            std::thread::sleep(Duration::from_millis(120));
            due = Instant::now();
            continue;
        }
        hidden_since = None;
        if buf.len() != frame_bytes {
            buf.resize(frame_bytes, 0);
        }
        if square && bg_buf.len() != bg_bytes {
            bg_buf.resize(bg_bytes, 0);
        }
        let Some(frame) = decoder.next_frame() else { break };
        scaler.convert(&frame, width, height, &mut buf);
        if square && wants_bg.load(Ordering::Relaxed) {
            // blurred reflection moves smoothly at half video rate while halving blur cpu cost
            if bg_tick.is_multiple_of(2) {
                blur.render(&buf, width, height, &mut bg_buf);
                if let Ok(mut slot) = bgs.lock() {
                    slot.publish(&mut bg_buf);
                }
            }
            bg_tick = bg_tick.wrapping_add(1);
        }
        if let Ok(mut slot) = frames.lock() {
            slot.publish(&mut buf);
        }
        wake();
        due += frame_time;
        let now = Instant::now();
        if due > now {
            std::thread::sleep(due - now);
        } else {
            due = now;
        }
    }
}

fn run_ffmpeg_pipe(clip_path: &PathBuf, out: FrameOut<'_>) {
    let FrameOut { width, height, stop, visible, hibernate_now, wants_bg, frames, bgs, wake } = out;
    use std::io::Read;
    use std::process::{Child, ChildStdout, Command, Stdio};
    let Some(ffmpeg) = ffmpeg() else { return };
    let spawn_pipe = || -> Option<(Child, ChildStdout)> {
        let mut child = quiet(Command::new(ffmpeg))
            .args(["-loglevel", "error", "-stream_loop", "-1", "-i"])
            .arg(clip_path)
            .args(["-an", "-vf", &format!("scale={width}:{height}:force_original_aspect_ratio=increase,crop={width}:{height},fps=24"), "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let Some(out) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        };
        Some((child, out))
    };
    let square = width == height;
    let frame_bytes = (width * height * 4) as usize;
    let bg_bytes = if square { (BG_SIZE * BG_SIZE * 4) as usize } else { 0 };
    let mut blur = SoftBlur::new(BG_SIZE as usize);
    let mut buf = Vec::new();
    let mut bg_buf = Vec::new();
    let mut pipe: Option<(Child, ChildStdout)> = None;
    let mut bg_tick = 0u32;
    let mut hidden_since: Option<Instant> = None;
    let mut due = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        if !visible.load(Ordering::Relaxed) {
            let since = *hidden_since.get_or_insert_with(Instant::now);
            if hibernate_now.load(Ordering::Relaxed) || since.elapsed() >= HIBERNATE_AFTER {
                if let Some((mut child, _)) = pipe.take() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                if !buf.is_empty() {
                    buf = Vec::new();
                }
                if !bg_buf.is_empty() {
                    bg_buf = Vec::new();
                }
                if let Ok(mut slot) = frames.lock() {
                    slot.clear();
                }
                if let Ok(mut slot) = bgs.lock() {
                    slot.clear();
                }
            }
            std::thread::sleep(Duration::from_millis(120));
            due = Instant::now();
            continue;
        }
        hidden_since = None;
        if pipe.is_none() {
            pipe = spawn_pipe();
            if pipe.is_none() {
                break;
            }
        }
        if buf.len() != frame_bytes {
            buf.resize(frame_bytes, 0);
        }
        if square && bg_buf.len() != bg_bytes {
            bg_buf.resize(bg_bytes, 0);
        }
        let Some((_, out)) = pipe.as_mut() else { break };
        if out.read_exact(&mut buf).is_err() {
            break;
        }
        if square && wants_bg.load(Ordering::Relaxed) {
            if bg_tick.is_multiple_of(2) {
                blur.render(&buf, width, height, &mut bg_buf);
                if let Ok(mut slot) = bgs.lock() {
                    slot.publish(&mut bg_buf);
                }
            }
            bg_tick = bg_tick.wrapping_add(1);
        }
        if let Ok(mut slot) = frames.lock() {
            slot.publish(&mut buf);
        }
        wake();
        due += FFMPEG_FRAME_TIME;
        let now = Instant::now();
        if due > now {
            std::thread::sleep(due - now);
        } else {
            due = now;
        }
    }
    if let Some((mut child, _)) = pipe.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

// reusable scratch buffers for downsampling and box blurring animated covers with zero per frame heap allocations
struct SoftBlur {
    n: usize,
    a: Vec<f32>,
    b: Vec<f32>,
    tmp: Vec<f32>,
}

impl SoftBlur {
    fn new(n: usize) -> Self {
        let len = n * n * 3;
        Self { n, a: vec![0.0; len], b: vec![0.0; len], tmp: vec![0.0; len] }
    }

    fn render(&mut self, frame: &[u8], width: u32, height: u32, out_rgba: &mut [u8]) {
        let n = self.n;
        let (w, h) = (width as usize, height as usize);
        if w == 0 || h == 0 || out_rgba.len() < n * n * 4 {
            return;
        }
        // stride sample large covers since two box blurs erase fine subpixel detail anyway
        let step_x = (w / n / 2).max(1);
        let step_y = (h / n / 2).max(1);
        for y in 0..n {
            let sy0 = y * h / n;
            let sy1 = ((y + 1) * h / n).max(sy0 + 1).min(h);
            for x in 0..n {
                let sx0 = x * w / n;
                let sx1 = ((x + 1) * w / n).max(sx0 + 1).min(w);
                let mut sum = [0u32; 3];
                let mut count = 0u32;
                let mut sy = sy0;
                while sy < sy1 {
                    let row = sy * w * 4;
                    let mut sx = sx0;
                    while sx < sx1 {
                        let p = row + sx * 4;
                        sum[0] += frame[p] as u32;
                        sum[1] += frame[p + 1] as u32;
                        sum[2] += frame[p + 2] as u32;
                        count += 1;
                        sx += step_x;
                    }
                    sy += step_y;
                }
                let k = count.max(1) as f32;
                let o = (y * n + x) * 3;
                self.a[o] = sum[0] as f32 / k;
                self.a[o + 1] = sum[1] as f32 / k;
                self.a[o + 2] = sum[2] as f32 / k;
            }
        }
        box_blur_into(&self.a, &mut self.tmp, &mut self.b, n, BG_BLUR);
        box_blur_into(&self.b, &mut self.tmp, &mut self.a, n, BG_BLUR);
        for (i, c) in self.a.chunks_exact(3).enumerate() {
            let o = i * 4;
            out_rgba[o] = c[0] as u8;
            out_rgba[o + 1] = c[1] as u8;
            out_rgba[o + 2] = c[2] as u8;
            out_rgba[o + 3] = 255;
        }
    }
}

// one horizontal and one vertical box pass clamped at the edges using caller owned buffers
fn box_blur_into(src: &[f32], tmp: &mut [f32], out: &mut [f32], n: usize, r: usize) {
    let span = (2 * r + 1) as f32;
    for pass in 0..2 {
        let (from, to): (&[f32], &mut [f32]) = if pass == 0 { (src, tmp) } else { (&*tmp, out) };
        let at = |a: usize, b: usize| if pass == 0 { (a * n + b) * 3 } else { (b * n + a) * 3 };
        for a in 0..n {
            let mut sum = [0f32; 3];
            for k in 0..=2 * r {
                let i = at(a, k.saturating_sub(r).min(n - 1));
                for ch in 0..3 {
                    sum[ch] += from[i + ch];
                }
            }
            for b in 0..n {
                let o = at(a, b);
                let (leaving, entering) = (at(a, b.saturating_sub(r)), at(a, (b + r + 1).min(n - 1)));
                for ch in 0..3 {
                    to[o + ch] = sum[ch] / span;
                    sum[ch] += from[entering + ch] - from[leaving + ch];
                }
            }
        }
    }
}

#[cfg(test)]
fn box_blur(src: &[f32], n: usize, r: usize) -> Vec<f32> {
    let mut tmp = vec![0f32; src.len()];
    let mut out = vec![0f32; src.len()];
    box_blur_into(src, &mut tmp, &mut out, n, r);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_box_blur_keeps_a_flat_colour_flat() {
        let flat = vec![100.0f32; 16 * 16 * 3];
        assert!(box_blur(&flat, 16, 4).iter().all(|v| (v - 100.0).abs() < 0.01));
    }

    #[test]
    #[ignore]
    fn live_apple_cover_and_artist_banner_decode_in_pure_rust() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let http = reqwest::Client::new();
        rt.block_on(async {
            let t0 = Instant::now();
            let tok_res = natki_core::integrations::apple_music::shared_developer_token(&http).await;
            println!("token fetched: {} in {:.2}s", tok_res.is_some(), t0.elapsed().as_secs_f32());
            let song_url = lookup_canvas_url(&http, "Blinding Lights", "The Weeknd", Some("After Hours"), Some(200)).await.expect("blinding lights cover url");
            println!("song_url = {song_url} in {:.2}s", t0.elapsed().as_secs_f32());
            let dest = std::env::temp_dir().join("natki_live_song_test.mp4");
            let _ = std::fs::remove_file(&dest);
            let playable = video::download_mp4(&http, &song_url, &dest, 512, 12.0).await.expect("download song mp4");
            assert!(playable, "song mp4 should parse for pure rust h.264");
            let mut loop_dec = PureH264Loop::open(&dest).expect("open pure h264 song");
            let t0 = Instant::now();
            let mut rgba = vec![0u8; 512 * 512 * 4];
            let mut count = 0;
            for _ in 0..10 {
                let frame = loop_dec.next_frame().expect("decode song frame");
                video::yuv_to_rgba_cover(&frame, 512, 512, &mut rgba);
                count += 1;
            }
            let ms = t0.elapsed().as_secs_f64() * 1000.0 / count as f64;
            println!("song cover decoded {count} frames at {:.1} ms/frame ({:?} target)", ms, loop_dec.frame_time());
            assert!(rgba.iter().any(|&b| b != 0 && b != 255));
            let _ = std::fs::remove_file(&dest);

            let editorial = natki_core::moving_covers::lookup_artist_editorial(&http, "Billie Eilish").await.expect("billie eilish editorial");
            let art_url = editorial.preferred_video().expect("billie eilish motion video");
            assert!(editorial.preview_frame.is_some(), "should include preview frame");
            let adest = std::env::temp_dir().join("natki_live_artist_test.mp4");
            let _ = std::fs::remove_file(&adest);
            let aplayable = video::download_mp4(&http, art_url, &adest, 540, 12.0).await.expect("download artist mp4");
            assert!(aplayable, "artist mp4 should parse for pure rust h.264");
            let mut aloop = PureH264Loop::open(&adest).expect("open pure h264 artist");
            let t1 = Instant::now();
            let mut argba = vec![0u8; 960 * 540 * 4];
            let mut acount = 0;
            for _ in 0..10 {
                let frame = aloop.next_frame().expect("decode artist frame");
                video::yuv_to_rgba_cover(&frame, 960, 540, &mut argba);
                acount += 1;
            }
            let ams = t1.elapsed().as_secs_f64() * 1000.0 / acount as f64;
            println!("artist banner decoded {acount} frames at {:.1} ms/frame ({:?} target)", ams, aloop.frame_time());
            assert!(argba.iter().any(|&b| b != 0 && b != 255));
            let _ = std::fs::remove_file(&adest);
        });
    }
}
