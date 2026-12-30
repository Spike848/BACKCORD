"""What scripts/package-windows.py and scripts/package-linux.py share: the
source snapshot each release carries, and the dependencies' licenses and
notices each package holds."""
import hashlib
import os
import shutil
import subprocess
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SOURCE_FILES = ("Cargo.toml", "Cargo.lock", "build.rs", "rust-toolchain.toml", "README.md", "LICENSE", "THIRD_PARTY.md",
                "flake.nix", "flake.lock", ".gitignore")
SOURCE_DIRECTORIES = (".cargo", "src", "ui", "packaging", "crates", "scripts", "nix", "vendor", "testing", "docs")
# The README's pictures and films, 42 MB that compress no further and nothing
# builds with, stay out of the snapshot, which says where they are instead. The
# small ones other docs are made of or link to go along.
PICTURES = "docs/images/"
SMALL_PICTURES = ("docs/images/funzioni/", "docs/images/readme/schema.png")
OWN_NOTICES = {
    "THIRD_PARTY.md": "THIRD_PARTY.md",
    "crates/backcord-core/src/facefinder.LICENSE": "LICENSE-facefinder.txt",
    "crates/backcord-core/assets/keyboard-switches/CREDITS.md": "CREDITS-keyboard-switches.md",
    "crates/backcord-iced/assets/wallpapers/CREDITS.md": "CREDITS-wallpapers.md",
}
# The Cargo features of each flavour: discord is the release, full adds
# Matrix as a separate preview. scripts/build-windows builds with these, and
# the packagers' cargo metadata, which lists the dependencies' licenses, must
# see the same ones.
FEATURES = {
    "discord": ["--no-default-features", "--features", "desktop,discord"],
    "full": ["--features", "matrix"],
}
# What BUILD.json says of the window's toolkit and renderers, in every package.
RENDERING = {
    "ui_framework": "iced 0.14, with the patches in vendor/iced_runtime, vendor/iced_winit, "
                    "vendor/iced_futures, vendor/iced_wgpu and vendor/iced_tiny_skia, "
                    "and cosmic-text 0.15, with those in vendor/cosmic-text, "
                    "and cryoglyph 0.1, with those in vendor/cryoglyph",
    "renderer_default": "wgpu",
    "renderers": "tiny-skia, wgpu (Settings: Render with the GPU)",
}


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def add_sum(sums, path):
    """Puts path's line in sums, a SHA256SUMS.txt not signed yet, in place of
    an older one of the same name."""
    signature = sums.with_name(sums.name + ".minisig")
    if signature.exists():
        raise SystemExit(f"{sums} is signed already; remove {signature.name}, and sign it again after")
    lines = [line for line in sums.read_text(encoding="utf-8").splitlines()
             if line.partition(" ")[2].lstrip(" *") != path.name]
    lines.append(f"{digest(path)}  {path.name}")
    sums.write_text("".join(f"{line}\n" for line in lines), encoding="utf-8", newline="\n")


def zip_directory(source, destination):
    # Nix inputs use an epoch timestamp, which predates ZIP's 1980 minimum.
    with zipfile.ZipFile(destination, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=6, strict_timestamps=False) as archive:
        for path in sorted(source.rglob("*")):
            if path.is_file():
                archive.write(path, source.name + "/" + path.relative_to(source).as_posix())


def license_file(path):
    name = path.name.upper()
    # FTL.TXT is the FreeType License, which FreeType's LICENSE.TXT only names.
    return path.is_file() and (name.startswith(("LICENSE", "COPYING", "NOTICE", "OFL")) or name == "FTL.TXT")


def crate_license_files(directory):
    """The licenses and notices of the crate in directory: its own, and those
    of the workspace or repository it comes from, which may sit up to two
    folders above it. A crate in vendor/ has only its own, in vendor/NAME:
    above that are BACKCORD's, which aren't the crate's."""
    parents = [directory, directory.parent, directory.parent.parent]
    vendor = ROOT / "vendor"
    if directory.is_relative_to(vendor):
        top = vendor / directory.relative_to(vendor).parts[0]
        parents = [parent for parent in parents if parent.is_relative_to(top)]
    files = set()
    for parent in parents:
        files.update(path for path in parent.iterdir() if license_file(path))
    files.update(path for path in directory.rglob("*") if license_file(path))
    return files


def names_home(contents):
    """Whether a binary names this machine's home folder, as Rust's panic
    messages and C's asserts do when built without scripts/release-env."""
    return any(str(Path.home()).encode(encoding) in contents for encoding in ("utf-8", "utf-16-le"))


def in_snapshot(name):
    """Whether the tracked file `name` goes in the source snapshot."""
    return not name.startswith(PICTURES) or name.startswith(SMALL_PICTURES)


