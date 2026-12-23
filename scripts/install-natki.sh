#!/usr/bin/env bash
# Installs Natki on Linux (x64) and cleanly removes legacy Mochy Desktop installs
# (distro package or standalone, including custom directories) WITHOUT touching user data.

set -euo pipefail

REPO="kan-ckm/Natki"
PREFIX="$HOME/.local"
TARBALL=""
USE_LOCAL=false
KEEP_OLD=false
DRY_RUN=false
ASSUME_YES=false
OLD_DIRS=()

usage() {
  cat <<'EOF'
Usage: install-natki.sh [options]

Installs Natki on Linux and optionally removes any previous Mochy Desktop
installation (distro package or standalone binary) while keeping all user data
(~/.local/share/Mochy and ~/Music/Mochy) intact for automatic migration.

Options:
  --prefix <dir>   Install Natki under <dir> (default: ~/.local)
  --tarball <path> Install offline from a downloaded Natki-*-linux-x64.tar.gz
  --local          Install from a local release build (native/target/release)
  --old-dir <dir>  Extra custom directory to check for legacy mochy binaries
  --keep-old       Do not uninstall legacy Mochy Desktop
  --dry-run        Show what would be done without changing any files
  -y, --yes        Skip confirmation prompts
  -h, --help       Show this help message
EOF
}

while [ $# -gt 0 ]; do
  case "$1" in
    --prefix)
      [ $# -ge 2 ] || { echo "Error: --prefix requires a directory." >&2; exit 1; }
      PREFIX="$2"
      shift 2
      ;;
    --tarball)
      [ $# -ge 2 ] || { echo "Error: --tarball requires a file path." >&2; exit 1; }
      TARBALL="$2"
      shift 2
      ;;
    --local)
      USE_LOCAL=true
      shift
      ;;
    --old-dir)
      [ $# -ge 2 ] || { echo "Error: --old-dir requires a directory." >&2; exit 1; }
      OLD_DIRS+=("$2")
      shift 2
      ;;
    --keep-old)
      KEEP_OLD=true
      shift
      ;;
    --dry-run)
      DRY_RUN=true
      shift
      ;;
    -y|--yes)
      ASSUME_YES=true
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      usage >&2
      exit 1
      ;;
  esac
done

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/natki-install.XXXXXX")"
trap 'rm -rf "$TMP_DIR"' EXIT

run_cmd() {
  if [ "$DRY_RUN" = true ]; then
    echo "  [dry-run] $*"
  else
    "$@"
  fi
}

confirm() {
  local prompt="$1"
  if [ "$ASSUME_YES" = true ] || [ "$DRY_RUN" = true ]; then
    return 0
  fi
  if [ ! -t 0 ]; then
    return 0
  fi
  local reply
  read -r -p "$prompt [Y/n] " reply
  case "$reply" in
    [nN]|[nN][oO]) return 1 ;;
    *) return 0 ;;
  esac
}

remove_file_if_exists() {
  local target="$1"
  if [ -e "$target" ] || [ -L "$target" ]; then
    echo "  Remove: $target"
    if [ -w "$(dirname "$target")" ] || [ "$DRY_RUN" = true ]; then
      run_cmd rm -f "$target"
    else
      run_cmd sudo rm -f "$target"
    fi
  fi
}

install_atomic() {
  local src="$1"
  local dst="$2"
  if [ "$DRY_RUN" = true ]; then
    echo "  [dry-run] install -m 755 $src $dst"
    return 0
  fi
  local tmp="${dst}.tmp.$$"
  install -m 755 "$src" "$tmp"
  mv -f "$tmp" "$dst"
}

