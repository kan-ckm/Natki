#!/usr/bin/env bash
# turns a packaged Natki.app zip into a dmg with the install banner behind it, Natki on the left of the arrow and Applications on the right

set -euo pipefail

if [ "$#" -ne 2 ]; then
  echo "Usage: $0 <Natki-...-macos-xxx.zip> <out.dmg>" >&2
  exit 1
fi

ZIP="$1"
DMG="$2"
REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ART="$REPO_ROOT/native/assets/dmg"
VOLUME="Natki"

# the banner is 660x400; the icons sit on its blue half, either side of the drawn arrow
WIDTH=660
HEIGHT=400
ICON_SIZE=96
APP_X=330
APP_Y=205
APPS_X=575
APPS_Y=205

WORK="$(mktemp -d)"
MOUNT="$WORK/mount"
trap 'hdiutil detach "$MOUNT" -quiet -force >/dev/null 2>&1 || true; rm -rf "$WORK"' EXIT

STAGE="$WORK/stage"
mkdir -p "$STAGE"
ditto -x -k "$ZIP" "$STAGE"
ln -s /Applications "$STAGE/Applications"
HAS_BANNER=0
BG_LINE=""
if [ -f "$ART/background.png" ] && [ -f "$ART/background@2x.png" ]; then
  # one tiff holding both sizes, so retina screens get the sharp one
  mkdir -p "$STAGE/.background"
  tiffutil -cathidpicheck "$ART/background.png" "$ART/background@2x.png" -out "$STAGE/.background/background.tiff" >/dev/null 2>&1
  HAS_BANNER=1
  BG_LINE="set background picture of viewOptions to (POSIX file \"$MOUNT/.background/background.tiff\" as alias)"
fi

# a writable image first, so finder can save the window layout into it
hdiutil create -volname "$VOLUME" -srcfolder "$STAGE" -fs HFS+ -format UDRW -ov "$WORK/rw.dmg" >/dev/null
mkdir -p "$MOUNT"
hdiutil attach "$WORK/rw.dmg" -readwrite -noverify -noautoopen -mountpoint "$MOUNT" >/dev/null

# finder draws the background and remembers icon spots in a .DS_Store; without finder (some ci machines) the dmg still works, just plain
if ! osascript <<EOF
tell application "Finder"
  set dmgFolder to POSIX file "$MOUNT" as alias
  open dmgFolder
  set dmgWindow to container window of dmgFolder
  set current view of dmgWindow to icon view
  set toolbar visible of dmgWindow to false
  set statusbar visible of dmgWindow to false
  set bounds of dmgWindow to {200, 120, 200 + $WIDTH, 120 + $HEIGHT + 28}
  set viewOptions to icon view options of dmgWindow
  set arrangement of viewOptions to not arranged
  set icon size of viewOptions to $ICON_SIZE
  set text size of viewOptions to 13
  $BG_LINE
  set position of item "Natki.app" of dmgFolder to {$APP_X, $APP_Y}
  set position of item "Applications" of dmgFolder to {$APPS_X, $APPS_Y}
  update dmgFolder without registering applications
  delay 1
  close dmgWindow
end tell
EOF
then
  echo "Finder couldn't lay out the dmg window, so this dmg opens without the banner" >&2
fi

sync
hdiutil detach "$MOUNT" -quiet
rm -f "$DMG"
hdiutil convert "$WORK/rw.dmg" -format UDZO -imagekey zlib-level=9 -o "$DMG" >/dev/null
echo "Created $DMG"
