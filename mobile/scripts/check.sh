#!/usr/bin/env bash
# tests the android app and builds a debug apk, scripts/verify.sh runs this together with everything else

set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../android"
# shellcheck disable=SC1091
source ../scripts/gradle.sh
run_gradle testDebugUnitTest assembleDebug
