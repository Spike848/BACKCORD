"""The source snapshot of a release: everything tracked but the README's
pictures, with a note of where those are."""
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest import mock

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
import release_package  # noqa: E402

COMMIT = "0123456789abcdef0123456789abcdef01234567"
TRACKED = {
    "README.md": '<img src="docs/images/backy.gif">\n',
    "LICENSE": "The licence\n",
    "THIRD_PARTY.md": "Notices\n",
    "src/main.rs": "fn main() {}\n",
    "docs/building.md": "# Building\n",
    "docs/images/backy.gif": "GIF",
    "docs/images/readme/tour.webp": "film",
    "docs/images/readme/schema.png": "plan",
    "docs/images/funzioni/01-a.svg": "<svg/>",
    "crates/backcord-iced/assets/images/leaf.png": "leaf",
}
LEFT_OUT = {"docs/images/backy.gif", "docs/images/readme/tour.webp"}


class SourceSnapshotTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.folder = Path(temporary.name)

    def snapshot(self):
        root = self.folder / "repository"
        for name, text in TRACKED.items():
            (root / name).parent.mkdir(parents=True, exist_ok=True)
            (root / name).write_text(text, encoding="utf-8", newline="\n")
        # Not tracked, so never in it.
        (root / "private.txt").write_text("mine", encoding="utf-8")
        answers = {"ls-files": "\0".join(TRACKED).encode() + b"\0", "rev-parse": COMMIT.encode() + b"\n",
                   "log": b"1700000000\n"}
        work = self.folder / "work"
        work.mkdir()
        with mock.patch.object(release_package, "ROOT", root), \
                mock.patch.object(release_package.subprocess, "check_output",
                                  side_effect=lambda command, **_: answers[command[1]]):
            self.assertFalse(release_package.source_snapshot({"packages": []}, "BACKCORD-1", work,
                                                             self.folder / "source.zip"))
        with zipfile.ZipFile(self.folder / "source.zip") as archive:
            return {name.removeprefix("BACKCORD-1-source/"): archive.read(name).decode()
                    for name in archive.namelist()}

    def test_all_but_the_readmes_pictures_goes_in(self):
        held = self.snapshot()
        self.assertEqual(set(held), set(TRACKED) - LEFT_OUT | {"docs/images/README.md"})
        for name in set(held) & set(TRACKED) - {"README.md"}:
            self.assertEqual(held[name], TRACKED[name])

    def test_it_says_where_the_pictures_are(self):
        held = self.snapshot()
        where = f"https://github.com/Spike848/BACKCORD/tree/{COMMIT}/docs/images"
        self.assertIn(where, held["docs/images/README.md"])
        self.assertIn(where, held["README.md"])
        self.assertTrue(held["README.md"].endswith(TRACKED["README.md"]), "the README itself follows")

    def test_what_the_other_docs_link_to_goes_along(self):
        self.assertTrue(release_package.in_snapshot("docs/images/readme/schema.png"))
        for name in release_package.SMALL_PICTURES:
            self.assertTrue((ROOT / name).exists(), name)


if __name__ == "__main__":
    unittest.main()
