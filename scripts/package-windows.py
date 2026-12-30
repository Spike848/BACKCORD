#!/usr/bin/env python3
"""Package the Windows executable, build inputs and dependency notices, as a
portable ZIP and an Inno Setup installer, and the smaller update file, which
portable copies update from.

The Discord flavour is the release; the full one, with Matrix, goes out as a
separate preview. They install as the same app, so one replaces the other."""
import argparse
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile

from release_package import FEATURES, RENDERING, ROOT, dependency_notices, digest, names_home, source_snapshot, zip_directory
from update_file import pack_program

TARGET = "x86_64-pc-windows-msvc"
# Inno Setup's compiler, run under Wine; installed once into its own prefix.
INNO_SETUP_VERSION = "7.1.0"
INNO_SETUP_URL = ("https://github.com/jrsoftware/issrc/releases/download/is-7_1_0/"
                  f"innosetup-{INNO_SETUP_VERSION}-x64.exe")
INNO_SETUP_SHA256 = "0362a383ed217d4c4239b5933866dd96d3eb2102737da92f80f6057a4b40df2f"
# LiveKit's libwebrtc release, as webrtc-sys-build pins it.
WEBRTC_TAG = "webrtc-51ef663"
# Cargo features, the suffix of file names and release tag, and the name the
# installer shows, for each flavour scripts/build-windows builds.
FLAVOURS = {
    "discord": {"features": FEATURES["discord"], "suffix": "", "edition": None},
    "full": {"features": FEATURES["full"], "suffix": "-full-preview", "edition": "full preview"},
}


def wine_environment(prefix):
    environment = dict(os.environ, WINEPREFIX=str(prefix), WINEDEBUG="-all")
    # The compiler is a console program; Wine opens no window for it.
    environment.pop("DISPLAY", None)
    environment.pop("WAYLAND_DISPLAY", None)
    return environment


def webrtc_directory():
    """LiveKit's libwebrtc for Windows, whose license the package carries:
    LK_CUSTOM_WEBRTC's, as nix develop path:./nix#windows sets it, or else
    the archive webrtc-sys-build downloaded into its scratch folder in the
    target directory."""
    custom = os.environ.get("LK_CUSTOM_WEBRTC")
    if custom:
        return Path(custom)
    target = ROOT / os.environ.get("CARGO_TARGET_DIR", "target")
    pattern = f"*/build/scratch-*/out/livekit_webrtc/livekit/win-x64-release-{WEBRTC_TAG}/win-x64-release"
    for directory in sorted(target.glob(pattern)):
        if (directory / "LICENSE.md").is_file():
            return directory
    raise SystemExit(f"No libwebrtc {WEBRTC_TAG} for Windows in {target}; set LK_CUSTOM_WEBRTC, "
                     "as nix develop path:./nix#windows does")


def inno_setup():
    """The Wine prefix holding Inno Setup, installed there on first use."""
    prefix = ROOT / ".local/windows/inno-setup" / INNO_SETUP_VERSION
    if (prefix / "drive_c/InnoSetup/ISCC.exe").is_file():
        return prefix
    installer = prefix.parent / f"innosetup-{INNO_SETUP_VERSION}-x64.exe"
    if not installer.is_file() or digest(installer) != INNO_SETUP_SHA256:
        installer.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(["curl", "--fail", "--location", "--silent", "--show-error",
                        "--output", str(installer), INNO_SETUP_URL], check=True, timeout=600)
        if digest(installer) != INNO_SETUP_SHA256:
            installer.unlink()
            raise SystemExit(f"{INNO_SETUP_URL} doesn't match its pinned SHA-256")
    # Its installer opens windows even when silent, so it gets a private X server.
    # xvfb-run sets DISPLAY to its own server.
    environment = wine_environment(prefix)
    subprocess.run(["xvfb-run", "--auto-servernum", "sh", "-c",
                    'wine "$0" /VERYSILENT /SUPPRESSMSGBOXES /CURRENTUSER /NORESTART '
                    '"/DIR=C:\\InnoSetup" /NOICONS && wineserver -w', str(installer)],
                   env=environment, check=True, timeout=600)
    if not (prefix / "drive_c/InnoSetup/ISCC.exe").is_file():
        raise SystemExit(f"Inno Setup didn't install into {prefix}")
    return prefix


