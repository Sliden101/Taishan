#!/usr/bin/env bash
# Print the package version from Cargo.toml, the release's only version source.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\([0-9][0-9.]*\)"$/\1/p' Cargo.toml | head -n 1)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || {
    echo "package-version: Cargo.toml has no semantic package version" >&2
    exit 1
}
printf '%s' "$version"
