import json
import stat
import subprocess
import sys
import tarfile
import tempfile
import textwrap
import unittest
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VERIFY = ROOT / "scripts" / "release-verify.py"
VERSION = "1.2.3"
FINGERPRINT = "AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99:" * 2


def linux_reader() -> bytes:
    return textwrap.dedent(
        f"""\
        #!/bin/sh
        if [ "${{1:-}}" = "--version" ]; then
          echo "taishan {VERSION}"
        else
          printf 'auth\\nlibrary\\n'
        fi
        """
    ).encode()


class Fixture:
    def __init__(self, base: Path, plugins: tuple[str, ...] = ("alpha", "beta")) -> None:
        self.base = base
        self.artifacts = base / "dist"
        self.artifacts.mkdir()
        self.contract = base / "release.json"
        self.assetlinks = base / "assetlinks.json"
        self.web_manifest = base / "manifest.webmanifest"
        self.android = {
            "package": "cc.barei.taishan",
            "label": "Taishan",
            "launch_activity": "cc.barei.taishan.TwaActivity",
            "host": "https://taishan.barei.cc/",
            "scope": "/",
            "manifest": "manifest.webmanifest",
            "min_sdk": 26,
            "target_sdk": 36,
            "assetlinks": "assetlinks.json",
        }
        self.contract.write_text(
            json.dumps(
                {
                    "plugins": list(plugins),
                    "native_scenes": ["auth", "library"],
                    "android": self.android,
                }
            )
        )
        self.write_assetlinks([FINGERPRINT])
        self.web_manifest.write_text(
            json.dumps({"scope": "/", "start_url": "/", "display": "standalone"})
        )
        self.tools = base / "tools"
        self.write_tools()
        for platform in ("windows-x86_64", "linux-x86_64", "macos-aarch64"):
            self.write_archive(platform, plugins)
        self.write_apk()

    def write_assetlinks(self, fingerprints: list[str]) -> None:
        self.assetlinks.write_text(
            json.dumps(
                [
                    {
                        "relation": ["delegate_permission/common.handle_all_urls"],
                        "target": {
                            "namespace": "android_app",
                            "package_name": "cc.barei.taishan",
                            "sha256_cert_fingerprints": fingerprints,
                        },
                    }
                ]
            )
        )

    def write_archive(self, platform: str, plugins: tuple[str, ...]) -> None:
        root = f"taishan-{VERSION}-{platform}"
        suffix = ".exe" if platform == "windows-x86_64" else ""
        files: dict[str, tuple[bytes, bool]] = {
            f"{root}/taishan{suffix}": (
                linux_reader() if platform == "linux-x86_64" else b"binary",
                platform != "windows-x86_64",
            ),
            f"{root}/taishan-sync{suffix}": (b"binary", platform != "windows-x86_64"),
            f"{root}/README.md": (b"readme", False),
            f"{root}/LICENSE": (b"license", False),
            f"{root}/INSTALL.md": (b"install", False),
        }
        for plugin in plugins:
            files[f"{root}/sources/taishan-source-{plugin}{suffix}"] = (
                b"binary",
                platform != "windows-x86_64",
            )
        if platform == "windows-x86_64":
            path = self.artifacts / f"taishan-{VERSION}-{platform}.zip"
            with zipfile.ZipFile(path, "w") as archive:
                for name, (content, _) in files.items():
                    info = zipfile.ZipInfo(name)
                    info.external_attr = (stat.S_IFREG | 0o644) << 16
                    archive.writestr(info, content)
        else:
            path = self.artifacts / f"taishan-{VERSION}-{platform}.tar.gz"
            with tarfile.open(path, "w:gz") as archive:
                for name, (content, executable) in files.items():
                    info = tarfile.TarInfo(name)
                    info.size = len(content)
                    info.mode = 0o755 if executable else 0o644
                    import io

                    archive.addfile(info, io.BytesIO(content))
        self.checksum(path)

    def write_apk(self) -> None:
        path = self.artifacts / f"taishan-{VERSION}-android-universal.apk"
        with zipfile.ZipFile(path, "w") as archive:
            archive.writestr("AndroidManifest.xml", "manifest")
        self.checksum(path)

    def checksum(self, path: Path) -> None:
        import hashlib

        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        path.with_name(path.name + ".sha256").write_text(f"{digest}  {path.name}\n")

    def write_tools(self) -> None:
        self.tools.mkdir()
        code = 1_002_003
        (self.tools / "aapt2").write_text(
            textwrap.dedent(
                f"""\
                #!/bin/sh
                cat <<'EOF'
                package: name='cc.barei.taishan' versionCode='{code}' versionName='{VERSION}' compileSdkVersion='36' platformBuildVersionName='16' platformBuildVersionCode='36'
                sdkVersion:'26'
                targetSdkVersion:'36'
                application-label:'Taishan'
                launchable-activity: name='cc.barei.taishan.TwaActivity'  label='' icon=''
                EOF
                """
            )
        )
        (self.tools / "apkanalyzer").write_text(
            textwrap.dedent(
                """\
                #!/bin/sh
                if [ "$1" = "manifest" ] && [ "$2" = "debuggable" ]; then
                  echo false
                  exit 0
                fi
                if [ "$1" = "manifest" ] && [ "$2" = "print" ]; then
                  cat <<'EOF'
                <manifest xmlns:android="http://schemas.android.com/apk/res/android" package="cc.barei.taishan">
                  <application android:label="Taishan">
                    <activity android:name="cc.barei.taishan.TwaActivity">
                      <meta-data android:name="android.support.customtabs.trusted.DEFAULT_URL" android:value="https://taishan.barei.cc/" />
                    </activity>
                  </application>
                </manifest>
                EOF
                  exit 0
                fi
                exit 2
                """
            )
        )
        (self.tools / "apksigner").write_text(
            textwrap.dedent(
                f"""\
                #!/bin/sh
                cat <<'EOF'
                Verifies
                Verified using v1 scheme (JAR signing): false
                Verified using v2 scheme (APK Signature Scheme v2): true
                Verified using v3 scheme (APK Signature Scheme v3): true
                Signer #1 certificate SHA-256 digest: {FINGERPRINT}
                EOF
                """
            )
        )
        (self.tools / "zipalign").write_text("#!/bin/sh\nexit 0\n")
        for tool in self.tools.iterdir():
            tool.chmod(0o755)

    def run(self) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [
                sys.executable,
                str(VERIFY),
                "--artifacts",
                str(self.artifacts),
                "--version",
                VERSION,
                "--contract",
                str(self.contract),
                "--android-tools",
                str(self.tools),
            ],
            check=False,
            capture_output=True,
            text=True,
            timeout=60,
        )


class ReleaseVerifierTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.fixture = Fixture(Path(self.temp.name))

    def tearDown(self) -> None:
        self.temp.cleanup()

    def test_a_complete_release_passes(self) -> None:
        result = self.fixture.run()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("release contract is complete", result.stdout)

    def test_a_truncated_artifact_fails_its_checksum(self) -> None:
        path = self.fixture.artifacts / f"taishan-{VERSION}-linux-x86_64.tar.gz"
        path.write_bytes(path.read_bytes()[:-4])
        result = self.fixture.run()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("checksum does not match", result.stderr)

    def test_an_extra_release_asset_fails(self) -> None:
        (self.fixture.artifacts / "notes.txt").write_text("stray")
        result = self.fixture.run()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("unexpected release asset notes.txt", result.stderr)

    def test_a_missing_source_plugin_fails(self) -> None:
        self.fixture.artifacts.joinpath(
            f"taishan-{VERSION}-linux-x86_64.tar.gz.sha256"
        ).unlink()
        self.fixture.artifacts.joinpath(
            f"taishan-{VERSION}-linux-x86_64.tar.gz"
        ).unlink()
        self.fixture.write_archive("linux-x86_64", ("alpha",))
        result = self.fixture.run()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("sources/taishan-source-beta", result.stderr)

    def test_a_web_manifest_scope_mismatch_fails(self) -> None:
        self.fixture.web_manifest.write_text(
            json.dumps({"scope": "/reader/", "start_url": "/"})
        )
        result = self.fixture.run()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("scope is '/reader/'", result.stderr)

    def test_a_mismatched_android_identity_fails(self) -> None:
        self.fixture.write_assetlinks(["11:22:33"])
        result = self.fixture.run()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("does not delegate cc.barei.taishan", result.stderr)

    def test_an_extra_archive_member_fails(self) -> None:
        path = self.fixture.artifacts / f"taishan-{VERSION}-linux-x86_64.tar.gz"
        import io

        with tarfile.open(path, "r:gz") as source:
            members = [(member, source.extractfile(member).read()) for member in source.getmembers()]
        with tarfile.open(path, "w:gz") as target:
            for member, content in members:
                target.addfile(member, io.BytesIO(content))
            extra = tarfile.TarInfo(f"taishan-{VERSION}-linux-x86_64/stale-plugin")
            extra.size = 0
            target.addfile(extra, io.BytesIO(b""))
        self.fixture.checksum(path)
        result = self.fixture.run()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("unexpected entry", result.stderr)

    def test_a_debuggable_apk_fails(self) -> None:
        tool = self.fixture.tools / "apkanalyzer"
        tool.write_text(tool.read_text().replace("echo false", "echo true"))
        tool.chmod(0o755)
        result = self.fixture.run()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("is debuggable", result.stderr)


if __name__ == "__main__":
    unittest.main()
