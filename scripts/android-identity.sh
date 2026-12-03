#!/usr/bin/env bash
# Write the Digital Asset Links document from a release keystore's public certificate.
#
# Usage: scripts/android-identity.sh <keystore> [--alias NAME] [--add]
#
# The keystore password is read from TAISHAN_ANDROID_KEYSTORE_PASSWORD. The private key never enters
# the repository; this writes only the public SHA-256 fingerprint.
set -euo pipefail
cd "$(dirname "$0")/.."

keystore=${1:-${TAISHAN_ANDROID_KEYSTORE:-}}
[[ -n $keystore ]] || {
    echo "android-identity: pass the release keystore path" >&2
    exit 2
}
shift || true
alias=${TAISHAN_ANDROID_KEY_ALIAS:-taishan}
add=0
while (($#)); do
    case "$1" in
        --alias) alias=${2:?--alias needs a value}; shift 2 ;;
        --add) add=1; shift ;;
        *) echo "android-identity: unknown argument $1" >&2; exit 2 ;;
    esac
done
: "${TAISHAN_ANDROID_KEYSTORE_PASSWORD:?TAISHAN_ANDROID_KEYSTORE_PASSWORD is required}"
[[ -f $keystore ]] || {
    echo "android-identity: keystore not found: $keystore" >&2
    exit 2
}

fingerprint=$(
    keytool -list -v -keystore "$keystore" -alias "$alias" \
        -storepass:env TAISHAN_ANDROID_KEYSTORE_PASSWORD 2>/dev/null |
        sed -n 's/^[[:space:]]*SHA256:[[:space:]]*//p' |
        head -n 1
)
[[ $fingerprint =~ ^([0-9A-Fa-f]{2}:){31}[0-9A-Fa-f]{2}$ ]] || {
    echo "android-identity: could not read a SHA-256 certificate fingerprint" >&2
    exit 1
}

mkdir -p web/.well-known
python3 - "$fingerprint" "$add" <<'PY'
import json
import pathlib
import sys

fingerprint = sys.argv[1]
append = sys.argv[2] == "1"
contract = json.loads(pathlib.Path("release.json").read_text())["android"]
package = contract["package"]
path = pathlib.Path(contract["assetlinks"])
statements = []
if append and path.exists():
    statements = json.loads(path.read_text())
target = None
for statement in statements:
    candidate = statement.get("target", {})
    if (
        statement.get("relation") == ["delegate_permission/common.handle_all_urls"]
        and candidate.get("namespace") == "android_app"
        and candidate.get("package_name") == package
    ):
        target = candidate
        break
if target is None:
    target = {
        "namespace": "android_app",
        "package_name": package,
        "sha256_cert_fingerprints": [],
    }
    statements.append(
        {
            "relation": ["delegate_permission/common.handle_all_urls"],
            "target": target,
        }
    )
fingerprints = [
    value for value in target.get("sha256_cert_fingerprints", []) if value != fingerprint
]
fingerprints.append(fingerprint)
target["sha256_cert_fingerprints"] = fingerprints
path.parent.mkdir(parents=True, exist_ok=True)
path.write_text(json.dumps(statements, indent=2) + "\n")
print(f"{path}: {package} -> {fingerprint}")
PY
