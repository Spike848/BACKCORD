"""The smaller update file of a release: what it holds, and its line in the sums."""
import hashlib
import shutil
import sys
import tempfile
import unittest
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
from release_package import add_sum, digest, pack_program  # noqa: E402


class UpdateFileTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.folder = Path(temporary.name)

    @unittest.skipUnless(shutil.which("zstd"), "zstd isn't installed")
    def test_the_program_packs_as_the_app_reads_it(self):
        program = self.folder / "BACKCORD-1.2.3-windows-x64.exe"
        # Larger than the window the app allows.
        program.write_bytes(b"".join(hashlib.sha256(str(n).encode()).digest() * 40 for n in range(8000)))
        packed = self.folder / f"{program.name}.zst"
        pack_program(program, packed)
        head = packed.read_bytes()[:6]
        self.assertEqual(head[:4], b"\x28\xb5\x2f\xfd")
        self.assertTrue(head[4] & 0b100, "a checksum")
        self.assertTrue(head[4] >> 6, "the program's size")
        self.assertFalse(head[4] & 0b100000, "a window of its own")
        self.assertLessEqual(10 + (head[5] >> 3), 23, "8 MiB at most")
        self.assertLess(packed.stat().st_size, program.stat().st_size)

    def test_its_line_takes_the_place_of_an_older_one(self):
        sums, packed = self.folder / "SHA256SUMS.txt", self.folder / "a.exe.zst"
        packed.write_bytes(b"new")
        other = "0" * 64 + "  a.zip\n"
        sums.write_text("1" * 64 + "  a.exe.zst\n" + other)
        add_sum(sums, packed)
        self.assertEqual(sums.read_text(), other + f"{digest(packed)}  a.exe.zst\n")

    def test_signed_sums_stay_as_they_are(self):
        sums, packed = self.folder / "SHA256SUMS.txt", self.folder / "a.exe.zst"
        packed.write_bytes(b"new")
        sums.write_text("signed")
        (self.folder / "SHA256SUMS.txt.minisig").write_text("signature")
        with self.assertRaisesRegex(SystemExit, "signed already"):
            add_sum(sums, packed)
        self.assertEqual(sums.read_text(), "signed")


if __name__ == "__main__":
    unittest.main()
