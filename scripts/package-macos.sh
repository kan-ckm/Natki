#!/usr/bin/env bash
# builds a signed Natki.app bundle and zips it for release

set -euo pipefail

if [ "$#" -ne 4 ]; then
  echo "Usage: $0 <path-to-binary> <version> <out-dir> <suffix>" >&2
  exit 1
fi

BIN_PATH="$1"
VERSION="$2"
OUT_DIR="$3"
SUFFIX="$4"

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ICON_SRC="$REPO_ROOT/native/assets/app-icons/icon.icns"

if [ ! -f "$BIN_PATH" ]; then
  echo "Binary not found: $BIN_PATH" >&2
  exit 1
fi

if [ ! -f "$ICON_SRC" ]; then
  echo "App icon not found: $ICON_SRC" >&2
  exit 1
fi

mkdir -p "$OUT_DIR"
OUT_DIR_ABS="$(cd "$OUT_DIR" && pwd)"
ZIP_PATH="$OUT_DIR_ABS/Natki-${VERSION}-macos-${SUFFIX}.zip"

# stage inside a temp directory so repeated runs into the same output folder never clash
STAGE_DIR="$(mktemp -d)"
trap 'rm -rf "$STAGE_DIR"' EXIT

APP_DIR="$STAGE_DIR/Natki.app"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"

cp "$BIN_PATH" "$APP_DIR/Contents/MacOS/Natki"
chmod +x "$APP_DIR/Contents/MacOS/Natki"
cp "$ICON_SRC" "$APP_DIR/Contents/Resources/icon.icns"
cp "$REPO_ROOT/native/assets/Natki.sdef" "$APP_DIR/Contents/Resources/Natki.sdef"

cat > "$APP_DIR/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>Natki</string>
  <key>CFBundleDisplayName</key>
  <string>Natki</string>
  <key>CFBundleIdentifier</key>
  <string>com.natki.desktop</string>
  <key>CFBundleExecutable</key>
  <string>Natki</string>
  <key>CFBundleIconFile</key>
  <string>icon</string>
  <key>NSAppleScriptEnabled</key>
  <true/>
  <key>OSAScriptingDefinition</key>
  <string>Natki.sdef</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key>
  <string>11.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.music</string>
</dict>
</plist>
EOF

# ad-hoc sign so macos can launch the bundle without an apple developer certificate
(cd "$STAGE_DIR" && codesign --force --deep -s - Natki.app)

# ditto preserves bundle metadata and signatures inside the archive
rm -f "$ZIP_PATH"
ditto -c -k --keepParent "$APP_DIR" "$ZIP_PATH"

echo "Created $ZIP_PATH"
