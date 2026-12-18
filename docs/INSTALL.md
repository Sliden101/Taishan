# Install Taishan

Taishan ships as a portable archive for Windows, Linux, and macOS, and a signed Android APK that
opens the hosted reader. The GitHub release for a version contains every platform together, and
every asset has a `.sha256` sidecar.

Checksums detect a truncated, corrupted, or accidentally substituted download. They do not prove
who built it. Android is the only signed artifact; the desktop binaries are unsigned.

## Verify a download

Use the commands for your platform. Each compares the asset with the `.sha256` file published
beside it.

```text
Windows (PowerShell): Get-FileHash -Algorithm SHA256 .\taishan-<version>-windows-x86_64.zip
Linux:                sha256sum -c taishan-<version>-linux-x86_64.tar.gz.sha256
macOS:                shasum -a 256 -c taishan-<version>-macos-aarch64.tar.gz.sha256
Android:              sha256sum -c taishan-<version>-android-universal.apk.sha256
```

## Windows x86_64

1. Verify and extract `taishan-<version>-windows-x86_64.zip`. The archive contains `taishan.exe`,
   `taishan-sync.exe`, bundled plugin executables under `sources/`, `README.md`, and `INSTALL.md`.
2. Run `taishan.exe`. `taishan-sync.exe` is optional unless you want cross-device shelf and
   progress sync.
3. The binaries are unsigned, so Windows SmartScreen may warn about an unknown publisher. That is
   expected for this beta; the SHA-256 sidecar is the integrity check.

The archive is portable and needs no installer or administrator rights. The binaries link the C
runtime statically, so they do not need a separate Visual C++ redistributable on a clean Windows 10
or 11 installation.

## Linux x86_64

1. Verify and extract `taishan-<version>-linux-x86_64.tar.gz`. The archive contains `taishan`,
   `taishan-sync`, bundled plugin executables under `sources/`, `README.md`, and `INSTALL.md`.
2. Run `./taishan`. The archive preserves executable permissions.
3. If the reader cannot open a window, install the runtime libraries named in the release notes:
   `libxkbcommon`, `libwayland-client`, the Vulkan loader, and a working Vulkan driver (software
   Vulkan is supported).

The release is built on an Ubuntu 22.04/glibc 2.35 baseline. Newer glibc distributions work; older
ones do not. Wayland and X11 are both supported.

## macOS aarch64

1. Verify and extract `taishan-<version>-macos-aarch64.tar.gz`. The archive contains `taishan`,
   `taishan-sync`, bundled plugin executables under `sources/`, `README.md`, and `INSTALL.md`.
2. Run `./taishan`. It is unsigned and not notarized; Gatekeeper may require
   **Open** from the context menu or System Settings → Privacy & Security.
3. Intel Macs are not published.

## Android

1. Verify `taishan-<version>-android-universal.apk`.
2. Allow installation from your browser or file manager, then open the APK. It installs a launcher
   named **Taishan**; it is not distributed through Google Play.
3. Android 8.0 (API 26) or newer is required. The reader itself needs a WebGPU-capable Chrome;
   without an adapter, Taishan shows an actionable message instead of a blank screen.
4. The APK is a Trusted Web Activity around `https://taishan.barei.cc/`. It loads the current
   deployed reader rather than a frozen copy, so web fixes arrive without an APK update.
5. Full-screen mode depends on Android verifying the site's Digital Asset Links document. If it
   is missing or not yet deployed, Taishan still opens but Android may show the browser address
   bar. This is a fallback, not a failed install.

Updates replace the APK only when they are signed with the same release key as the installed
version. Uninstalling removes the app's local profile; signing in again restores shelf and reading
progress from sync. Updating the app keeps the local profile.

## After installing

`taishan --version` and `taishan-sync --version` print the build version. Settings shows the same
version in the app. To sync, run `taishan-sync` over TLS and point the reader at it; see the main
README for the environment variables and server setup.

On first run, Taishan installs the bundled plugin executables under `sources/` into the local
profile, so the bundled native sources are available without a separate install. Additional
sources can be installed from Discover or from a trusted manifest.