def compile_installer(package, version, flavour, output):
    """Compiles packaging/windows/backcord.iss over the ZIP's files."""
    prefix = inno_setup()
    environment = wine_environment(prefix)

    def windows_path(path):
        return subprocess.check_output(["winepath", "-w", str(path)], env=environment, text=True,
                                       timeout=60).strip()

    # The file's version resource takes only numbers, without a nightly's suffix.
    definitions = [f"/DAppVersion={version}", f"/DVersionNumber={version.split('-')[0]}",
                   f"/DSourceDir={windows_path(package)}"]
    if FLAVOURS[flavour]["edition"]:
        definitions += [f"/DEdition={FLAVOURS[flavour]['edition']}", f"/DFileSuffix={FLAVOURS[flavour]['suffix']}"]
    license_path = ROOT / "LICENSE"
    if license_path.is_file():
        definitions.append(f"/DLicenseFile={windows_path(license_path)}")
    subprocess.run(["wine", "C:\\InnoSetup\\ISCC.exe", "/Q", *definitions,
                    f"/O{windows_path(output)}", windows_path(ROOT / "packaging/windows/backcord.iss")],
                   env=environment, check=True, timeout=1800)
    subprocess.run(["wineserver", "-w"], env=environment, check=True, timeout=120)
    return output / f"BACKCORD-{version}{FLAVOURS[flavour]['suffix']}-windows-x64-setup.exe"


