"""scripts/copy-checkout: only what changed gets a new time, so Cargo compiles
only that again, and nothing but a copy of BACKCORD is ever written over."""
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "scripts/copy-checkout"
OLD = 1_600_000_000


@unittest.skipUnless(shutil.which("rsync") and shutil.which("bash"), "rsync isn't installed")
class CopyCheckoutTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.here = Path(temporary.name) / "here"
        self.there = Path(temporary.name) / "there"
        (self.here / "scripts").mkdir(parents=True)
        shutil.copy(SCRIPT, self.here / "scripts/copy-checkout")
        self.write("Cargo.toml", '[package]\nname = "backcord"\n')
        for name in ("same.rs", "edited.rs", "deleted.rs"):
            self.write(f"src/{name}", "fn one() {}\n")

    def write(self, name, text, time=None):
        path = self.here / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        if time:
            os.utime(path, (time, time))

    def copy(self, to=None):
        return subprocess.run(["bash", str(self.here / "scripts/copy-checkout"), str(to or self.there)],
                              capture_output=True, text=True)

    def test_only_what_changed_gets_a_new_time(self):
        self.assertEqual(self.copy().returncode, 0)
        for path in self.there.rglob("*.rs"):
            os.utime(path, (OLD, OLD))
        (self.there / "target").mkdir()
        (self.there / "target/built").write_text("built", encoding="utf-8")
        # Edited to the same length, with a time before the copy's; the other
        # only touched.
        self.write("src/edited.rs", "fn two() {}\n", OLD - 100)
        self.write("src/same.rs", "fn one() {}\n")
        (self.here / "src/deleted.rs").unlink()
        done = self.copy()
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual((self.there / "src/edited.rs").read_text(encoding="utf-8"), "fn two() {}\n")
        self.assertGreater((self.there / "src/edited.rs").stat().st_mtime, OLD + 1000)
        self.assertEqual((self.there / "src/same.rs").stat().st_mtime, OLD)
        self.assertFalse((self.there / "src/deleted.rs").exists())
        self.assertTrue((self.there / "target/built").exists(), "the builds stay")

    def test_it_writes_over_nothing_else(self):
        self.there.mkdir()
        (self.there / "photo.jpg").write_text("mine", encoding="utf-8")
        self.assertEqual(self.copy().returncode, 2)
        self.assertEqual([path.name for path in self.there.iterdir()], ["photo.jpg"])
        self.assertEqual(self.copy(self.here / "inside").returncode, 2)
        self.assertEqual(self.copy(self.here.parent).returncode, 2)

    def test_a_repository_is_refused(self):
        self.assertEqual(self.copy().returncode, 0)
        (self.there / ".git").mkdir()
        (self.there / "work.rs").write_text("mine", encoding="utf-8")
        self.assertEqual(self.copy().returncode, 2)
        self.assertTrue((self.there / "work.rs").exists())


if __name__ == "__main__":
    unittest.main()
