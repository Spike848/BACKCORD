"""The update file of a release, BACKCORD-VERSION-windows-x64.update: the
Windows program alone, which src/update/packed.rs unpacks.

It's one zstd frame. Before compressing, two kinds of numbers in the program
are rewritten so that what repeats looks the same each time:

- code: the address in a call, a jump, or a mov or lea of something in the
  program is counted from the instruction, so every caller of one function
  holds another number. It's written counted from the program's start, highest
  byte first.
- the unwind table (.pdata), three growing numbers for each function: each is
  written as its distance from the one before.

The frame starts with HEAD, which says where those are and what the program's
SHA-256 is. Unpacked, the program is the same byte for byte."""
import hashlib
import re
import shutil
import struct
import subprocess
import tempfile
from pathlib import Path

MAGIC = b"BACKUPD1"
# MAGIC; the code's start and length in the file and its address in memory;
# the program's size in memory; the table's start and length in the file; the
# program's SHA-256.
HEAD = struct.Struct("<8s6I32s")
# call and jmp; mov and lea of a 64-bit register from an address in the
# program. The four bytes after each are the address. Matches don't overlap,
# and the bytes that choose them are never changed, so the app finds the same.
INSTRUCTION = re.compile(rb"(?s)(?:[\xe8\xe9]|[\x48\x4c][\x8b\x8d][\x05\x0d\x15\x1d\x25\x2d\x35\x3d]).{4}")
LITTLE, BIG = struct.Struct("<i"), struct.Struct(">i")


def layout(program):
    """Where the code and the unwind table of a Windows program are, as HEAD
    has them; nothing to rewrite in one that isn't a Windows program."""
    code, table, image = (0, 0, 0), (0, 0), 0
    if program[:2] == b"MZ" and len(program) >= 0x40:
        pe, = struct.unpack_from("<I", program, 0x3C)
        if program[pe:pe + 4] != b"PE\0\0":
            raise SystemExit("The program has no PE header")
        sections, = struct.unpack_from("<H", program, pe + 6)
        optional, = struct.unpack_from("<H", program, pe + 20)
        image, = struct.unpack_from("<I", program, pe + 24 + 56)
        for number in range(sections):
            section = pe + 24 + optional + 40 * number
            name = program[section:section + 8].rstrip(b"\0")
            address, length, start = struct.unpack_from("<3I", program, section + 12)
            if name == b".text":
                code = (start, length, address)
            elif name == b".pdata":
                table = (start, length)
    return (*code, image, *table)


def rewrite_code(code, address, image, undo=False):
    """code, whose first byte is at address in a program of image bytes. The
    numbers from -here to image, where here is the end of the instruction,
    change places among themselves, and the others stay: so it can be undone."""
    read, write = (BIG, LITTLE) if undo else (LITTLE, BIG)

    def one(match):
        found = match.group()
        value, = read.unpack_from(found, len(found) - 4)
        here = address + match.end()
        if -here <= value < image:
            if undo:
                value = value - here if value >= 0 else value + image
            else:
                value = value + here if value < image - here else value - image
        return found[:-4] + write.pack(value)

    return INSTRUCTION.sub(one, code)


def rewrite_table(table, undo=False):
    """table, whose rows are a function's start, its end and where its unwind
    data is: the start is counted from the end before, the end from the start,
    the data from the data before."""
    count = len(table) // 12 * 3
    numbers = list(struct.unpack_from(f"<{count}I", table))
    end = data = 0
    for row in range(0, count, 3):
        a, b, c = numbers[row:row + 3]
        if undo:
            a = (a + end) & 0xFFFFFFFF
            b = (b + a) & 0xFFFFFFFF
            c = (c + data) & 0xFFFFFFFF
            numbers[row:row + 3] = a, b, c
            end, data = b, c
        else:
            numbers[row:row + 3] = (a - end) & 0xFFFFFFFF, (b - a) & 0xFFFFFFFF, (c - data) & 0xFFFFFFFF
            end, data = b, c
    return struct.pack(f"<{count}I", *numbers) + table[count * 4:]


def rewritten(program, where, undo=False):
    code, code_length, address, image, table, table_length = where
    out = bytearray(program)
    out[code:code + code_length] = rewrite_code(program[code:code + code_length], address, image, undo)
    out[table:table + table_length] = rewrite_table(program[table:table + table_length], undo)
    return bytes(out)


def prepare(program, where=None):
    """What's compressed for program: HEAD, and the program rewritten."""
    where = where or layout(program)
    return HEAD.pack(MAGIC, *where, hashlib.sha256(program).digest()) + rewritten(program, where)


def restore(prepared):
    """The program prepare was given."""
    _, *where, _ = HEAD.unpack_from(prepared)
    return rewritten(prepared[HEAD.size:], where, undo=True)


def pack_program(executable, destination):
    """Writes the update file of a Windows program to destination, and unpacks
    it again within the memory the app allows, to see that the app will."""
    if not shutil.which("zstd"):
        raise SystemExit("zstd isn't installed; nix develop path:./nix#windows has it")
    program = executable.read_bytes()
    with tempfile.TemporaryDirectory(prefix="backcord-update-file-") as temporary:
        prepared = Path(temporary) / "prepared"
        prepared.write_bytes(prepare(program))
        # Level 19's own window, 8 MiB, is the largest the app takes. The app asks
        # for the size and a checksum too, which zstd writes for a file.
        subprocess.run(["zstd", "-q", "-f", "-19", "--zstd=wlog=23", "--check", "-T1",
                        "-o", str(destination), str(prepared)], check=True, timeout=3600)
    unpacking = subprocess.run(["zstd", "-q", "-d", "-c", "--memory=8MB", str(destination)],
                               stdout=subprocess.PIPE)
    if unpacking.returncode != 0 or restore(unpacking.stdout) != program:
        destination.unlink(missing_ok=True)
        raise SystemExit(f"{destination} doesn't unpack to {executable}")
