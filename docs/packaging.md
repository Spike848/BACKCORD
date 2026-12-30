# Packaging and releases

How the Linux and Windows releases are made and published. Building and
checking BACKCORD for development is in [building](building.md).

## Linux AppImage

`scripts/build-appimage` makes the Linux release in `target/dist/linux`:
`BACKCORD-VERSION-x86_64.AppImage`, its `.zsync` file, the source snapshot and
`SHA256SUMS.txt`. All four go on the release page. AppImageUpdate, and AppImage
managers such as Gear Lever, find a newer release through the `.zsync` file,
named by the update information in the runtime:
`gh-releases-zsync|Spike848|BACKCORD|latest|BACKCORD-*-x86_64.AppImage.zsync`.
The first build compiles every dependency in the Nix sandbox; packing takes
about 10 seconds after that.

`scripts/build-appimage --keep-libraries` compiles the libraries in a Nix step
of their own (`libraries` in `nix/package.nix`), which stays in Nix's store and
serves the next release too while no library, feature, compiler or patched
crate in `vendor/` changed; a change to BACKCORD's own code or version then
compiles its own crates alone. The first such build takes no less time, and
`nix store gc` throws the step away. It's off by default, as it hasn't made a
release yet. To trust it, build both ways at one commit and compare the
programs. They should be the same file; if they aren't, see [how two builds can
differ](building.md#the-same-build-byte-by-byte) before using it:

```sh
cmp "$(nix build --no-link --print-out-paths .#appdir)/AppDir/usr/bin/BACKCORD" \
  "$(nix build --no-link --print-out-paths .#appdir-kept)/AppDir/usr/bin/BACKCORD"
```

Nix builds the binary, `nix/package.nix`'s Discord-only release build, and
`nix/appimage.nix` puts it in an AppDir with the desktop file, the icons and
the AppStream metainfo, `packaging/linux/io.github.spike848.BACKCORD.metainfo.xml`.
It sets the binary's interpreter to `/lib64/ld-linux-x86-64.so.2` and removes
Nix's RUNPATH, so the binary runs on the host's loader, glibc and libstdc++, as
one built on a distribution would. That's what lets the host's GPU driver,
Mesa or NVIDIA's, load into it: a driver needs the glibc it was built for, and
NVIDIA's must match the kernel module, so neither can come in the AppImage.
Nothing else is bundled either. Besides the C and C++ runtimes, the binary
links only GLib and PulseAudio's client, which every desktop has, and it
loads EGL, Vulkan, Wayland, X11 and PipeWire at runtime.

The derivation fails if the binary links anything else, or asks for a glibc
newer than 2.39 or a libstdc++ newer than GCC 14's. That covers Ubuntu 24.04,
Fedora 40, Debian 13 and anything newer. nixpkgs' glibc is newer than that, so
a nixpkgs update can raise what the binary asks for. Raise the floors in
`nix/appimage.nix` only knowing which distributions that drops. Older ones,
such as Ubuntu 22.04, would need a build against their own glibc.

`scripts/package-linux.py`, which runs in the development shell, with
squashfs-tools and zsync added from the shell's nixpkgs, adds the
licenses and notices, `THIRD-PARTY.json`, `SOURCE.txt` and `BUILD.json` to
`usr/share/doc/backcord`, as the Windows package has them, through the helpers
in `scripts/release_package.py` that both packaging scripts use. Then it
packs the AppDir with mksquashfs
(zstd level 19, 1 MiB blocks, fixed owners and times, so the same AppDir packs
to the same file) behind AppImage's official type-2 runtime, pinned by hash.
The runtime is static: it mounts the image with FUSE 3's `fusermount3` and
needs no libfuse, and `--appimage-extract-and-run` runs it without FUSE at all.
The flake sees only the files Git tracks, so add a new file under `nix/` or
`packaging/` before building.

Screen sharing hasn't been tried from the AppImage.

## Arch Linux packages

`packaging/arch/PKGBUILD` builds the Discord-only release from source with
Arch's toolchain, as `nix/package.nix` builds it: `cd packaging/arch && makepkg
-si`. It clones the tag of its `pkgver`, which `scripts/set-version` sets to a
stable version, so run `scripts/set-version 0.2.0` before committing and
tagging `v0.2.0`. The tag's commit holds the PKGBUILD, which can't hold its own
checksum, so that source has none; the libwebrtc archive keeps its own.
Nothing builds this PKGBUILD automatically: build it in a clean
`archlinux:base-devel` container before a release, about 6 minutes from cold.

The releases carry a package of their own binary instead. `scripts/package-arch`,
run after `scripts/build-appimage`, packs the AppImage's binary, desktop file,
icon, metainfo and notices into `backcord-VERSION-1-x86_64.pkg.tar.zst` beside
it, through `packaging/arch/release.PKGBUILD`, and adds it to
`SHA256SUMS.txt`. It's the AppImage's binary, which runs on the host's loader
and libraries, so the two packages can't differ. The script runs makepkg in an
`archlinux:base-devel` container with Docker, then installs the package there
and runs `backcord --smoke-test`, in about 20 seconds. A nightly's version
becomes `0.2.0nightly.20261020.5`, which pacman sorts after 0.1.0 and before
0.2.0, as SemVer sorts the nightly; with a dot before `nightly`, pacman would
sort it after 0.2.0. `sudo pacman -U` installs the file or its link; there's no
repository, so `pacman -Syu` doesn't update it.

## Nightly releases

A nightly is a prerelease built from `main`. The repository holds no workflow
that builds one: it is made with the same scripts as a release. Its version is
the next minor version, the day (UTC) and a number that puts two nightlies of
one day in order, such as `0.2.0-nightly.20261020.5`, with the tag
`v0.2.0-nightly.20261020.5`. `scripts/set-version` writes that version into
`Cargo.toml` and `Cargo.lock` before building, so the app reports it and the
packages and `SOURCE.txt` name it. Its `SHA256SUMS.txt` is signed by the
nightly key ([Signing releases](#signing-releases)). Every build zips the
source snapshot with the commit's time on every file, so the Linux and Windows
builds of one commit make the same file, and the release carries one. The
README's pictures and films, 42 MB, stay out of it: a note at the top of its
README and one in its `docs/images` say where they are.

Publish it as a prerelease. A prerelease is never `latest`, so the AppImage's
update information leaves stable installs on stable releases, and takes a
nightly AppImage to the latest stable release, not the next nightly.

## Which build is running

Settings shows which build it's in, in two lines under its sections, and
`backcord --version` prints it, so a report says at once whether it comes from
a stable release, a nightly or a build from source, and whether that has a fix
or a feature. A click on the lines copies them as one line for a bug report:

```
BACKCORD v0.4.0-nightly.20261107.12 · Nightly · 59391f96 · 2026-11-07
```

The channel is Stable, Nightly, Pre-release (a release whose version has some
other prerelease part, such as `0.5.0-rc.1`) or Development build, and the
commit and its day, in UTC, follow. A development build's first line names its
commit, not the version of the release it grew from. `src/build_info.rs` makes
the text, and `build.rs` gives it the commit.

A build is a release only when its packaging says so. `Cargo.toml` holds a
stable release's version between releases too, so the version alone would call
every build from source a stable release. `scripts/build-windows`, the
`release` package in the flake (which the AppImage holds) and the Arch
PKGBUILD set `BACKCORD_RELEASE`; a plain `cargo run` doesn't, and is a
development build. A nightly says what it is in its version, which
`scripts/set-version` sets.

The commit comes from Git where the build runs in a checkout of this
repository. Nix's sandbox has no Git, so the flake gives it `self.rev` as
`BACKCORD_COMMIT`, and the commit's time as `BACKCORD_COMMIT_DATE`; a release
built after `scripts/set-version` has a dirty tree, and the flake's
`dirtyRev` names its commit as well. This makes Nix rebuild the program for a
new commit even when no file it reads changed. A build outside a repository,
such as a source archive, names no commit. A build doesn't look for edits to
files on top of the commit, so a development build can't say it has them.

## Newer releases

Settings' About page shows the build, as the lines under the sections do, and
says whether a newer release is out. A line under the sections tells too:
"Update available" with the release's tag, and a click opens About. About
shows what's new in that release (see below) and offers Update and restart, or
Download, which opens the release's page in the browser, when this copy can't
replace itself. It also links to the website, the GitHub project and the
Discord server, each button with its mark.

Check for updates automatically is on unless a person turns it off in About, a fresh install
included. On, BACKCORD looks when it starts and every six
hours while it runs, with one request for the list of releases
(`api.github.com/repos/Spike848/BACKCORD/releases`) that carries only
`BACKCORD/VERSION` as its user agent and no account or identifier. A look nobody
asked for tells of a newer release in a notification, once for each release
(`announced_update` in `layout.json`), unless notifications are off or the
release was skipped; clicking it opens About. Check for updates looks once, whatever
the switch says, and doesn't notify. Nightlies count as newer only with
Update nightlies, so a stable install isn't offered one. A build from
source is never offered an update: its version is that of the release it grew
from, so every later release would look new. A nightly is offered the stable
release that follows it.

A look that fails says why in plain words (`update::plain`), with the
library's own in the log, and leaves an update an earlier look found on
offer.

`src/update.rs` compares versions as SemVer does and decides from the list
what to offer, in functions the tests call without a network;
`src/desktop.rs` keeps the last list for the session (its `Updates`), and
`crates/backcord-iced/src/updates.rs` asks for a look on its timer and shows
what was found, which About draws (`settings/updates.rs`). The saved choices
are `check_for_updates`,
`update_nightlies`, `update_goes_back`, `skipped_update` and `ran_before` in
`layout.json`.

It also works out how BACKCORD was installed, from the program's path, the
`FLATPAK_ID` variable, and `APPIMAGE` only when the program runs from that
AppImage's mount (`APPDIR`), as a program an AppImage starts inherits both: Scoop, Chocolatey, WinGet, the Microsoft
Store, Nix, Snap, Homebrew, Flatpak and a distribution's `/usr` are managed, and
About then says to update through that package manager.

### What's new

The text comes from the release's own description on GitHub, which
whoever publishes it writes: for a stable release a summary and a "What's new"
list, for a nightly the commits since the previous nightly. `update::notes_of` makes plain
lines of it: it leaves out the Install section, the folded "Other changes", the
link to the full comparison and the footer, and it takes the `feat(scope):`
before a commit line and the `by @name in <sha>` after it off. Only the newest
stable release and the newest nightly keep their text in memory. The release's
page has the rest.

### Updating itself

An update that's ready during a call doesn't restart BACKCORD: a notice says
it will as the call ends, and then it does (`updates::waits_for_call`,
finished in `App::settle`). Until then About says so and offers Leave the
call and restart (`Event::RestartNow`), which does it at once. BACKCORD quit before that puts it in
place as it ends and starts nothing (`main::install_quietly`), so the next
start is the new version.

Update and restart is shown only when this copy can replace itself, and
installs only what a person asked for: there is no automatic install.
`src/update/install.rs` does the work, for three installs:

- **A Linux AppImage** that the person can write to. The release's AppImage
  streams to `.backcord-update-PID-N.part` beside the old one, a file of its
  own for each attempt, hashed as it arrives. Cancel stops it only while it
  downloads; the AppImage is never tried or renamed once cancelled.
  Unless its SHA-256 matches the release's signed `SHA256SUMS.txt` it is
  deleted. It
  then runs once with `--smoke-test` (a minute at most), so a build that
  can't start on this computer never replaces one that can. A check that runs
  out of time refuses the update too, as no old file is kept. It is renamed
  over the old file, which is atomic on one filesystem, and BACKCORD
  restarts into that path. The running program keeps the old file open
  until then.
- **Windows' installer**, when `unins000.exe` is beside the program (the
  installer wrote it) and the folder can be written to. The release's
  `BACKCORD-VERSION-windows-x64-setup.exe` is downloaded to
  `%TEMP%\backcord-update` and checked the same way. BACKCORD quits, and a
  hidden `cmd` runs the installer with `/SILENT /SUPPRESSMSGBOXES /NORESTART
  /CLOSEAPPLICATIONS`, waits for it, starts BACKCORD again and deletes the
  installer; the installer's log stays beside it for three days. A silent run of the
  installer starts nothing itself, so that `cmd` does, and leaves starting at
  sign-in as Settings has it. A path that holds a `%`
  or `"` is refused, as `cmd` would read it as more than a name. If `cmd`
  can't start, the old BACKCORD starts again.
- **Windows' portable ZIP**, any other copy on Windows x64 whose folder can
  be written to. The release's `BACKCORD-VERSION-windows-x64.zip` is
  downloaded to the temporary folder and checked the same way, and its
  `backcord.exe` is unpacked to `.backcord-update-PID-N.exe`, a name of its
  own for each window and attempt: the ZIP keeps
  everything in one folder, `BACKCORD-VERSION-windows-x64/`, so the program
  is looked for at the top or one folder down, `BACKCORD.exe` in any case,
  or else the one program there. It then runs once with `--smoke-test`, as the
  AppImage does; one that doesn't pass is deleted, and the page says why. A
  check still running after a minute (a slow disk, an antivirus reading the
  whole program first) is stopped, noted in the log, and the update goes on. Once
  BACKCORD has quit, the running program
  is renamed to `.backcord-old.exe`, which Windows allows, the new one takes
  its name, and BACKCORD starts again; the next start removes the old one. If
  the new one can't be started then (an antivirus took it, a rule blocks it),
  the old one gets its name back and starts instead (`install::put_in_place`).
  If it can't get its name back either, it starts from `.backcord-old.exe`,
  and a new one that never went in is kept beside it.
  A name with a version in it, such as `BACKCORD-1.3.1-windows-x64.exe`,
  takes the new version instead (`versioned_name`), unless another file
  already has that name; `BACKCORD.exe` stays as it is. On Windows a
  program named for another version renames itself as it opens its window and
  starts again from the new name (`name_for_version`), so an update by a
  version that kept the old name ends up named right too.

  A release also carries that program alone, for updates only:
  `BACKCORD-VERSION-windows-x64.update`, over a fifth smaller than the
  ZIP. It isn't a program to open or unpack by hand. A copy from 1.9.9 on
  downloads it instead (About and Go back one version show its size); earlier versions don't know its name and go on with the ZIP. It
  is checked as the ZIP is, by its line in the signed `SHA256SUMS.txt`, and
  `src/update/packed.rs` unpacks it: one zstd frame alone, with the program's size
  (1 GiB at most, and exactly that many bytes) and a checksum, looking back 8 MiB
  at most, so that unpacking takes that much memory and three small buffers.

  Before compressing, `scripts/update_file.py` rewrites the numbers in the
  program that hide what repeats. The address in a call, a jump, or a `mov` or
  `lea` of something in the program is counted from the instruction, so it
  differs at each caller of the same function: it's counted from the program's
  start instead. The rows of the unwind table (`.pdata`) are written as
  distances from the row before. The frame starts with where those are and the
  program's SHA-256; the app puts the numbers back while it unpacks, and what
  comes out must have that SHA-256, so the program is the same byte for byte.
  On a build just after 1.9.8 (226,141,696 bytes) the file is 71,127,115 bytes,
  and with zstd alone it was 78,144,064.

  When the release has no such file, GitHub answers with an error for it, its sum is
  missing or differs, or it doesn't unpack, the ZIP is downloaded instead, with
  its own checks; the log says why. A connection that drops, a full disk, GitHub
  limiting this network and Cancel end the update instead of starting a larger
  download. A download cut off is asked for again, up to four times, after 1, 2, 4
  and 8 seconds: from where it was, or from its beginning where the server
  sends no parts. The signed sum is of the whole file either way. Started again
  by hand, it starts from its beginning, whichever file it is. The program is the only file an update of a portable copy replaces,
  from either: the licenses and `README.txt` beside it stay the older ones.

An update cut off halfway, by a crash or the power, is done again from About:
until its last step the old program is untouched. What it left is removed by a
start more than three days later (`remove_leftovers`): downloads, installers
and logs in `%TEMP%\backcord-update`, and a `.backcord-update-PID-N.exe` never
put in place. A Setup cut off halfway leaves the old program or the new one; running it again
finishes, and removes the `is-*.tmp` file the first left. One gap stays: the
power going between a portable update's two renames leaves the old program
under `.backcord-old.exe` alone, to be renamed by hand.

Everything else is left alone, with the reason on the page: a package manager's
or Flatpak's copy (it updates it), a build of one's own elsewhere than on
Windows x64, a
release without the file for this install (nightlies carry no Windows
installer, so a Windows install is offered Download for them), a release
without `SHA256SUMS.txt` or its signature, and a folder that can't be written
to. Any failure (no network, a signature or sum that doesn't match, a failed
start-up check) is shown on the page with the old BACKCORD still running and
the downloaded file removed. Cancel stops a download that is still going.
Before anything is downloaded, `src/update/signature.rs` checks the sums'
signature, so a release someone changed on GitHub isn't installed; the sums
then catch a broken or cut-off download. A portable copy's program is unpacked
from the file that was hashed, still open, which on Windows no other program can
write to meanwhile. The installer is started by its path, so it's hashed again
just before, and held open against changes until BACKCORD ends. An AppImage is
closed before it's tried, as Linux runs no file that's open for writing.

The window ends with `backcord_iced::Exit::Update`, and `main::finish_update`
finishes it once the window, the tray icon and the session are gone. Test it
with `cargo test --profile fast update`: the tests serve files from a
local HTTP server, and on Unix start a script as the AppImage.

### Going back one version

About's Go back one version returns to the version before. Nothing is looked
for until its button is pressed, and nothing downloaded until its question is
answered. It shows where a copy replaces itself: not for a package manager's,
whose own command does it, nor for a build from source.

- **Which one** (`src/update/go_back.rs`): the version that installed a newer
  one on this PC, whose tag is kept once the update is in place
  (`ran_before` in `layout.json`, not in a backup), else the newest listed
  release older than this one, and the question says which of the two it is.
  With its file or signature missing the reason shows; it goes no further
  back than that. From a stable version a nightly is offered only if it ran
  here. A version put in by hand isn't known to have run. The version that
  leaves hands its tag to the one it starts, in `BACKCORD_UPDATED_FROM`, and
  that one notes it if it's newer (`go_back::came_from`), so an update that
  fails leaves the tag that was there. When BACKCORD quits with an update
  waiting, nothing starts to note it: it's noted once the swap is done, or, for
  the installer, as Setup starts, whose end nobody waits for.
- **How**: it's fetched again from its release and goes through the update's
  own path (`install::prepare`): the sums signed by a key this build trusts,
  with that release's tag in the signed comment, and the file's SHA-256 among
  them. No copy of the program is kept for it, which would take its size on
  disk. So it needs the network, and a BACKCORD that starts: one that doesn't
  goes back [by itself](#a-new-version-that-keeps-failing), if that's on, or is
  replaced by hand, from the release's page.
- **Only when asked**: `update::decide` offers only a newer version, so an old
  signed release put at the top of the list isn't an update to anyone. The
  way back starts only at the question's button, which names the version;
  should the list change meanwhile, nothing is installed. Whoever controls
  the list could still hide releases, so that the question names an older
  one than it should: that's why it names it.
- **After it**: the older version neither notifies of the one just left nor
  puts its banner up (`announced_update` and `dismissed_update` hold its
  tag), and its About still offers it. A newer one is told of as ever.

What the newer version wrote stays. `layout.json` is changed a key at a time,
so the keys an older version doesn't know stay in it. What it doesn't read, the
question lists (`CHANGES`, by the release that first wrote it):

| Since | What an older version does |
| --- | --- |
| 1.9.8 | Settings' secrets are sealed (`bck-sealed-1:`): 1.9.7 takes the sealed text for the key or token, and leaves out a proxy with a login, connecting without it. |
| 1.9.9 | Stalking's logs are `.sealed`: 1.9.8 reads only the `.json` ones, and writes those, in the clear. They're sealed at the next update. |
| 1.9.9 | App Lock's password is the same, but windows of other accounts don't lock with it, and wrong ones are forgotten when BACKCORD restarts. |
| 1.9.9 | `delete-in-servers-ID.sealed` isn't read: a deletion under way stops. |

The files with what's new since the last whole write (`…-latest.json`) aren't
among them: they go into the whole ones as BACKCORD closes, which it does to
go back. A release that changes what a file holds, so that the version before
can't read it, adds its line to `CHANGES` and here.

### A new version that keeps failing

With Go back if a new version doesn't start on (Updates, `update_goes_back`, off
unless turned on, shown where a copy replaces itself), an update is on trial
(`src/update/trial.rs`):

- **What's kept**: as the update goes in, the program that ran is kept beside
  the new one as `.backcord-before.exe` (`.backcord-before` beside an
  AppImage), as a second name for the same file where the disk has those,
  else a copy. `update-trial.json` in the data folder notes its
  version, its name and its SHA-256. If either can't be written the update goes
  on without a trial.
- **What fails**: a start that neither lasts three minutes with its window drawn
  nor ends as it should: a crash, a kill, a hang. One that ends as it should
  begins the count again, unless it was to show a window and drew none. A
  start in the tray needs none. Windows shutting down isn't counted, nor a
  start whose GPU failed, which goes on in one on the CPU. Chat windows, accounts'
  own windows and a second BACKCORD on the folder aren't counted either.
- **Going back**: after three failed starts in a row (Safe Mode's limit, which
  would come next) the following one, before its login and its window, checks the kept
  program's sum, puts it back under its old name as an update is put in
  (`install::put_in_place`), starts it and ends. Safe Mode's count begins again. A
  program missing or changed isn't used: the new version goes on, and Safe Mode
  comes as usual.
- **Once**: the version left is noted. It's skipped (`skipped_update` in
  `layout.json`), so neither the notification, the banner nor Updates
  offers it, and a newer one is offered as ever; put in again by hand, it gets
  no second trial. The version that's back says what happened in a banner until it's dismissed.
