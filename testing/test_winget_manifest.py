"""The WinGet manifest comes from a stable release's own, matching files."""
import hashlib
import importlib.util
import json
import sys
import tempfile
import unittest
from pathlib import Path

# A __pycache__ in packaging/ would be newer than a built program.
sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("make_manifest", Path(__file__).resolve().parents[1] / "packaging/winget/make-manifest.py")
if spec is None or spec.loader is None:
    raise SystemExit("could not load packaging/winget/make-manifest.py")
make_manifest = importlib.util.module_from_spec(spec)
spec.loader.exec_module(make_manifest)


class WingetManifestTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.folder = Path(temporary.name)

    def release(self, version="1.2.3", signed="1.2.3", contents=b"setup"):
        name = f"BACKCORD-{version}-windows-x64-setup.exe"
        (self.folder / name).write_bytes(contents)
        (self.folder / "SHA256SUMS.txt").write_text(f"{hashlib.sha256(b'setup').hexdigest()}  {name}\n")
        (self.folder / "SHA256SUMS.txt.minisig").write_text(
            f"untrusted comment: x\nAAAA\ntrusted comment: backcord v{signed} SHA256SUMS.txt\nBBBB\n")

    def test_the_manifest_names_the_releases_installer(self):
        self.release()
        installer, version, sha256 = make_manifest.read_release(self.folder)
        files = make_manifest.manifests(installer, version, sha256, "2026-12-31")
        read = {}
        for name, contents in files.items():
            lines = [line for line in contents.splitlines() if line and not line.startswith("#")]
            read[name] = {key: json.loads(value) for key, _, value in (line.partition(": ") for line in lines)}
        self.assertEqual(len(read), 4)
        for fields in read.values():
            self.assertEqual((fields["PackageIdentifier"], fields["PackageVersion"]), ("Spike848.BACKCORD", "1.2.3"))
        installer = read["Spike848.BACKCORD.installer.yaml"]
        self.assertEqual(installer["ProductCode"], "{19FF8D53-8D7E-4E66-91BB-E2F5BE307E9A}_is1")
        self.assertEqual(installer["Installers"], [{
            "Architecture": "x64",
            "InstallerUrl": "https://github.com/Spike848/BACKCORD/releases/download/v1.2.3/BACKCORD-1.2.3-windows-x64-setup.exe",
            "InstallerSha256": hashlib.sha256(b"setup").hexdigest().upper(),
        }])

    def test_a_changed_unsigned_or_unstable_release_has_none(self):
        self.release(contents=b"changed")
        with self.assertRaisesRegex(SystemExit, "doesn't match"):
            make_manifest.read_release(self.folder)
        self.release(signed="1.2.2")
        with self.assertRaisesRegex(SystemExit, "isn't the signature"):
            make_manifest.read_release(self.folder)
        (self.folder / "SHA256SUMS.txt.minisig").unlink()
        with self.assertRaisesRegex(SystemExit, "has no SHA256SUMS.txt.minisig"):
            make_manifest.read_release(self.folder)
        for path in self.folder.iterdir():
            path.unlink()
        self.release(version="1.3.0-nightly.20261020.5")
        with self.assertRaisesRegex(SystemExit, "holds 0 installers"):
            make_manifest.read_release(self.folder)


if __name__ == "__main__":
    unittest.main()
