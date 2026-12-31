#!/usr/bin/env bash
# Installs Natki from the Linux tarball for this user, and the system libraries it's missing after asking.
# Shipped as install.sh next to the program. Run it again to update.

set -euo pipefail

YES=false
for arg in "$@"; do
  case "$arg" in
    -y|--yes) YES=true ;;
    -h|--help)
      echo "Usage: ./install.sh [--yes]"
      echo "Installs Natki into ~/.local. --yes installs missing libraries without asking."
      exit 0
      ;;
    *)
      echo "Unknown option: $arg" >&2
      exit 1
      ;;
  esac
done

HERE="$(cd "$(dirname "$0")" && pwd)"
PROGRAM="$HERE/natki"
if [ ! -f "$PROGRAM" ]; then
  echo "The natki program should be next to this script. Unpack the whole archive and try again." >&2
  exit 1
fi

# the first group is linked and natki won't start without it, the second is opened while it runs, so ldd can't see it
missing() {
  ldd "$PROGRAM" 2>&1 | awk '/not found/ { print $1 }'
  local lib known
  known="$(PATH="$PATH:/sbin:/usr/sbin" ldconfig -p 2>/dev/null || true)"
  [ -n "$known" ] || return 0
  for lib in libvulkan.so.1 libxkbcommon.so.0 libxkbcommon-x11.so.0 libwayland-client.so.0 libX11.so.6 libX11-xcb.so.1 libXcursor.so.1 libXrandr.so.2 libXi.so.6; do
    grep -qF "$lib" <<<"$known" || echo "$lib"
  done
}

# the same names the distro packages depend on, see scripts/nfpm.yaml
install_libraries() {
  local as_root=()
  if [ "$(id -u)" -ne 0 ]; then
    if ! command -v sudo >/dev/null 2>&1; then
      echo "Installing libraries needs sudo or root." >&2
      return 1
    fi
    as_root=(sudo)
  fi
  local tool
  for tool in apt-get dnf pacman zypper none; do
    command -v "$tool" >/dev/null 2>&1 && break
  done
  local cmd=()
  case "$tool" in
    apt-get)
      # the time64 change renamed two of these, so each system is asked for the name it has
      "${as_root[@]}" apt-get update || return 1
      local alsa=libasound2 gtk=libgtk-3-0
      apt-cache show libasound2t64 >/dev/null 2>&1 && alsa=libasound2t64
      apt-cache show libgtk-3-0t64 >/dev/null 2>&1 && gtk=libgtk-3-0t64
      cmd=(apt-get install -y "$alsa" "$gtk" libwebkit2gtk-4.1-0 libvulkan1 mesa-vulkan-drivers libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 libx11-6 libx11-xcb1 libxcursor1 libxrandr2 libxi6)
      ;;
    dnf)
      cmd=(dnf install -y alsa-lib gtk3 webkit2gtk4.1 vulkan-loader mesa-vulkan-drivers libxkbcommon libxkbcommon-x11 libwayland-client libX11 libX11-xcb libXcursor libXrandr libXi)
      ;;
    pacman)
      cmd=(pacman -S --needed --noconfirm alsa-lib gtk3 webkit2gtk-4.1 vulkan-icd-loader libxkbcommon libxkbcommon-x11 wayland libx11 libxcursor libxrandr libxi)
      ;;
    zypper)
      cmd=(zypper install -y libasound2 libgtk-3-0 libwebkit2gtk-4_1-0 libvulkan1 libxkbcommon0 libxkbcommon-x11-0 libwayland-client0 libX11-6 libX11-xcb1 libXcursor1 libXrandr2 libXi6)
      ;;
    *)
      echo "Couldn't find apt, dnf, pacman or zypper. Install WebKitGTK 4.1, GTK 3, ALSA and the Vulkan loader with your own package manager." >&2
      return 1
      ;;
  esac
  "${as_root[@]}" "${cmd[@]}"
}

gone="$(missing | sort -u)"
if [ -n "$gone" ]; then
  echo "Natki needs a few system libraries that aren't here yet:"
  sed 's/^/  /' <<<"$gone"
  if [ "$YES" = false ]; then
    answer=n
    if [ -t 0 ]; then
      read -r -p "Install them now? This asks for your password. [Y/n] " answer
    fi
    case "${answer:-y}" in
      [Yy]*) ;;
      *)
        echo "Nothing was installed. Run ./install.sh again when you're ready." >&2
        exit 1
        ;;
    esac
  fi
  if ! install_libraries; then
    echo "Your package manager couldn't install them, its message is above. Updating the system first often helps, then run ./install.sh again." >&2
    exit 1
  fi
  gone="$(missing | sort -u)"
  if [ -n "$gone" ]; then
    echo "These are still missing, so Natki may not start on this system:" >&2
    sed 's/^/  /' <<<"$gone" >&2
    exit 1
  fi
fi

BIN_DIR="$HOME/.local/bin"
APPS_DIR="$HOME/.local/share/applications"
ICONS_DIR="$HOME/.local/share/icons/hicolor/512x512/apps"
mkdir -p "$BIN_DIR" "$APPS_DIR" "$ICONS_DIR"

# put in place in one step, so an open Natki keeps running until it's closed
install -m 755 "$PROGRAM" "$BIN_DIR/natki.new"
mv -f "$BIN_DIR/natki.new" "$BIN_DIR/natki"
install -m 644 "$HERE/natki.png" "$ICONS_DIR/natki.png"
sed "s|^Exec=.*|Exec=\"$BIN_DIR/natki\"|" "$HERE/natki.desktop" >"$APPS_DIR/natki.desktop"

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$APPS_DIR" 2>/dev/null || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
fi

echo "Natki is installed. Open it from your applications menu."
