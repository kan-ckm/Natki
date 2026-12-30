#!/usr/bin/env bash
# builds natki-core for android and writes the kotlin that calls it, gradle runs this by itself
#   mobile/scripts/build-core.sh <output folder> <processor type>...

set -euo pipefail

[ $# -ge 2 ] || { echo "Usage: $0 <output folder> <processor type>..." >&2; exit 2; }
out="$1"
shift
mkdir -p "$out"
out="$(cd "$out" && pwd)"
cd "$(dirname "${BASH_SOURCE[0]}")/../ffi"
# shellcheck disable=SC1091
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"

command -v cargo-ndk > /dev/null || { echo "cargo-ndk is missing. Run: cargo install cargo-ndk --locked" >&2; exit 1; }

args=()
for abi in "$@"; do args+=(-t "$abi"); done

# a type that is no longer built must not linger in the apk
rm -rf "$out/jni" "$out/kotlin"
mkdir -p "$out/jni" "$out/kotlin"
# the bindings come from a build for this computer, the android ones have their descriptions stripped
cargo build --locked --features bindgen &
host_build=$!
# 26 is the app's minSdk
cargo ndk "${args[@]}" --platform 26 -o "$out/jni" build --locked --release --lib
wait "$host_build"
host=target/debug/libnatki_ffi.so
[ -f "$host" ] || host=target/debug/libnatki_ffi.dylib
target/debug/uniffi-bindgen generate --library "$host" --language kotlin --no-format --out-dir "$out/kotlin"