- **Once it works**: a start that lasted removes the kept program and the note.
  The trial costs one sleeping thread for those minutes; without one, a start only looks
  whether the note is there.

Nothing is downloaded and no signature check changes: only the file that ran on
this PC goes back in. A new version that can't get as far as this check, as
one whose program doesn't load, can't go back; the start-up check before the
update is for those. After Setup, Windows' list of apps goes on naming the newer
version until the next update.

A release that closes a security hole sets `go_back::LOWEST` to its own
version, and later ones keep it: from them nothing goes back by itself to a version
older than that. None is set yet. The list of releases can't change it, as it's in the
signed program.

### Trying another BACKCORD

About's Try another BACKCORD, shown in a build made by hand too, starts
another program the person picks in this one's place, to compare the two
(`crates/backcord-iced/src/updates/other.rs`, `src/other_program.rs`). One at a
time: a data folder has one BACKCORD.

- **Which one**: the file must carry words every BACKCORD since 1.8.8 has, or
  it isn't asked about at all. Any file can carry them, and no release says its
  programs' sums where BACKCORD can read them, so the question, with the whole
  path, says that nobody knows who made it, and whether Windows marks it as
  downloaded from the internet. Nothing of it runs before the yes; then
  `--version` names it and its `--smoke-test` must pass. What an older version
  doesn't read (`CHANGES`) is known only then, and asked about once more.
