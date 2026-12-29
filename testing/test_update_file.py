"""The smaller update file of a release: what it holds, and its line in the sums."""
import hashlib
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
from release_package import add_sum, digest  # noqa: E402
from update_file import HEAD, layout, pack_program, prepare, restore  # noqa: E402

# The program and the places tests::sample in src/update/packed.rs makes too,
# and the SHA-256 of what both make of it: the script and the app agree.
SAMPLE_PLACES = (100, 3007, 4096, 1 << 20, 3200, 1205)
SAMPLE_PREPARED = "9722092c97dada5d6b2bfcbe4de65cdfbe7aa854e9ac6fa2aac017bce38fb60e"


def sample(length=5000):
    state, out = 7, bytearray()
    for _ in range(length):
        state = (state * 1664525 + 1013904223) & 0xFFFFFFFF
        out.append(b"\xe8\xe9\x48\x4c\x8b\x8d\x05\x3d\x00\x00\xff\xff\x00\xff\x01\x7f"[state >> 28])
    return bytes(out)


def windows_program():
    """A PE file of one .text, whose calls go to a few functions from all over,
    and one .pdata."""
    code = b"".join(hashlib.sha256(str(n).encode()).digest()[:7].replace(b"\xe8", b"\x90").replace(b"\xe9", b"\x90")
                    + b"\xe8" + struct.pack("<i", 0x1000 + n % 50 * 4096 - (0x1000 + 12 * (n + 1)))
                    for n in range(40000))
    table = b"".join(struct.pack("<3I", 0x1000 + 12 * n, 0x100C + 12 * n, 0x90000 + 8 * n) for n in range(40000))
    head = bytearray(0x400)
    head[:2] = b"MZ"
    struct.pack_into("<I", head, 0x3C, 0x80)
    head[0x80:0x84] = b"PE\0\0"
    struct.pack_into("<H", head, 0x86, 2)
    struct.pack_into("<H", head, 0x80 + 20, 240)
    struct.pack_into("<I", head, 0x80 + 24 + 56, 0x200000)
    for number, (name, address, body, start) in enumerate(
            [(b".text", 0x1000, code, 0x400), (b".pdata", 0x100000, table, 0x400 + len(code))]):
        struct.pack_into("<8s4I", head, 0x80 + 24 + 240 + 40 * number, name, len(body), address, len(body), start)
    return bytes(head) + code + table


class UpdateFileTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.folder = Path(temporary.name)

    @unittest.skipUnless(shutil.which("zstd"), "zstd isn't installed")
    def test_the_program_packs_as_the_app_reads_it(self):
        program = self.folder / "program.exe"
        # Larger than the window the app allows.
        program.write_bytes(b"".join(hashlib.sha256(str(n).encode()).digest() * 40 for n in range(8000)))
        packed = self.folder / "program.update"
        pack_program(program, packed)
        head = packed.read_bytes()[:6]
        self.assertEqual(head[:4], b"\x28\xb5\x2f\xfd")
        self.assertTrue(head[4] & 0b100, "a checksum")
        self.assertTrue(head[4] >> 6, "the program's size")
        self.assertFalse(head[4] & 0b100000, "a window of its own")
        self.assertLessEqual(10 + (head[5] >> 3), 23, "8 MiB at most")
        self.assertLess(packed.stat().st_size, program.stat().st_size)

    def test_what_is_compressed_is_what_the_app_undoes(self):
        prepared = prepare(sample(), SAMPLE_PLACES)
        self.assertEqual(hashlib.sha256(prepared).hexdigest(), SAMPLE_PREPARED)
        self.assertNotEqual(prepared[HEAD.size:], sample())
        self.assertEqual(restore(prepared), sample())

    def test_every_number_comes_back(self):
        # The ends of what's rewritten, and of the numbers there are.
        here, image = 4096 + 5, 1 << 20
        numbers = [0, 1, -1, -here - 1, -here, -here + 1, image - here - 1, image - here, image - 1, image, image + 1,
                   -2 ** 31, 2 ** 31 - 1]
        for number in numbers:
            program = b"\xe8" + struct.pack("<i", number)
            prepared = prepare(program, (0, 5, 4096, image, 0, 0))
            self.assertEqual(restore(prepared), program, number)

    @unittest.skipUnless(shutil.which("zstd"), "zstd isn't installed")
    def test_a_windows_program_gets_smaller_than_zstd_alone(self):
        contents = windows_program()
        self.assertEqual(layout(contents), (0x400, 480000, 0x1000, 0x200000, 0x400 + 480000, 480000))
        program, packed = self.folder / "program.exe", self.folder / "program.update"
        program.write_bytes(contents)
        pack_program(program, packed)
        alone = subprocess.run(["zstd", "-q", "-19", "-c", str(program)], stdout=subprocess.PIPE, check=True).stdout
        self.assertLess(packed.stat().st_size, len(alone) * 0.9)

    def test_its_line_takes_the_place_of_an_older_one(self):
        sums, packed = self.folder / "SHA256SUMS.txt", self.folder / "a.update"
        packed.write_bytes(b"new")
        other = "0" * 64 + "  a.zip\n"
        sums.write_text("1" * 64 + "  a.update\n" + other)
        add_sum(sums, packed)
        self.assertEqual(sums.read_text(), other + f"{digest(packed)}  a.update\n")

    def test_signed_sums_stay_as_they_are(self):
        sums, packed = self.folder / "SHA256SUMS.txt", self.folder / "a.update"
        packed.write_bytes(b"new")
        sums.write_text("signed")
        (self.folder / "SHA256SUMS.txt.minisig").write_text("signature")
        with self.assertRaisesRegex(SystemExit, "signed already"):
            add_sum(sums, packed)
        self.assertEqual(sums.read_text(), "signed")


if __name__ == "__main__":
    unittest.main()
