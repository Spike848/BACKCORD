# Windows

The portable package targets Intel/AMD PCs running 64-bit Windows 10 or 11.
It comes in two flavours. The release is Discord-only; the full preview adds
Matrix, with the homeserver prefilled as `https://matrix.org` and editable,
and goes out as a separate pre-release. Both install as the same app, so
installing one replaces the other, and both keep one data folder.

## Run the package

`target/dist/discord` holds the release's portable ZIP and installer,
`BACKCORD-VERSION-windows-x64-setup.exe`; `target/dist/full` the preview's,
`BACKCORD-VERSION-full-preview-windows-x64-setup.exe`. The installer needs no administrator
rights: it installs for the current user into `%LOCALAPPDATA%\Programs\BACKCORD`,
adds BACKCORD to the Start menu, optionally to the desktop, and starts it when
the person signs in unless they untick that. Settings → Advanced turns that
on and off later ([the tray](tray.md#starting-at-sign-in)). Uninstalling,
from Settings → Apps, removes the program and the sign-in entry and keeps the
data folder. If that BACKCORD is running, it's quit first, as from the tray
(`backcord.exe --close-installed`, `src/uninstall.rs`), and ended by force
only if it's still there after 35 seconds; a portable copy goes on running.

The uninstaller asks whether to delete the data too, and keeps it unless told
yes. Yes empties the data folder as "Reset everything" on the sign-in screen
does, which also forgets the Discord logins in Credential Manager, then removes
`%LOCALAPPDATA%\Spike848\BACKCORD`, which a portable copy without a folder of
its own shares, and a `BACKCORD-data` folder beside the program. A silent
uninstall keeps the data unless given `/DELETEDATA=1`. If the program is missing
or broken the uninstaller still finishes and gives `discord://` links back, but
can't forget the logins; with the program missing, its question says so and how
to delete them. The full preview's Matrix logins stay in Credential
Manager either way. Folders given with `--data-dir` are never touched.
[Checking the installer](packaging.md#checking-the-windows-installer) is done
in Windows Sandbox.

Neither package is signed, so SmartScreen warns before either runs.

For the ZIP:

1. Copy `target/dist/discord/BACKCORD-VERSION-windows-x64.zip`, or the full
   preview's ZIP, to the tester's PC.
2. Extract the whole ZIP, then double-click `backcord.exe` in the extracted folder.
3. Link Discord by its QR code, or, in the full preview, sign in with a Matrix
   account. Matrix voice needs a homeserver that offers MatrixRTC (see
   [voice](voice.md)).
4. Open an encrypted room for text, or a voice channel for voice.

The package needs no Rust or Visual Studio installation. It includes the native
media code and both renderers. Opened from Explorer, BACKCORD shows only its
window and writes its diagnostics to `backcord.log` in its data folder,
`%LOCALAPPDATA%\Spike848\BACKCORD\data`, or the `--data-dir` folder. The log
grows across starts and starts over past 4 MiB. Started from a console, as
`run-backcord.cmd` does, BACKCORD writes there instead. If it closes immediately,
run `run-backcord.cmd` to keep the error visible. `run-backcord.cmd --renderer
gpu` or `--renderer software` picks the renderer for one start; see [Rendering
on Windows](#rendering-on-windows).

Passwords, recovery keys and saved sessions are excluded from the package.
Session secrets use Windows Credential Manager. Encrypted SDK stores live under
the user's application-data directory. Keep the first verified session while
device verification and recovery are being tested.

## Rendering on Windows

BACKCORD draws on the GPU, with wgpu, while "Render with the GPU" in
Settings → Advanced is on, as it is unless turned off; off, it draws on the
CPU with tiny-skia. On the GPU it starts Direct3D 12 alone when the machine
has an adapter for it, and Vulkan and OpenGL only when it hasn't;
`WGPU_BACKEND` names one for a start. If the GPU can't start, BACKCORD restarts itself on the CPU,
says so in the window and turns the setting off
(`crates/backcord-iced/src/graphics.rs`, `relaunch` in `src/main.rs`); see
[the window](client/window.md#building-and-running).

The program's manifest (`packaging/windows/backcord.manifest`, built in by
`backcord.rc`) gives it the segment heap, on Windows 10 2004 and later: with
a real account it keeps about 25–30 MB less private memory than the default
heap did, at the same processor time. By itself that heap keeps the
pages of nearly every small block freed and about 50 MB of larger ones', so
BACKCORD has it give them back
(`backcord_core::memory::free_unused`): 15 s after each connection to
Discord, 30 s after a channel closes, 5 s after a call ends or the window is
minimized, and from the first of these on every 30 s while there's something
to give back, down to every 2 minutes at rest. Nothing in use is paged out,
and it runs on a thread of its own.

The window's thread keeps the small blocks it frees for its next ones, 2 MB at
the very most (`backcord_core::drawer`): each time the view is built it asks
for thousands and frees those of the view before. Scrolling a chat, the heap
took 14 million processor cycles a second there without it and 3 with it. An
allocator with a heap of its own saved as much and kept far more memory.
`f32::round` there is BACKCORD's own too (`backcord_core::rounding`), as
the C runtime's takes detours; a test goes through every number there is.

## What the program says of itself

Explorer, SmartScreen and antivirus programs read who made a file and what it
asks for before it runs, and take one that says nothing for a worse one.
`backcord.exe` carries:

- A version resource, `packaging/windows/version.rc`, whose version
  `build.rs` fills in from `Cargo.toml`: company, product, description,
  version, original name, licence and the source's address. A nightly is
  marked as a prerelease.
- A manifest that asks for no administrator's rights (`asInvoker`), names
  Windows 10 and 11 as what it's made for and draws at each screen's own
  scale (`PerMonitorV2`), as winit asks for the window anyway.
- A header with its checksum (the linker's `/RELEASE`) and a real date: the
  commit's, or the build's own outside a checkout. The Nix shell's
  `SOURCE_DATE_EPOCH` made it 1980.

`scripts/package-windows.py` refuses an executable without that version
resource, checksum or date (`identity_problems`). The installer names itself
the same way (`VersionInfo…` in `backcord.iss`). Nothing is packed or hidden, and nothing
may be: what helps against a mistaken alarm is a program that says what it
is, does things through Windows itself rather than through scripts, and,
once there's a certificate, is signed.

BACKCORD reads the registry, ends a bot's programs and reads a picture's text
through Windows' own calls (`registry.rs`, `process_tree.rs` and
`windows_ocr.rs` in `backcord-core`). It still starts Windows' own programs,
each only as the person uses what needs it: PowerShell for speech, whose
32-bit voices (Loquendo's) a 64-bit program can't load, `tracert` and `ping`
for Trace Route, Explorer to show a folder, and `cmd` for Bot Manager's
command lines and to run an update's installer.

SmartScreen checks the pages of the web views (Activities, captchas, a
card's video), unless a proxy or tunnel is on: it asks Microsoft about each
page, and nothing says it would ask through the proxy
(`WebWay::browser_arguments`).

## First two-machine check

With Alice signed in on Linux and Bob on Windows:

1. Exchange messages in general and confirm they survive restarting BACKCORD.
2. Alice joins Lounge, stays muted and waits. Bob joins later and should see Alice.
3. Choose microphone and speakers in the voice settings. Use headphones.
4. Unmute both people and confirm each can hear the other.
5. Check mute, deafen, leaving, and rejoining. Browse general while voice stays connected.
6. Choose a camera in the voice settings, try "Test video", then turn the camera
   on in Lounge. Each should see the other's camera. Restart BACKCORD and check the
   camera is still chosen.
7. Record Windows version, GPU/driver, audio devices, cameras, input/copy/paste behavior,
   window resizing, and any error text. Never include passwords or recovery keys.

## Discord voice on Windows

Discord voice, the input meter and the Discord input sensitivity meter,
ringing, BACKCORD's sounds, and a watched stream's or a video's sound use WASAPI
on Windows, in `crates/backcord-core/src/audio_io/wasapi.rs`. Each stream is
shared-mode and event-driven: the audio engine converts between BACKCORD's 48 kHz
and the device's format, and reading or writing waits for its event on the
thread that already did the reading or writing on Linux, copying straight
between BACKCORD's buffers and the engine's. WebRTC's Windows device module names
each device by its endpoint id (`{0.0.0.00000000}.{…}` for speakers,
`{0.0.1.00000000}.{…}` for microphones), so the chosen device opens directly
by that id; none is the console default. Go Live's sound is in
[Go Live on Windows](#go-live-on-windows).

Microphones open in raw mode (`AUDCLNT_STREAMOPTIONS_RAW`, through
`IAudioClient2::SetClientProperties`), which skips the effects Windows and the
sound driver run on them: what Sound settings calls "device default effects"
or "audio enhancements", often the driver's own noise suppression or
beamforming. Under BACKCORD's suppressor they muffled a voice that Discord's
client left clear. A device without raw mode opens with its effects. BACKCORD now
always keeps them (there's no setting any more), for laptop microphones
that need their driver's beamforming. Matrix calls record
through LiveKit's WebRTC, which opens the microphone itself, with the effects.

A Discord call's threads join MMCSS tasks, the microphone's "Audio" and the
call's and speakers' "Pro Audio", and while the call goes on the process opts
out of power throttling and asks for a 1 ms timer; see
[Voice](discord/voice.md#playing-what-others-say). Whether that keeps the
microphone whole on a weak processor sharing its screen through x264, with
BACKCORD's window minimized, needs checking on real Windows.

Wine's capture starts 0.3–1 s after it's opened, so the first moments a
microphone hears are lost there. Real Windows needs checking for that, along
with Bluetooth headsets, a device unplugged during a call, a default device
changed during a call, exclusive-mode applications, and whether the
communications ducking setting turns other sound down during a call. Wine has
no microphone effects, so raw mode, and a device without it, need checking on
Windows too.

## Go Live on Windows

Sharing, watching and playing a video run in the stream worker, as on Linux:
BACKCORD starts its own executable with `--stream-worker`, which writes its logs
where BACKCORD does: BACKCORD's console, or BACKCORD's log file. The video frames reach
the window through a temporary file both processes map. Windows won't delete
a mapped file, so there BACKCORD creates it with `FILE_FLAG_DELETE_ON_CLOSE` and
`FILE_ATTRIBUTE_TEMPORARY`, which keeps it in memory while it fits, and
Windows removes it once both processes close it. On Linux it's still unlinked once the worker has it open.

A worker playing a message's video lowers itself to low integrity once it has
that file open (`confine::play`), so it can't write to the person's files; the
file that takes its sound to a shared screen is marked for it
(`confine::let_low_write`).

Windows has no screen sharing dialog for BACKCORD to use, so the share menu
lists what there is to share above the resolution: the screens as pictures, two
to a row, named "Entire screen" (or "Screen 1", "Screen 2", … with several),
then each window with a title. BACKCORD's own windows come last, which
`job::own_windows` lists; such a share's sound is BACKCORD's media alone, never
the call (`sink::heard_of`). libwebrtc's
capturers make the list, on a short-lived thread as the menu opens, and the
worker finds the picked one by its id. The menu opens with the screens' names;
their pictures come from a worker job (`Job::Glance`) that takes one frame of
each screen, scaled down to its card, and exits, so capturing them takes memory
only until they're in. A window closed after it was listed ends sharing with
"That screen or window is gone." Without a pick, BACKCORD shares the first
screen.

Go Live's sound comes from WASAPI process loopback: one stream of everything
Windows plays except BACKCORD's own process tree, the BACKCORD window and its
workers. It needs Windows 10's 2004 update or later. Unlike Linux, where
each application is heard on its own and Discord's own client is left out,
Windows mixes every other application into one stream and can leave out only
BACKCORD. The videos and voice messages BACKCORD plays reach a shared screen's
sound all the same, mixed in by BACKCORD itself ([Go Live](discord/go-live.md));
a shared window's sound is its application's alone. Where Windows refuses
process loopback, BACKCORD shares only those, or without sound when nothing of
BACKCORD's plays, and logs why, as it does on Linux without a PulseAudio server.
A loopback stream that ends by itself (the Windows Audio service restarted,
the device gone) is opened again 2 s later, twice as long after each time up
to a minute; it used to stay silent for the rest of the stream.

Streams you watch, calls with several cameras and large videos in messages can
be decoded by the graphics card when they're in H264, H265 or AV1, with
"Decode streams with the GPU", which turns on by itself once the card has passed
a check ([Go Live](discord/go-live.md)).

The stream's H264 goes to NVIDIA's NVENC, then AMD's AMF, through FFmpeg in
`crates/backcord-core/native/hwenc.c`, while "Encode streams with the GPU" is
on, and to x264 when neither opens or the setting is off. Intel graphics
encode with x264 on Windows. Where the card encodes AV1 or H265, the stream
offers those first, in the same way. The camera always uses x264. AMF has
run on AMD hardware only in a test of `native/hwenc.c` on its own, on an
RX 7900 XTX. [Encoding on the GPU](discord/go-live.md#encoding-on-the-gpu) has
the rest.

Real Windows needs checking for: the window list's contents and titles,
sharing a window that's minimized, moved to another screen or closed while
shared, screens on mixed-DPI setups, Windows Graphics Capture's yellow
border, process loopback hearing other applications and leaving out BACKCORD's
own voices and what plays into a microphone (a virtual cable, Voicemeeter),
the cursor that libwebrtc's DesktopAndCursorComposer draws into screen and
window shares (once, and in the right place on a second screen), AMF on an AMD card in a whole BACKCORD (AV1 on an RX 7000 or
newer), and the worker's start-up time from a
packaged build.

## Cameras on Windows

Cameras film through libwebrtc's DirectShow capture; see
[Cameras](voice.md#cameras) for how, and how a camera's id is kept.

Only real Windows can check a real camera through DirectShow's kernel
streaming (MJPEG, YUY2 and NV12, and the capability chosen for 1280×720 at 30
frames a second), that a camera's id survives restarts and replugging, COM on
the threads that list and open cameras, a camera another application is
using, the camera privacy setting turned off, built-in laptop cameras that
only Media Foundation lists, and the memory and processor time a camera
takes.

## The tray on Windows

The notification-area icon is `Shell_NotifyIconW` on a hidden window of the
UI thread; see [the tray](tray.md#windows).

Under Wine, closing the window to the tray and opening it again from the
icon work. A right click reaches BACKCORD (`WM_RBUTTONDOWN`, `WM_RBUTTONUP`) and
`TrackPopupMenu` runs, but Wine's Wayland driver never shows the menu,
most likely because its owner is a window that was never shown. Until the
menu closes, its loop holds BACKCORD's UI thread, as every Win32 menu does; on
Windows a click anywhere else closes it. So Open BACKCORD, Disconnect and Quit
in the menu are untested on Windows.

[The tray](tray.md#windows) lists what to check on real Windows.

## Notifications on Windows

Desktop notifications are WinRT toasts, shown from a thread of their own
(`src/notify.rs`). Windows shows a toast only from an app ID it knows. Setting
one on the process would also have to go on the Start menu shortcut, or the
taskbar would group the window apart from it, and a portable copy has no
shortcut. So each start registers `io.github.spike848.BACKCORD` under
`HKCU\Software\Classes\AppUserModelId` instead, with BACKCORD's name and the
256-pixel picture from its icon, written to `notifications\icon.png` in the
data folder; uninstalling removes the key. Each toast's author picture goes in
`notifications\0.png` to `19.png`: a conversation's next toast takes its last
one's place, else a free one, else the oldest's (`place`), so a busy
conversation doesn't take another's picture and Reply. Toasts are silent, since BACKCORD
plays its own sounds.

Clicking a toast while BACKCORD runs opens its conversation, through the toast's
`Activated` event, for the last 20 shown: as many as the notification center
keeps of an app's. BACKCORD registers no COM activator, so a toast clicked after
it quit doesn't start it. A message's toast has a text input and Reply, a
friend request's Accept and Ignore, all `activationType="foreground"`: the same
`Activated` event brings the button's `Arguments` and the input's text
(`ToastActivatedEventArgs::UserInput`), so they too work while BACKCORD runs.
A message's toast also has Mark As Read (`read`) and, in a DM, Mute 1H
(`mute`); a ringing call's has Join Call (`answer`) and Decline
(`decline`). A conversation's toasts carry its tag (an FNV-1a hash of its
room id, as a tag holds 64 characters at most) in the group `chats`: the
next one replaces the last in the notification center, with an attribution
line "{count} new messages", and once the conversation is read
`ToastNotificationHistory::RemoveGroupedTagWithId` takes it away. On Linux
the same goes through `Notify`'s `replaces_id` and `CloseNotification`.
Not tried on real Windows yet.

Wine has no toast service: BACKCORD logs `starting toasts: 0x80040154` (class
not registered) as it starts and goes on without notifications. The app ID's
registry key and `icon.png` are still written, so that much can be checked
there.

Real Windows needs checking for: a toast's name, icon and picture; a click
bringing the window forward from behind another and from the tray; Focus
assist and Do Not Disturb; and BACKCORD in Settings > System > Notifications.

## Rebuild from Linux

On this NixOS host, from the project folder:

```sh
nix develop path:./nix#windows --command scripts/build-windows        # Discord release
nix develop path:./nix#windows --command scripts/build-windows full   # full preview
```

Both flavours build to the same `BACKCORD.exe`, so each run packages straight
away; the packaging script tells them apart by the Matrix SDK's source paths
and refuses the wrong one. This installs the pinned Rust toolchain's Windows
target, cross-compiles with cargo-xwin and Clang, then packages the executable.
The first run downloads the Microsoft CRT/SDK and compiles the C++ media
bindings.

The Windows Nix shell supplies the matching `webrtc-51ef663` archive, LLVM 21,
cargo-xwin, CMake, Ninja, Protobuf, NASM and Wine. The executable links the C
runtime statically (`+crt-static` in `scripts/release-env`), as WebRTC does,
so it needs no separate Visual C++ runtime DLL.

`scripts/build-windows` sources `scripts/release-env x86_64-pc-windows-msvc`
before `cargo build --release`: it takes `cargo xwin env`'s environment and
remaps source paths, so a binary people download names no folder of this
machine ([Building](building.md#windows)). Source it the same way before any
Windows binary you hand to someone.

A [one-line WebRTC patch](../vendor/webrtc-sys/README.backcord.md) also fixes an
MSVC class/struct declaration mismatch, matching the upstream resolution.

The package contains dependency notices, original licenses and build hashes.
The source snapshot, `BACKCORD-VERSION-source.zip` (the full preview's
`BACKCORD-VERSION-full-preview-source.zip`), sits beside the packages in
`target/dist/FLAVOUR` rather than in them, and goes on the release page with
them, tag `vVERSION` or `vVERSION-full-preview`: `SOURCE.txt` in each package
names that page and `BUILD.json` the snapshot's SHA-256, which the AGPL
dependencies' source offer rests on, so a release's snapshot stays up as long
as its packages do. `SHA256SUMS.txt` in each folder covers the snapshot, the
ZIP, the update file (`.update`) and the installer. The notices and `THIRD-PARTY.json` list only the crates
the flavour builds. The snapshot holds only what git tracks; the full
preview's adds the exact upstream source of the AGPL MatrixRTC crates, which
the Discord release doesn't build. It leaves out the README's pictures, and
says where they are. It excludes `.local`, ignored private material, account credentials, sessions,
logs and the Wine prefixes.

## Build for development

For work on Windows code, build with the `fast` profile in the Windows shell,
with cargo-xwin's environment. thorvg-sys's bindgen needs the target that
`scripts/release-env` adds, which `cargo xwin build` would overwrite. That
environment also exports an empty `RUSTFLAGS`, which Cargo takes in place
of the target's own flags, the static C runtime among them; left set, the
link fails on a `RuntimeLibrary` mismatch in webrtc-sys:

```sh
nix develop path:./nix#windows --command bash -c '
  eval "$(cargo xwin env --target x86_64-pc-windows-msvc)"
  unset RUSTFLAGS
  export BINDGEN_EXTRA_CLANG_ARGS_x86_64_pc_windows_msvc="$BINDGEN_EXTRA_CLANG_ARGS_x86_64_pc_windows_msvc --target=x86_64-pc-windows-msvc"
  cargo build --profile fast --target x86_64-pc-windows-msvc'
```

Add `--features matrix` for the full build. The executable is
`target/x86_64-pc-windows-msvc/fast/BACKCORD.exe`. `BACKCORD.exe --help` and
`--smoke-test` run under Wine without a display; `--audio-devices` lists the
microphones, speakers and cameras Wine sees.

## Test under Wine

Build the test executable without running it, then run it with Wine:

```sh
nix develop path:./nix#windows --command \
  cargo xwin test --no-run --profile fast --target x86_64-pc-windows-msvc -p
  backcord-core --lib
```

Cargo prints the path,
`target/x86_64-pc-windows-msvc/fast/deps/backcord_core-HASH.exe`. Run it in its
own prefix, with the usual test filter and flags:

```sh
nix develop path:./nix#windows --command env WINEPREFIX=/tmp/wine-test
WINEDEBUG=-all \
  DISPLAY= WAYLAND_DISPLAY= wine
  target/x86_64-pc-windows-msvc/fast/deps/backcord_core-HASH.exe frames
```

A new prefix takes `wineboot -i` first. The device tests are `#[ignore]`d;
run each by name with `--ignored`, and give it what its ignore reason asks
for:

- Sound (`audio_io` and `discord_audio` tests): `BACKCORD_TEST_AUDIO=1`, as
  tests otherwise open no sound device, and `PULSE_SERVER` naming a private
  PulseAudio of null sinks, whose default input hears its default output, so
  nothing reaches real speakers. `a_call_sends_what_the_microphone_hears` also
  needs `bun testing/fake_discord.ts` and `BACKCORD_DISCORD_TEST_SERVER`.
- Screens and windows
  (`stream_worker::tests::shares_a_listed_screen_and_window`): an X display,
  such as `Xvfb`, with `wine notepad` open on it. Wine's GDI window capture
  gives black windows without a compositor; Windows uses Windows Graphics
  Capture.
- Cameras (`camera::tests::films_a_real_camera`, with `BACKCORD_TEST_CAMERA`
  naming it): Wine's DirectShow, built without libv4l2, reads only a V4L2
  device that supports `read()` and BGR24, such as a v4l2loopback device fed
  by `ffmpeg -re -f lavfi -i testsrc2=size=1280x720:rate=30 -pix_fmt bgr24 -f
  v4l2 /dev/videoN`. It lists a USB webcam too, which then fails to open.

`audio_io::tests::hears_other_applications` can only show the fallback under
Wine: Wine has no `VAD\Process_Loopback` device, so the capture fails with
"File not found" and sharing goes on without sound. AMF can't open either,
since Wine has no `amfrt64.dll`, so streams encode with x264 there.

## Test on Windows

Some tests are compiled for Windows alone, so `scripts/check` never sees them:
the workers' limits, the registry's readers, decoding on the graphics card,
encoding on NVIDIA's, Windows' reader of text, the keyboard hook, the battery
and the uninstaller's.
One command, in PowerShell on Windows, builds them in WSL, in the checkout
named there, and runs them:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\windows-tests.ps1 -Build '~/src/backcord'
```

That checkout must have the sources to test: nothing copies them there. The
build alone is `scripts/build-windows-tests`, in the Windows Nix shell. It
leaves the test programs and `tests.tsv`, their list, in
`target/windows-tests`, or in the folder given. It compiles as the release
does, but for BACKCORD's own crates, made in 16 pieces each rather than one,
which takes less time. Without `-Build` the
script runs those that are there. `-Only WORD` picks tests by name and
`-Quick` leaves out those that need a graphics card or the reader of text.
The list comes from the sources (`scripts/windows_tests.py list` prints it), so
a new Windows test needs no line anywhere.

Each test runs in a process and a temporary folder of its own, with no
`BACKCORD_` variable set. One that fails, takes over five minutes, or leaves a
file or a program behind makes the script exit with 1; `results.log`, beside
the programs, has what each said. The tests read the registry, copy Windows'
command prompt to a temporary folder to end it, and use the graphics card.

The ignored tests that change the account they run on stay out: those that
write the registry, which also refuse to run outside Wine, and those that type
or click. Of ignored tests the script runs only those that say they need a
graphics card or a Windows with a language to read.

### The hunt for flicker

`flicker::filmed::no_window_flickers_as_it_changes` (`src/flicker.rs`) opens a
window in one colour over a backdrop in another, takes it full screen,
maximizes, minimizes and brings it back, five times each, and films its place
from the screen. It fails on a frame that's black or white, without the
window, or where the window isn't between where it was and where it goes, and
says which and when. It covers the whole screen for about a minute and a half,
so none of the scripts runs it. It refuses to start unless
`BACKCORD_FLICKER_HUNT=1` is set, nobody used the mouse or keyboard for ten
minutes, and nothing has the screen, the lock included; it fails between two
rounds if somebody is back. With nobody at the PC, after
`scripts/build-windows-tests`:

```powershell
$env:BACKCORD_FLICKER_HUNT = '1'
& target\windows-tests\program-tests.exe --exact flicker::filmed::no_window_flickers_as_it_changes --ignored --nocapture
```

Its window goes through BACKCORD's own `full_screen.rs` and
`window_minimize.rs`, but is drawn by Windows, not by the graphics card, so a
flicker of BACKCORD's own drawing doesn't show there.

### Each night

`scripts/night-tests.ps1` runs the same tests unattended and says what changed
since the last run. By hand:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\night-tests.ps1 -Build '~/src/backcord' -Idle 0
```

It looks once, before anything, and doesn't run when another night's run is on,
the PC is on its battery, someone used the mouse or keyboard in the last 20
minutes (`-Idle`, 0 doesn't ask), a disk it needs has less than 30 GB free
(`-Room`), or cargo already builds in WSL. It can't tell whether BACKCORD is in a
call. The build has three hours (`-BuildHours`) and gives way to other programs.
While it runs, the PC doesn't go to sleep by itself.

`target\night\latest.txt` is the last report: passed, failed or not run, and
why; which tests fail now and didn't, still fail or work again; the commit here
and which files the checkout in WSL has otherwise. That checkout is tested as it
is: nothing is copied there. Each run keeps its report and what the build and
the tests said in a folder of its own beside it; the last 30 stay (`-Keep`).
Nothing is sent anywhere. It exits with 0 when all passed, 1 when a test failed,
2 when it can't tell, as after a failed build, and 3 when it didn't run for one
of the reasons above. `-Weigh NEW.exe -Accepted FILE` then also compares that
build's weight and first frame with the last accepted one's
([measurements](measurements/README.md)); heavier or slower exits with 1 too. `-SelfTest` tries its rules on made-up results.

The script makes no scheduled task. To have one, make it in Windows' Task
Scheduler: a daily trigger, and as the action the program `powershell.exe` with
these arguments, the path being the checkout's:

```text
-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File "C:\path\to\backcord\scripts\night-tests.ps1" -Build ~/src/backcord
```

Leave it on "Run only when user is logged on": WSL, the graphics card and the
time since the last key are that user's. A sleeping PC starts it only with "Wake
the computer to run this task".

## Run the app under Wine

`scripts/ui-session` runs a Windows build through `--bin`, a script that
starts Wine and waits on `wineserver -w`. Start the session from the Windows
shell, which has Wine, with `TMPDIR=/tmp`: the shell's own `TMPDIR` makes the
Wayland socket's path longer than its 108-byte limit.

```sh
nix develop path:./nix#windows --command env TMPDIR=/tmp \
  scripts/ui-session start --discord --desktop --bin /tmp/wine-backcord.sh
```

There are two ways to show the window, and each misses something:

- Wine's Wayland driver, on the session's Weston: the script unsets `DISPLAY`
  and runs plain `wine BACKCORD.exe "$@"`. This is enough for most UI checks.
  `wine explorer /desktop=…` fails here with "xdg_surface geometry … is
  larger than the configured fullscreen state", since the desktop's frame
  doesn't fit the kiosk window. Screen capture gets no frames, the preview of
  a share is black, Weston's kiosk shell ignores moves and resizes, and the
  tray's menu never shows. Start the session with `--desktop`: BACKCORD's own
  title bar leaves the window frameless, so the kiosk shell sizes it to the
  whole display. Wine then confines the pointer to it, as to any fullscreen
  window, and moving that lock trips an assertion in Weston 14
  (`weston_coord_surface_to_global`). Weston quits, and Wine's Wayland driver
  ends every process with exit code 1 ("Failed to read events from the
  compositor"), a few seconds after BACKCORD starts.
- Wine's X11 driver, on a rootful Xwayland inside the session: the script
  starts `Xwayland :58 -geometry 1120x760` (the session's size; not
  `-fullscreen`, which gives 640×480 stretched), then, with `DISPLAY=:58`
  and `WAYLAND_DISPLAY` unset, runs `wine explorer
  /desktop=backcord,1120x760 BACKCORD.exe "$@"`. GDI then captures the real
  screen, and the window can be moved, resized and maximized. Stop the extra
  Xwayland by its PID after `scripts/ui-session stop`.

`--renderer gpu` starts wgpu, which under Wine has only Mesa's software
Vulkan behind it, so it shows the path works but nothing about a real card.
`--renderer software` draws on the CPU whatever the setting says. To see
a GPU that can't start, hide Vulkan from Wine in the script, with
`VK_DRIVER_FILES=/nonexistent.json VK_ICD_FILENAMES=/nonexistent.json`:
wgpu finds no adapter, and BACKCORD starts again on the CPU with its
banner.

## What's open

Most of what this guide describes was checked under Wine, and each section
above ends with what real Windows still needs. Beyond those: text entry,
selection, copy/paste, keyboard focus, resizing, both renderers, restarts,
network interruptions and crashes on a tester's PC; the GPU renderer on real
cards, and its CPU use; what moves while the window is held by its title bar
or resized by a border; and Intel GPU encoding. The packages are unsigned.
