# Resource measurements

These are measurements of the 0.2.0 Linux release. No later version has been
measured this way: today's BACKCORD does much more and takes more memory, so
don't quote them for it.

## Vesktop 1.6.7 and BACKCORD

| | Vesktop memory | BACKCORD memory | Vesktop CPU | BACKCORD CPU |
| --- | --- | --- | --- | --- |
| Idle | 724 MB | 30 MB (−96%) | 0.11% | 0.015% (−86%) |
| Image-heavy channel | 706 MB | 41 MB (−94%) | 0.17% | 0.008% (−95%) |
| In a call | 888 MB | 44 MB (−95%) | 0.46% | 0.33% (−28%) |
| Sharing your screen¹ | 1,013 MB | 113 MB (−89%) | 2.15% | 1.1% (−48%) |

Vesktop is basically Discord's own app: the same Discord web app, in the same
Electron, with Vencord on top. So its numbers stand in for Discord's.

¹ Sharing a 1920×1080 monitor at 30 frames a second, while in the call.
BACKCORD encodes on the graphics card when it has an encoder, here NVENC
sending H264. Encoding on the processor with x264 instead, it takes 126 MB and
2.5%, a little more CPU than Vesktop.

<details>
<summary>How these were measured</summary>

Measured on 25 October 2026, and screen sharing on 27 October, on the same
PC: an AMD Ryzen 9 9900X (12 cores, 24 threads) with 32 GB of RAM and an NVIDIA
RTX 3090 (driver 580), under NixOS with Hyprland, and each app's default
renderer (the GPU for Vesktop, the CPU for BACKCORD). BACKCORD is the 0.2.0 Linux
release binary, except while sharing a screen: that's main after 0.2.0, which
encodes on the GPU, or with x264 in place of OpenH264, built for Discord alone
and optimized as the release is.

Memory is what Windows' Task Manager counts: each app's own memory across all
its processes, without the program files and fonts it maps from disk. On
Linux, that's the private anonymous memory of every process in the app, plus
BACKCORD's window frames, which BACKCORD draws itself. While NVENC encodes, the
NVIDIA driver also maps about 21 MB of shared memory into the stream's process,
which this leaves out, as it leaves out other shared memory. CPU counts the
whole processor as 100%. The percentages compare BACKCORD with Vesktop.

Vesktop's window was maximized at 1920×1044. BACKCORD's was 1920×1080 on the
test display, and 941×1020 while sharing on the desktop.

- Idle: a DM open, a minute or two after starting.
- Image-heavy channel: scrolled up through about a hundred pictures, then back
  down to the newest.
- In a call: measured from the call's third minute to its fifth, with the
  microphone on and a text channel open. BACKCORD's memory held steady from
  the second minute to the sixteenth.
- Sharing your screen: the call, live with one monitor, measured from the
  stream's second minute to its third. BACKCORD captures and encodes in a
  second process that runs only while the stream is live; it takes about
  73 MB of the 113 MB. The stream starts in H265, which the test server
  accepts, and switches to H264 a second later, when a viewer who decodes only
  H264 starts watching, as one of Discord's clients would.

Vesktop ran on a real account, which has more servers than BACKCORD's, once
for each scenario; its call had one friend talking now and then. BACKCORD ran
against the local test server (`testing/fake_discord.ts`), five times for each
scenario, which stayed within 1 MB of each other, and twice for screen
sharing; its call had three people talking without pause. BACKCORD shared a
real screen on the Hyprland desktop through the screen sharing portal.

The scripts behind these numbers, with their raw samples, are in the private
`2026-10-25-release-summary` folder beside this file. `suite.sh` ran the idle,
image-heavy and call scenarios through `scripts/ui-session`,
`desktop-share/run.sh` ran screen sharing on the real desktop, and `sample.py`
sampled each app's whole process tree once a second.

</details>

## Targets

| Scenario | Ceiling |
| --- | --- |
| Settled idle after the first sync | Under 250 MiB and under 1% of one core |
| Ten-person audio call | Under 400 MiB |
| Inactive window | No continuous rendering |

These are ceilings; aim lower where the numbers allow. Check them on a
machine of about four cores with 8 GB of RAM and integrated graphics, and on
real Windows.

## How to measure

Measure a `measure` build of the release features, which are the default.
`measure` is optimized as `fast` is and builds into a target folder of its
own, so a measurement never runs a build that tests or local runs made. Use
`release` only when the question is the shipped build's absolute number.

```sh
nix develop path:./nix --command cargo build --locked --profile measure --bin BACKCORD
```

`scripts/ui-session start --discord --profile measure` builds the same and
runs it against `testing/fake_discord.ts` on a private display; `--bin PATH`
runs a build saved outside `target` instead, so two builds can alternate.

Report memory as the table above does: what Windows' Task Manager shows, the
private working set, and on Linux the app's `RssAnon`, plus `VmSwap` when the
host swaps. RSS and PSS also count the mapped code and fonts, and they fall
whenever the kernel reclaims those pages, so they mislead on a busy host.

To compare two builds, use glibc's heap in use, which reclaim doesn't move:
append `stats` to `.local/ui-session/window-control`, and BACKCORD writes
glibc's `malloc_stats` to `.local/ui-session/backcord.log`.

