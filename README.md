<div align="center">

  <img src="native/assets/app-icons/icon.png" width="112" height="112" alt="Natki icon"/>

  <h1>Natki</h1>

  <p><strong>A fast, GPU-native desktop music player built with Rust &amp; wgpu</strong></p>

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
    <a href="#build-from-source">Build</a> ·
    <a href="#credits--license">Credits</a>
  </p>

</div>

---

Natki is a lightweight desktop music player rendered directly on the GPU — no Electron, no bundled browser UI. All libraries, caches, and settings stay local on your machine (`~/.local/share/Natki` on Linux, `%APPDATA%\Natki` on Windows), with no central server or telemetry.

> [!WARNING]
> The use of Natki to access YouTube Music may violate YouTube's Terms of Service.
>
> YouTube Music is region-restricted. If the service is unavailable in your region, you need a VPN or proxy in a supported region to use the app. Changing your DNS can bypass some blocks.

<p align="center">
  <img src="native/assets/img_readme/natki-collage.png" width="100%" alt="Natki: Home, the full player with synced lyrics, pinned playlists, and Audio Lab"/>
</p>

---

## Features

- **Local & Self-Hosted Libraries:** Index local folders (`FLAC`, `MP3`, `M4A`, `ALAC`, `WAV`, `OGG`, `Opus`) in place without copying. Connect your own **OpenSubsonic** (Navidrome, Gonic, LMS, Ampache, Funkwhale), **Jellyfin**, or **Emby** servers with direct play, optional transcoding, and isolated server credentials (`0600` on Unix).
- **Library & Portability:** Playlists, liked songs, followed artists with release checks, drag-and-drop ordering, standard file import/export (`CSV`, `JSON`, `XML`), local offline caching, and selective **Backup & Restore v2** (`Merge` / `Replace` with safety snapshots).
- **Audio Lab:** Real-time DSP built for low overhead — `20-band Parametric EQ` with **AutoEq** profiles, BS2B headphone crossfeed, Reverb & 8D audio, look-ahead peak limiter, ReplayGain (`Track` / `Album`), Skip Silence, logarithmic Volume Curve, and pause/skip Transport FX.
- **Synced Lyrics:** Embedded tag and `.lrc` / `.txt` lyrics support, vocal timing alignment with one-tap Undo, and offline CJK / Hangul romanization.
- **Native Desktop UX:** Smooth `wgpu` interface (Vulkan / DirectX 12, OpenGL on older Linux GPUs), adaptive Home Hero Banner, **Miniplayer (PiP)** (`Ctrl+M`), **Focus Mode** with Pomodoro & FFT visualizer, **Listening Insights** (`4:5` PNG export), **Command Palette** (`Ctrl+K`), crisp **UI Zoom** (`Ctrl++` / `Ctrl+-` / `Ctrl+0`), MPRIS / SMTC / tray controls, and **English / Tiếng Việt / Deutsch / 繁體中文** localization.

---

## Install