- **The same file**: its SHA-256 is taken as it's looked at, and compared
  before it's run and right before `main` starts it; on Windows the file is
  held open meanwhile, so nobody writes, renames or deletes it. Elsewhere it
  could still change in the instant between the last comparison and the start.
- **Going**: the settings are copied (Settings Backup's "Before trying
  another BACKCORD"; the last two stay, and the one from before the first
  try until the next first one), the window closes, and `main` starts
  the other with the same arguments and `--data-dir` with this folder, as it
  would open the portable one beside itself (`Exit::Other`). One
  that can't be started leaves this one, which starts again. In a call the
  button says that it leaves it. While an update downloads it waits.
- **Coming back**: `compared_programs` in `layout.json` (never in a backup or
  a copy) keeps the programs' paths, versions and SHA-256, the one the
  person had first. Switch to it goes to the last other one with no question,
  once its `--smoke-test` passed; if its file changed since, as an update's
  does, it's looked at and asked about as a new one. An update that renames
  a program renames it there too. A
  build from before this has no such button, and the question says to open
  this program by hand.
- **Meanwhile** starting at sign-in and links go on naming the program the
  person had (`other_program::on_trial`), also when the one tried is updated.
  Keep the one open now forgets the others, and both name it at once. A build from before this
  points them at itself, and the first one puts them back as it starts.