def identity_problems(contents, version):
    """What the executable leaves out of who made it and what it is: its
    version resource, its header's checksum and date, all from build.rs."""
    problems = []
    start = contents.find("VS_VERSION_INFO".encode("utf-16-le"))
    resource = contents[start:start + 4096] if start >= 0 else b""
    for key, value in {"CompanyName": "BACKCORD", "ProductName": "BACKCORD", "FileDescription": "BACKCORD",
                       "OriginalFilename": "BACKCORD.exe", "ProductVersion": version,
                       "FileVersion": version, "LegalCopyright": ""}.items():
        # A value follows its key, both ended by a zero and padded to four bytes.
        at = resource.find(f"{key}\0".encode("utf-16-le"))
        said = resource[at + 2 * len(key) + 2:].lstrip(b"\0") if at >= 0 else b""
        if not said.startswith(value.encode("utf-16-le")) or not said:
            problems.append(f"its version resource has no {key} {value}".rstrip())
    header = struct.unpack_from("<I", contents, 60)[0]
    date = struct.unpack_from("<I", contents, header + 8)[0]
    if date < 1577836800:  # 2020: 1980 is the Nix shell's stand-in.
        problems.append("its header has no real date")
    if struct.unpack_from("<I", contents, header + 24 + 64)[0] == 0:
        problems.append("its header has no checksum")
    return problems


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, default=ROOT / "target" / TARGET / "release/BACKCORD.exe")
    parser.add_argument("--flavour", choices=FLAVOURS, default="discord",
                        help="the features the executable was built with (default: discord)")
    parser.add_argument("--output", type=Path, help="default: target/dist/FLAVOUR")
    parser.add_argument("--no-installer", action="store_true", help="make only the portable ZIP and the update file")
    args = parser.parse_args()
    flavour = FLAVOURS[args.flavour]
    output = args.output or ROOT / "target/dist" / args.flavour
    executable = args.exe.resolve()
    # Before the checks below: a build without zstd or libwebrtc's license fails here.
    if not shutil.which("zstd"):
        raise SystemExit("zstd isn't installed; nix develop path:./nix#windows has it")
    webrtc = webrtc_directory()
    newest_input = max(path.stat().st_mtime for path in
                       [ROOT / "Cargo.toml", ROOT / "Cargo.lock", ROOT / "build.rs",
                        *list((ROOT / "src").rglob("*.rs")), *list((ROOT / "crates").rglob("*")),
                        *list((ROOT / "vendor").rglob("*")), *list((ROOT / "packaging").rglob("*"))]
                       # The installer's script and the WinGet manifest's don't
                       # go into the executable.
                       if path.is_file() and path.suffix not in (".iss", ".py"))
    if executable.stat().st_mtime < newest_input:
        raise SystemExit("Windows executable predates the current source; run scripts/build-windows first")
    with executable.open("rb") as stream:
        header = stream.read(64)
        if header[:2] != b"MZ":
            raise SystemExit("Expected a Windows executable")
        stream.seek(struct.unpack_from("<I", header, 60)[0])
        pe = stream.read(6)
        if pe[:4] != b"PE\0\0" or struct.unpack_from("<H", pe, 4)[0] != 0x8664:
            raise SystemExit("Expected an AMD64 Windows PE executable")
    contents = executable.read_bytes()
    if names_home(contents):
        raise SystemExit(f"{executable} names {Path.home()}; build it with scripts/build-windows")
    # Both flavours build to the same path; the Matrix SDK's source paths
    # tell which one is there.
    if (b"/matrix-rust-sdk-" in contents) != (args.flavour == "full"):
        raise SystemExit(f"{executable} isn't the {args.flavour} flavour; run scripts/build-windows {args.flavour}")
    # Only the packages this flavour's features build.
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", TARGET,
         *flavour["features"]],
        cwd=ROOT, timeout=180,
    ))
    version = next(package["version"] for package in metadata["packages"] if package["name"] == "backcord")
    if problems := identity_problems(contents, version):
        raise SystemExit(f"{executable}: {'; '.join(problems)}. Build it with scripts/build-windows")
    del contents
    output.mkdir(parents=True, exist_ok=True)
    base = f"BACKCORD-{version}{flavour['suffix']}"
    archive_path = output / f"{base}-windows-x64.zip"
    update_path = output / f"{base}-windows-x64.update"
    source_path = output / f"{base}-source.zip"
    with tempfile.TemporaryDirectory(prefix="backcord-windows-package-") as temporary:
        temporary = Path(temporary)
        rtc = source_snapshot(metadata, base, temporary, source_path)

        package = temporary / f"{base}-windows-x64"
        package.mkdir()
        shutil.copy2(executable, package / "backcord.exe")
        shutil.copy2(ROOT / "LICENSE", package / "LICENSE.txt")
        # The source snapshot goes beside the packages, on the release page,
        # rather than into every install; SOURCE.txt says where.
        source_url = f"https://github.com/Spike848/BACKCORD/releases/tag/v{version}{flavour['suffix']}"
        (package / "SOURCE.txt").write_text(
            f"The source code of this build of BACKCORD {version}"
            + (", with the exact source of\nthe libraries it includes under the AGPL," if rtc else "")
            + " is published with it:\n\n"
            f"  {source_url}\n  {source_path.name}, SHA-256 in BUILD.json\n\n"
            "and in the repository, https://github.com/Spike848/BACKCORD. The licenses folder\n"
            "holds every dependency's own license and notices.\n",
            encoding="utf-8", newline="\r\n",
        )
        if args.flavour == "discord":
            first_steps = (
                "3. Link your Discord account: BACKCORD shows a QR code, which Discord on\n"
                "   your phone scans (Settings, Scan QR Code). Discord doesn't allow apps\n"
                "   like BACKCORD on personal accounts; linking puts your account at some\n"
                "   risk of being suspended.\n"
                "4. Open a channel, or a voice channel to talk.\n\n"
                "No account or saved session is included.\n"
            )
            secrets = "password or Discord token"
        else:
            first_steps = (
                "3. Sign in with your Matrix account; the homeserver is editable.\n"
                "   Or link Discord, which shows a QR code for Discord on your phone.\n"
                "4. Open a room, or a voice channel to talk.\n\n"
                "Passwords, recovery keys and saved sessions are not included.\n"
            )
            secrets = "password or recovery key"
        edition = f" ({flavour['edition']})" if flavour["edition"] else ""
        renderer_note = (
            "BACKCORD draws on the GPU unless Settings > Advanced > Render with the\n"
            "GPU is off. If the GPU cannot start, BACKCORD restarts on the processor\n"
            "and turns the setting off. run-backcord.cmd --renderer software or\n"
            "--renderer gpu picks one for one start.\n\n"
        )
        (package / "README.txt").write_text(
            f"BACKCORD{edition} for 64-bit Windows 10/11\n\n"
            "1. Extract the entire ZIP to a folder.\n"
            "2. Double-click backcord.exe.\n"
            + first_steps +
            "No Rust, Visual Studio, or separate app installation is required.\n"
            "BACKCORD writes diagnostics to backcord.log in its data folder,\n"
            "%LOCALAPPDATA%\\Spike848\\BACKCORD\\data, or to the console run-backcord.cmd opens.\n"
            "Windows stores session secrets in Credential Manager and app data\n"
            "under your Windows user profile. Keep the first verified session.\n\n"
            "Voice: select a voice channel and Join voice; the gear chooses devices.\n"
            "Use headphones for the first two-machine audio test.\n"
            "If anything fails, record the error text, Windows version, GPU and\n"
            f"audio device model. Never send your {secrets} in logs.\n\n"
            "If BACKCORD closes immediately, run run-backcord.cmd to keep its error visible.\n\n"
            + renderer_note +
            "BACKCORD is released into the public domain (the Unlicense), in LICENSE.txt;\n"
            "parts of it, and what it's built with, are under other licenses, in\n"
            "licenses; SOURCE.txt says where this build's source code is published.\n",
            encoding="utf-8",
        )
        (package / "run-backcord.cmd").write_text(
            '@echo off\ncd /d "%~dp0"\nbackcord.exe %*\n'
            'if errorlevel 1 (\n  echo BACKCORD exited with an error.\n  pause\n)\n',
            encoding="utf-8", newline="\r\n",
        )
        dependencies = dependency_notices(metadata, package, package / "licenses", webrtc)
        (package / "THIRD-PARTY.json").write_text(json.dumps(dependencies, indent=2) + "\n", encoding="utf-8")
        build = {
            "version": version, "flavour": args.flavour, "target": TARGET,
            "cargo_features": " ".join(flavour["features"]) or "default",
            "rustc": subprocess.check_output(["rustc", "--version"], text=True, timeout=10).strip(),
            "cargo_xwin": subprocess.check_output(["cargo", "xwin", "--version"], text=True, timeout=10).strip(),
            **RENDERING,
            "cargo_lock_sha256": digest(ROOT / "Cargo.lock"),
            "executable_sha256": digest(executable),
            "source_archive_sha256": digest(source_path),
            "webrtc_tag": WEBRTC_TAG,
            "webrtc_archive_sha256": "0a56a5c91b3b7b4222082b8a09388d16a802cde22d67295beb24c55700755b30",
        }
        if rtc:
            build["homeserver_default"] = "https://matrix.org"
        (package / "BUILD.json").write_text(json.dumps(build, indent=2) + "\n", encoding="utf-8")
        zip_directory(package, archive_path)
        pack_program(executable, update_path)
        installer_path = None if args.no_installer else compile_installer(package, version, args.flavour, output.resolve())
    hashes = output / "SHA256SUMS.txt"
    artifacts = [archive_path, update_path, source_path, *([installer_path] if installer_path else [])]
    hashes.write_text("".join(f"{digest(path)}  {path.name}\n" for path in artifacts), encoding="utf-8")
    print(f"Packaged {archive_path} ({archive_path.stat().st_size / 1024 / 1024:.1f} MiB)")
    print(f"Update file: {update_path} ({update_path.stat().st_size / 1024 / 1024:.1f} MiB)")
    if installer_path:
        print(f"Installer: {installer_path} ({installer_path.stat().st_size / 1024 / 1024:.1f} MiB)")
    print(f"Source snapshot: {source_path}")
    print(f"Checksums: {hashes}")


if __name__ == "__main__":
    main()
