#!/usr/bin/env bash
# Opt-in network integration test. Never execute an unreviewed Store update.
set -euo pipefail
cd "$(dirname "$0")/.."
temp=$(mktemp -d)
trap 'rm -rf -- "$temp"' EXIT
fetch_store() {
    local id=$1 hash=$2 url
    url=$(curl --max-time 30 -fsSL "https://backend.raycast.com/api/v1/extensions/$id" |
        jq -er '.download_url | select(startswith("https://extensions.raycast-releases.com/"))')
    curl --max-time 60 -fsSL "$url" -o "$temp/store.zip"
    echo "$hash  $temp/store.zip" | sha256sum --check
    unzip -q "$temp/store.zip" -d "$temp/plugins"
}
fetch_store gebeto/translate c6449ff1599750366e752da81aff083d490bca5693aa5875ba8795b7ec6b6d9d
fetch_store mooxl/coffee ac30d7f6f56d0b31290964cac67b721921faae0c9dac8ada2c388ad66943a818
FLAREUP_STORE_FIXTURES="$temp/plugins" node --test sidecar/tests/compatibility.test.cjs
