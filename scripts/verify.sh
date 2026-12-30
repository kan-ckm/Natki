#!/usr/bin/env bash
# runs every check a change has to pass, the same ones ci runs, side by side where they don't share a build
#   scripts/verify.sh          rules, warnings, all tests
#   scripts/verify.sh --live   also the tests that talk to the real youtube
# the android app is built too when this computer has the tools for it

set -uo pipefail

cd "$(dirname "$0")/.."
# shellcheck disable=SC1091
[ -f "$HOME/.cargo/env" ] && source "$HOME/.cargo/env"

LIVE=false
case "${1:-}" in
  "") ;;
  --live) LIVE=true ;;
  *) echo "Usage: $0 [--live]" >&2; exit 2 ;;
esac

logs="$(mktemp -d)"
trap 'rm -rf "$logs"' EXIT
failed=0
names=()
pids=()

start() {
  local name="$1"; shift
  "$@" > "$logs/$name" 2>&1 &
  names+=("$name")
  pids+=("$!")
}

finish() {
  local i
  for i in "${!pids[@]}"; do
    if wait "${pids[$i]}"; then
      echo "ok      ${names[$i]}  $(grep -h '^test result' "$logs/${names[$i]}" | head -1)"
    else
      failed=1
      echo "FAILED  ${names[$i]}"
      grep -vE '^test .* \.\.\. (ok|ignored)|^ +(Compiling|Checking) ' "$logs/${names[$i]}" | tail -40 | sed 's/^/        /'
    fi
  done
  names=(); pids=()
}

# a cached build prints its old warnings again, so this counts them without rebuilding everything
no_warnings() {
  local out
  out="$(cargo check --locked --tests --message-format short "$@" 2>&1)" || { echo "$out"; return 1; }
  if grep -E '(^|: )warning' <<< "$out"; then return 1; fi
}

start rules python3 scripts/check-rules.py
start core-tests cargo test --locked --manifest-path core/Cargo.toml
start native-tests cargo test --locked --manifest-path native/Cargo.toml --lib
start bridge-tests cargo test --locked --manifest-path mobile/ffi/Cargo.toml
finish
start core-warnings no_warnings --manifest-path core/Cargo.toml
start native-warnings no_warnings --manifest-path native/Cargo.toml
start bridge-warnings no_warnings --manifest-path mobile/ffi/Cargo.toml
finish
# a folder of its own, or the two kinds of core would keep rebuilding each other
start core-for-phones cargo test --locked --no-default-features --manifest-path core/Cargo.toml --target-dir core/target/phone
start core-for-phones-warnings no_warnings --no-default-features --manifest-path core/Cargo.toml --target-dir core/target/phone
if command -v cargo-ndk > /dev/null && [ -d "${ANDROID_HOME:-$HOME/Android/Sdk}/ndk" ]; then
  start android mobile/scripts/check.sh
else
  echo "skipped android, cargo-ndk or the android ndk is missing"
fi
finish

if $LIVE; then
  live() { cargo test --locked --manifest-path core/Cargo.toml --lib -- --ignored --test-threads=1 "$@"; }
  # one at a time, youtube blocks an address that asks too much at once
  start live-youtube live live_ --skip live_stream_auto_flips
  finish
  # an unsigned visitor without a po token is turned away now and then whatever the code does, so this only informs
  if live live_stream_auto_flips > "$logs/flip" 2>&1; then
    echo "ok      live-ip-flip"
  else
    echo "note    live-ip-flip was turned away, worth a look only if it happens every time"
  fi
fi

[ "$failed" = 0 ] && echo "Everything passed."
exit "$failed"