Only the settings are copied: messages, drafts and the rest are shared, and
two builds with one version number may write them differently.

It isn't offered in the preview, a chat's or another account's window, nor
in an AppImage.

### New tags

A setting added by an update shows a NEW tag until the person has been on its
page, and so does its section's entry in the list
(`crates/backcord-core/src/new_tags.rs`). Each tagged setting is listed there,
in `NEW`, with the release it first shipped in.
A setting is new when that release is newer than the version the person's
`layout.json` counts as having met (`first_version`) and they haven't left its
section since; leaving the section or closing Settings saves it as seen
(`seen_new`). A fresh install has met every setting that exists, so it sees no
tags until an update brings a setting; a layout from before the tags existed
has met 0.3.0, so everything tagged since shows. Updating over several
releases without opening Settings shows what each one added.

To tag the next new setting, add its key, page and release to the list and
mark its row in Settings' page with `self.fresh("<key>")`; a test
(`every_tagged_setting_has_its_tag`) fails if a listed setting has no tag on
a page. Remove an entry once its release is old.

## Signing releases

Every release publishes `SHA256SUMS.txt.minisig`, a
[minisign](https://jedisct1.github.io/minisign/) signature of its sums, and
Update and restart installs nothing without it. The app carries the public
keys, `packaging/keys/*.pub`, and checks with the `minisign-verify` crate. Two
kinds of key sign, and the app takes each only for its own releases:

- **Stable**, `stable.pub`, for every version that isn't a nightly. Its secret
  key is in `~/.minisign/backcord-stable.key` on the maintainer's machine,
  behind a password, and never on GitHub. `stable-backup.pub` is a second key,
  kept offline apart from the first, for when that one is lost or has to be
  retired: without it, installs would have to be updated by hand.
- **Nightly**, `nightly.pub`, for nightlies only. Its secret key is
  not in this repository. Whoever gets it can sign nightlies, which reach only the people who turned nightlies on.

The trusted comment, which the signature covers, is `backcord TAG
SHA256SUMS.txt`, and the app requires the tag of the release it is
installing, so one release's signed sums can't stand in for another's.

A stable release is signed on the maintainer's machine once its sums are final, with `scripts/sign-release DIR
TAG`, which asks for the key's password and checks the signature against the
keys in `packaging/keys`. Built elsewhere, say by a workflow that leaves a
draft release, the release is signed the same way: download its
`SHA256SUMS.txt`, sign it, upload the signature and publish.

Before signing a release whose files were put together by hand, run
`python3 scripts/pack-update.py DIR/BACKCORD-VERSION-windows-x64.exe` in the
Windows dev shell, which has `zstd`. It writes the smaller update file beside
the program (a little over a minute for that of 1.9.8), unpacks it again within
the app's limits, and adds its line to `SHA256SUMS.txt`; it refuses sums already
signed. Publish the `.update` with the other files, and keep the ZIP: every
version before 1.9.9 updates from it, and later ones fall back to it.
`scripts/package-windows.py` makes the file by itself.
`testing/test_update_file.py` tests both steps.

A new key is made with `minisign -G -p packaging/keys/NAME.pub -s
~/.minisign/backcord-NAME.key`. A build trusts the keys it was built with, so
a key added now signs releases only once the builds that carry it are what
people run; a key retired from the list stops releases it signed from
installing in builds made after.

The tests sign with their own keys in `src/update/testdata`, without a
password; `src/update/testdata/sign` remakes their signatures after a test
changes what it serves.

## Checking the Windows installer

`scripts/sandbox-installer` checks the installer in
[Windows Sandbox](https://learn.microsoft.com/windows/security/application-security/application-isolation/windows-sandbox/),
away from the installed BACKCORD and its data. On Windows Pro or Enterprise,
with the feature turned on:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/sandbox-installer/prepare.ps1 -New BACKCORD-NEW-windows-x64-setup.exe -Old BACKCORD-OLD-windows-x64-setup.exe
```

`prepare.ps1` copies both installers and the check into a new folder and fills
in `installer.wsb.in`; it runs neither. Opening the `installer.wsb` it names
starts the sandbox, without network, which runs `check.ps1` and writes
`results\report.txt`. `check.ps1` refuses to run anywhere else. It covers:

- a clean install, and uninstalling with the data kept;
- uninstalling while BACKCORD runs (its preview), with the data deleted;
- an install whose program is missing or broken, or whose uninstaller is
  missing: installed again, and uninstalled as it is;
- an update over the older version: the data, starting at sign-in and a
  deleted desktop shortcut stay as they were, the older version's notices go;
- an update ended after 0.3, 1, 2, 4 and 8 seconds, then run again.

Without `-Old` the last two are skipped. Setup's and the uninstaller's pages,
SmartScreen and an update through BACKCORD itself are checked by hand.

## WinGet manifest

`packaging/winget/make-manifest.py FOLDER [--date YYYY-MM-DD]` writes a stable
release's [WinGet](https://learn.microsoft.com/windows/package-manager/package/manifest)
manifest from the files of its page: the installer, `SHA256SUMS.txt` and
`SHA256SUMS.txt.minisig`. It refuses a nightly, the full preview, an installer
that doesn't match the sums, and a signature made for another version (it reads
the signature's comment; `scripts/sign-release` checks the signature). The
version, installer and English and Italian texts go to
`target/winget/manifests/s/Spike848/BACKCORD/VERSION`, for
`winget validate --manifest`. It sends nothing: submitting it to winget-pkgs is
a person's decision. An install by WinGet is the installer's own silent one, so
it doesn't start BACKCORD at sign-in, and Update and restart goes on working.
`testing/test_winget_manifest.py` tests it.

## The app icon

`packaging/icon.svg` is BACKCORD's icon: the logo in marigold, its dots in
on-accent ink, so it reads on a light taskbar as well as a dark one. The UI
keeps drawing `crates/backcord-iced-kit/icons/logo.svg`.

On Linux the window's app ID is `io.github.spike848.BACKCORD`
(`APP_ID` in `src/main.rs`).
Wayland desktops show a window's icon only through the desktop entry of that
name, `packaging/linux/io.github.spike848.BACKCORD.desktop`;
`scripts/install-desktop-entry [EXECUTABLE]` installs it and the icon for
this user, running `target/release/BACKCORD` unless told otherwise. The
AppImage installs nothing, so BACKCORD run from one writes the entry and the
icon to `~/.local/share` itself before it opens its window
(`src/desktop_entry.rs`), with Exec and TryExec naming the AppImage. It
rewrites them when the AppImage has moved, and leaves them alone when a package
has its own entry in `XDG_DATA_DIRS`, or an AppImage manager such as Gear Lever
made one that runs the same file. On X11 the window also carries the icon
itself. Notifications name the entry, so the notification server shows the
same name and icon.

On Windows, `build.rs` compiles `packaging/windows/backcord.rc`, with
`version.rc` ([what the program says of itself](windows-beta.md#what-the-program-says-of-itself)),
with `llvm-rc`, or the Windows SDK's `rc.exe` where there is none,
and links the icon into `backcord.exe`, for Explorer and shortcuts; the window
loads it from there for its title bar and the taskbar, each at the size
Windows draws it. After changing `icon.svg`, run `scripts/make-windows-icon`
to draw `backcord.ico` again.