def say_where_pictures_are(source, commit):
    """Tells, in the snapshot's README and in the pictures' folder, where the
    pictures left out of it are."""
    url = f"https://github.com/Spike848/BACKCORD/tree/{commit}/{PICTURES.rstrip('/')}"
    readme = source / "README.md"
    readme.write_text(
        "> **Le immagini di questa pagina non sono in questo archivio**, per non raddoppiarne il peso: sono su\n"
        f"> <{url}>.\n>\n"
        "> This page's pictures aren't in this archive, which they would double in size. They are at the link above.\n\n"
        + readme.read_text(encoding="utf-8"),
        encoding="utf-8", newline="\n")
    folder = source / PICTURES
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "README.md").write_text(
        "# Pictures\n\nThe README's pictures and films aren't in this source archive: building BACKCORD\n"
        f"doesn't need them, and they would double its size. They are at\n<{url}>.\n",
        encoding="utf-8", newline="\n")


def source_snapshot(metadata, base, temporary, destination):
    """Zips the repository's tracked source to destination, without the
    README's pictures (in_snapshot), and with the exact upstream RTC source the AGPL dependencies came from when the build has
    them. Returns whether it does."""
    source = temporary / f"{base}-source"
    source.mkdir()
    # Only what the repository tracks: the folders also hold private,
    # ignored material.
    tracked = subprocess.check_output(["git", "ls-files", "-z", "--", *SOURCE_FILES, *SOURCE_DIRECTORIES],
                                      cwd=ROOT, timeout=30).decode().split("\0")
    for name in filter(in_snapshot, filter(None, tracked)):
        (source / name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(ROOT / name, source / name)
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, timeout=30).decode().strip()
    say_where_pictures_are(source, commit)
    # Only the Matrix flavour builds the AGPL RTC dependencies.
    rtc = next((package for package in metadata["packages"] if package["name"] == "matrix-rtc-core"), None)
    if rtc:
        rtc_root = Path(rtc["manifest_path"]).parent.parent.parent
        shutil.copytree(rtc_root, source / "upstream/matrix-rust-rtc",
                        ignore=shutil.ignore_patterns(".git", "target", "node_modules"))
    # Every file takes the commit's time, so two builds of one commit, such as
    # a release's Linux and Windows ones, zip the same snapshot.
    committed = int(subprocess.check_output(["git", "log", "-1", "--format=%ct"], cwd=ROOT, timeout=30))
    for path in source.rglob("*"):
        os.utime(path, (committed, committed), follow_symlinks=False)
    zip_directory(source, destination)
    return rtc is not None


def dependency_notices(metadata, package, licenses, webrtc):
    """Copies each crate's and libwebrtc's licenses and notices into licenses,
    and returns the crates' entries for THIRD-PARTY.json, with paths relative
    to package."""
    dependencies = []
    licenses.mkdir()
    font_notices = licenses / "fonts"
    font_notices.mkdir()
    for path in sorted((ROOT / "crates/backcord-iced-kit/fonts").iterdir()):
        if license_file(path) or path.name == "README.md":
            shutil.copy2(path, font_notices / path.name)
    shutil.copy2(ROOT / "src/LICENSE-emojibase.txt", licenses / "LICENSE-emojibase.txt")
    # What BACKCORD's own code and assets take from others.
    for source, name in OWN_NOTICES.items():
        shutil.copy2(ROOT / source, licenses / name)
    for item in sorted(metadata["packages"], key=lambda value: (value["name"], value["version"])):
        if item["name"] == "backcord":
            continue
        files = crate_license_files(Path(item["manifest_path"]).parent)
        target = licenses / (item["name"] + "-" + item["version"])
        copied = []
        for index, path in enumerate(sorted(files)):
            target.mkdir(exist_ok=True)
            name = f"{index}-{path.name}"
            shutil.copy2(path, target / name)
            copied.append((target / name).relative_to(package).as_posix())
        dependencies.append({
            "name": item["name"], "version": item["version"], "license": item["license"],
            "source": item["source"], "repository": item["repository"], "license_files": copied,
        })
    shutil.copy2(webrtc / "LICENSE.md", licenses / "libwebrtc-LICENSE.md")
    # Twemoji's pictures, which the picker's and reactions' emoji are drawn from:
    # CC-BY 4.0, which asks for the attribution its README.backcord.md carries.
    twemoji = ROOT / "vendor" / "twemoji"
    twemoji_licenses = []
    for name in ["LICENSE-GRAPHICS", "LICENSE", "README.md", "README.backcord.md"]:
        target = licenses / ("twemoji-" + name)
        shutil.copy2(twemoji / name, target)
        twemoji_licenses.append(target.relative_to(package).as_posix())
    dependencies.append({
        "name": "twemoji",
        "version": (twemoji / "REVISION").read_text().strip(),
        "license": "CC-BY-4.0",
        "source": "https://github.com/discord/twemoji",
        "repository": "https://github.com/discord/twemoji",
        "license_files": twemoji_licenses,
    })
    # Some crates ship a license only their owner may read (fnv's are 0600),
    # and the AppImage's files all belong to root.
    for path in licenses.rglob("*"):
        if path.is_file():
            path.chmod(0o644)
    return dependencies
