<div align="center">

  <img src="native/assets/app-icons/icon.png" width="120" height="120" alt="Natki icon"/>

  <h1>Natki</h1>

  <p><strong>An independent GPU-native desktop music player built with Rust &amp; wgpu</strong></p>

  <p align="center">
    <a href="https://github.com/kan-ckm/Natki/releases">
      <img src="https://shieldcn.dev/github/downloads/kan-ckm/Natki.svg?mode=dark&radius=999&font=geist&split=true&height=28&fontSize=13&labelColor=1e1e2e&labelTextColor=ffffff&color=313244&valueColor=ffffff&logoColor=fab387" alt="Downloads">
    </a>
    <a href="https://github.com/kan-ckm/Natki/stargazers">
      <img src="https://shieldcn.dev/github/stars/kan-ckm/Natki.svg?mode=dark&radius=999&font=geist&split=true&height=28&fontSize=13&labelColor=1e1e2e&labelTextColor=ffffff&color=313244&valueColor=ffffff&logoColor=f9e2af" alt="Stars">
    </a>
    <a href="https://github.com/kan-ckm/Natki/releases/latest">
      <img src="https://shieldcn.dev/github/release/kan-ckm/Natki.svg?mode=dark&radius=999&font=geist&split=true&height=28&fontSize=13&labelColor=1e1e2e&labelTextColor=ffffff&color=313244&valueColor=ffffff&logoColor=cba6f7" alt="Latest Release">
    </a>
    <a href="#install">
      <img src="https://shieldcn.dev/badge/Platform-Windows%20%C2%B7%20Linux-313244.svg?mode=dark&radius=999&font=geist&split=true&height=28&fontSize=13&labelColor=1e1e2e&labelTextColor=ffffff&color=313244&valueColor=ffffff&logoColor=94e2d5" alt="Windows and Linux">
    </a>
    <a href="./LICENSE">
      <img src="https://shieldcn.dev/badge/License-GPL--3.0-313244.svg?mode=dark&radius=999&font=geist&split=true&height=28&fontSize=13&labelColor=1e1e2e&labelTextColor=ffffff&color=313244&valueColor=ffffff&logoColor=a6e3a1" alt="GPL-3.0 License">
    </a>
  </p>

  <p>
    <a href="#features">Features</a> ·
    <a href="#install">Install</a> ·
    <a href="#faq">FAQ</a> ·
    <a href="#build-from-source">Build</a> ·
    <a href="#credits--license">Credits</a>
  </p>

</div>

---