`scripts/measure-process PID --seconds N` samples one process once a second
and prints the mean and peak RSS, mean PSS and CPU, with one core as 100%; it
doesn't read `RssAnon`. For a process's lifetime peak, read `VmHWM` from
`/proc/PID/status`. `testing/measure_tray.py` measures anonymous memory plus
swap and heap in use with #general open, closed to the tray and in a call;
it takes `--bin` for a saved build. The other `testing/measure_*.py` harnesses
and `testing/join_voice.py` cover cameras, scrolling, the network builds and
joining a call.

On Windows, `scripts/measure-windows.ps1 -Seconds 20` prints a running
BACKCORD's processor time by thread, as a share of one core counted in
cycles, with each thread's name and the module it started in (the unnamed
ones are the graphics driver's and Windows' own), and its
private memory split into the heap's and what the graphics driver and the
renderer hold to upload through. Say whether it's in a call: the call's
threads (`backcord-discord-call`, `-in`, `-out`, `-udp`) work all through
one. DevTools' Performance lists what the renderer's own buffers and textures
take (`iced_wgpu::gpu_memory`, Direct3D 12 only).

Beside another desktop client on Windows, `scripts/compare-clients.ps1`
samples both clients' whole process trees into a file, and
`testing/usage_report.py` reads it:

```sh
powershell -ExecutionPolicy Bypass -File scripts/compare-clients.ps1 -A 'BACKCORD*' -B NAME -State chat -Seconds 120 -Out usage.jsonl
python3 testing/usage_report.py usage.jsonl
```

- It reads only the system's counters: private memory, Task Manager's memory,
  working set, processor and graphics card seconds, graphics card memory,
  handles, threads, and the window's size and whether it's in front. It never
  reads a client's memory, files, command line, window title or traffic, and
  sends a client nothing. Give the other client's version with
  `-OtherVersion`.
- Network use isn't measured, and the report says so: Windows tells it by
  process only to an administrator.
- A person puts both clients in the state `-State` names (`idle`, `chat`,
  `scroll`, `call`, `stream`), at the same window size, and scrolls both by
  hand. Only one window can be in front: bring one there for half the time,
  then the other. The report keeps the time in front, behind and minimized
  apart, and says when the two aren't alike.
- `-State long` takes a sample each 30 seconds for 12 hours. The report gives
  how much private memory and how many handles each client gained an hour, in
  each place, after its first hour.
- A client's tree holds all it started, a browser it opened too: the report
  names the processes counted, and `-Skip NAME` leaves one out.
- `-A NAME -Start` waits for that client to be started by hand, and gives the
  time to its first window and to rest. For both clients that's the same
  moment, unlike the `startup:` lines, which only BACKCORD writes.
- What the desktop itself spends to show the windows is its own process's,
  not either client's.

Whether a build is heavier than the last one:

```sh
powershell -ExecutionPolicy Bypass -File scripts/check-weight.ps1 -New NEW.exe -Base OLD.exe
```

It starts each in turn on the preview, five times, and compares the middle of
the runs; then each 15 times more (`-Starts`, 0 for none), 4 seconds each, for
the first frame alone, read from the log of that start. It fails when the new
build takes over 5 MB or 3% more private memory (whichever is more), over 4 MB
more of the graphics card's, over 4 threads more, or over 25 ms more to its
first frame. It only warns of 15% more handles or a file 2% larger, and prints
the processor's and the card's shares without judging them: they vary too much.
It takes about 16 minutes, with its windows behind the others.

- A failure is measured once more, for those numbers alone, and only what fails
  twice in a row exits with 1. It exits with 2 when it can't tell, as when the
  base build alone varies by more than a margin, or when anything went wrong.
- A window of another size takes other memory: of ten runs of two builds,
  one had stayed at 1120×760 and one was 1418×978, which made one build differ
  from itself by 13.6 MB of the graphics card's. So the size is read back, a run
  at another one is thrown away and done again, three times at most, and
  `usage_report.py --gate` can't tell from runs whose sizes differ.
- Each build's first start is left out. The others are judged by the middle one,
  as one far slower is usual (256 258 262 265 265 275 287 342 ms for one build),
  and nothing is said when half of the base's own are over 25 ms from its
  middle. Drawn at random from those eight, a like build fails once in two
  thousand times, one 30 ms slower six times in seven. They are few and of an
  older build: take 30 starts of today's before trusting the 25.
- A build from before the preview wrote its `startup:` line has no first frame to
  compare: as `-Base`, give `-Starts 0` too, or it can't tell.
- The margins are `MARGINS` and `FIRST_FRAME` in `testing/usage_report.py`. To
  see that they hold, give one build as both `-New` and `-Base`, which must pass,
  five times in a row; a build that sleeps 50 ms before its window, and one that
  holds 12 MB more, must fail. Not done yet.
- The preview has no network and no call, so their weight isn't in it, and the
  report says so.

Growth under the margin passes at each build. `-Accepted FILE` in place of
`-Base` takes the base from a file with the name and SHA-256 of the last accepted
build, and of an older one, which is measured too and only warns, at twice the
margin. Both programs are looked for beside the new one, then beside the file.

