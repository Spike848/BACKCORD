#!/usr/bin/env python3
"""Writes the WinGet manifest of a stable release from the release's own files:
packaging/winget/make-manifest.py target/dist/release-1.9.9

The folder holds the Windows installer, SHA256SUMS.txt and its signature, as
the release page does. The manifest goes to target/winget, in the folders
winget-pkgs keeps it in. Nothing is downloaded, sent or submitted; see
docs/packaging.md."""
import argparse
import datetime
import hashlib
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
IDENTIFIER = "Spike848.BACKCORD"
SCHEMA = "1.10.0"
REPOSITORY = "https://github.com/Spike848/BACKCORD"
# A stable release's installer: no nightly, and no full preview, which goes
# out as a prerelease and would replace the release.
INSTALLER = re.compile(r"BACKCORD-(\d+\.\d+\.\d+)-windows-x64-setup\.exe")

SHORT = {
    "en-US": "An unofficial Discord client, written in Rust.",
    "it-IT": "Un client non ufficiale per Discord, scritto in Rust.",
}
DESCRIPTION = {
    "en-US": "BACKCORD is a desktop client for Discord with chat, voice, video and screen sharing. "
             "It isn't made by Discord, which doesn't allow apps like it on personal accounts: "
             "linking one puts the account at some risk of being suspended.",
    "it-IT": "BACKCORD è un client desktop per Discord con chat, voce, video e condivisione dello schermo. "
             "Non è fatto da Discord, che non permette app come questa sugli account personali: "
             "collegarne uno lo espone a un certo rischio di sospensione.",
}


def product_code():
    """The name Windows lists the installed BACKCORD under: Inno Setup's AppId
    in backcord.iss, where {{ is an escaped {, and _is1."""
    script = (ROOT / "packaging/windows/backcord.iss").read_text(encoding="utf-8")
    found = re.search(r"^AppId=\{(\{[0-9A-F-]{36}\})$", script, re.MULTILINE)
    if not found:
        raise SystemExit("packaging/windows/backcord.iss has no AppId")
    return found[1] + "_is1"


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def read_release(folder):
    """The version and SHA-256 of the installer in folder, once it matches the
    release's sums and these are signed for that version. The signature's words
    are read, not checked: scripts/sign-release and the updater do that."""
    found = [(path, match[1]) for path in sorted(folder.iterdir()) if (match := INSTALLER.fullmatch(path.name))]
    if len(found) != 1:
        raise SystemExit(f"{folder} holds {len(found)} installers of a stable release; it must hold one")
    installer, version = found[0]
    sums = folder / "SHA256SUMS.txt"
    signature = folder / "SHA256SUMS.txt.minisig"
    for path in (sums, signature):
        if not path.is_file():
            raise SystemExit(f"{folder} has no {path.name}: take the files of a finished release")
    if f"trusted comment: backcord v{version} SHA256SUMS.txt" not in signature.read_text(encoding="utf-8").splitlines():
        raise SystemExit(f"{signature} isn't the signature of v{version}")
    published = {name.strip().lstrip("*"): sha.lower() for sha, _, name in
                 (line.partition(" ") for line in sums.read_text(encoding="utf-8").splitlines())}
    actual = digest(installer)
    if published.get(installer.name) != actual:
        raise SystemExit(f"{installer} doesn't match {sums}")
    return installer.name, version, actual


def document(kind, fields):
    """One YAML file. JSON's strings and lists are YAML's too, which spares a
    dependency and every question of quoting."""
    lines = [f"# yaml-language-server: $schema=https://aka.ms/winget-manifest.{kind}.{SCHEMA}.schema.json", ""]
    for key, value in {**fields, "ManifestType": kind, "ManifestVersion": SCHEMA}.items():
        lines.append(f"{key}: {json.dumps(value, ensure_ascii=False)}")
    return "\n".join(lines) + "\n"


def manifests(installer, version, sha256, date=None):
    """The manifest's files: names and contents."""
    package = {"PackageIdentifier": IDENTIFIER, "PackageVersion": version}
    release = f"{REPOSITORY}/releases/tag/v{version}"

    def words(language):
        return {
            **package,
            "PackageLocale": language,
            "Publisher": "BACKCORD",
            "PublisherUrl": REPOSITORY,
            "PublisherSupportUrl": f"{REPOSITORY}/issues",
            "PackageName": "BACKCORD",
            "PackageUrl": REPOSITORY,
            "License": "Unlicense",
            "LicenseUrl": f"{REPOSITORY}/blob/v{version}/LICENSE",
            "ShortDescription": SHORT[language],
            "Description": DESCRIPTION[language],
            "Tags": ["chat", "discord", "rust", "voice"],
            "ReleaseNotesUrl": release,
        }

    return {
        f"{IDENTIFIER}.yaml": document("version", {**package, "DefaultLocale": "en-US"}),
        f"{IDENTIFIER}.installer.yaml": document("installer", {
            **package,
            "MinimumOSVersion": "10.0.0.0",
            "InstallerType": "inno",
            "Scope": "user",
            "InstallModes": ["interactive", "silent", "silentWithProgress"],
            "UpgradeBehavior": "install",
            "Protocols": ["backcord"],
            "ProductCode": product_code(),
            **({"ReleaseDate": date} if date else {}),
            "Installers": [{
                "Architecture": "x64",
                "InstallerUrl": f"{REPOSITORY}/releases/download/v{version}/{installer}",
                "InstallerSha256": sha256.upper(),
            }],
        }),
        f"{IDENTIFIER}.locale.en-US.yaml": document("defaultLocale", {**words("en-US"), "Moniker": "backcord"}),
        f"{IDENTIFIER}.locale.it-IT.yaml": document("locale", words("it-IT")),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, help="the folder with the release's files")
    parser.add_argument("--output", type=Path, default=ROOT / "target/winget")
    parser.add_argument("--date", type=lambda text: datetime.date.fromisoformat(text).isoformat(),
                        help="the day the release came out, as 2026-12-31")
    args = parser.parse_args()
    installer, version, sha256 = read_release(args.folder)
    target = args.output / "manifests" / IDENTIFIER[0].lower() / Path(*IDENTIFIER.split(".")) / version
    target.mkdir(parents=True, exist_ok=True)
    for name, contents in manifests(installer, version, sha256, args.date).items():
        (target / name).write_text(contents, encoding="utf-8", newline="\n")
    print(f"Wrote {target}")
    print(f"Check it on Windows with: winget validate --manifest {target}")


if __name__ == "__main__":
    main()
