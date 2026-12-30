#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ANDROID_DIR="$ROOT_DIR/android"
APK_PATH="$ANDROID_DIR/app/build/outputs/apk/debug/app-debug.apk"
APP_ID="app.natki.mobile.debug"
MAIN_ACTIVITY="${APP_ID}/app.natki.mobile.MainActivity"

AVD="natki_pixel"
GPU_MODE="host"
DO_BUILD=0
DO_LOGCAT=0

usage() {
  cat <<'EOF'
Usage: mobile/scripts/run-emulator.sh [options]

Starts the Android emulator (if not already running), installs the debug APK
(reinstalling cleanly if a different signature is present), and launches Natki Mobile.

Options:
  --avd <name>    AVD name to boot (default: natki_pixel)
  --gpu <mode>    Emulator GPU mode (default: host; try swiftshader_indirect if black screen)
  --build         Rebuild debug APK with Gradle before installing
  --logcat        Stream app logcat output after launching
  -h, --help      Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --avd)
      AVD="${2:?--avd requires a value}"
      shift 2
      ;;
    --gpu)
      GPU_MODE="${2:?--gpu requires a value}"
      shift 2
      ;;
    --build)
      DO_BUILD=1
      shift
      ;;
    --logcat)
      DO_LOGCAT=1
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

ANDROID_SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}"
ADB_BIN="$ANDROID_SDK/platform-tools/adb"
EMULATOR_BIN="$ANDROID_SDK/emulator/emulator"

if [[ ! -x "$ADB_BIN" ]]; then
  echo "adb not found at $ADB_BIN. Set ANDROID_HOME or install Android platform-tools." >&2
  exit 1
fi

if [[ "$DO_BUILD" -eq 1 || ! -f "$APK_PATH" ]]; then
  echo "==> Building the debug APK"
  # shellcheck disable=SC1091
  source "$ROOT_DIR/scripts/gradle.sh"
  (cd "$ANDROID_DIR" && run_gradle assembleDebug)
fi

if [[ ! -f "$APK_PATH" ]]; then
  echo "Debug APK not found: $APK_PATH" >&2
  exit 1
fi

has_online_device() {
  "$ADB_BIN" devices | awk 'NR>1 && $2=="device" {found=1} END {exit !found}'
}

if ! has_online_device; then
  if [[ ! -x "$EMULATOR_BIN" ]]; then
    echo "emulator binary not found at $EMULATOR_BIN." >&2
    exit 1
  fi
  echo "==> Starting emulator '$AVD' (-gpu $GPU_MODE)"
  nohup env QT_QPA_PLATFORM=xcb "$EMULATOR_BIN" -avd "$AVD" -gpu "$GPU_MODE" >/tmp/natki-emulator.log 2>&1 &
  disown || true
else
  echo "==> Reusing running Android device/emulator"
fi

echo "==> Waiting for device to come online..."
"$ADB_BIN" wait-for-device

BOOT_DONE=0
for _ in $(seq 1 90); do
  if [[ "$("$ADB_BIN" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" == "1" ]]; then
    BOOT_DONE=1
    break
  fi
  sleep 2
done
if [[ "$BOOT_DONE" -ne 1 ]]; then
  echo "Timed out waiting for emulator boot. Check /tmp/natki-emulator.log" >&2
  exit 1
fi

echo "==> Installing $(basename "$APK_PATH")"
set +e
INSTALL_OUT="$("$ADB_BIN" install -r "$APK_PATH" 2>&1)"
INSTALL_RC=$?
set -e
if [[ "$INSTALL_RC" -ne 0 ]]; then
  if [[ "$INSTALL_OUT" == *"INSTALL_FAILED_UPDATE_INCOMPATIBLE"* ]]; then
    echo "==> Existing app has a different signing key; reinstalling cleanly..."
    "$ADB_BIN" uninstall "$APP_ID" >/dev/null
    "$ADB_BIN" install "$APK_PATH"
  else
    echo "$INSTALL_OUT" >&2
    exit "$INSTALL_RC"
  fi
else
  echo "$INSTALL_OUT"
fi

echo "==> Launching $MAIN_ACTIVITY"
"$ADB_BIN" shell am start -n "$MAIN_ACTIVITY"

if [[ "$DO_LOGCAT" -eq 1 ]]; then
  echo "==> Streaming logcat (Ctrl+C to stop)"
  exec "$ADB_BIN" logcat -v time NatkiLog:* AndroidRuntime:E *:S
fi

echo "==> Done! Natki Mobile is running on $AVD."