Download from [kan-ckm/Natki/releases/latest](https://github.com/kan-ckm/Natki/releases/latest):

| Platform | Package |
|---|---|
| **Windows 10 / 11 (x64)** | `Natki-<version>-win64-setup.exe` |
| **Debian / Ubuntu** | `natki_<version>_amd64.deb` |
| **Fedora / Nobara** | `natki-<version>-1.x86_64.rpm` |
| **Arch / Manjaro / CachyOS** | `natki-<version>-1-x86_64.pkg.tar.zst` |
| **Other Linux (x64)** | `Natki-<version>-linux-x64.tar.gz` |

**Android** is in beta and lives in [`mobile/`](./mobile/README.md), sharing its core with the desktop app.

The Windows installer also gets Microsoft Edge WebView2 when it's missing, and the distro packages bring their own dependencies. From the Linux tarball, unpack it and run `./install.sh`: it asks before installing any missing libraries and puts Natki in `~/.local`.

Windows installer and Linux tarball update via **Settings → Advanced → Updates**. Distro packages show package-manager guidance instead of overwriting `/usr/bin`. Optional animated covers use `ffmpeg`.

---

## Build from Source

Requires stable [Rust](https://rustup.rs) (and Visual Studio Build Tools on Windows).

<details>
<summary><strong>Linux build dependencies</strong></summary>

```bash
# Debian / Ubuntu
sudo apt install -y build-essential pkg-config libasound2-dev libfontconfig1-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxrandr-dev libxi-dev libvulkan-dev libwebkit2gtk-4.1-dev libgtk-3-dev

# Fedora
sudo dnf install -y gcc gcc-c++ make pkgconf-pkg-config alsa-lib-devel fontconfig-devel libxkbcommon-devel wayland-devel libX11-devel libXcursor-devel libXrandr-devel libXi-devel vulkan-loader-devel webkit2gtk4.1-devel gtk3-devel

# Arch Linux
sudo pacman -S --needed base-devel pkgconf alsa-lib fontconfig libxkbcommon wayland libx11 libxcursor libxrandr libxi vulkan-icd-loader vulkan-headers webkit2gtk-4.1 gtk3
```

</details>

```bash
git clone https://github.com/kan-ckm/Natki.git
cd Natki
cargo run --release --manifest-path native/Cargo.toml

# Checks & tests
cargo check --manifest-path native/Cargo.toml
cargo test --manifest-path core/Cargo.toml
cargo test --manifest-path native/Cargo.toml --lib
```

Optional scrobbling/presence integrations accept `LASTFM_API_KEY`, `LASTFM_SECRET`, and `DISCORD_CLIENT_ID` at build time (never commit keys).

---

## Report a Problem

[Open an issue](https://github.com/kan-ckm/Natki/issues/new/choose). The form shows how to find and paste the log:

| Platform | Log |
|---|---|
| **Windows** | `%APPDATA%\Natki\natki.log` |
| **Linux** | `~/.local/share/Natki/natki.log` |
| **Android** | **Settings → Diagnostics → Copy** |

If you have reopened the desktop app since the problem, send `natki.prev.log` instead. Desktop versions after `2.10.0` hide passwords, tokens, IP addresses, and your user folder in the log; read through older logs before posting them.

---

## Disclaimer

Natki is open source (**GPL-3.0**), non-commercial, and provided *as is* without warranty. It is not affiliated with, endorsed by, or sponsored by any third-party service or trademark holder. Users are responsible for ensuring they have the legal right to access, stream, or store any media they use with this software.

## Credits & License

Licensed under **GPL-3.0** — see [LICENSE](./LICENSE).

- **Original codebase:** [ryukeicii/Mochy-Desktop](https://github.com/ryukeicii/Mochy-Desktop) and [Mochy Music](https://github.com/The-Mochy-Projects/Mochy-Music).
- **Core stack:** [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit), [wry](https://github.com/tauri-apps/wry), [tao](https://github.com/tauri-apps/tao), [cosmic-text](https://github.com/pop-os/cosmic-text), [taffy](https://github.com/DioxusLabs/taffy), [Symphonia](https://github.com/pdeljanov/Symphonia), [cpal](https://github.com/RustAudio/cpal), [Tokio](https://github.com/tokio-rs/tokio), [reqwest](https://github.com/seanmonstar/reqwest), [boa_engine](https://github.com/boa-dev/boa), [resvg](https://github.com/linebender/resvg), [lofty](https://github.com/Serial-ATA/lofty-rs), [Lindera](https://github.com/lindera/lindera), [rusqlite](https://github.com/rusqlite/rusqlite), [mdns-sd](https://github.com/keepsimple1/mdns-sd), [ring](https://github.com/briansmith/ring), [UniFFI](https://github.com/mozilla/uniffi-rs), [AutoEq](https://github.com/jaakkopasanen/AutoEq), [Inter](https://github.com/rsms/inter).