remove_legacy_mochy() {
  echo "==> Checking for previous Mochy Desktop installations..."
  local found_any=false

  # 1. Distro packages (pacman / deb / rpm)
  local pkg_mgr=""
  if command -v pacman >/dev/null 2>&1 && pacman -Qi mochy >/dev/null 2>&1; then
    pkg_mgr="pacman"
  elif command -v dpkg >/dev/null 2>&1 && dpkg -s mochy >/dev/null 2>&1; then
    pkg_mgr="dpkg"
  elif command -v rpm >/dev/null 2>&1 && rpm -q mochy >/dev/null 2>&1; then
    pkg_mgr="rpm"
  fi

  if [ -n "$pkg_mgr" ]; then
    found_any=true
    echo "  Found distro package: mochy ($pkg_mgr)"
    if confirm "  Remove distro package 'mochy' (your data stays safe)?"; then
      case "$pkg_mgr" in
        pacman) run_cmd sudo pacman -R --noconfirm mochy ;;
        dpkg)   run_cmd sudo apt-get remove -y mochy ;;
        rpm)    run_cmd sudo dnf remove -y mochy ;;
      esac
    else
      echo "  Skipped removing distro package 'mochy'."
    fi
  fi

  # 2. Standalone binaries (PATH, standard dirs, and --old-dir)
  local candidates=()
  if command -v mochy >/dev/null 2>&1; then
    candidates+=("$(dirname "$(command -v mochy)")")
  fi
  candidates+=("$HOME/.local/bin" "/usr/local/bin")
  if [ ${#OLD_DIRS[@]} -gt 0 ]; then
    candidates+=("${OLD_DIRS[@]}")
  fi

  local -A seen=()
  for dir in "${candidates[@]}"; do
    [ -n "$dir" ] || continue
    local resolved
    resolved="$(readlink -m "$dir" 2>/dev/null || echo "$dir")"
    if [ -n "${seen[$resolved]+x}" ]; then
      continue
    fi
    seen[$resolved]=1

    # Skip /usr/bin here; package managers own it and were handled above.
    if [ "$resolved" = "/usr/bin" ]; then
      continue
    fi

    for bin_name in mochy mochy-mcp; do
      local bin_path="${resolved}/${bin_name}"
      if [ -e "$bin_path" ] || [ -L "$bin_path" ]; then
        found_any=true
        remove_file_if_exists "$bin_path"
      fi
    done
  done

  # 3. Old desktop entry & launcher icon
  for f in \
    "$HOME/.local/share/applications/mochy.desktop" \
    "$HOME/.local/share/icons/hicolor/512x512/apps/mochy.png" \
    "$HOME/.local/share/pixmaps/mochy.png"
  do
    if [ -e "$f" ] || [ -L "$f" ]; then
      found_any=true
      remove_file_if_exists "$f"
    fi
  done

  # 4. Old GNOME Shell extension
  local old_ext_uuid="mochy-controls@mochy.app"
  local old_ext_dir="$HOME/.local/share/gnome-shell/extensions/${old_ext_uuid}"
  if [ -d "$old_ext_dir" ]; then
    found_any=true
    echo "  Found legacy GNOME extension: $old_ext_dir"
    if command -v gnome-extensions >/dev/null 2>&1; then
      run_cmd gnome-extensions disable "$old_ext_uuid" 2>/dev/null || true
    fi
    run_cmd rm -rf "$old_ext_dir"
  fi

  if [ "$found_any" = false ]; then
    echo "  No previous Mochy Desktop installation found."
  fi

  echo "  Preserved user data (never deleted):"
  [ -d "$HOME/.local/share/Mochy" ] && echo "    - $HOME/.local/share/Mochy (migrated into ~/.local/share/Natki during install)"
  [ -d "$HOME/Music/Mochy" ] && echo "    - $HOME/Music/Mochy (downloads remain readable by Natki)"
  true
}

prepare_source_files() {
  local script_dir repo_root
  script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
  repo_root="$(cd "$script_dir/.." && pwd)"

  if [ "$USE_LOCAL" = true ]; then
    SRC_BIN="${repo_root}/native/target/release/natki-native"
    SRC_MCP="${repo_root}/native/target/release/natki-mcp"
    SRC_ICON="${repo_root}/native/assets/app-icons/icon.png"
    if [ ! -f "$SRC_BIN" ]; then
      if [ "$DRY_RUN" = true ]; then
        echo "  [dry-run] Would require local binary at $SRC_BIN"
        return 0
      fi
      echo "Error: local build not found at $SRC_BIN" >&2
      echo "Build first with: cargo build --release --manifest-path native/Cargo.toml" >&2
      exit 1
    fi
    return 0
  fi

  if [ -z "$TARBALL" ]; then
    if ! command -v curl >/dev/null 2>&1; then
      echo "Error: curl is required to download Natki. Use --tarball or --local." >&2
      exit 1
    fi
    echo "==> Checking latest release on github.com/${REPO}..."
    local api_url="https://api.github.com/repos/${REPO}/releases/latest"
    local json
    json="$(curl -fsSL -H "User-Agent: Natki-Installer" -H "Accept: application/vnd.github+json" "$api_url")"
    local asset_url
    asset_url="$(printf '%s' "$json" | grep -oE '"browser_download_url"[[:space:]]*:[[:space:]]*"[^"]*linux-x64\.tar\.gz"' | head -n1 | sed -E 's/.*"([^"]+)"/\1/')"
    if [ -z "$asset_url" ]; then
      echo "Error: could not find a linux-x64.tar.gz asset in the latest release of ${REPO}." >&2
      exit 1
    fi
    TARBALL="${TMP_DIR}/natki-linux-x64.tar.gz"
    if [ "$DRY_RUN" = true ]; then
      echo "  [dry-run] Would download: $asset_url"
      SRC_BIN="${TMP_DIR}/natki"
      SRC_MCP=""
      SRC_ICON="${TMP_DIR}/natki.png"
      return 0
    fi
    echo "==> Downloading ${asset_url}..."
    curl -fL --progress-bar -H "User-Agent: Natki-Installer" -o "$TARBALL" "$asset_url"
  else
    [ -f "$TARBALL" ] || { echo "Error: tarball not found: $TARBALL" >&2; exit 1; }
    if [ "$DRY_RUN" = true ]; then
      echo "  [dry-run] Would unpack: $TARBALL"
      SRC_BIN="${TMP_DIR}/natki"
      SRC_MCP=""
      SRC_ICON="${TMP_DIR}/natki.png"
      return 0
    fi
  fi

  local unpack="${TMP_DIR}/unpacked"
  mkdir -p "$unpack"
  tar -xzf "$TARBALL" -C "$unpack"
  SRC_BIN="$(find "$unpack" -type f -name 'natki' | head -n1 || true)"
  SRC_MCP="$(find "$unpack" -type f -name 'natki-mcp' | head -n1 || true)"
  SRC_ICON="$(find "$unpack" -type f -name 'natki.png' | head -n1 || true)"
  if [ -z "$SRC_BIN" ]; then
    echo "Error: could not find 'natki' binary inside $TARBALL." >&2
    exit 1
  fi
}