```sh
powershell -ExecutionPolicy Bypass -File scripts/check-weight.ps1 -New NEW.exe -Accepted accepted.json
powershell -ExecutionPolicy Bypass -File scripts/check-weight.ps1 -New NEW.exe -Accepted accepted.json -Accept
```

Only `-Accept` writes the file, and measures nothing; with `-Fixed` the build
becomes the older one too, as the first accepted is. `scripts/night-tests.ps1
-Weigh NEW.exe -Accepted accepted.json` does it after the night's tests, and
stops when someone is back at the PC (`-Idle`). `-SelfTest` tries the script's
rules on made-up numbers, `testing/test_usage_report.py` the report's.

`testing/usage_report.py --bench NEW BASE` does the same for two tables of
`scripts/bench-discord`, by their allocations and renders.

On four slow cores and without a graphics card, on Windows:

```sh
powershell -ExecutionPolicy Bypass -File scripts/weak-pc.ps1 -Exe BACKCORD.exe
```

It starts one build on the preview in three ways in turn, five times each: as
it is; on four of this PC's slowest cores, one thread of each (`-Cores`); and on
those with `--renderer software`. The difference of the first two is the cores',
of the last two the card's. It prints the middle of the runs: settings read and
first frame, processor at rest, and memory, with `OVER` where a target above is
passed. It compares no builds. It takes about 22 minutes, with its windows
behind the others, and hasn't been run yet, so no numbers are here.

- Windows says which cores are the slowest (`GetSystemCpuSetInformation`). The
  program inherits them as it starts, which is checked, and what measures it runs
  on the others too.
- BACKCORD still counts all of this PC's processors (`available_parallelism`), so it
  may start more threads than on a true weak PC: the result is on the hard side.
- 8 GB of memory isn't imitated. BACKCORD alone never fills it, and what slows such
  a PC is what else runs: only its own memory is told. Nor is a slow disk, or a
  card that's there but weak. A Windows without any card draws on the processor
  after trying the card first, which `--renderer software` skips.
- It says nothing of moving screens: scroll by hand with DevTools' Performance.
- `-SelfTest` tries its rules, and that a program started has the cores chosen,
  on a command prompt without a window.

How weight went from build to build, on Windows:

```sh
powershell -ExecutionPolicy Bypass -File scripts/weight-history.ps1 -Id PID -Build 1.9.9 -State idle -Chart weight.html
```

It samples the one process named by its id, 12 times 5 seconds apart, adds a
line to `docs/measurements/weight-history.jsonl` (which Git ignores;
`-History` names another file), and compares the build with the one measured
before it in the same state. Without `-Id` it only reads the history.

