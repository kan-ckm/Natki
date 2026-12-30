#!/usr/bin/env bash
# checks everything, then tags and pushes a mobile release, github builds and publishes it
#   mobile/scripts/release.sh beta-0.9 notes.md

set -euo pipefail

[ $# = 2 ] && [ -s "$2" ] || { echo "Usage: $0 <version like beta-0.9> <file with the release notes>" >&2; exit 2; }
[[ "$1" =~ ^(beta-)?[0-9]+(\.[0-9]+){1,2}$ ]] || { echo "'$1' is not a version like beta-0.9 or 1.0.0" >&2; exit 2; }
tag="mobile-$1"
notes="$(realpath "$2")"
cd "$(dirname "${BASH_SOURCE[0]}")/../.."

# the branch is pushed along with the tag, and this one is not for the public repository
[ "$(git branch --show-current)" != beta ] || { echo "beta is an internal branch. Merge it into dev and release from there." >&2; exit 1; }
[ -z "$(git status --porcelain)" ] || { echo "Commit or stash your changes before releasing $tag." >&2; exit 1; }
! git rev-parse -q --verify "refs/tags/$tag" > /dev/null || { echo "Tag $tag already exists." >&2; exit 1; }

scripts/verify.sh
git tag -a "$tag" -F "$notes"
git push origin "$(git branch --show-current)" "$tag"
echo "Pushed $tag. The Mobile Release workflow builds and publishes it."
