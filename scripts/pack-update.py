#!/usr/bin/env python3
"""Makes the smaller update file of a Windows program already built, for a
release whose files were put together by hand: PROGRAM.update beside
PROGRAM.exe, whose name must end in -windows-x64.exe, and its line in the
folder's SHA256SUMS.txt. Run it before scripts/sign-release.
scripts/package-windows.py makes the same file by itself."""
import argparse
from pathlib import Path

from release_package import add_sum
from update_file import pack_program


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("program", type=Path, help="such as release-1.9.9/BACKCORD-1.9.9-windows-x64.exe")
    program = parser.parse_args().program
    # The app looks for this end (src/update/install.rs).
    if not program.name.endswith("-windows-x64.exe"):
        raise SystemExit(f"{program.name} doesn't end in -windows-x64.exe, so BACKCORD wouldn't find its update")
    sums = program.with_name("SHA256SUMS.txt")
    if not sums.is_file():
        raise SystemExit(f"no {sums}")
    if sums.with_name(sums.name + ".minisig").exists():
        raise SystemExit(f"{sums} is signed already; remove its signature, and sign it again after")
    packed = program.with_suffix(".update")
    pack_program(program, packed)
    add_sum(sums, packed)
    print(f"Packed {packed} ({packed.stat().st_size / 1024 / 1024:.1f} MiB), added to {sums}")


if __name__ == "__main__":
    main()