- A line is JSON: `v` (1), `at` (UTC, to the minute), `build`, `state`,
  `samples`, and for `private_mb`, `working_mb`, `cpu` (one core as 100%),
  `gpu_mb` (the card's own memory), `handles`, `threads`, `exe_mb` and
  `start_ms` the median (`mid`) with the quarter points around it (`low`,
  `high`), or `null` where nothing was told. It keeps no path, process id,
  account or computer name.
- `start_ms` is the `first frame` of the last `startup: settings` line in the
  log given with `-Log`; without it, it's left out.
- Unlike `compare-clients.ps1` it leaves out what the process started, such as
  a stream's own process. It starts nothing and joins no call: `-State` only
  says what a person put BACKCORD in. Wait a minute or two after a start.
- Worse is more than 8 MB or 3% of private memory (whichever is more), 15 MB or
  10% of working set, 1 point of processor, 4 MB of graphics memory, 15% of
  handles, 4 threads, 2% of the file, or 100 ms or 20% of the start. The first
  guesses of `check-weight.ps1` where it has one, though here all of them fail.
  `-Margin 'cpu=2,private_mb=12'` sets others.
- It exits with 1 when a number got worse, and names it; with 2 when it can't
  tell, because the samples are too uneven or something went wrong; with 0
  otherwise. Runs under the same `-Build` name count as one build, by their
  median: measure three of each when it can't tell.
- Growth under the margin at each build passes each time: look at the chart,
  or compare with an older build with `-Base NAME`. The chart is one HTML file
  with nothing from the network, light or dark as the system is.
- `-SelfTest` checks its rules on made-up numbers.

Whether it grows over many hours, on Windows:

```sh
powershell -ExecutionPolicy Bypass -File scripts/long-run.ps1 -Id PID -Hours 8
```

It samples the one process named by its id every 30 seconds (`-Every`) and
says in the end what grew: private memory, working set, graphics memory,
handles, threads, GDI and USER objects, the processor's use, and the bytes
written a second. It starts nothing and only reads Windows' counters.

- The first 15 minutes (`-Settle`) are left out. The rest is cut into twelve
  windows, each with the middle of its samples. The rise is the middle of the
  slopes between every two windows, over the time watched: a spike, or the
  first and last samples, decide nothing.
- A number grew when that rise is over its margin, most pairs of windows go
  up, and the second half still rises by a quarter of the whole; or when the
  second half does it alone. One that rose and stopped "levelled off", as a
  cache does while it fills.
- The margins are for the whole watch, however long: 8 MB or 3% of private
  memory (whichever is more), 15 MB or 10% of working set, 4 MB or 5% of
  graphics memory, 30 or 5% of handles, 4 threads, 10 or 10% of GDI and of
  USER objects, half a point or a quarter of the processor's use, 5 KB a
  second or half of what's written. First guesses; `-Margin
  'private_mb=20,handles=60'` sets others.
- It exits with 1 when something grew, 2 when it can't tell, 0 otherwise. A
  driver that doesn't tell its memory has that line say so, and no more.
- Each sample is added at once to a file, whose place it prints (`-Out` names
  it): `-Read FILE` judges a watch cut short. It holds numbers alone.
- Leave BACKCORD in one state all along: opening more channels takes more
  memory, which isn't a leak. Bytes written are those Windows counts for the
  process, pipes and devices too, not the disk alone.
- What BACKCORD started, such as a stream's own process, isn't in it: watch
  that one by its own id.
- `-SelfTest` checks its rules on made-up numbers. When something grew, the
  `memory:` lines below say which part.

Where the memory is: DevTools (F12), Stores, the table under Performance
(`crates/backcord-iced/src/memory_table.rs`). Every cache and large holder
says its bytes and count (`backcord_core::held`), beside what Windows says of
the process (`process_memory.rs`): private and write-combined memory, stacks,
and the heap in use, in use by nothing the table lists, and free but not
given back. The table is made again every 10 seconds while it shows. With the
debug log on, the same goes to `backcord.log` as `memory:` lines, one for
each part, as the page opens and every 10 minutes: compare those of a fresh
start with those an hour later. They name no person, place or address.
Settings' Performance shows the same table added up, as a bar for each part
(`settings/pages/usage.rs`): what nothing names is Not named there, the
threads' stacks among it.

- Decoded pictures counts every picture's pixels alive, whoever holds them;
  the rows in grey under it say which cache has them. If they come to much
  less, something else keeps pictures.
- Servers, names, messages and lists are estimates: texts and entries as
  kept, without what the allocator rounds up. Messages of the channels kept
  and Message Logger are worked out from a sample.
- A call's voices, each with its Opus decoder and packets, and its cameras'
  packets and whole frames waiting to be decoded have their bytes under Call.
  Voices and packets are weighed once a second. The cameras' decoders only
  have their number: what one takes is in the graphics memory or, decoding
  on the processor, in the heap nothing names.
- Heap, in use by nothing listed here is what still has to be found: the
  widgets' own state and laid out text, the sockets' and the sound devices'
  buffers and libraries' memory are in it. To tell whether a call is what
  fills it, compare the `memory:` lines before a call, in it with no camera,
  with cameras, and after it.
- A stream watched or shared runs in a process of its own, whose memory and
  replay aren't here.
- Nothing is worked out while nobody asks, but the counts of pictures and
  frames, two additions as one is made and as it goes, and in a call the
  weight of its voices and cameras' packets, once a second.

It also gives how often each thread woke in a second, which is what timers
cost at rest, and the log's last two `startup:` lines (`-Log PATH` for a
`--data-dir` of its own). What to run it for:

- A start: quit BACKCORD, start it and open the script once the chat shows.
  `settings`, `fonts`, `graphics`, `window`, `first frame`, `presented`,
  `session restored` and `chat shown` are milliseconds from
  the process's start, the chat's from the disk when it was kept. From
  `settings` to `window` is making the window and what's left of the GPU's
  start; from `device` to `graphics`, compiling its shaders, side by side.
  The first start after the
  computer's is the cold one; the second in a row, the warm one.
- At rest: a channel open, nobody writing, the pointer out of the window,
  `-Seconds 60`; then again minimised for over ten seconds.
- Memory after an hour: once a minute after the start, again after opening
  fifty channels and leaving a call, and 40 seconds after that, once the
  heap's free pages went back.

Alternate the builds over several runs and give the spread between runs of
one build. Keep the hardware, workload, warm-up, window state and memory
metric with every result. Dated records of past measurements are in the
private `records.md` beside this file.

## Playing video files

```sh
nix shell nixpkgs#ffmpeg -c nix develop path:./nix --command cargo test \
  --profile measure -p backcord-core --lib measure_video_files -- --ignored --nocapture
```

It has ffmpeg make 1080p files of AV1 (in one tile and in four), H264 and VP9,
at 30 and 60 pictures a second, plays each through `native/video.c` and prints
the pictures a second, processor time and memory: decoded only, drawn too, and
at the file's own pace. On Windows H264 and AV1 play on the graphics card as well.
`BACKCORD_FFMPEG` names another ffmpeg, and `BACKCORD_VIDEO_BENCH` a folder
that keeps the files, so another build or Windows plays the same ones.

## A watched stream's worker, and an MJPEG camera's colours

`BACKCORD_STREAM_WORKER=PATH cargo test -p backcord-core --profile fast --lib
spare_worker_cost -- --ignored --nocapture`, `PATH` being a built BACKCORD,
prints how long a stream's worker takes to be ready once Discord has answered:
started then, and started at the click on Watch.

`cargo test -p backcord-core --profile fast --lib limit_range_cost -- --ignored
--nocapture` prints what bringing a camera's picture into the limited range
takes at 720p and 1080p, looked up in a table byte by byte and worked out many
bytes at a time.

## Connecting, and the list after READY

`cargo test -p backcord-discord --profile fast --lib early_connection_cost --
--ignored --nocapture` prints the time to IDENTIFY with the gateway's connection
opened after the saved account is read and beside it, on made-up times for
both: it shows what overlaps. The real gain is in the `startup:` line's
`gateway connect`, `hello` and `READY`, over ten warm starts of each build in
turn.

`cargo test -p backcord-core --profile fast --lib ready_again_cost -- --ignored
--nocapture` prints what the window's list of 300 servers of 67 channels costs
after a READY that changed nothing, with every server made anew and with the
ones of before. How many are equal on a real account is in the debug log
(`servers READY left as they were`).

## The Discord tracker's hot paths

`scripts/bench-discord [ROUNDS]` times the work the Discord session does
for each gateway event and each snapshot, on a large account it makes up:
50 servers of 40 channels, 5,000 members learned, 500 friends with their
presences, 110 DMs, 200 people in voice channels and 10 folders, with the
first server's first channel open. It runs the ignored test
`service::bench::tracker_hot_paths` in `crates/backcord-discord/src/service/bench.rs`
with the `fast` profile, which feeds the tracker gateway events as the
session does (`Tracker::apply`, then `Tracker::snapshot` as the publisher
takes it), already parsed from JSON. The network, the member lists' own
bookkeeping and the window are left out.

It prints the commit, the load average, what the account came to, and a
table with one row per case, each the median of ROUNDS rounds (7 by
default) on a fresh account:

- READY + READY_SUPPLEMENTAL, first snapshot: the account built from them.
- snapshot, nothing changed: 600 snapshots in a row, what most events cost
  the publisher.
- friend PRESENCE_UPDATE + snapshot: 600 times, a friend's status or game
  changes and a snapshot follows, so the lists of people change each time.
- the bursts: 10,000 PRESENCE_UPDATEs (three in ten a friend's), 5,000
  GUILD_MEMBER_UPDATEs renaming members of servers other than the open
  channel's, 100 member list SYNCs of 100 rows each in those servers, and
  2,000 VOICE_STATE_UPDATEs moving people between voice channels. A snapshot
  follows every 64 events that changed the account (every SYNC that did),
  about one a frame for a burst of a few thousand events a second.

Its columns: the time in all and per event; per event without the
snapshots, which is `Tracker::apply` alone; the snapshots taken and each
one's time; how many times the open channel would render its messages again,
as `OpenChannel::names_changed` compares the names' version for its server,
checked where each snapshot could go; and the allocations and KiB asked for
per event, which the test binary counts with a global allocator of its own.

Run it on a quiet machine, and alternate the builds being compared: on a
busy one the times of one build drift by 10% or more between runs, while
the allocation and render counts stay the same. To compare an earlier
commit, unpack it apart (`git archive COMMIT | tar -x -C DIR`), copy
`bench.rs` and the `mod bench` line in `service.rs` into it, and give it
a `CARGO_TARGET_DIR` of its own.

## Reading and saving a large account

`cargo test -p backcord-discord --profile fast --lib account_cost --
--ignored --nocapture` (`crates/backcord-discord/src/cache.rs`) makes up an
account of 300 servers of 67 channels and 20,000 people, and prints the way
before beside the one now:

- the median of 21 reads of the whole save and of what changed since, one after
  the other and side by side on two threads, in turn;
- eight rounds of saves with two chat windows open, saved by all three
  processes and by the main one alone: how many were whole, the KiB written
  and the time.

The files are in the system's cache by then; a first read from the disk takes
longer. In the app, the `startup:` line's `session restored` has the read.

## A frame on a large account

`cargo test -p backcord-iced --profile fast --lib frame_cost -- --ignored
--nocapture` (`crates/backcord-iced/src/tests/frame_cost.rs`) times what a
message handled costs the window on the crowded account of
`search_speed.rs` (5,000 DMs, 300 servers of 67 channels) with 300 messages
in the open conversation: the tree built (`App::view`), built and laid out
(`iced_test::Simulator`, as the window lays it out), `App::update` of a
message that changes nothing, `App::sync` from the core, and that sync after
one more unread message in a server not on screen, with the DMs and with a
server open. It prints the
median and the slowest of `FRAME_ROUNDS` runs (60 by default); drawing,
which the GPU renderer does, isn't in it. Animations (the typing dots,
moving pictures, a speaker's glow) redraw their own widgets with
`request_redraw_at` and build nothing; the tree is built again only after
a message. Friends' page of 1,000 friends, under WSL, is built and laid out in
1.24 ms anew, 0.75 ms from what's kept.
`switch_cost`, in the same file and run the same way, times going from one
room to another: `App::sync` alone, between two rooms of 200 mixed messages and
of one message each, then what of it grows with the messages, by itself: the
rows, their looks, and the text laid out in them (`body_of`), of all 200 and of
the last 30.

Settings and DevTools have theirs, each run the same way by its name, in the
crate it's in:

- `settings_pages_cost` (`tests/settings_search.rs`): Settings' heavier pages
  beside a light one, built, and laid out over the view before. Plugins' layout
  is the most that laying out only the cards in view could save: under 2 ms it
  isn't worth it.
- `search_pages_cost` (the same file): each page laid out for the search.
- `plugin_search_cost` (`settings/pages/extras.rs`): Plugins' search over every
  card, folded for each card as it was, beside once.
- `crop_cost` (`crop_step.rs`): what's made of a picture to crop, which the
  window's thread did before.
- `devtools_list_cost` (`backcord-discord`, `devtools.rs`): a list of 300 out of
  the 2,000 kept, the whole ring copied as it was, beside those alone.

In a call:

- `large_call_view_cost` (`tests/calls_tiles.rs`): the window's view in a call
  of 50, every tile built, as it was, beside those near the viewport.
- `soundboard_search_cost` (`tests/calls_soundboard.rs`): the soundboard's
  search over thousands of sounds, their words folded each time, as they were,
  beside kept.

What typing asks of the core is timed in `backcord-core`, each as it was once
worked out beside as it is, in one run:

```sh
cargo test -p backcord-core --profile fast --lib typing_cost -- --ignored --nocapture
```

`emoji_typing_cost` has 100 servers of 100 emoji: a letter of a `:name`, a colon
that closes none (`note:`), and the hover bar's three custom quick reactions.
`mention_typing_cost` has a letter after an `@` among 1,000 members.

The window's share of a key is timed the same way, by `draft_cost` (`-p
backcord-iced-kit`: the wavy lines under 100 words, and what a layout reads of
a draft that didn't change), `template_cost` (the same crate: a new text's
template in Italian), `suggestions_cost` (`-p backcord-iced`: Word
Suggestions in a view) and `spelling_cost` (`-p backcord-core`: one more word
in a draft of 20 and of 300). `spelling_cost` says which dictionaries it asked:
only on Windows are they the system's.

With nothing happening, `wakes_at_rest` (`tests/plugin_audit.rs`) prints what
the window's timers and widgets still ask for. Under WSL, with every plug-in on
and Settings and DevTools open: 2.33 ticks a second, and none minimized.

Drawing on the window itself: run a `measure` build with
`BACKCORD_LOG=debug` and read the CPU renderer's frame trace
(`frames.rs`), or with the GPU's `scripts/measure-windows.ps1 -Seconds
20` while a wheel scrolls the member list of a server whose names have
gradient roles, then a channel in a language whose letters haven't shown
yet: the main thread's share is the list's words drawn and the glyphs made.
Do it with BACKCORD in front and with another window in front.

The `perf:` line's `late while moving` (DevTools' Performance: Late while
moving) is how evenly frames came while something moved, over its two
seconds: how many came more than half a frame after they were due, of how
many, the longest wait, and the time between two frames as most came. That
time is measured, not asked of the screen: 13.8 ms on a 144 Hz screen says
every second frame is missed, though none counts as late. It's counted only
while the debug log or DevTools' Performance is read; opening DevTools
builds the window twice a second itself, so compare with the log.

The `perf:` line's `whole for` (DevTools' Performance: Drawn whole for) counts
the main window's whole frames by what had them drawn whole, rather than for
their pictures and moving parts alone (`swaps.rs`): the view built again,
something moving, a widget's timer (a meter), the pointer or a
key a widget answered, a frame that came after one no widget answered (but a
move of the pointer, which leaves pictures and parts to go on alone), a
picture that couldn't be drawn alone, the frame drawn whole each second while
something moves, or anything else (who speaks, the system, a menu over the
window). A frame with several reasons counts once.

With the GPU renderer, the `perf:` line and DevTools' Performance also say
how many layers' texts were prepared and how many were drawn again as they
were (`iced_wgpu::text_layers`). With a moving avatar on screen and nothing
else changing, nearly all are kept: each trim of the glyph atlas, at most
every 120 frames that prepared some text, has them all prepared once. A
scrolled list counts as kept while it's only moved, whole pixels at a time,
with the few texts at its edges prepared: at 100% most frames of a slow
scroll, at 125% only those whose step is whole.
`cargo test -p iced_wgpu -- --ignored kept_text` compares the pixels on the
graphics card.

## What noting slow frames costs

`cargo test -p backcord-iced --profile fast --lib noting_cost -- --ignored
--nocapture` (`perf.rs`) prints what a frame of eight things done costs with
Performance's slow frames noted, a tenth of them late, and without; it fails
at 5 µs a frame. Measured under WSL: 19 ns without, 236 ns with.

## What unpacking the background picture costs

`cargo test -p backcord-iced --profile measure --lib unpack_cost -- --ignored
--nocapture` (`pictures/packing.rs`) unpacks a 2560×1440 picture as one piece
on one thread and in bands on one to eight, with the size it's kept at each
way. In the window it's in the `perf:` line's longest frame as BACKCORD comes
back from ten seconds minimized. Not measured yet.

## What GIF tiles download again

`cargo test -p backcord-core --profile measure --lib gif_tiles_cost -- --ignored
--nocapture` (`discord_text/gifs.rs`) shows 60 tiles scrolled down, back up and
opened again, with every one downloaded and with their files kept, and prints
the downloads, their bytes and what decoding took; it uses no network.

## The first zoom into a large picture

The viewer uploads the full picture in the frame that first draws it zoomed
(`Cache::upload_raster` in `vendor/iced_wgpu/src/image/cache.rs`). To measure
it, with `BACKCORD_LOG=debug` and nothing else moving, open a picture of 4000×3000,
wait until it's sharp, turn the wheel one notch, and read the `perf:` line's
`late while moving` and longest wait; five times at 100% and at 150% display
scale, against a second notch, which uploads nothing. Not measured yet.

## What the Message Log's and Stalking's searches cost

`cargo test -p backcord-iced --profile fast --lib message_log_cost -- --ignored
--nocapture` (`message_log.rs`) prints what a view's search of a full log
costs, worked out at each view as it was and kept as it is, and what reading
the log at a change costs, copied and shared. `stalking_page_cost`
(`backy/stalking.rs`), run the same way, prints the same of Stalking's viewer,
and what reading its logs took on the window's thread beside what asking for
them takes. Its logs are plain ones: sealed ones take longer to read.

## What noise suppression costs without tract

`cargo test -p backcord-core --profile fast --lib without_tract_cost -- --ignored
--nocapture` (`noise.rs`) prints what a pair of 10 ms blocks costs
DeepFilterNet by tract and by the networks written out, and how far apart the
sound is, for each kind of processor this one can stand in for: AVX2 and FMA,
AVX and FMA, AVX, and neither. Each runs in a process of its own, where
`TRACT_CPU_ISA` has tract do without what an older processor hasn't. It fails
where tract is faster. Not measured yet.

## What looking for games costs

`cargo test -p backcord-discord --profile fast --lib process_list_cost --
--ignored --nocapture` (`game_detection.rs`, on Windows alone) prints what
listing the processes takes with each asked for its path and user, as every scan
did, and with none asked, as when no process is new. `steam_look_cost`
(`game_detection/steam.rs`), run the same way on any system, prints a minute's
look at the manifests of 100 games with every one read and with none. Whole
scans: `backcord-game-detection-probe`
([Game detection](../discord/people.md#game-detection)). Not measured yet.

## What Presence Lab's page costs

`cargo test -p backcord-iced --profile fast --lib presence_lab_cost -- --ignored
--nocapture` (`backy/lab.rs`) prints what a view of 20,000 sessions of 20 people
costs, its days, cadences and history worked out anew as they were and from
what's kept, and what working that out at a change of the log costs. Not
measured yet.

## What each screen draws

`cargo test -p backcord-iced --lib screen_cost -- --ignored --nocapture`
(`crates/backcord-iced/src/tests/screen_cost.rs`) draws eleven screens of the
preview, with their animations and with no GPU and no window, and prints a line
for each, the most pixels first:

- layers, boxes, pictures and texts in view;
- `filled`, how many times over they fill the window, by the boxes around
  them, `hidden`, how much of that lies under a solid box, and `drawn`, what
  the graphics card fills once the renderer leaves out what it can of it
  (`vendor/iced_wgpu/src/covered.rs`): a layer behind solid boxes is drawn in
  the few places it shows in, or not at all. Shaders and shadows aren't in
  it. Under one is no fault: where nothing is drawn, as over most of Friends,
  the window shows the colour it's cleared to;
- `MB`, the pixels of its pictures, each uploaded once as it first shows;
- `moving p/s/f`, the most one frame of its animations alone does: parts
  painted, their shapes, and new frames of pictures;
- `scroll share/fill`, how much of the window a frame of a wheel's scroll
  changes, and how many times the window drawing only that would fill.

Drawing a scrolled frame only where it changed would be drawn on the canvas
(below), which is then copied to the screen's texture: it can only win where
`scroll fill` and that copy, one more time the window, come to clearly less
than `drawn`. The canvas isn't used above a third of the window for the same
reason.

Measured under WSL (a dash: no figure). `filled` is also what the card
filled before Settings' card left out the window behind it:

| Screen | Layers | Filled | Hidden | Drawn |
| --- | --- | --- | --- | --- |
| Settings' Themes | 151 | 6.32 | 3.84 | 3.19 |
| Settings' Plugins | 15 | 5.67 | 3.35 | 2.58 |
| Settings' Chat | — | 5.60 | 3.27 | 2.51 |
| Settings' Performance | — | 5.56 | 3.22 | 2.47 |
| Settings' Voice | — | 5.54 | 3.25 | 2.45 |
| The emoji picker | — | 1.65 | 0.48 | 1.41 |
| A call of nine | 45 | 1.44 | 0.41 | 1.31 |
| A busy channel | — | 1.43 | — | 1.17 |
| A DM | — | 1.33 | — | 1.33 |
| A channel with GIFs | — | 1.24 | — | 0.97 |
| Friends | — | 0.87 | 0.33 | 0.60 |

`what_settings_hide_is_left_out_and_every_pixel_stays` holds it at two
windows under `filled` on each of Settings' pages, with every pixel the same.

What the card is really given is in the `perf:` line's `drawn each frame`
(DevTools' Performance: Drawn each frame), from `iced_wgpu::tally`: layers
drawn and left out as hidden, boxes, pictures and texts, how many times over
they fill the window, and the KB sent (pictures, and the places of what
changed; the shapes of new letters aren't in it). It's an average over the
frames of its two seconds, counted only while the debug log or DevTools'
Performance is read.

## The GPU renderer's share on Windows

On Windows most of what Task Manager shows for BACKCORD is the GPU
renderer's: Direct3D 12 and the graphics driver in the process, apart from
BACKCORD's own data. Measured on 19 December 2026 with an RTX 3090 (driver
580) on Windows 11, the perf/ottimizzazioni branch, a 1120×760 window, its
own data folder and `BACKCORD_DISCORD_TEST_SERVER` pointing at
`testing/fake_discord.ts` in WSL:

| | Task Manager memory | Private bytes | Video memory |
| --- | --- | --- | --- |
| `--preview`, `--renderer software` | 21 MB | 27 MB | 0 |
| `--preview`, GPU | — | 176 MB | 65 MB |
| fake Discord, #general open, GPU | 105–117 MB | 199–221 MB | 65–73 MB |

Idle, the GPU renderer took 0.05–0.16% of the GPU's engines and about 0.1%
of the processor. `scripts/ui-session` and its display have no GPU under
WSL, so the GPU renderer's memory is measured on Windows itself.

Small pictures share the renderer's pages, 1024×1024 textures of 4 MiB of
video memory each, for each window its own. One is made when a picture finds
no room, and nothing already there is copied; stock iced_wgpu made its one
texture again, layers and all, for each layer more. A page empty for three
seconds is let go, but one spare
(`vendor/iced_wgpu/src/image/atlas/pages.rs`).

A window in which only pictures or parts move is drawn where they are, on a
texture of its own size, rather than whole
(`vendor/iced_wgpu/src/canvas.rs`). Measured on Windows with an NVIDIA card,
the window in front with a DM of two GIFs, flames and nameplates: 3.3% of the
GPU rather than 8.0%, 70 MB of video memory rather than 62, and the same
processor time and about the same private memory. To measure it again, start
one build with and without `BACKCORD_CANVAS=0`, at the same window size and
with the same things moving, and compare Task Manager's share of the GPU, the
main thread's in `scripts/measure-windows.ps1`, and the private and video
memory. The memory is by calculation 4 bytes a pixel, 6 MB at 1500×1000 and
20 MB at 3440×1440, while such frames follow one another and three seconds
after. DevTools' Performance, under GPU memory, lists it as `backcord
canvas` while it's there, and says how many frames went each way and how much
of the window those on it drew; DevTools itself redraws the window, so close it
to measure.

A frame whose changes are all under a solid card (flames or a video behind
Settings) isn't shown at all; the same line counts them. To see it, open
Settings so that its card hides all that moves in the window, and compare the
GPU's share with and
without `BACKCORD_CANVAS=0`: with nothing moving round the card, about one
frame a second is left. `cargo test --profile fast -p iced_wgpu -- --ignored
--nocapture under_a_card_costs` prints both ways in one run. For a shader
that stays between its frames (Animated Background at 30 frames a second with
the typing dots over it, a video with Upscale), `a_shader_that_stays` in the
same place prints the pixels drawn before and now.

Whether windows on screens of different rates hold each other back isn't
measured yet. One thread draws them all, and each frame waits for its own
window's screen (`get_current_texture` in
`vendor/iced_wgpu/src/window/compositor.rs`), so a window that moves at 60 a
second may take turns from one at 144. It takes two screens of different
rates and Intel's PresentMon, which logs each window's presents by its swap
chain. Pop a call or a video with AI Smoothness out, which moves at every
frame, scroll a long channel in the main window on the fast screen without a
stop, and log 30 seconds each with the popped-out window closed, on the fast
screen, and on the slow one. The main window's time between presents going
from the fast screen's (6.9 ms at 144 Hz) towards the slow one's (16.7 ms)
only in the last case says it does; the same in all three says it doesn't.
Without PresentMon, the `perf:` line's `late while moving` says the time
between frames too, for those the scroll has drawn whole; its slow frames then
name `Waiting for the graphics card`.

The window's swap chain holds three buffers rather than two (at 1920×1080,
8 MB more), so a frame that takes longer than one refresh isn't missed on the
screen. A layer's first buffers take 64 KiB rather than 768 KiB. By
calculation; not measured yet.

A picture of 640×360 or more, or larger than a layer, has a texture of its
own size (`image/frames.rs`), which the next picture of that size is written
over once this one leaves. A video's next frame is written over its last, so a
1080p stream holds one of 8 MB, and nothing is made, copied or cut into pieces
per frame. It's let go of in the first frame without the video, and the
driver is sent commands that do nothing until it has given the memory back
(`give_back` in `vendor/iced_wgpu/src/lib.rs`), also in a window where nothing
else moves. By calculation; not measured yet. To measure it, watch a stream or
a camera, close it, leave the window alone, and read DevTools' GPU memory and
Task Manager's dedicated GPU memory after 5 and after 80 seconds.

A closed picture's texture goes too with nothing moving: the window is drawn
once or twice more within about eight seconds (`vendor/iced_wgpu/src/settle.rs`),
and the heap's free pages go back five seconds after the viewer closed
(`memory::free_unused`). Not measured yet. To measure it, against the fake
Discord with the composer not focused and no moving picture in view, open a
picture of 4000×3000 (45.8 MiB on the card), close it and touch nothing for 15
seconds; read the dedicated GPU memory and the private memory from outside
before, open and after, as DevTools' own reading may draw the frame.

Channels with the same readers hold one member list. Not measured yet. To
measure it, start the fake Discord with `--members 300`, open 20 channels with
the same readers, and read "Members listed" in DevTools' memory table: about 300
people, where it was 20 times that.
