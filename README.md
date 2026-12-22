<div align="center">

  <img src="native/assets/app-icons/icon.png" width="128" height="128" alt="Mochy icon"/>

  <h1>Mochy Desktop</h1>

  <sub>GPU-native music player — actively maintained fork of <a href="https://github.com/ryukeicii/Mochy-Desktop">ryukeicii/Mochy-Desktop</a></sub>
  <br/><br/>

<p align="center">
  <a href="https://github.com/kan-ckm/Mochy-Desktop/releases">
    <img src="https://shieldcn.dev/github/downloads/kan-ckm/Mochy-Desktop.svg?mode=dark&radius=999&font=geist&split=true&height=28&fontSize=13&labelColor=1e1e2e&labelTextColor=ffffff&color=313244&valueColor=ffffff&logoColor=fab387" alt="Downloads">
  </a>
  <a href="https://github.com/kan-ckm/Mochy-Desktop/stargazers">
    <img src="https://shieldcn.dev/github/stars/kan-ckm/Mochy-Desktop.svg?mode=dark&radius=999&font=geist&split=true&height=28&fontSize=13&labelColor=1e1e2e&labelTextColor=ffffff&color=313244&valueColor=ffffff&logoColor=f9e2af" alt="Stars">
  </a>
  <a href="https://github.com/kan-ckm/Mochy-Desktop/releases/latest">
    <img src="https://shieldcn.dev/github/release/kan-ckm/Mochy-Desktop.svg?mode=dark&radius=999&font=geist&split=true&height=28&fontSize=13&labelColor=1e1e2e&labelTextColor=ffffff&color=313244&valueColor=ffffff&logoColor=cba6f7" alt="Release">
  </a>
  <a href="#install">
    <img src="https://shieldcn.dev/badge/Desktop-Windows%20%C2%B7%20Linux-313244.svg?mode=dark&radius=999&font=geist&split=true&height=28&fontSize=13&labelColor=1e1e2e&labelTextColor=ffffff&color=313244&valueColor=ffffff&logoColor=94e2d5" alt="Windows and Linux">
  </a>
  <a href="https://github.com/realidkroo/mochy-music">
    <img src="https://shieldcn.dev/badge/Android-Get%20the%20app-313244.svg?mode=dark&radius=999&font=geist&split=true&height=28&fontSize=13&labelColor=1e1e2e&labelTextColor=ffffff&color=313244&valueColor=ffffff&logo=android&logoColor=a6e3a1" alt="Mochy for Android">
  </a>
  <a href="https://discord.gg/4DAafDMxZb">
    <img src="https://shieldcn.dev/badge/Discord-Join%20Server-313244.svg?mode=dark&radius=999&font=geist&split=true&height=28&fontSize=13&labelColor=1e1e2e&labelTextColor=ffffff&color=313244&valueColor=ffffff&logo=discord&logoColor=b4befe" alt="Mochy's Bar">
  </a>
</p>
</div>

