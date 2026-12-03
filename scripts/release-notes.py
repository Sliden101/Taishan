#!/usr/bin/env python3
"""Write the GitHub release body for one verified Taishan release."""

from __future__ import annotations

import argparse
import pathlib


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--version", required=True)
    parser.add_argument("--repo", required=True)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--output", required=True, type=pathlib.Path)
    parser.add_argument("--commit", default="")
    args = parser.parse_args()
    version = args.version
    install = f"https://github.com/{args.repo}/blob/{args.tag}/docs/INSTALL.md"
    body = f"""Taishan {version}  
{("Commit `" + args.commit + "`") if args.commit else ""}

Every platform ships together. Each asset has a `.sha256` sidecar; verify it before running.

| Platform | Download | Requirements |
| --- | --- | --- |
| Windows x86_64 | `taishan-{version}-windows-x86_64.zip` | Windows 10/11, portable, static CRT, unsigned |
| Linux x86_64 | `taishan-{version}-linux-x86_64.tar.gz` | glibc 2.35+, libxkbcommon, Wayland/X11, Vulkan |
| macOS aarch64 | `taishan-{version}-macos-aarch64.tar.gz` | Apple silicon, unsigned and not notarized |
| Android | `taishan-{version}-android-universal.apk` | Android 8+, Chrome with WebGPU |

Each desktop archive contains the reader, `taishan-sync`, every bundled native source plugin, the
license, and `INSTALL.md`. Keep the executables and `sources/` together. The macOS build is
unsigned and not notarized.

Android is a signed Trusted Web Activity for `https://taishan.barei.cc/`. It is not a Google Play
build and does not bundle the web reader. Full-screen mode depends on the site's Digital Asset Links
document; if it is not yet deployed, Android may show the address bar. The APK shell version is
`{version}`; the hosted web build can update independently.

Verify a download with its sidecar:

```text
Windows (PowerShell): Get-FileHash -Algorithm SHA256 .\\taishan-{version}-windows-x86_64.zip
Linux:                sha256sum -c taishan-{version}-linux-x86_64.tar.gz.sha256
macOS:                shasum -a 256 -c taishan-{version}-macos-aarch64.tar.gz.sha256
Android:              sha256sum -c taishan-{version}-android-universal.apk.sha256
```

Extract the desktop archive and keep the reader, `taishan-sync`, and `sources/` together. Windows
may show SmartScreen because the desktop binaries are unsigned; this is expected. The APK is signed
and sideloads on Android 8+; it is the only signed artifact. Checksums detect corrupted downloads;
they do not prove who built the desktop binaries. See the [install and verification
guide]({install}) for the full platform requirements.
"""
    args.output.write_text(body)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
