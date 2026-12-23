#!/usr/bin/env bash
# builds the rust app as an arm64 android apk named Natki (com.natki.native), which installs beside the kotlin Mochy Music and never over it
# usage: scripts/build-android.sh [--release]; without --release it's the quicker optimised dev build, stripped

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO_ROOT"

PROFILE_FLAG=()
PROFILE_DIR=debug
if [ "${1:-}" = "--release" ]; then
  PROFILE_FLAG=(--release)
  PROFILE_DIR=release
fi

SDK="${ANDROID_HOME:-$HOME/Library/Android/sdk}"
NDK="${ANDROID_NDK_HOME:-$(ls -d "$SDK"/ndk/* | sort -V | tail -1)}"
TOOLS="$(ls -d "$NDK"/toolchains/llvm/prebuilt/*/bin | head -1)"
BUILD_TOOLS="$SDK/build-tools/$(ls "$SDK/build-tools" | sort -V | tail -1)"
PLATFORM="$SDK/platforms/android-34/android.jar"
# aaudio, which the sound output uses, arrived in android 8 (api 26)
API=26
TARGET=aarch64-linux-android

# the release workflow passes the tag's version, otherwise it's the one in native/Cargo.toml
VERSION="${NATKI_VERSION:-$(grep -m1 '^version' native/Cargo.toml | cut -d'"' -f2)}"
IFS=. read -r MAJOR MINOR PATCH <<<"${VERSION%%-*}"
VERSION_CODE=$((MAJOR * 10000 + MINOR * 100 + PATCH))

# a key of its own kept outside the repo, and the release workflow hands over the same one so each apk installs over the last
KEYSTORE="${NATKI_ANDROID_KEYSTORE:-$HOME/.android/natki-native.keystore}"
KEY_PASS="${NATKI_ANDROID_KEY_PASS:-natki-native}"
if [ ! -f "$KEYSTORE" ]; then
  mkdir -p "$(dirname "$KEYSTORE")"
  keytool -genkeypair -keystore "$KEYSTORE" -alias natki-native -keyalg RSA -keysize 2048 -validity 10000 \
    -storepass "$KEY_PASS" -keypass "$KEY_PASS" -dname "CN=Natki" >/dev/null
fi

# the ndk's clang links the library and builds the bits of c some crates carry (ring, for https)
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$TOOLS/$TARGET$API-clang"
export CC_aarch64_linux_android="$TOOLS/$TARGET$API-clang"
export CXX_aarch64_linux_android="$TOOLS/$TARGET$API-clang++"
export AR_aarch64_linux_android="$TOOLS/llvm-ar"

# same keys as the desktop builds when they're around; never printed
if [ -f "$HOME/.natki-keys.env" ]; then
  set -a
  # shellcheck disable=SC1091
  . "$HOME/.natki-keys.env"
  set +a
fi

echo "Building the library for $TARGET ($PROFILE_DIR)..."
(cd native && cargo rustc --lib --crate-type cdylib --target "$TARGET" ${PROFILE_FLAG[@]+"${PROFILE_FLAG[@]}"})
LIB="native/target/$TARGET/$PROFILE_DIR/libnatki_native.so"

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
mkdir -p "$STAGE/res/mipmap-xxxhdpi" "$STAGE/lib/arm64-v8a"
# sips on a mac, and imagemagick on the linux machine the release workflow builds on
ICON="$STAGE/res/mipmap-xxxhdpi/ic_launcher.png"
if command -v sips >/dev/null; then
  sips -z 192 192 native/assets/app-icons/icon.png --out "$ICON" >/dev/null
else
  convert native/assets/app-icons/icon.png -resize 192x192 "$ICON"
fi
"$TOOLS/llvm-strip" --strip-unneeded -o "$STAGE/lib/arm64-v8a/libnatki_native.so" "$LIB"

echo "Packaging the apk..."
"$BUILD_TOOLS/aapt2" compile --dir "$STAGE/res" -o "$STAGE/res.zip"
"$BUILD_TOOLS/aapt2" link -o "$STAGE/base.apk" -I "$PLATFORM" --manifest native/android/AndroidManifest.xml \
  -R "$STAGE/res.zip" --version-code "$VERSION_CODE" --version-name "$VERSION"
(cd "$STAGE" && zip -q base.apk lib/arm64-v8a/libnatki_native.so)
"$BUILD_TOOLS/zipalign" -p -f 4 "$STAGE/base.apk" "$STAGE/aligned.apk"

mkdir -p dist
OUT="dist/Natki-$VERSION-arm64.apk"
"$BUILD_TOOLS/apksigner" sign --ks "$KEYSTORE" --ks-pass "pass:$KEY_PASS" --key-pass "pass:$KEY_PASS" --out "$OUT" "$STAGE/aligned.apk"
rm -f "$OUT.idsig"
echo "Created $OUT"
echo "Install it on a phone with USB debugging on: $SDK/platform-tools/adb install -r $OUT"
