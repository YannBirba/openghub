#!/usr/bin/env bash
# Publishes a release: checks the version, then tags and pushes. The
# Release workflow (.github/workflows/release.yml) builds the Linux package
# and the Windows installer, writes SHA256SUMS and publishes the release the
# app's updater and the download page read.
#
#   scripts/release.sh 0.3.0          stable release
#   scripts/release.sh 0.4.0-beta.1   pre-release (beta channel)
#
# Before: set the version in Cargo.toml and write its section in CHANGELOG.md.
set -euo pipefail
cd "$(dirname "$0")/.."
version="${1:?usage: release.sh VERSION}"
workspace=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[[ "$version" == "$workspace" ]] || { echo "Cargo.toml says $workspace, not $version" >&2; exit 1; }
grep -q "^## $version\$" CHANGELOG.md || { echo "CHANGELOG.md has no '## $version' section" >&2; exit 1; }
[[ -z "$(git status --porcelain)" ]] || { echo "uncommitted changes" >&2; exit 1; }
git fetch -q origin
[[ "$(git rev-parse HEAD)" == "$(git rev-parse origin/main)" ]] || { echo "push main first" >&2; exit 1; }
git tag -a "v$version" -m "Open G HUB $version"
git push origin "v$version"
echo "v$version pushed: https://github.com/YannBirba/openghub/actions/workflows/release.yml"