install_natki() {
  local bin_dir="${PREFIX}/bin"
  local apps_dir="${PREFIX}/share/applications"
  local icons_dir="${PREFIX}/share/icons/hicolor/512x512/apps"

  echo "==> Installing Natki into ${PREFIX}..."
  run_cmd mkdir -p "$bin_dir" "$apps_dir" "$icons_dir"

  install_atomic "$SRC_BIN" "${bin_dir}/natki"
  if [ -n "${SRC_MCP:-}" ] && [ -f "$SRC_MCP" ]; then
    install_atomic "$SRC_MCP" "${bin_dir}/natki-mcp"
  fi
  if [ -n "${SRC_ICON:-}" ] && [ -f "$SRC_ICON" ]; then
    if [ "$DRY_RUN" = true ]; then
      echo "  [dry-run] copy $SRC_ICON -> ${icons_dir}/natki.png"
    else
      cp "$SRC_ICON" "${icons_dir}/natki.png.tmp.$$"
      mv -f "${icons_dir}/natki.png.tmp.$$" "${icons_dir}/natki.png"
    fi
  fi

  if [ "$DRY_RUN" = true ]; then
    echo "  [dry-run] write ${apps_dir}/natki.desktop"
  else
    cat > "${apps_dir}/natki.desktop" <<EOF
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
  fi

  if command -v update-desktop-database >/dev/null 2>&1; then
    run_cmd update-desktop-database "$apps_dir" 2>/dev/null || true
  fi
  if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    run_cmd gtk-update-icon-cache -f -t "${PREFIX}/share/icons/hicolor" 2>/dev/null || true
  fi

  echo "==> Done!"
  case ":${PATH}:" in
    *":${bin_dir}:"*) ;;
    *) echo "Note: Add '${bin_dir}' to your PATH to launch 'natki' from a terminal." ;;
  esac
}

migrate_legacy_data() {
  local bin="${PREFIX}/bin/natki"
  if [ -d "$HOME/.local/share/Mochy" ]; then
    echo "==> Migrating legacy Mochy data into ~/.local/share/Natki..."
    if [ "$DRY_RUN" = true ]; then
      echo "  [dry-run] $bin --migrate-legacy"
    elif [ -x "$bin" ]; then
      "$bin" --migrate-legacy || echo "  Warning: automatic migration skipped; Natki will retry on first launch."
    fi
  fi
}

SRC_BIN=""
SRC_MCP=""
SRC_ICON=""

if [ "$KEEP_OLD" = false ]; then
  remove_legacy_mochy
else
  echo "==> Skipping legacy Mochy removal (--keep-old)."
fi

prepare_source_files
install_natki
migrate_legacy_data
