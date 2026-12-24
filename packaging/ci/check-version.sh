#!/usr/bin/env bash
# Stops if the version is not the same in Cargo.toml, in the README, in the manual, in the text of
# the Release and, when building one, in the tag.
#
#   packaging/ci/check-version.sh [refs/tags/vX.Y.Z]
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."

version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
bad=0
for file in README.md docs/installation.md packaging/release-notes.md; do
    others=$(grep -oE 'gyrex[-_][0-9]+\.[0-9]+\.[0-9]+' "$file" | grep -vE "[-_]${version//./\\.}\$" | sort -u || true)
    [ -z "$others" ] || { echo "$file: $others, but the version is $version" >&2; bad=1; }
done
grep -qF "New in $version" packaging/release-notes.md \
    || { echo "packaging/release-notes.md does not say what is new in $version" >&2; bad=1; }
case ${1:-} in
    refs/tags/*) [ "$1" = "refs/tags/v$version" ] || { echo "the tag is ${1#refs/tags/}, but the version is $version" >&2; bad=1; } ;;
esac
[ $bad = 0 ] || exit 1
echo "version $version"