> [!NOTE]
> This is an actively maintained fork of **[ryukeicii/Mochy-Desktop](https://github.com/ryukeicii/Mochy-Desktop)** (`kan-ckm/Mochy-Desktop`), released under **GPL-3.0**. In-app updates and release packages come directly from this repository.

---

## Highlights in this fork

- **Offline downloads with self-healing:** Download individual songs, playlists/albums, or your entire library (**Download all** in Library or Settings → Storage) straight into a user-managed folder. Mochy maps `video_id → file` internally, embeds `lofty` metadata safely (verified with Symphonia before commit, skipped for `.webm`), and auto-recovers renamed or moved files using 3 layers: Unix `(dev, inode)`, embedded `mochy:id` tag, and a lightweight 64 KiB head/tail SHA-256 fingerprint. Deleting a file removes its index entry instead of silently re-downloading.
- **Floating download progress bar & rate-limit safety:** Compact glass progress card showing active tracks, bytes downloaded, `%`, overall batch progress, expandable queue with per-track cancel, polite `1.6s` inter-track batch pacing, and a 3-consecutive-error circuit breaker (with raw YouTube error logging to `mochy.log`).
- **Offline artwork & Offline Mode Home:** Cached covers (`offline/covers/`, preferred `544px`) and embedded pictures load instantaneously across URL size variants with zero network calls. When offline, the Home tab switches to **Offline mode** with **Play offline**, **Shuffle**, and shelves for *Ready offline*, *Downloaded*, *Local music*, and *Your playlists*.
- **3-state Repeat Mode (`Off → All → One`):** Instant in-RAM replay and post-EOF seeking without re-fetching from the network, reused FFT resampler buffers, and proper vector `repeatOne` icon.
- **UI & transition polish:** Opaque desktop backdrop during playlist/album transitions and aligned card-morph transforms when `main` is inset by the sidebar.
- **Streamlined Releases:** GitHub Actions publishes packages for **Windows x64** and **popular Linux distros** (`.tar.gz`, `.deb`, `.rpm`, `.pkg.tar.zst`) with clean container checks on Debian, Ubuntu, Fedora, and Arch.

---

## Install

1. Open the [latest release](https://github.com/kan-ckm/Mochy-Desktop/releases/latest).
2. Download the package for your system:

| Your computer | Download |
|---|---|
| **Windows 10 or 11 (x64)** | `Mochy-<version>-win64-setup.exe` *(recommended installer — adds Start Menu & Windows Search shortcut)*, `Mochy-<version>-win64.exe` *(portable)*, or `Mochy-<version>-windows-x64.zip` *(used by in-app updater)* |
| **Debian, Ubuntu, Mint, Pop!_OS** | `mochy_<version>_amd64.deb` |
| **Fedora, Nobara** | `mochy-<version>-1.x86_64.rpm` |
| **Arch, EndeavourOS, Manjaro, CachyOS** | `mochy-<version>-1-x86_64.pkg.tar.zst` |
| **Any other Linux (x64)** | `Mochy-<version>-linux-x64.tar.gz` (used by in-app updater) |
| **macOS / Linux on ARM** | Build it yourself — see [How to build it yourself](#how-to-build-it-yourself) |

On Linux, install `.deb`, `.rpm`, or `.pkg.tar.zst` with your package manager (or unpack `.tar.gz` into `~/.local/bin`). Distro packages are updated through your package manager; standalone builds (`windows-x64.zip` / `linux-x64.tar.gz`) can check and update via **Settings → Advanced → Updates**.

> [!TIP]
> Only download builds from the [releases page of this repository](https://github.com/kan-ckm/Mochy-Desktop/releases).

### Where files & data are stored

| What | Linux | Windows |
|---|---|---|
| **Offline downloads** *(configurable in Settings → Storage)* | `~/Music/Mochy/Downloads` | `C:\Users\<You>\Music\Mochy\Downloads` |
| **Songs copied from phone (Mochy Link)** | `~/Music/Mochy` | `C:\Users\<You>\Music\Mochy` |
| **App data, `OfflineIndex.json`, cached covers & `mochy.log`** | `~/.local/share/Mochy` | `%APPDATA%\Mochy` |

*(On Windows, `dirs::audio_dir()` resolves to your Music folder and `dirs::data_dir()` resolves to `%APPDATA%`.)*

### Animated covers need ffmpeg

Animated album covers are decoded with `ffmpeg`. Without it, covers stay static and everything else works normally.

| System | Command |
|---|---|
| Windows | `winget install ffmpeg` |
| Linux | Your distro's `ffmpeg` package (e.g. `sudo apt install ffmpeg`, `sudo pacman -S ffmpeg`) |
| macOS | `brew install ffmpeg` |

---

## FAQ

**Q: Do I need the phone app?**

A: No — Mochy Desktop works standalone. If you use Mochy on Android, pair them in **Settings → Device integration** to sync and stream between devices.

**Q: Windows says it protected my PC**

A: The builds aren't signed with a paid certificate. Click **More info**, then **Run anyway**.

**Q: The window doesn't open on Linux**

A: Mochy renders with Vulkan, so make sure your Vulkan driver is installed (`mesa-vulkan-drivers` / `vulkan-radeon` / `vulkan-intel`, or the proprietary NVIDIA driver). If Wayland misbehaves on your compositor, try `WAYLAND_DISPLAY= mochy` to test under XWayland.

**Q: Why did a large offline download batch pause automatically?**

A: YouTube may temporarily rate-limit rapid requests with a bot check (`LOGIN_REQUIRED`). Mochy paces batch downloads (`1.6s` per track) and automatically pauses after 3 consecutive errors; wait a while and try again. Check `mochy.log` for the raw reason.

**Q: Where's my data?**

A: Stored locally in `~/.local/share/Mochy` (Linux) or `%APPDATA%\Mochy` (Windows). There is no central Mochy server or telemetry.

---

## How to build it yourself

### What you need

- [Rust](https://rustup.rs) (latest stable)
- ~10 GB free disk space for the initial build
- **Windows:** [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with **Desktop development with C++**
- **Linux:** distro build libraries listed below

### Clone & run

```bash
git clone https://github.com/kan-ckm/Mochy-Desktop.git
cd Mochy-Desktop/native
cargo run --release
```

Release binaries land in `native/target/release/mochy-native` (`mochy-native.exe` on Windows) and `native/target/release/mochy-mcp`.

### Building on Linux

**Debian, Ubuntu, Linux Mint, Pop!_OS**

```bash
sudo apt update && sudo apt install -y \
  build-essential pkg-config \
  libasound2-dev libfontconfig1-dev libxkbcommon-dev libwayland-dev \
  libx11-dev libxcursor-dev libxrandr-dev libxi-dev libvulkan-dev
```

**Fedora, Nobara and other RHEL-based distros**

```bash
sudo dnf install -y \
  gcc gcc-c++ make pkgconf-pkg-config \
  alsa-lib-devel fontconfig-devel libxkbcommon-devel wayland-devel \
  libX11-devel libXcursor-devel libXrandr-devel libXi-devel vulkan-loader-devel
```

**Arch, EndeavourOS, Manjaro, CachyOS**

```bash
sudo pacman -S --needed \
  base-devel pkgconf \
  alsa-lib fontconfig libxkbcommon wayland \
  libx11 libxcursor libxrandr libxi vulkan-icd-loader vulkan-headers
```

**openSUSE Tumbleweed and Leap**

```bash
sudo zypper install -y \
  gcc gcc-c++ make pkg-config \
  alsa-devel fontconfig-devel libxkbcommon-devel wayland-devel \
  libX11-devel libXcursor-devel libXrandr-devel libXi-devel vulkan-devel
```

Build and install into `~/.local/bin` (with desktop entry, no `sudo` required):

```bash
./scripts/install-local.sh              # build release and install
./scripts/install-local.sh --skip-build # install existing release binary
./scripts/install-local.sh --dev        # build & install debug binary
```

### Optional keys

Mochy builds and runs without these; users can enter their own under **Settings → Integrations**. To bake them in at build time (or configure them as GitHub Actions secrets):

```bash
export LASTFM_API_KEY=...
export LASTFM_SECRET=...
export DISCORD_CLIENT_ID=...
```

Never commit your keys.

### Verification & internal docs

```bash
cargo check --manifest-path native/Cargo.toml
cargo test --manifest-path core/Cargo.toml
cargo test --manifest-path native/Cargo.toml --lib
```

See [docs/README.md](./docs/README.md) and [docs/DEVELOPMENT.md](./docs/DEVELOPMENT.md) for architecture notes, testing checklists, upstream sync steps, and the GitHub Actions release pipeline.

---

## Contributing & Issues

- Found a bug or idea in this fork? Open an issue at [kan-ckm/Mochy-Desktop/issues](https://github.com/kan-ckm/Mochy-Desktop/issues) with your version, OS/distro, steps to reproduce, and relevant lines from `mochy.log`.
- Contributions are welcome — keep PRs focused, follow existing conventions, and run `cargo check` / `cargo test` before submitting.

---

## Disclaimer

Mochy is an independent, unofficial project made for personal and educational use. It is provided as is, without warranty of any kind.

- Mochy is fully open source (GPL-3.0) and is not monetized.
- Please respect artists, musicians, and content creators — consider supporting them via YouTube Premium or Apple Music.
- It is **not affiliated with, endorsed by, or sponsored by** YouTube, YouTube Music, Google, Apple, Last.fm, ListenBrainz, Discord, or any third-party service it connects to.
- You are responsible for how you use the app, including third-party terms of service and copyright laws where you live.

---

## Credits & License

Licensed under **GPL-3.0** — see [LICENSE](./LICENSE).

This fork builds directly on the work of:

- **[ryukeicii/Mochy-Desktop](https://github.com/ryukeicii/Mochy-Desktop)**, the upstream desktop project.
- **[Mochy Music](https://github.com/realidkroo/mochy-music)**, the Android app where the design, transport animations, and Mochy Link protocol originated.

### Open-source libraries

- **[AutoEq](https://github.com/jaakkopasanen/AutoEq)** ([Web](https://autoeq.app)), headphone equalizer profiles.
- **[Inter](https://github.com/rsms/inter)** by [rsms](https://github.com/rsms), the typeface.
- **[wgpu](https://github.com/gfx-rs/wgpu)**, GPU rendering on DirectX 12, Vulkan, and Metal.
- **[winit](https://github.com/rust-windowing/winit)**, windowing and input.
- **[cosmic-text](https://github.com/pop-os/cosmic-text)**, text shaping and font fallback.
- **[taffy](https://github.com/DioxusLabs/taffy)**, flexbox and grid layout.
- **[Symphonia](https://github.com/pdeljanov/Symphonia)** and **[cpal](https://github.com/RustAudio/cpal)**, audio decoding and playback.
- **[resvg](https://github.com/linebender/resvg)**, SVG icon rendering.
- **[Lindera](https://github.com/lindera/lindera)**, Japanese lyric readings.
- **[Tokio](https://github.com/tokio-rs/tokio)** and **[reqwest](https://github.com/seanmonstar/reqwest)**, async runtime and HTTP client.
- **[lofty](https://github.com/Serial-ATA/lofty-rs)**, audio tag and embedded artwork handling.
- **[rusqlite](https://github.com/rusqlite/rusqlite)**, reading synced phone databases.
- **[mdns-sd](https://github.com/keepsimple1/mdns-sd)** and **[ring](https://github.com/briansmith/ring)**, LAN discovery, pairing, and SHA-256 fingerprinting.

### Open-source lyrics APIs

- **Better Lyrics API** by [Boidushya](https://github.com/boidushya) ([repo](https://github.com/better-lyrics/api))
- **LyricsPlus** by [Ibra Al Tabian](https://github.com/ibratabian17) ([repo](https://github.com/ibratabian17/LyricsPlus))
- **SimpMusic Lyrics** by [maxrave-dev](https://github.com/maxrave-dev) ([repo](https://github.com/maxrave-dev/SimpMusic))
- **LRCLIB** by [tranxuanthang](https://github.com/tranxuanthang) ([repo](https://github.com/tranxuanthang/lrclib) / [Web](https://lrclib.net/))
- **Unison Lyrics** ([repo](https://github.com/better-lyrics/unison))
- **lrc.red** ([Web](https://lrc.red))
