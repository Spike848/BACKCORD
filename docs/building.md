# Native builds

## Shells

Three Nix shells cover the work:

- `nix develop path:./nix` is the development shell. Run every `cargo` command
  in it, as `nix develop path:./nix --command cargo ...`. It also provides
  `bun` for the fake Discord.
- `nix-shell --impure testing/display/shell.nix` adds Weston,
  PulseAudio, the ALSA plugins and FFmpeg to it, for the private display that
  `scripts/ui-session` starts.
- `nix develop path:./nix#windows` cross-builds for Windows; see the
  [Windows beta guide](windows-beta.md).

The repository's own `flake.nix` builds no shell, only the package that
`nix profile add github:Spike848/BACKCORD#backcord` installs: the Discord-only
release build, from `nix/package.nix`. It shares libwebrtc and the
system libraries with the development shell through `nix/native.nix`, and pins
the same nixpkgs in its own `flake.lock`. `nix build` puts it in `result`.
It also builds the AppDir that the [AppImage](packaging.md#linux-appimage) is packed from.
`nix/package.nix` holds one hash per Git dependency's repository and commit,
in `outputHashes`. Moving a Git dependency to another commit needs a new
hash there; a `nix build` with the old one prints it.

## Without Nix

On Linux, `cargo run --locked` works without Nix too, with rustup, which
installs Rust 1.97.1 from `rust-toolchain.toml`, and the tools and libraries
the Arch package builds with, in `packaging/arch/PKGBUILD`. Cargo downloads
the same libwebrtc archive the Nix shell pins.

## Dependencies

BACKCORD pins Rust 1.97.1 and iced 0.14.0. Cargo.lock pins the complete Rust
graph. iced's two renderers, its text shaper, cosmic-text, and cryoglyph, which
draws the text on the GPU, are patched in `vendor/`; see [dependency sources](#dependency-sources) and [the vendored
toolkit](client/toolkit.md).

The Matrix SDK revision follows the pinned MatrixRTC revision. Keep those two
sources together when upgrading.

Every emoji BACKCORD draws, in the picker, reactions, suggestions, names and
message text, is drawn from Twemoji's pictures, the artwork Discord's client uses: `vendor/twemoji` is
`assets/72x72` from https://github.com/discord/twemoji at the revision
`vendor/twemoji/REVISION` names, under CC-BY 4.0, which asks for the attribution
`vendor/twemoji/README.backcord.md` gives. `crates/backcord-iced/build.rs` makes them
one font the window loads (`emoji_font_tables.rs` beside it writes the font's
tables). The font maps each single emoji's own code point and joins each sequence
of several, such as a flag or a skin tone, into its picture with GSUB ligatures, so
text draws Twemoji's picture for an emoji as typed; no system emoji font is used,
and the picker lists only the emoji Twemoji has a picture for. `scripts/release_package.py` copies the
licences and attribution into each package and `THIRD-PARTY.json`. Update by
taking the new commit's files over these, as `vendor/twemoji/README.backcord.md`
says.

LiveKit's Rust crates must stay on the mutually compatible versions in
Cargo.lock. Do not run an unrestricted `cargo update`. Upgrade against the
MatrixRTC lockfile and rebuild the native media stack. On Linux, the Nix shell
supplies libwebrtc `webrtc-51ef663`, matching webrtc-sys-build 0.3.18. Updating
that crate requires updating the archive URL and checksum in `nix/native.nix`
(Linux) and `nix/flake.nix` (Windows) too.

The Linux environment includes ALSA, PulseAudio, fontconfig, FreeType, GLib,
Wayland, X11, Vulkan, OpenGL, OpenSSL, Clang 21, CMake, pkg-config, Protobuf
and NASM. It uses the host's graphics driver under `/run/opengl-driver/lib`. A
real display session is required to open the window. It draws on the
GPU, with wgpu, by default; `--renderer software`, or turning the GPU setting
off, draws on the CPU with tiny-skia, and a GPU that can't start falls back to
the CPU. See [the
window](client/window.md#building-and-running).

The first build downloads dependencies and compiles native C++. Cargo uses every
core. On a machine with 8 GB of memory, set `CARGO_BUILD_JOBS=2` so the Matrix
SDK and the C++ media bindings do not exhaust it.

Development builds omit debug symbols for dependencies; the app keeps line
tables. They optimize DeepFilterNet's crates and turn off the debug assertions
of tract-core, which only tests build and which reject its model; see
Cargo.toml. Release builds strip
symbols and use no LTO, which made both platforms' binaries bigger for no
measured speed. Use them for builds people run. A struct of hundreds of fields
that derives `Deserialize` can take megabytes on Windows, as `layout::Prefs`
did: `kept_by_field!` (`plugin_batches.rs`) reads it field by field instead. The `measure` profile
optimizes like release, keeps symbols and builds incrementally. Use it for
[measurements](measurements/README.md) and profiling: `cargo build --profile
measure`. The `fast` profile has the same settings in a target folder of its
own, `target/fast/`. Use it for tests, local runs and checks: `cargo build
--profile fast` or `cargo test --profile fast`. Builds to measure then stay
apart from the ones everyday work replaces.

The `light` profile is one to try: `fast`, in `target/light/`, with this
repository's own crates optimized at level 1 instead of 3. They compile
sooner and their tests run slower, and nothing uses it unless asked. Its first
build compiles every library again. Compare the two after the same edit of one
crate, compiling and running together:

```sh
touch crates/backcord-core/src/lib.rs; time cargo test --locked --profile fast --workspace
touch crates/backcord-core/src/lib.rs; time cargo test --locked --profile light --workspace
```

Never measure with `light`: the `_cost` tests, `scripts/bench-discord` and
`scripts/practice-call` stay on `fast` or `measure`.

A plain `cargo build`, `cargo build --workspace` (`scripts/check`'s) and
`scripts/ui-session`'s build give `backcord-core`, the window and the binary
the same features, so after an edit only the first of them compiles: Cargo
compiles a crate once per set of features, and these three are the slowest.
Two things keep them alike. The root's `discord` feature also turns on
`backcord-core/default`, which `--workspace` turns on as it selects the core.
And the programs ui-session runs beside BACKCORD, `testing/tray_host.rs` and
`testing/record_host.rs`, are the package `testing/hosts`, not examples of
the root: an example builds with the root's dev-dependencies, which turn on
`backcord-core/test-fixtures`. Tests do build with that feature, so `cargo
test` compiles those crates once more, apart from these.

### What runs often

The Windows release is compiled with counts of what ran in a tour of the app
(profile-guided optimization): `packaging/windows/counts.profdata.zst`, which
`scripts/release-env` unpacks into `target/` and gives to rustc. What ran often
is made fast and everything else small (`-pgso-lwss-only=false`). Going through
servers, channels, messages and settings against the fake Discord, that took
7.9% fewer processor cycles than the same code without it, for a program of
184.2 MB instead of 178.7; without the small part, 7.4% and 189.7 MB. The
counts fit the functions they were made from: one changed since is compiled as
without them, so old counts cost speed, never correctness. Linux builds have
none.

Make them again before a release that changed a lot, or when
`rust-toolchain.toml` changes:

1. `BACKCORD_COUNT=1 scripts/build-windows` leaves a program that counts in
   `target/counting/x86_64-pc-windows-msvc/release/`.
2. On Windows, run it on the fake Discord (`testing/fake_discord.ts`), never on
   an account, with `BACKCORD_DISCORD_TEST_SERVER` set to its address,
   `--data-dir` an empty folder and `LLVM_PROFILE_FILE` a path ending in
   `%p.profraw`. Go through what people do every day for some minutes: servers,
   channels, scrolling, typing, pictures, settings. Close it from its own
   menu: a program that's stopped writes no counts.
3. With the toolchain's `llvm-tools` component, `llvm-profdata merge --sparse -o
   counts.profdata *.profraw`, then `zstd -19 counts.profdata`, into
   `packaging/windows/`.

### Dependency sources

BACKCORD patches these crates in `vendor/`, through `[patch.crates-io]` or a path
dependency in Cargo.toml:

- `matrix-rtc-livekit`: Element's matrix-rust-rtc at `5831af8`, with native
  audio tracks and cancellable joins.
- `webrtc-sys`: webrtc-sys 0.3.35 with a Windows link fix, a capture gain hook,
  remote track volume and camera capture from pooled buffers.
- `davey`: davey 0.1.4, keeping its key packages when a Go Live stream's group
  id changes, and reading a frame's overlong nonce without panicking.
- `tungstenite`: tungstenite 0.26.2, giving back the read buffer a large frame
  such as Discord's READY grew.
- `iced_tiny_skia`: iced 0.14's CPU renderer, 0.14.1: pictures drawn from the
  app's own pixels and copied
  onto the frame with their round corners, glyphs copied the same way, clips
  by rectangle instead of a window-sized mask, quads, gradients and shadows
  filled only inside the clip, damaged regions merged, and a hook through
  which the client draws video frames itself with libyuv, which the libwebrtc
  archive already links in.
- `iced_wgpu`: iced 0.14's GPU renderer, 0.14.0: round image corners where
  the quad shader puts them, each corner's own radius, and pictures up to 4K
  uploaded in the frame that draws them, so a stream's frames show; and on
  Windows DX12 before Vulkan, presenting through DirectComposition with
  premultiplied alpha, so a transparent window (the game overlay) is;
  pictures staged for upload at 512-byte offsets, where DX12 copies from
  without a buffer of its own (each picture's upload made one, and running
  out of memory for it ended BACKCORD); on Windows an instance of Direct3D
  12 alone when the machine has an adapter for it, so Vulkan's and OpenGL's
  drivers aren't started too (about 35 MB less memory and a third less of
  the start's CPU on an NVIDIA card), its adapters found once, and its
  device and pipelines made, ahead of the window; the pipelines made at once, on three threads; a staging belt that drops the chunks
  unused for five seconds, and the image worker's chunks made for one large
  picture as soon as it is uploaded, where wgpu's kept every chunk mapped
  until the window closed; each picture the image worker uploads in a
  texture of its own shape, where stock made a square of its longer side; the device's errors logged, not a panic,
  and its loss told to the client, which makes its windows again; and WARP,
  which draws on the processor, never taken for a GPU; and a layer's text
  drawn again as prepared while nothing of it changes, where stock prepared
  all the window's text each frame; its quads and pictures written to the GPU
  again only when they change; small pictures in textures added one by one,
  never copied; two frames waiting for the screen at most, not one; and a
  primitive's shaders compiled on a thread for a client that asks
  (`primitive::ready`).
- `iced_winit`: iced 0.14's window loop, 0.14.1, presenting new frames of
  moving pictures without updating or drawing the window's widgets, and
  redrawing one window rather than all.
- `iced_runtime`: iced 0.14's runtime, 0.14.0: overlays laid out again as
  they're drawn, and what `iced_winit` needs for frames of pictures alone.
- `iced_futures`: iced 0.14's subscriptions, 0.14.0, waking a thread only for
  an event its listener wants, not for each frame and move of the pointer.
- `cosmic-text`: cosmic-text 0.15.0, the text shaper, telling
  the client which characters no loaded font has, so it can load a system
  font that covers them.
- `cryoglyph`: cryoglyph 0.1.0, which draws the shaped text on the GPU,
  stretching the letters it has while what holds them grows or shrinks.
- `deep_filter`: libDF, DeepFilterNet's Rust implementation, from its
  repository at `d375b2d` (crates.io has only its 0.2.5), with the model it
  builds in, that model's networks written out rather than run by tract, which
  only the tests build, to compare the two, and taking a stereo sound's two
  ears by one decision.
- `nnnoiseless`: nnnoiseless 0.5.2, RNNoise in Rust, its library alone, also
  taking two ears by one decision.

`vendor/x264-src` isn't a patched crate but x264's own C source, unchanged and
trimmed to what an 8-bit encoder library uses, with a build script in place of
its configure and Makefile. Go Live and the camera encode H264 with it; NASM
assembles its x86-64 code, so every shell, package and native build needs
`nasm`.

`vendor/ffmpeg-src` is FFmpeg's source trimmed to its hardware encoders
(NVENC, AMF on Windows, VA-API on Linux) and its HEVC decoder, with
nv-codec-headers', AMF's and libva's headers and configure's output for
Linux and Windows, all made by its `update.sh`, which configures Windows
with clang-cl against the MSVC runtime and SDK cargo-xwin downloads; three
patches let NVENC, AMF and VA-API change their bitrate without a keyframe.
Its build script compiles it, and NASM assembles its x86-64 assembly, with
every symbol prefixed, apart from the FFmpeg in libwebrtc, and it loads
libva, NVIDIA's driver and AMD's AMF runtime only when an encoder opens.
Its `README.backcord.md` explains the rest. Targets without a `gen/` folder build without hardware
encoding or H265 decoding.

`vendor/blood-pictures` is the picture decoders of
[Blood](https://blood-lang.org)'s standard library behind a C interface, built
ahead as `backcord_pictures.lib`: still JPEG, PNG and WebP pictures are read
with them on Windows, on a processor with AVX2, and with the `image` crate
anywhere else and for what they refuse (`crates/backcord-core/src/still.rs`).
A moving GIF's or WebP's frames go through them too, each wrapped in a file of
its own and put on the canvas by `crates/backcord-core/src/chat/moving.rs`.
Blood's compiler isn't needed to build BACKCORD; `scripts/build-blood.ps1`
makes the library again, on Windows.

Each has a `README.backcord.md` with its changes.

Crates that aren't vendored are in
`~/.cargo/registry/src/index.crates.io-*/NAME-VERSION/`. The Matrix SDK is a git
dependency; its checkout is `~/.cargo/git/checkouts/matrix-rust-sdk-*/c6ad52e/`,
the short form of the revision pinned in Cargo.toml. libwebrtc's headers are in
`$LK_CUSTOM_WEBRTC/include` inside the development shell.

### Media libraries

Three libraries decode and encode media, each for its own formats. The C
files named here are in `crates/backcord-core/native/`.

- LiveKit's libwebrtc archive, `$LK_CUSTOM_WEBRTC` in the development shell,
  holds libvpx, dav1d, libyuv and Chromium's FFmpeg, which has H264 and
  common audio codecs but no HEVC decoder. `decode.c` decodes watched VP8
  and H264 streams with it, and `av1.c` watched AV1 with its dav1d.
  `video.c` plays video files: libavformat demuxes, libavcodec decodes
  H264 and the sound, libvpx VP8 and VP9, dav1d AV1, and libyuv converts to
  RGBA. AV1 decodes one picture at a time, its tiles on up to three threads
  at 1080p and four at 4K: with two pictures at once, a damaged file can have
  dav1d wait for ever. `video.c` also decodes the soundboard's MP3
  and Ogg sounds, which have no pictures. `vp8.c` and `clip.c` encode VP8 and VP9
  with libvpx, `picture.c` scales with libyuv, and `camera.cc` captures
  through libwebrtc's capture module.
- `vendor/ffmpeg-src` holds only the GPU encoders, which `hwenc.c` drives,
  the HEVC decoder for watched H265 streams, in `hevc.c`, and on Windows
  the AV1 decoder that has the graphics card decode, in `av1_card.c`.
- `vendor/x264-src` encodes H264 on the CPU, in `h264.c`, for Go Live and
  the camera.

But for HEVC, and AV1 on Windows' graphics card, playing a file never touches
`vendor/ffmpeg-src`, so what plays is what libwebrtc's FFmpeg was built with. Check a symbol in the archive:

```sh
nm $LK_CUSTOM_WEBRTC/lib/libwebrtc.a | grep ' T avformat_open_input'
```

On NixOS, a binary run outside `nix develop` opens NVENC only with
`LD_LIBRARY_PATH=/run/opengl-driver/lib`, which the dev shell and the Nix
package's wrapper add. BACKCORD names the libva driver for each render node
itself, but `vainfo` or FFmpeg's command line on a host that sets
`LIBVA_DRIVER_NAME=nvidia` needs `env -u LIBVA_DRIVER_NAME` to reach AMD's
or Intel's driver.

## Checks

`scripts/check` enters the development shell itself when Nix is installed, and
uses the tools already installed otherwise. `scripts/check --fast`
builds with the `fast` profile, as local work does. It runs, in order:
formatting; `scripts/check-doc-links`, which fails on a Markdown link to a
missing file or heading; the tests of the packages' font notices, of the
[WinGet manifest](packaging.md#winget-manifest) and of the release's smaller
[update file](packaging.md#updating-itself) and source snapshot, of
`scripts/copy-checkout` and of `testing/with-fake-discord`; the tests of `testing/usage_report.py`, which reads
what BACKCORD and another client used; `scripts/check-libraries`, which has `cargo audit` look `Cargo.lock`'s crates up
in the RustSec advisories, only where [cargo-audit](https://crates.io/crates/cargo-audit)
is installed (it fetches the advisories; `.cargo/audit.toml` lists those let
through, each with why; run by itself it exits 3 where cargo-audit is missing,
and hands its arguments on, such as `--no-fetch`); Clippy with warnings denied and the tests for the
whole workspace; a build; and the smoke test, which runs
`target/<profile>/BACKCORD` from that build. These build the default features,
the release's: the window with Discord (see [Networks](#networks)).

Then, without `--fast`, it runs the Discord service tests,
`scripts/test-fake-discord` (see [Networks](#networks)), as the step
`fake-discord`; where Bun, curl or Python isn't installed it says so and leaves
them out. `--fast` leaves them out too, unless `--fake` is given:
`scripts/check --fast --fake` always runs them, and fails where it can't. They
build with the `fast` profile either way: with `--fast` they are the test
step's own programs, with nothing to compile again, and without it the call
cut [a hundred times in a row](client/tests.md#a-call-cut-a-hundred-times)
runs too.

Clippy checks more than its defaults: the root `Cargo.toml`'s
`[workspace.lints]` adds lints against clones, copies and collections the
code doesn't need, against leftovers such as `dbg!` and `todo!`, and asks a
reason on every `#[allow]` and a `// SAFETY:` comment on every `unsafe`
block. Each crate takes them with `[lints] workspace = true`. An allow that
only one build needs, such as dead code outside Windows or a `&mut` only
Discord uses, goes in `#[cfg_attr(<that build>, allow(...))]`.

`scripts/check --matrix` adds the builds with Matrix, after those and one at
a time, as two compiles at once can run a machine out of memory: Clippy and
the tests with Matrix beside Discord; then, in `target/check-combinations/`
so their binary doesn't replace the desktop one, the builds without the
window: Clippy with Matrix alone, in the program and the core, and the
headless build's Clippy and smoke test with both networks. Run it before a
release and after a change to code that Matrix shares, such as
`#[cfg(feature = "matrix")]` branches in `backcord-core` and the app. Each
step prints `=== step` and `rc=N` when it ends, with Rust's errors when it
fails, and keeps its full log under `target/check/`. The script runs every
step and exits non-zero if any failed.

A new worktree starts with an empty `target/`, and its first check compiles
every dependency. `scripts/warm-worktree`, run inside it
before the first build, copies the main checkout's `target/fast/` and
`target/check-combinations/` as reflinks, which share disk space with the
originals, and cleans the crates whose sources are in the repository, so those
build from the worktree's own files. The first check then takes about 3.5
minutes. Reflinks need a filesystem such as btrfs.

`scripts/copy-checkout FOLDER` copies the checkout to build it elsewhere, such
as from Windows' disk into WSL's. It needs `rsync`, compares files by content,
and gives the time of the copy only to those that changed, so Cargo compiles
the crates that changed and no others. Don't `touch` the sources after it.

After a change under `vendor/ffmpeg-src` or `vendor/x264-src`, each check
step compiles it again; Clippy alone takes about 4 minutes. Run Clippy on the
changed crate first, `cargo clippy --profile fast -p <crate> --all-targets --
-D warnings`, to catch lints in seconds before `scripts/check`.

`git config core.hooksPath .githooks` turns on the pre-commit hook, which
checks formatting only, so commits stay quick.

Tests open no sound device. The core's tests, and the clients' once they
make their window's state, play to and record from silent stand-ins that
take and give samples at a device's pace (`audio_io::silence_audio`), so a
test is never heard and never hears the room. The ignored device tests use
the system's devices when `BACKCORD_TEST_AUDIO` is set; set it only with
`PULSE_SERVER` naming a private PulseAudio of null sinks, as
`scripts/run-framework-isolated --audio` makes, never the desktop's own.

## Seeing the app

`scripts/ui-session` runs BACKCORD on a private Weston display, for screenshots and
checks by hand, without touching the desktop or a real account:

```sh
scripts/ui-session start      # the preview; --discord for the fake Discord
scripts/ui-session do 'click 40 100' 'type hello' 'key enter' 'shot sent'
scripts/ui-session relaunch   # rebuild and restart BACKCORD on the same display
scripts/ui-session stop
```

`start` builds the default build, the release's, into `target/fast/BACKCORD`
and runs a copy of it: on the preview, or with `--discord` against the fake
Discord. Screenshots go to `.local/ui-session/shots/`, and `scripts/ui-session
--help` lists every option and command. `start --tray` adds a stand-in tray on
the session's bus; see [the tray](tray.md#testing).

For demo footage, the session records its display at 60 frames a second:

```sh
scripts/ui-session start --discord --size 1920x1080 --zoom 1.2 --cursor 32
scripts/ui-session do 'record start tour' 'glide 400 600' 'click 170 264 glide' \
  'glide 1000 500' 'scroll -1200 1.5' 'sleep 1' 'record stop'
```

`testing/record_host.rs` takes the frames through Weston's capture protocol
and ffmpeg encodes them to `.local/ui-session/videos/tour.mp4`, which later
starts keep. `--zoom` opens BACKCORD at that zoom level, `--corners` at
that corner roundness (0 to 200, as Appearance's), `--cursor` shows the
pointer, `glide` and `click … glide` move it as a hand would, `scroll
PIXELS SECONDS` scrolls smoothly as a touchpad whose fingers stay down,
`fling PIXELS SECONDS` as one at a steady speed whose fingers then lift,
and `wheel NOTCHES SECONDS` turns a mouse wheel notch by notch. Weston's headless display repaints about
58.5 times a second at most, so about one frame in 40 repeats the one
before.

To see how smoothly a list moves, `start --refresh HZ` gives the display
another refresh rate, and `steps` records every repaint's row sums instead
of a video:

```sh
scripts/ui-session start --discord --size 1920x1080 --refresh 180 --bin target/fast/BACKCORD
scripts/ui-session do 'move 900 500' 'steps start notch 400 1300' 'wheel -1' 'sleep 1' 'steps stop'
testing/frame_steps.py .local/ui-session/videos/notch.rows --from 60 --to 1000
```

`testing/frame_steps.py` matches each repaint's rows against the one
before and prints how far the list moved on each repaint, the time between
repaints and between moves, the repaints that showed no move while it
moved, and how even the steps were. Weston's headless output times its
repaints in whole milliseconds and waits at least one more, so a busy
display repaints every `floor(1000 / HZ) + 1` ms or a little over: 180
gives about 164 repaints a second, 250 about 196. The window's own
timings come from its frame trace (`BACKCORD_LOG=debug`, target
`backcord::frames`; see [the window](client/window.md#building-and-running)).

## Networks

Matrix and Discord are Cargo features, `matrix` and `discord`, and the window
is `desktop`, which turns `discord` on: the window shows Discord in every
build. The default build is the release's, the window with Discord; a build
can add Matrix:

```sh
cargo build --release                    # Discord only
cargo build --release --features matrix  # Discord and Matrix
```

Releases are the Discord-only build: `nix/package.nix` (`buildFeatures`) and
`scripts/package-linux.py` (`FEATURES`) name its features, `desktop,discord`,
rather than rely on the defaults. The Matrix tools, such as `--voice-demo`,
`--call-experiment`, the session commands and `scripts/test-voice`, need
`--features matrix`. Measure with the release's features.

A Discord-only build signs in by linking Discord by QR code, and connects with
the account linked on the device from then on. Voice calls
still need LiveKit's libwebrtc, which provides the audio processing and the
device list for both networks. A build without `desktop`, such as
`--no-default-features --features matrix,discord`, has no window: it runs only
the commands that need none. A build with Matrix alone still compiles
`crates/backcord-discord`, whose types the chat model shares, but nothing in it
connects to Discord.

`BACKCORD_DISCORD_TEST_SERVER=http://127.0.0.1:18400` points Discord at
`testing/fake_discord.ts` (`bun testing/fake_discord.ts --port 18400`). It uses
a test token instead of the linked account, so the real token never reaches it.
`scripts/test-fake-discord [FILTER]` runs the ignored tests in
`crates/backcord-discord/tests/fake_server/` with the `fast` profile, or those
a filter names, such as `forum` or `calls_in_dms`, a second or so apiece. Each starts a
fake of its own, so none depends on another and a filter runs any alone. `cargo
nextest`, in the development shell, runs them side by side, eight at a time.
With them go backcord-core's Discord tests, and
`crates/backcord-discord/tests/fake_env.rs` on a fake that runs the example
environment: `testing/with-fake-discord`, the runner the script gives nextest,
starts a fake for each of those, with temporary and data folders of its own.
Without nextest, `cargo test` runs them all one after another, the core's
against one fake. `--long` adds the call cut
[a hundred times in a row](client/tests.md#a-call-cut-a-hundred-times). `scripts/practice-call [MINUTES]` repeats a call through all that
can happen to it, and writes a report
([the practice call](client/tests.md#the-practice-call)).

`--env PATH` replaces the fake's built-in content with an environment, for
demos, promo recordings and screenshots. An environment is a JSON file, or a
TypeScript module whose default export is the environment. It sets up the
account, people with avatar pictures, statuses and friendships, DMs and
group DMs, and servers. A server has roles, members, categories, text
channels with history and unread counts, and voice channels with people in
them. One of those people can stream a video file with Go Live.
`testing/fake_discord_env.ts` defines the format as TypeScript types, and
`testing/envs/example.json` uses every part of it:

```sh
scripts/ui-session start --discord --fake-args '--env testing/envs/example.json'
```

Media paths are relative to the environment file. Videos need `ffprobe` and
`ffmpeg`. A streamed video is converted once to the fake's stream formats,
and the result is cached in the system's temporary directory. Without
`--env`, the fake serves its built-in content unchanged, and the tests rely
on it.
`BACKCORD_DISCORD_TEST_UNLINKED=1` starts BACKCORD unlinked, to link against the fake.
[Network memory](measurements/README.md) compares the three builds.

With [direnv](https://direnv.net/), the repository's `.envrc` loads the Nix
development shell when you enter the folder, so commands need no
`nix develop` prefix. On NixOS, `programs.direnv.enable = true;` installs direnv
with nix-direnv, which caches the shell.

## Windows

The Linux cross-build and portable ZIP route is documented in the
[Windows beta guide](windows-beta.md). It supplies the matching Windows WebRTC
archive through the Windows Nix shell. The executable uses static CRT linkage
to match LiveKit.
`scripts/build-windows [discord|full] [options]` builds the Discord-only release,
the default, or the full preview with Matrix, and passes the options to
`scripts/package-windows.py`, such as `--no-installer`.
`scripts/package-windows.py`, which `scripts/build-windows` runs, makes the
flavour's portable ZIP and compiles the installer, `packaging/windows/backcord.iss`, with
Inno Setup 7.1.0 under Wine. The first run downloads Inno Setup's installer,
pinned by SHA-256, and installs it into its own Wine prefix in
`.local/windows/inno-setup`, under `xvfb-run`, since it opens windows even
when silent. `--no-installer` leaves the installer out. The program alone, in
zstd, is made beside the ZIP: portable copies
[update from it](packaging.md#updating-itself).

### The same build byte by byte

Two builds of one commit aren't promised to be the same file, and nothing
checks it. What already doesn't change them: the compiler (`rust-toolchain.toml`),
the crates (`Cargo.lock`, `--locked`), the tools of the Nix shell
(`nix/flake.lock`), the folders' names (`scripts/release-env`), and the commit
and date the program says, which are Git's and not the clock's
(`build.rs`). What still can:

- The date in the executable's header. `lld-link` is given the commit's;
  outside a checkout, and with a native `link.exe`, it's the build's own.
- C and C++ made outside this repository's build. The Nix shell pins the
  libwebrtc archive; another one in `LK_CUSTOM_WEBRTC` is another program. The
  MSVC runtime and SDK are those `cargo xwin` downloads, whose version nothing
  here pins.
- The machine's own flags and compilers: `CC`, `CFLAGS` and `RUSTFLAGS` set by
  hand, and a build without `scripts/release-env`, which leaves its folders in.
- The packages: the ZIP holds its files' times, and Inno Setup's installer its
  own. The AppImage's filesystem is packed with fixed times and owners, so the
  same files give the same image.
- A signature, made with a key and at a time: compare what's under it.

To compare two builds, make both from clean `target` folders at one commit, then
`cmp -l a.exe b.exe | wc -l` counts the bytes apart, and
[diffoscope](https://diffoscope.org) says where they are. The program itself is
the one to compare, not its ZIP or installer.

### Folders in the binaries

Binaries people download name no folder of the machine that built them.
Rust embeds source paths for panic messages, and C's `__FILE__` reaches
AWS-LC's errors and asserts, so a plain build names its builder's home folder
thousands of times, through `~/.cargo`. `scripts/release-env TARGET`, sourced
before `cargo build --target TARGET`, maps the home folder, Cargo's folder and
the repository to `/home`, `/cargo` and `/backcord` with `--remap-path-prefix`
and Clang's `-ffile-prefix-map`. On Windows it takes `cargo xwin env`'s
environment and adds the C flags to it, since `cargo xwin build` sets the
`CFLAGS_<target>` the `cc` crate reads first; `scripts/build-windows` uses it.
It also gives bindgen the real target: thorvg-sys's build script passes
`--target=x86_64-none-elf` on every cross build, which can't read the MSVC
headers.
`scripts/package-windows.py` refuses an executable holding the home folder's
path in UTF-8 or UTF-16. A Linux build from the dev shell needs the same, and
its linker also writes a RUNPATH of `$PWD/outputs/out/lib` and Nix store
folders into the binary; the [AppImage](packaging.md#linux-appimage) avoids both by
building in the Nix sandbox.

The supported and packaged build route remains the Linux MSVC cross-build.
A native Windows build is for development only: it names this machine's folders
and must not be shipped. It needs Rust 1.97.1, Visual Studio C++ tools and the
Windows 10/11 SDK, LLVM with `clang-cl`, `llvm-rc` and `libclang` on `PATH`
(the SDK's `rc.exe` can replace `llvm-rc`), and NASM on `PATH`. bindgen, which
`thorvg-sys` runs, finds `libclang` only through `LIBCLANG_PATH`, `llvm-config
--prefix` or `LIBRARY_PATH`, never `PATH`, so set `LIBCLANG_PATH` to LLVM's
`bin` where `llvm-config` is not on `PATH`. A network connection is needed
once for the libwebrtc archive.
`vendor/ffmpeg-src/build.rs` and `crates/backcord-core/build.rs` select
`clang-cl` for MSVC targets only when `CC`/`CXX` are unset, because FFmpeg's x86
assembly and the camera shim's Clang warning flags need it; an explicitly
selected compiler wins.

```powershell
cargo build --release
```

The downloadable package needs none of these tools to run.

The executable reserves an 8 MiB stack for its main thread, as Linux gives
one, where Windows' own default is 1 MiB: the window builds and lays out its
widget trees on that thread, and the deepest of them (Settings' pages, long
menus, the call's view) could run past 1 MiB, which ends a program at once
and without a word. `build.rs` passes `/STACK:8388608` to the MSVC linker
(`lld-link` in the cross-build, `link.exe` natively) for the binaries,
`-Wl,--stack` for a GNU target; a built executable's PE header says so in
its `SizeOfStackReserve` (`objdump -p`, or Python reading the optional
header).

Before accepting the Windows build, check text entry, selection, copy/paste,
keyboard focus, navigation, both renderers, resizing, normal close, and reopen
on the tester's actual GPU.

### What the executable weighs

Most of it is code, and the files it carries. Two things keep a file or a
table from being stored more than once:

- **A large file is a `static`, not a `const`**, and stands in one place:
  `static LOGO: &[u8] = include_bytes!(...)`. Each part of the program that
  uses a `const` can store it again. Another crate takes it from where it is
  (`backcord_iced::LOGO`, `fonts::dm_sans`) rather than including the file
  itself.
- **The `emojis` crate is read in `backcord-core/src/emoji/table.rs` alone.**
  Its list, 250 KB, is a `const` behind functions inlined where they're
  called. The others write `use backcord_core::emoji::table as emojis;`.

A release build leaves `BACKCORD.pdb` beside the executable, in
`target/x86_64-pc-windows-msvc/release`: its section contributions say how
many bytes each crate's objects gave, and its public symbols name part of the
functions. Of two pieces of `.rdata` over 1 KB with the same bytes, one is
to spare.

The built-in wallpapers are PNGs without an alpha channel, which none of them
uses, so they take less room for the same pixels.

## Logs

BACKCORD logs only its own operational events at info level and above. Dependency
logs are disabled on purpose, because they can expose authentication data or
message content. BACKCORD ignores `RUST_LOG`; `BACKCORD_LOG=debug` turns on BACKCORD's own
debug logs (`crates/backcord-core/src/logging.rs`).
Typed text never enters the log. Future errors must use fixed event
names and safe classifications rather than raw protocol responses or SDK Debug
output.

A panic is logged too, with its message, where it happened, its thread, a
backtrace and the build's line (as `--version` prints it); see [crash
reports](client/window.md#crash-reports). A release's executable carries no
symbols, so its backtrace's frames are addresses, but the panic's message
and its source line say where it was.

## Initial resource measurement

After a `measure` build with the release's features (see
[Networks](#networks)), open `target/measure/BACKCORD` inside the Nix shell;
measure `release` only for the shipped build's absolute numbers. Leave it
inactive for at least 15 seconds, then sample its PID on Linux.
`scripts/ui-session` writes the PID of the BACKCORD it runs to
`.local/ui-session/backcord.pid`.

```sh
scripts/measure-process PID --seconds 30
```

The JSON reports mean and peak RSS, mean PSS, CPU use relative to one core,
and GPU engine counters when the driver exposes them through `/proc/PID/fdinfo`.
An unavailable GPU metric is reported explicitly. Record hardware, account and
room counts, renderer, build mode, warm-up, window size and activity alongside
the output.

## Local backend

Synapse and the authorization service communicate over an internal TLS listener
using a throwaway self-signed certificate. LiveKit and authorization share a
network namespace, and use the same signaling port inside and outside Docker.
Authorization uses the standalone `/get_token` mode from lk-jwt-service 0.7.0.
BACKCORD's native experiment sets the local authorization fallback explicitly,
because this stack does not advertise a production RTC discovery endpoint.
See [sessions](sessions.md) for credential storage and headless sign-in.

The service only allows the local `synapse` homeserver to create SFU rooms. This
does not establish a production friend-group or room-membership access policy.
That policy remains part of the encrypted calling experiment.
