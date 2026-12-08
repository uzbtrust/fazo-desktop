#!/usr/bin/env bash
# Final step of .github/workflows/release.yml, after both platform builds uploaded their files
# to the draft release:
#   1. adds the stable-named copies Fazo.dmg and Fazo-Setup.exe,
#   2. writes latest.json for the updater from the uploaded .sig files,
#   3. publishes the release as the latest one,
#   4. checks that the /releases/latest/download/ links resolve to this version.
# Needs: GH_TOKEN, GITHUB_REPOSITORY, RELEASE_ID, VERSION. Re-runnable.
set -euo pipefail

repo="$GITHUB_REPOSITORY"
tag="v$VERSION"
api="repos/$repo/releases"
work="$(mktemp -d)"
download_base="https://github.com/$repo/releases/download/$tag"

assets_json() { gh api "$api/$RELEASE_ID/assets?per_page=100"; }

# First asset whose name matches the regex (the stable copies are excluded).
asset_name() {
  assets_json | jq -r --arg re "$1" \
    '[.[] | select(.name | test($re)) | select(.name != "Fazo.dmg" and .name != "Fazo-Setup.exe")] | .[0].name // empty'
}

asset_id() { assets_json | jq -r --arg n "$1" '.[] | select(.name == $n) | .id'; }

fetch() {
  local id
  id="$(asset_id "$1")"
  gh api -H "Accept: application/octet-stream" "repos/$repo/releases/assets/$id" > "$work/$1"
}

upload() { # file, asset name
  local old
  old="$(asset_id "$2")"
  if [ -n "$old" ]; then gh api -X DELETE "repos/$repo/releases/assets/$old"; fi
  curl --fail --silent --show-error -X POST \
    -H "Authorization: Bearer $GH_TOKEN" \
    -H "Content-Type: application/octet-stream" \
    --data-binary @"$1" \
    "https://uploads.github.com/repos/$repo/releases/$RELEASE_ID/assets?name=$2" > /dev/null
  echo "uploaded $2"
}

dmg="$(asset_name '\.dmg$')"
mac_bundle="$(asset_name '\.app\.tar\.gz$')"
mac_sig="$(asset_name '\.app\.tar\.gz\.sig$')"
win_setup="$(asset_name '-setup\.exe$')"
win_sig="$(asset_name '-setup\.exe\.sig$')"

for v in dmg mac_bundle mac_sig win_setup win_sig; do
  if [ -z "${!v}" ]; then
    echo "missing asset: $v" >&2
    assets_json | jq -r '.[].name' >&2
    exit 1
  fi
  echo "$v = ${!v}"
done

# 1. Stable names.
fetch "$dmg"
fetch "$win_setup"
upload "$work/$dmg" "Fazo.dmg"
upload "$work/$win_setup" "Fazo-Setup.exe"

# 2. latest.json (signatures are the contents of the .sig files).
fetch "$mac_sig"
fetch "$win_sig"
jq -n \
  --arg version "$VERSION" \
  --arg notes "Fazo $VERSION" \
  --arg date "$(date -u +%Y-%m-%dT%H:%M:%SZ)" \
  --arg mac_url "$download_base/$mac_bundle" \
  --arg mac_sig "$(cat "$work/$mac_sig")" \
  --arg win_url "$download_base/$win_setup" \
  --arg win_sig "$(cat "$work/$win_sig")" \
  '{
    version: $version,
    notes: $notes,
    pub_date: $date,
    platforms: {
      "darwin-aarch64":     { signature: $mac_sig, url: $mac_url },
      "darwin-aarch64-app": { signature: $mac_sig, url: $mac_url },
      "darwin-x86_64":      { signature: $mac_sig, url: $mac_url },
      "darwin-x86_64-app":  { signature: $mac_sig, url: $mac_url },
      "windows-x86_64":      { signature: $win_sig, url: $win_url },
      "windows-x86_64-nsis": { signature: $win_sig, url: $win_url }
    }
  }' > "$work/latest.json"
cat "$work/latest.json"
upload "$work/latest.json" "latest.json"

# 3. Publish.
gh api -X PATCH "$api/$RELEASE_ID" -F draft=false -F prerelease=false -f make_latest=true --jq '.html_url'

# 4. The permanent links must now serve this version.
for i in $(seq 1 12); do
  served="$(curl -fsSL "https://github.com/$repo/releases/latest/download/latest.json" | jq -r .version || true)"
  [ "$served" = "$VERSION" ] && break
  sleep 5
done
echo "latest.json serves $served"
test "$served" = "$VERSION"
for name in Fazo.dmg Fazo-Setup.exe; do
  code="$(curl -o /dev/null -sIL -w '%{http_code}' "https://github.com/$repo/releases/latest/download/$name")"
  echo "$name -> $code"
  test "$code" = "200"
done
