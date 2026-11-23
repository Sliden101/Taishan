#!/usr/bin/env bash
# Prepare the Rune checkout that Taishan's path dependency expects at ../rune.
#
# Taishan pins Rune to the upstream commit its local checkout was based on and applies the
# app-specific fixes kept in `patches/`: touch fling physics and browser cover downscaling. CI
# uses the same pair so the published reader matches the local build.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
dest="${RUNE_DIR:-$(dirname "$root")/rune}"
base=3cbc9eb53c7aedac2800fa4e6ee9fa1df78b8f0b
patches=(
    "$root/patches/rune-touch-fling.patch"
    "$root/patches/rune-touch-pan-clears-selection.patch"
    "$root/patches/rune-touch-selection-on-tap.patch"
    "$root/patches/rune-web-image-resize.patch"
)

if [[ ! -d "$dest/.git" ]]; then
    git clone --filter=blob:none https://github.com/anomalyco/rune.git "$dest"
fi
git -C "$dest" fetch --filter=blob:none origin
git -C "$dest" checkout --force --detach "$base"

for patch in "${patches[@]}"; do
    if git -C "$dest" apply --check "$patch"; then
        git -C "$dest" apply "$patch"
    elif git -C "$dest" apply --reverse --check "$patch"; then
        : # A cached checkout already has the patch.
    else
        echo "$(basename "$patch") does not apply to Rune $base." >&2
        exit 1
    fi
done

printf 'Rune ready at %s (%s plus %d patches)\n' "$dest" "$base" "${#patches[@]}"
