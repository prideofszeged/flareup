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
fetch_store Melvynx/qrcode-generator ac6a819f018bd5e5db8cba34c45bba91a7e34a4594731e3f82c0f4f7f0d0d9c2
fetch_store thomas/color-picker ed14546935a68a13e956d32b0050414a585c0ec36f03b3d7c051b3e1fcfd8ae2
fetch_store dimagrossman/ssh-manager e9d0afe5e72f7a20c116e12860ef7412531e289c7383926dbba2a83be459dded
fetch_store devutils/devutils 3b9a4b0bdae4733e87dae194a3987781d8827247cba09a9b423ed43b6a93de41
fetch_store mattisssa/spotify-player 6486700c7934e992669c4e0b432be9f3d38ab68c19c6bd3959ba9b932b98df0e
FLAREUP_STORE_FIXTURES="$temp/plugins" node --test sidecar/tests/compatibility.test.cjs
