#!/usr/bin/env bash
# builds the rust app for the iphone, in the phone layout, as an ipa you sideload with AltStore, Sideloadly or TrollStore, which sign it for your phone themselves
# run it as scripts/build-ios.sh for the quicker optimised dev build, or add --release for the full one
# to sign it here instead, set NATKI_IOS_IDENTITY to a codesigning identity and NATKI_IOS_PROFILE to a matching .mobileprovision

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO_ROOT"

PROFILE_FLAG=()
PROFILE_DIR=debug
if [ "${1:-}" = "--release" ]; then
  PROFILE_FLAG=(--release)
  PROFILE_DIR=release
fi

TARGET=aarch64-apple-ios
# ios 15 still runs on the iphone 6s, and everything the app draws with is there
MIN_IOS=15.0
BUNDLE_ID="${NATKI_IOS_BUNDLE_ID:-com.natki.native}"

# the release workflow passes the tag's version, otherwise it's the one in native/Cargo.toml
VERSION="${NATKI_VERSION:-$(grep -m1 '^version' native/Cargo.toml | cut -d'"' -f2)}"
IFS=. read -r MAJOR MINOR PATCH <<<"${VERSION%%-*}"
BUILD=$((MAJOR * 10000 + MINOR * 100 + PATCH))

if ! command -v xcrun >/dev/null || ! xcrun --sdk iphoneos --show-sdk-path >/dev/null 2>&1; then
  echo "This needs Xcode with the iOS SDK. Install it from the App Store, open it once, then try again." >&2
  exit 1
fi
if ! rustup target list --installed | grep -qx "$TARGET"; then
  rustup target add "$TARGET"
fi

# same keys as the desktop builds when they're around, never printed
if [ -f "$HOME/.natki-keys.env" ]; then
  set -a
  # shellcheck disable=SC1091
  . "$HOME/.natki-keys.env"
  set +a
fi

export IPHONEOS_DEPLOYMENT_TARGET="$MIN_IOS"
echo "Building Natki for $TARGET ($PROFILE_DIR)..."
(cd native && cargo build --bin natki-native --target "$TARGET" ${PROFILE_FLAG[@]+"${PROFILE_FLAG[@]}"})
BIN="native/target/$TARGET/$PROFILE_DIR/natki-native"

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
APP="$STAGE/Payload/Natki.app"
mkdir -p "$APP"
cp "$BIN" "$APP/Natki"
sed -e "s/__BUNDLE_ID__/$BUNDLE_ID/" -e "s/__VERSION__/$VERSION/" -e "s/__BUILD__/$BUILD/" -e "s/__MIN_IOS__/$MIN_IOS/" \
  native/ios/Info.plist >"$APP/Info.plist"

# the mac icon sits padded with a shadow, so the iphone gets just its dark rounded square and rounds the corners itself
echo "Adding the icon..."
sips --cropToHeightWidth 824 824 --cropOffset 100 100 native/assets/app-icons/icon.png --out "$STAGE/icon.png" >/dev/null
# plain pngs named in Info.plist, since actool's asset catalog won't build without a simulator runtime installed
sips -z 120 120 "$STAGE/icon.png" --out "$APP/AppIcon60x60@2x.png" >/dev/null
sips -z 180 180 "$STAGE/icon.png" --out "$APP/AppIcon60x60@3x.png" >/dev/null

SIGNED=unsigned
if [ -n "${NATKI_IOS_IDENTITY:-}" ]; then
  echo "Signing with $NATKI_IOS_IDENTITY..."
  if [ -n "${NATKI_IOS_PROFILE:-}" ]; then
    cp "$NATKI_IOS_PROFILE" "$APP/embedded.mobileprovision"
    security cms -D -i "$NATKI_IOS_PROFILE" >"$STAGE/profile.plist"
    /usr/libexec/PlistBuddy -x -c "Print :Entitlements" "$STAGE/profile.plist" >"$STAGE/entitlements.plist"
    codesign --force --sign "$NATKI_IOS_IDENTITY" --entitlements "$STAGE/entitlements.plist" "$APP"
  else
    codesign --force --sign "$NATKI_IOS_IDENTITY" "$APP"
  fi
  SIGNED=signed
fi

mkdir -p dist
OUT="dist/Natki-$VERSION-ios.ipa"
rm -f "$OUT"
(cd "$STAGE" && zip -qry "$REPO_ROOT/$OUT" Payload)
echo "Created $OUT ($SIGNED)"
if [ "$SIGNED" = unsigned ]; then
  echo "Install it with AltStore, Sideloadly or TrollStore, which sign it for your phone."
fi
