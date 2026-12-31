#!/usr/bin/env bash
# builds natki for linux, with optional dependency install and local desktop setup

set -euo pipefail

INSTALL_DEPS=false
INSTALL_APP=false

for arg in "$@"; do
  case "$arg" in
    --deps)
      INSTALL_DEPS=true
      ;;
    --install)
      INSTALL_APP=true
      ;;
    -h|--help)
      echo "Usage: $0 [--deps] [--install]"
      echo "  --deps     Install system build packages for your distro"
      echo "  --install  Copy the built binary, icon, and desktop entry into ~/.local"
      exit 0
      ;;
    *)
      echo "Unknown option: $arg" >&2
      echo "Usage: $0 [--deps] [--install]" >&2
      exit 1
      ;;
  esac
done

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO_ROOT"

install_deps() {
  local sudo_cmd=""
  if [ "$(id -u)" -ne 0 ]; then
    sudo_cmd="sudo"
  fi

  if command -v apt-get >/dev/null 2>&1; then
    echo "Installing build dependencies with apt..."
    $sudo_cmd apt-get update
    $sudo_cmd apt-get install -y \
      build-essential pkg-config \
      libasound2-dev libfontconfig1-dev libxkbcommon-dev libwayland-dev \
      libx11-dev libxcursor-dev libxrandr-dev libxi-dev libvulkan-dev \
      libwebkit2gtk-4.1-dev libgtk-3-dev
  elif command -v dnf >/dev/null 2>&1; then
    echo "Installing build dependencies with dnf..."
    $sudo_cmd dnf install -y \
      gcc gcc-c++ make pkgconf-pkg-config \
      alsa-lib-devel fontconfig-devel libxkbcommon-devel wayland-devel \
      libX11-devel libXcursor-devel libXrandr-devel libXi-devel vulkan-loader-devel \
      webkit2gtk4.1-devel gtk3-devel
  elif command -v pacman >/dev/null 2>&1; then
    echo "Installing build dependencies with pacman..."
    $sudo_cmd pacman -S --needed --noconfirm \
      base-devel pkgconf \
      alsa-lib fontconfig libxkbcommon wayland \
      libx11 libxcursor libxrandr libxi vulkan-icd-loader vulkan-headers \
      webkit2gtk-4.1 gtk3
  elif command -v zypper >/dev/null 2>&1; then
    echo "Installing build dependencies with zypper..."
    $sudo_cmd zypper install -y \
      gcc gcc-c++ make pkg-config \
      alsa-devel fontconfig-devel libxkbcommon-devel wayland-devel \
      libX11-devel libXcursor-devel libXrandr-devel libXi-devel vulkan-devel \
      webkit2gtk3-devel gtk3-devel
  else
    echo "Couldn't find apt, dnf, pacman, or zypper. Install the build packages listed in README.md by hand." >&2
    exit 1
  fi
}

install_app() {
  local bin_src="native/target/release/natki-native"
  local icon_src="native/assets/app-icons/icon.png"
  local bin_dir="$HOME/.local/bin"
  local apps_dir="$HOME/.local/share/applications"
  local icons_dir="$HOME/.local/share/icons/hicolor/512x512/apps"

  if [ ! -f "$bin_src" ]; then
    echo "Built binary not found at $bin_src" >&2
    exit 1
  fi

  mkdir -p "$bin_dir" "$apps_dir" "$icons_dir"
  install -m 755 "$bin_src" "$bin_dir/natki"
  cp "$icon_src" "$icons_dir/natki.png"

  cat > "$apps_dir/natki.desktop" <<EOF
[Desktop Entry]
Name=Natki
Comment=Native desktop music player
Exec=${bin_dir}/natki
Icon=natki
Terminal=false
Type=Application
Categories=AudioVideo;Audio;Music;Player;
StartupWMClass=natki
EOF

  # refresh launcher caches when the desktop tools are available
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$apps_dir" 2>/dev/null || true
  fi
  if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
  fi

  echo "Installed Natki to $bin_dir/natki"
  case ":$PATH:" in
    *":$bin_dir:"*) ;;
    *)
      echo "Add $bin_dir to your PATH to launch Natki from a terminal."
      ;;
  esac
}

if [ "$INSTALL_DEPS" = true ]; then
  install_deps
fi

# Optional build-time integration keys kept outside the repo; never echoed.
if [ -f "$HOME/.natki-keys.env" ]; then
  set -a
  # shellcheck disable=SC1091
  . "$HOME/.natki-keys.env"
  set +a
fi

if ! command -v cargo >/dev/null 2>&1; then
  echo "Cargo wasn't found. Install Rust from https://rustup.rs and try again." >&2
  exit 1
fi

ARCH="$(uname -m)"
echo "Building Natki release binary for $ARCH..."
cargo build --release --manifest-path native/Cargo.toml

if [ "$INSTALL_APP" = true ]; then
  install_app
else
  echo "Built native/target/release/natki-native"
fi
