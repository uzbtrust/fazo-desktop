#!/usr/bin/env bash
# Sets the app version everywhere it lives, commits and tags.
#   scripts/bump.sh 1.0.1        then: git push && git push origin v1.0.1
set -euo pipefail
version="${1:?usage: scripts/bump.sh X.Y.Z}"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "not a version: $version" >&2; exit 1; }
cd "$(dirname "$0")/.."
test -z "$(git status --porcelain)" || { echo "commit or stash your changes first" >&2; exit 1; }

# First `version = "…"` in Cargo.toml is the package's own.
perl -0pi -e "s/^version = \".*?\"/version = \"$version\"/m" src-tauri/Cargo.toml
npm version "$version" --no-git-tag-version --allow-same-version > /dev/null
(cd src-tauri && cargo update --workspace --offline > /dev/null 2>&1 || cargo update --workspace > /dev/null)

git add src-tauri/Cargo.toml src-tauri/Cargo.lock package.json package-lock.json
git commit -m "Fazo $version"
git tag "v$version"
echo "Tagged v$version. Publish with: git push && git push origin v$version"
