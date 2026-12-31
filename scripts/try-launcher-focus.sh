#!/usr/bin/env bash
# Try a verified GitHub Actions build or compile locally. Both paths leave
# the installed launcher intact. Run in a desktop terminal as a normal user.
set -euo pipefail
die() { printf '%s\n' "$*" >&2; exit 1; }
[[ $EUID != 0 ]] || die 'Run this as your desktop user.'
[[ $# == 0 || ( $# == 2 && ${1:-} == --ci && ${2:-} =~ ^[0-9]+$ ) ]] ||
    die 'Usage: bash scripts/try-launcher-focus.sh [--ci RUN_ID]'
cd "$(dirname "$0")/.."
installed=/usr/bin/flareup
host=/usr/bin/flareup-host
lib=/usr/lib/flareup
if [[ ! -x $installed ]]; then
    installed=/usr/bin/flare
    host=/usr/bin/app
    lib=/usr/lib/flare
fi
[[ -x $installed && -x $host && -f "$lib/SoulverWrapper/.build/release/libSoulverWrapper.so" ]] ||
    die 'The installed launcher package is incomplete.'
version=$(node -p 'require("./package.json").version')
[[ -n ${DISPLAY:-} ]] && xprop -root _NET_ACTIVE_WINDOW >/dev/null ||
    die 'Run from a terminal in the Cinnamon X11 desktop session.'
cache="${XDG_CACHE_HOME:-$HOME/.cache}/flareup-preview"
mkdir -p "$cache"
stage=$(mktemp -d "$cache/build-XXXXXX")
trap 'rm -rf -- "$stage"' EXIT

if (( $# )); then
    command -v gh >/dev/null || die 'The GitHub CLI is required for --ci.'
    repo=prideofszeged/flareup
    sha=$(gh api "repos/$repo/actions/runs/$2" --jq '
        select(.conclusion == "success" and .event == "pull_request" and
            .head_repository.full_name == "prideofszeged/flareup" and
            .head_branch == "codex/flareup-rename" and .path == ".github/workflows/deb.yml")
        | .head_sha')
    [[ $sha =~ ^[0-9a-f]{40}$ ]] || die 'Expected a passing package run for the FlareUp rename branch.'
    revision=${sha:0:8}
    echo "Downloading FlareUp $revision from GitHub Actions run $2."
    gh run download "$2" --repo "$repo" --name "flareup-$revision-amd64" --dir "$stage"
    name=flareup_${version}_amd64.deb
    deb="$stage/$name"
    read -r checksum file < "$stage/SHA256SUMS"
    [[ $file == "$name" && $checksum =~ ^[0-9a-f]{64}$ ]] || die 'Unexpected package manifest.'
    printf '%s  %s\n' "$checksum" "$deb" | sha256sum --check --strict -
else
    revision=$(git rev-parse --short=8 HEAD)
    for tool in pnpm rustup xvfb-run xdotool xclip xwininfo xmessage dbus-run-session git patchelf; do
        command -v "$tool" >/dev/null || die "Missing $tool"
    done
    [[ $(git branch --show-current) == codex/flareup-rename && -z $(git status --porcelain) ]] ||
        die 'The focus branch or local files have changed. No changes made.'
    echo 'Building a preview. The existing package stays installed.'
    deps=()
    for pkg in libwebkit2gtk-4.1-dev librsvg2-dev libxdo-dev libayatana-appindicator3-dev; do
        if ! dpkg-query --show --showformat='${Status}' "$pkg" 2>/dev/null | grep -q 'install ok installed'; then
            deps+=("$pkg")
        fi
    done
    if ! command -v openbox >/dev/null && ! command -v xfwm4 >/dev/null; then deps+=(openbox); fi
    if (( ${#deps[@]} )); then
        echo "Ubuntu build dependencies needed: ${deps[*]}"
        sudo apt-get install --no-install-recommends --no-remove "${deps[@]}"
    fi
    if ! rustup run 1.99.0 rustc --version >/dev/null 2>&1; then
        echo 'Installing the project Rust compiler alongside the current toolchain.'
        rustup toolchain install 1.99.0 --profile minimal
    fi
    export RUSTUP_TOOLCHAIN=1.99.0
    # build.rs patches copies of the Swift libraries. Keep the checkout unchanged.
    git clone --quiet --local --no-hardlinks --single-branch . "$stage/src"
    cd "$stage/src"
    [[ $(git rev-parse --short=8 HEAD) == "$revision" ]] || die 'Branch changed during staging.'
    pnpm install --frozen-lockfile --prefer-offline
    mkdir -p src-tauri/binaries
    cp "$host" src-tauri/binaries/flareup-host-x86_64-unknown-linux-gnu
    cp -R "$lib/SoulverWrapper/." src-tauri/SoulverWrapper/
    export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_OPT_LEVEL=2
    export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
    LD_LIBRARY_PATH="$PWD/src-tauri/SoulverWrapper/.build/release:$PWD/src-tauri/SoulverWrapper/Vendor/SoulverCore-linux" \
        pnpm tauri build --ci --bundles deb -- --locked
    deb=src-tauri/target/release/bundle/deb/flareup_${version}_amd64.deb
fi
dpkg-deb -x "$deb" "$stage/preview"
preview="$stage/preview/usr/bin/flareup"
[[ $("$preview" --version) == "flareup $version+g$revision" ]] || die 'Unexpected preview version.'
if (( ! $# )); then
    echo 'Testing on a private X11 display before starting the preview.'
    bash scripts/check-launcher-focus.sh "$preview"
fi
cp "$deb" "$cache/flareup-preview-$revision.deb"
echo "Tested package saved to $cache/flareup-preview-$revision.deb"
if pgrep -x -u "$UID" 'flare(up)?' >/dev/null; then
    read -r -p 'Choose Quit from the FlareUp tray menu, then press Enter here. '
    ! pgrep -x -u "$UID" 'flare(up)?' >/dev/null || die 'FlareUp is still running. Preview not started.'
fi
echo "Starting the preview. Quit it from the tray and run $installed to return to your installed build."
"$preview"