Natki is a fast, distraction-free desktop music player rendered natively on the GPU — no Electron, no embedded browser chrome. It started from the open-source codebase of **[Mochy Desktop](https://github.com/ryukeicii/Mochy-Desktop)** and is now developed independently in its own direction under **GPL-3.0**, with its own releases, updater, offline-first architecture, and multi-service sync workflow.

> [!NOTE]
> All data, libraries, caches, and credentials stay local on your machine (`~/.local/share/Natki` on Linux, `%APPDATA%\Natki` on Windows). There is no central Natki server or telemetry.

<p align="center">
  <img src="native/assets/img_readme/natki-collage.png" width="100%" alt="Natki — Home, Full Player with synced lyrics, Focus timer, and Audio Lab"/>
</p>

---

## Features

### Offline-First Listening
- **Self-healing offline downloads:** Save individual tracks, playlists, albums, or your whole library (**Download all**) into a normal user-managed folder. Natki maps `video_id → file` internally, writes safe `lofty` metadata tags (verified before commit), and automatically recovers renamed or moved files via Unix `(dev, inode)`, embedded `natki:id` tags, and a 64 KiB head/tail SHA-256 fingerprint.
- **Offline Mode & cached artwork:** Covers are cached locally (`offline/covers/`) and loaded with zero network requests when offline. When disconnected, Home switches to **Offline mode** with **Play offline**, **Shuffle**, and shelves for *Ready offline*, *Downloaded*, *Local music*, and *Your playlists*.
- **Smart Downloads & Local Music:** Optional background **Smart Downloads** caches recent/liked tracks into a separate managed folder (`offline/smart/`) with configurable song/size caps and automatic eviction — never touching manual downloads. **Local Music** indexes folders or loose files (`FLAC`, `MP3`, `M4A`, `ALAC`, `WAV`, `OGG`, `Opus`) in place without copying.
- **Smart download queue:** Floating glass progress bar showing active downloads, bytes, `%`, batch progress, expandable queue with per-track cancel, polite `2.4–3.4s` jittered inter-track pacing, and an automatic pause after repeated YouTube rate-limit errors.

### Sync & Library Management
- **Spotify, Apple Music & YouTube Music Sync:** Sign in through an isolated embedded WebView helper (0 MB RAM when idle), browse cached playlists with cover art and search, import public links or XML/CSV/JSON files, and match tracks via a 5-tier YouTube Music matcher with undo and live cross-view updates.
- **Save external playlists & albums:** Bookmark YouTube Music playlists and albums with custom cover art, pin favorites, filter by platform source (`All`, `Local`, `YouTube Music`, `Spotify`, `Apple Music`, `From devices`, `Pinned`, `Albums`), reverse sort (`↑`/`↓`), and reorder songs with hold-to-lift drag & drop.
- **Follow Artists & Local Release Radar:** Follow and pin artists locally (included in Backup v2 `Merge` / `Replace`), browse them in **Library → Artists** with search, sort, smart suggestions, and `Ctrl+K` quick jump, import followed artists from **YouTube Music** and **Spotify**, and get quiet background checks for new releases with a **New releases** shelf and unseen badges.

### Playback, Lyrics & Desktop Polish
- **Instant replay, resilience & fallback:** 3-state Repeat Mode (`Off → All → One`) with in-RAM replay and post-EOF seeking without re-downloading. Automatically searches for an official Audio (`ATV`) companion when a video stream is unavailable, recovers mid-stream drops, supports `Auto / IPv4 / IPv6` auto-flip/pinning and `HTTP / SOCKS5` proxy, and keeps optional YouTube account playback + built-in PoToken opt-in (off by default, suggested if both IPv4 & IPv6 are blocked).
- **Floating Miniplayer, Focus Mode & Insights:** Dual-window **Miniplayer (PiP)** (`Ctrl+M`) with synced lyrics & queue drawer, **Focus / Study Mode** with Pomodoro timer and audio-reactive FFT spectrum visualizer, **Personal Music Desk** Home, **Listening Insights** dashboard with `4:5` PNG Recap export, dynamic theming, and **Command Palette (`Ctrl+K`)**.
- **Lyrics & local `.lrc`:** Multi-provider synced lyrics with custom modules support, Japanese/Chinese/Korean Hangul romanization, improved YouTube title cleanup, and per-song **Import `.lrc` / `.txt`**, **URL import**, and **clipboard paste** (with optional Natki Link v2 sync across devices).
- **Native feel & localization:** Smooth GPU transitions on Vulkan / DirectX 12, system tray & MPRIS / SMTC media controls, full **English** and **Tiếng Việt** interface, plus proper multilingual IME input support.

---

## Install

Download the latest build from [github.com/kan-ckm/Natki/releases/latest](https://github.com/kan-ckm/Natki/releases/latest):

| Platform | Package |
|---|---|
| **Windows 10 / 11 (x64)** | `Natki-<version>-win64-setup.exe` *(recommended installer — Start Menu & Windows Search shortcut)*, `Natki-<version>-win64.exe` *(portable)*, or `Natki-<version>-windows-x64.zip` *(auto-updater asset)* |
| **Debian / Ubuntu / Mint / Pop!_OS** | `natki_<version>_amd64.deb` |
| **Fedora / Nobara** | `natki-<version>-1.x86_64.rpm` |
| **Arch / EndeavourOS / Manjaro / CachyOS** | `natki-<version>-1-x86_64.pkg.tar.zst` |
| **Other Linux (x64)** | `Natki-<version>-linux-x64.tar.gz` *(auto-updater asset)* |
| **macOS / Linux ARM** | Build from source — see [Build from source](#build-from-source) |

Standalone builds (`windows-x64.zip`, `linux-x64.tar.gz`) update automatically via **Settings → Advanced → Updates**. Distro packages (`.deb`, `.rpm`, `.pkg.tar.zst`) are detected automatically and display package-manager update guidance instead of overwriting `/usr/bin`.

### Where data is stored

| Data | Linux | Windows |
|---|---|---|
| **Offline downloads** *(configurable in Settings → Storage)* | `~/Music/Natki/Downloads` | `C:\Users\<You>\Music\Natki\Downloads` |
| **App data, `Library.json`, `OfflineIndex.json`, covers & `natki.log`** | `~/.local/share/Natki` | `%APPDATA%\Natki` |

### Animated covers (optional)

Animated album covers use `ffmpeg`. Without it, covers remain static and everything else works normally:
- **Windows:** `winget install ffmpeg`
- **Linux:** Install your distro's `ffmpeg` package (`sudo apt install ffmpeg`, `sudo pacman -S ffmpeg`, etc.)
- **macOS:** `brew install ffmpeg`

---

## FAQ

- **Do I need a companion phone app?**  
  No — Natki is a standalone desktop player. Its LAN pairing protocol (**Natki Link**) is decoupled from legacy Mochy identifiers so a standalone Natki mobile app can be developed independently.
- **Windows SmartScreen warning?**  
  Builds are not signed with a paid certificate. Click **More info → Run anyway**.
- **Window fails to open on Linux?**  
  Ensure Vulkan drivers are installed (`mesa-vulkan-drivers` / `vulkan-radeon` / `vulkan-intel` or proprietary NVIDIA). On Wayland compositors with issues, try `WAYLAND_DISPLAY= natki` to fall back to XWayland.
- **Large offline download batch paused?**  
  YouTube may temporarily throttle rapid requests (`LOGIN_REQUIRED`). Natki paces requests and pauses after 3 consecutive errors; check `natki.log` for details and resume later.

---

## Build from Source

### Prerequisites

- [Rust](https://rustup.rs) (latest stable) and ~10 GB free disk space
- **Windows:** [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) (*Desktop development with C++*)
- **Linux:** system development libraries below

<details>
<summary><strong>Linux build dependencies</strong></summary>

**Debian / Ubuntu / Mint / Pop!_OS**
```bash
sudo apt update && sudo apt install -y \
  build-essential pkg-config \
  libasound2-dev libfontconfig1-dev libxkbcommon-dev libwayland-dev \
  libx11-dev libxcursor-dev libxrandr-dev libxi-dev libvulkan-dev \
  libwebkit2gtk-4.1-dev libgtk-3-dev
```

**Fedora / Nobara**
```bash
sudo dnf install -y \
  gcc gcc-c++ make pkgconf-pkg-config \
  alsa-lib-devel fontconfig-devel libxkbcommon-devel wayland-devel \
  libX11-devel libXcursor-devel libXrandr-devel libXi-devel vulkan-loader-devel \
  webkit2gtk4.1-devel gtk3-devel
```

**Arch / EndeavourOS / Manjaro / CachyOS**
```bash
sudo pacman -S --needed \
  base-devel pkgconf \
  alsa-lib fontconfig libxkbcommon wayland \
  libx11 libxcursor libxrandr libxi vulkan-icd-loader vulkan-headers \
  webkit2gtk-4.1 gtk3
```

**openSUSE Tumbleweed / Leap**
```bash
sudo zypper install -y \
  gcc gcc-c++ make pkg-config \
  alsa-devel fontconfig-devel libxkbcommon-devel wayland-devel \
  libX11-devel libXcursor-devel libXrandr-devel libXi-devel vulkan-devel \
  webkit2gtk3-devel gtk3-devel
```

</details>

### Clone, build & test

```bash
git clone https://github.com/kan-ckm/Natki.git
cd Natki

# Run directly
cargo run --release --manifest-path native/Cargo.toml

# Install into ~/.local/bin (no sudo required, Linux)
./scripts/install-local.sh

# Check & run tests
cargo check --manifest-path native/Cargo.toml
cargo test --manifest-path core/Cargo.toml
cargo test --manifest-path native/Cargo.toml --lib
```

Optional build-time integration keys (also configurable inside **Settings → Integrations** — never commit keys):

```bash
export LASTFM_API_KEY=...
export LASTFM_SECRET=...
export DISCORD_CLIENT_ID=...
```

---

## Contributing & Disclaimer

- Report bugs or feature ideas at [kan-ckm/Natki/issues](https://github.com/kan-ckm/Natki/issues) (include version, OS/distro, steps, and relevant lines from `natki.log`).
- Natki is open source (GPL-3.0), non-monetized, and provided as is without warranty. It is **not affiliated with, endorsed by, or sponsored by** YouTube, Google, Spotify, Apple, Last.fm, ListenBrainz, or Discord.

---

## Credits & License

Licensed under **GPL-3.0** — see [LICENSE](./LICENSE).

### Original Codebase & Heritage

While Natki is now evolving independently in its own direction, its foundational codebase originates from:

- **[ryukeicii/Mochy-Desktop](https://github.com/ryukeicii/Mochy-Desktop)** — the original desktop codebase Natki was built upon.
- **[Mochy Music](https://github.com/realidkroo/mochy-music)** — the Android project where the initial design concepts, transport animations, and legacy Mochy Link protocol originated.

### Open-Source Libraries & Lyrics APIs

- **Core stack:** [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit), [wry](https://github.com/tauri-apps/wry), [tao](https://github.com/tauri-apps/tao), [cosmic-text](https://github.com/pop-os/cosmic-text), [taffy](https://github.com/DioxusLabs/taffy), [Symphonia](https://github.com/pdeljanov/Symphonia), [cpal](https://github.com/RustAudio/cpal), [Tokio](https://github.com/tokio-rs/tokio), [reqwest](https://github.com/seanmonstar/reqwest), [boa_engine](https://github.com/boa-dev/boa), [resvg](https://github.com/linebender/resvg), [lofty](https://github.com/Serial-ATA/lofty-rs), [Lindera](https://github.com/lindera/lindera), [rusqlite](https://github.com/rusqlite/rusqlite), [mdns-sd](https://github.com/keepsimple1/mdns-sd), [ring](https://github.com/briansmith/ring), [AutoEq](https://github.com/jaakkopasanen/AutoEq), [Inter](https://github.com/rsms/inter).
- **Lyrics APIs:** [Better Lyrics API](https://github.com/better-lyrics/api), [LyricsPlus](https://github.com/ibratabian17/LyricsPlus), [SimpMusic Lyrics](https://github.com/maxrave-dev/SimpMusic), [LRCLIB](https://github.com/tranxuanthang/lrclib), [Unison Lyrics](https://github.com/better-lyrics/unison), [lrc.red](https://lrc.red).
