#!/usr/bin/env bash
# builds the releases a mac can make (windows 64 and 32-bit, mac intel and apple silicon) into dist/, one target at a time so the disk holds out

set -uo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO_ROOT"

VERSION="${1:-$(grep -m1 '^version' native/Cargo.toml | cut -d'"' -f2)}"
# all, mac or windows, so one half can be built again on its own
ONLY="${2:-all}"
OUT="$REPO_ROOT/dist"
# each cross target's build folder is a few gigabytes, set KEEP_TARGETS=1 to keep them for faster rebuilds
KEEP_TARGETS="${KEEP_TARGETS:-0}"

# the last.fm and discord keys get built in the way the github workflow does it, and they're never printed
if [ -f "$HOME/.natki-keys.env" ]; then
  set -a
  . "$HOME/.natki-keys.env"
  set +a
  echo "Using the build keys from ~/.natki-keys.env"
elif [ -f "$HOME/.mochy-keys.env" ]; then
  set -a
  # shellcheck disable=SC1091
  . "$HOME/.mochy-keys.env"
  set +a
  echo "Using the build keys from ~/.mochy-keys.env"
else
  echo "No ~/.mochy-keys.env, so Last.fm and Discord will need people's own keys"
fi

mkdir -p "$OUT"
DONE=()
FAILED=()

drop_target() {
  if [ "$KEEP_TARGETS" != "1" ]; then
    rm -rf "native/target/$1"
  fi
}

# the dmg with the install banner, named without "macos-" so the in-app updater keeps picking the zip
make_dmg() {
  ./scripts/make-dmg.sh "$OUT/Natki-$VERSION-macos-$1.zip" "$OUT/Natki-$VERSION-$1.dmg"
}

# the intel build is this mac's own, so it reuses native/target/release and needs no cross compiler
build_mac_intel() {
  echo "== macOS Intel (x86_64)"
  (cd native && cargo build --release) || return 1
  ./scripts/package-macos.sh native/target/release/natki-native "$VERSION" "$OUT" x86_64 || return 1
  make_dmg x86_64
}

build_mac_arm() {
  echo "== macOS Apple Silicon (arm64)"
  (cd native && cargo build --release --target aarch64-apple-darwin) || return 1
  ./scripts/package-macos.sh native/target/aarch64-apple-darwin/release/natki-native "$VERSION" "$OUT" arm64 || return 1
  make_dmg arm64
  drop_target aarch64-apple-darwin
}

# cargo-xwin fetches microsoft's c runtime and windows sdk once and links with rust's own lld, and the zip is what the updater looks for
build_windows() {
  local triple="$1" xwin_arch="$2" word="$3" short="$4" exe stage
  echo "== Windows $short ($word)"
  (cd native && cargo xwin build --release --target "$triple" --xwin-arch "$xwin_arch") || return 1
  exe="native/target/$triple/release/natki-native.exe"
  stage="$(mktemp -d)"
  cp "$exe" "$stage/Natki.exe"
  rm -f "$OUT/Natki-$VERSION-windows-$word.zip"
  (cd "$stage" && zip -q -9 "$OUT/Natki-$VERSION-windows-$word.zip" Natki.exe) || return 1
  cp "$exe" "$OUT/Natki-$VERSION-$short.exe"
  rm -rf "$stage"
  drop_target "$triple"
}

run() {
  local name="$1"
  shift
  if "$@"; then
    DONE+=("$name")
  else
    FAILED+=("$name")
    echo "!! $name didn't build; carrying on with the rest"
  fi
}

if [ "$ONLY" = "all" ] || [ "$ONLY" = "mac" ]; then
  run "macOS Intel" build_mac_intel
  run "macOS Apple Silicon" build_mac_arm
fi
if [ "$ONLY" = "all" ] || [ "$ONLY" = "windows" ]; then
  run "Windows 64-bit" build_windows x86_64-pc-windows-msvc x86_64 x64 win64
  run "Windows 32-bit" build_windows i686-pc-windows-msvc x86 x86 win32
fi

echo
echo "Built: ${DONE[*]:-nothing}"
[ "${#FAILED[@]}" -gt 0 ] && echo "Failed: ${FAILED[*]}"
ls -lh "$OUT"/Natki-"$VERSION"-* 2>/dev/null
[ "${#FAILED[@]}" -eq 0 ]
