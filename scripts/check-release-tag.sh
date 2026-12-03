#!/usr/bin/env bash
# Fail unless the release tag is exactly v<package version>.
set -euo pipefail
cd "$(dirname "$0")/.."
tag=${1:-${GITHUB_REF_NAME:-}}
[[ -n $tag ]] || {
    echo "check-release-tag: no tag supplied" >&2
    exit 2
}
version=$(scripts/package-version.sh)
[[ "v$version" == "$tag" ]] || {
    echo "tag $tag does not match package version v$version" >&2
    exit 1
}
