#!/usr/bin/env bash
# Builds and installs Natki into ~/.local without touching /usr.
# Kept separate from upstream scripts/build-linux.sh to avoid merge conflicts when syncing upstream.

set -euo pipefail

SKIP_BUILD=false
PROFILE="release"

usage() {
  cat <<'EOF'
Usage: scripts/install-local.sh [--skip-build] [--dev]

Options:
  --skip-build  Skip cargo build and install the existing built binary
  --dev         Build/install the debug profile instead of --release
  -h, --help    Show this help message
EOF
}

for arg in "$@"; do
  case "$arg" in
    --skip-build)
      SKIP_BUILD=true
      ;;
    --dev)
      PROFILE="debug"
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Unknown option: $arg" >&2
      usage >&2
      exit 1
      ;;
  esac
done

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO_ROOT"

if [ -f "$HOME/.cargo/env" ]; then
  # shellcheck disable=SC1091
  . "$HOME/.cargo/env"
fi

# Optional build-time integration keys kept outside the repo; never echoed.
if [ -f "$HOME/.natki-keys.env" ]; then
  set -a
  # shellcheck disable=SC1091
  . "$HOME/.natki-keys.env"
  set +a
elif [ -f "$HOME/.mochy-keys.env" ]; then
  set -a
  # shellcheck disable=SC1091
  . "$HOME/.mochy-keys.env"
  set +a
fi

if [ "$SKIP_BUILD" = false ]; then
  if ! command -v cargo >/dev/null 2>&1; then
    echo "cargo not found. Install Rust or ensure ~/.cargo/env exists." >&2
    exit 1
  fi
  if [ "$PROFILE" = "release" ]; then
    echo "Building Natki (release)..."
    cargo build --release --manifest-path native/Cargo.toml
  else
    echo "Building Natki (debug)..."
    cargo build --manifest-path native/Cargo.toml
  fi
fi

TARGET_DIR="native/target/${PROFILE}"
BIN_MAIN="${TARGET_DIR}/natki-native"
BIN_MCP="${TARGET_DIR}/natki-mcp"
ICON_SRC="native/assets/app-icons/icon.png"

if [ ! -f "$BIN_MAIN" ]; then
  echo "Binary not found at $BIN_MAIN. Run without --skip-build first." >&2
  exit 1
fi

BIN_DIR="$HOME/.local/bin"
APPS_DIR="$HOME/.local/share/applications"
ICONS_DIR="$HOME/.local/share/icons/hicolor/512x512/apps"

mkdir -p "$BIN_DIR" "$APPS_DIR" "$ICONS_DIR"

# Install atomically so replacing succeeds even if a previous instance is running.
install_atomic() {
  local src="$1"
  local dst="$2"
  local tmp="${dst}.tmp.$$"
  install -m 755 "$src" "$tmp"
  mv -f "$tmp" "$dst"
}

install_atomic "$BIN_MAIN" "$BIN_DIR/natki"
echo "Installed $BIN_DIR/natki ($PROFILE)"

if [ -f "$BIN_MCP" ]; then
  install_atomic "$BIN_MCP" "$BIN_DIR/natki-mcp"
  echo "Installed $BIN_DIR/natki-mcp ($PROFILE)"
fi

if [ -f "$ICON_SRC" ]; then
  cp "$ICON_SRC" "${ICONS_DIR}/natki.png.tmp.$$"
  mv -f "${ICONS_DIR}/natki.png.tmp.$$" "${ICONS_DIR}/natki.png"
fi

cat > "${APPS_DIR}/natki.desktop" <<EOF
[Desktop Entry]
Name=Natki
Comment=Native desktop music player
Exec=${BIN_DIR}/natki
Icon=natki
Terminal=false
Type=Application
Categories=AudioVideo;Audio;Music;Player;
StartupWMClass=natki
EOF

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$APPS_DIR" 2>/dev/null || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
fi

if [ -x /usr/bin/natki ]; then
  echo "Note: /usr/bin/natki also exists (system package)."
  echo "      Ensure \$HOME/.local/bin precedes /usr/bin in PATH, or optionally remove it with: sudo pacman -R natki"
fi

if [ -x "$BIN_DIR/natki" ] && [ -d "$HOME/.local/share/Mochy" ]; then
  "$BIN_DIR/natki" --migrate-legacy || true
fi

echo "Done! Launch with 'natki' or from your application menu."
