#!/usr/bin/env bash
# Publishes the version in Cargo.toml:  installer/release.sh <file with the release notes>
# Tests, builds and signs on this computer, so the private key never has to leave it.
set -euo pipefail
notes=$(realpath "${1:?file with the release notes}")
[ -s "$notes" ] || { echo "$notes is empty."; exit 1; }
cd "$(dirname "$0")/.."
tag=v$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

# What is published has to be what is on GitHub.
[ -z "$(git status --porcelain)" ] || { echo "There are changes that aren't committed."; exit 1; }
git fetch --quiet origin main
[ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || { echo "This isn't what is on GitHub's main."; exit 1; }
[ -z "$(git ls-remote --tags origin "$tag")" ] || { echo "$tag exists already; raise the version in Cargo.toml."; exit 1; }

cargo test --lib --locked
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
installer/build.sh "$out"
# A draft first, so nobody finds a release with half its files.
gh release create "$tag" --draft --target "$(git rev-parse HEAD)" --title "$tag" --notes-file "$notes" \
  "$out/DocOpen-Setup.exe" "$out/update.json" "$out/update.json.sig"
gh release edit "$tag" --draft=false --latest
