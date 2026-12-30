# Tests

`cargo test -p backcord-iced-kit` runs the kit's own tests, with a message
of their own (`testing::Message`) and without the core.
`cargo test -p backcord-iced` runs the client's.

## The window's tests

`crates/backcord-iced/src/tests/` drives the window through `iced_test`'s
headless simulator on the core's preview: a test builds the view, clicks and
types into it, and hands the messages that come out to `App::update`.

Each file there holds one area's tests and says at its top what they cover:
`navigation.rs` the rail and the sidebar, `timeline.rs` a channel's
messages, `writing.rs` the composer, `shell.rs` the window's frame, the tray
and notifications, and so on. A new test goes in its area's file; a new
area gets a file and a `mod` line in `mod.rs`. `mod.rs` holds what they
share and no tests: `preview` and `start` make the window, `interact` runs a
simulator over it, and `shows`, `present`, `last` and `right_click` find and
click what it draws.

The call's tests and Settings' are too many for one file: `calls.rs` and
`settings.rs` hold what their files share (`in_call`, `open`, `stored`), and
`calls_tiles.rs`, `settings_voice.rs` and the others named so take a theme each.

Five of them hold for what is added later too:

- `every_setting.rs` and `settings/backup/every_setting.rs` go through every
  key of `layout.json`: each is kept, read back, reset, taken along or left by
  Settings Backup as its rules say, found by Settings' search and has its
  Italian. A new preference that misses one of these fails there, and the
  tables at their top say where it belongs.
- `old_layouts.rs` reads `old_layouts/VERSION.json`, what released versions
  wrote with invented values, and fails for a setting that's lost. One that
  changes its name goes in `RENAMED` (`layout/disk.rs`), and one that goes for
  good in the test's `GONE` with the reason. A release that changes a shape
  gets a file of its own.
- `feature_list.rs` finds every plug-in's card in `docs/FUNZIONI.md` by its name,
  and the number of features the list and the README give among its rows.
- `key_screens.rs` draws a few screens at 1000 by 680 and measures them rather
  than comparing pictures: no words past the window, cut without an ellipsis or
  over others, in English and in Italian, and in every built-in theme words
  that contrast with their ground (4.5:1, 3:1 for a page's title, less a tenth
  for the letters' soft edges). What is dimmed on purpose isn't measured: muted
  channels, people offline, buttons that are off.
- `screen_cost.rs`, ignored unless asked for by name, prints what each main
  screen has the graphics card draw ([how to read
  it](../measurements/README.md#what-each-screen-draws)).
- `frame_guard.rs` runs the main screens' animations frame by frame as the GPU
  shows them, with no GPU (a channel with GIFs, in front and behind other
  windows, a DM, Friends, three pages of Settings, the preview's call, a
  profile card). It fails when what moves has the window drawn whole or laid
  out again, sends a message at a frame, stands still, or does more in a frame
  than the limits at its top, counted in parts, shapes, layout nodes and lines
  shaped rather than in time. A failure names the file and line that asked for
  the whole window, for what asks through the kit, and the pictures that
  couldn't be shown alone. `-- --nocapture` prints what each screen came to.
  Only layout nodes are counted for the whole window's words, not how often they
  are shaped; a call's network and sound are the practice call's (below). A
  timer quicker than 250 ms needs its reason in `TIMERS`.
- `flicker.rs` hunts flickers: it plays what moves frame by frame at 60 and 144
  Hz on a clock it steps itself (`motion::hold_time`) and looks at the CPU
  renderer's pixels. It fails when a frame is empty, when brightness or place
  jumps and is back within 50 ms, or when an animation doesn't start and end at
  its still looks. It plays the kit's animations with Phoenix animations on
  (popups of each kind opening, closing and shutting, menus, tooltips, switches,
  pages, notices, rows folding, what comes in and goes, call tiles, the server
  rail), then another channel, a DM, Friends, Settings opening, changing page and
  closing, a profile card, and the large camera and the call over the whole
  screen and back. A new animation of the kit gets a `case` there. Endless ones,
  what follows the hand, shaders and what Windows draws aren't played.

What to know when writing one:

- Tests find widgets by their text or their id, as iced has no accessible
  labels yet. The client's own text widgets report their text as it shows:
  an elided one's start and ellipsis, a folded message without its cut-off
  parts.
- `shows` counts a text only inside the window and the lists it's in, and
  not under a dimmed layer (`controls::DIMMED`). `present` counts any in the
  tree. A tooltip, which iced's operations don't reach, is told by what
  hovering draws (`hover_draws`).
- iced's buttons lay their content at their top: a label in a button
  taller than it sits in a box that centres it (`container(..).center_y`,
  or a row as tall as the button). `centred_in_button` checks a label is
  in the middle of its button's height, and of its width when asked; the
  picker's tabs, the Go Live picker's buttons, Jump to present and the profile
  editor's chips use it.
- Each test's window starts with Themes' Flaming buttons, Avatar neon and Neon icons
  and text off (`start`), as the pixels the tests look for predate them;
  their own tests turn them on.
- The tasks `update` returns (focus, the clipboard, timers) don't run, and
  the core's meters open no microphone (its `test-fixtures`).
- Each test starts as the window opens. The simulator keeps widget state
  only while it lives, so a field is clicked in the same simulator it's
  typed into.
- Server tests run on the Discord server `tests::server::discord_server`
  builds, with the permissions the test names.
- Emoji draw from the Twemoji font the window carries (`tests::twemoji`),
  which the app's `build.rs` packs from `vendor/twemoji` with
  `emoji_font_tables.rs`, so the emoji tests always run.
- A test that reads the process's call volumes back holds them
  (`layout::tests::hold_volumes`), as every window plays its own as it
  opens.
- The tests run side by side, each on its own thread, so the settings a
  window hands the kit and the core for the whole program (the glow, the
  icon pack, the focus ring, studio mode, Text Replace's rules, the composer
  plug-ins and the like) are each test's own with `test-fixtures`: a thread
  that set one reads its own from then on (`shared::Shared`). What has no
  such copy, as where people are online (`backcord_discord::platforms`),
  a test gives ids of its own rather than the preview's.
- The call's clock reads no time in the tests (`call::dock::clock`), so two
  drawings made one after another match however long the test took.

## Tests beside the code

What needs no window is tested in its own module, at its end: `markdown.rs`
Discord's Markdown, `call/stage/layout.rs` the tiles' layout and the pixels
a tile's frames are made at, `call/dock.rs` the call's time,
`image_viewer.rs` the fit, `timeline/rows.rs` the rows, `themes.rs` the
theme a layout names.

`scripts/check` lints the build, runs the tests, and builds and smoke-tests
it, then runs the Discord service tests unless it's given `--fast` without
`--fake`; see [building](../building.md#checks).

## Two people in a call

`crates/backcord-discord/tests/voice_bench/` puts two of BACKCORD's own voice
connections in a call with each other: `cargo test -p backcord-discord --test
voice_bench`, and any run of the workspace's tests. It needs no Discord, no
fake of it, no sound device and no camera.

- `server.rs` is a voice server on loopback: the voice gateway's version 8 as
  far as two people need it, and a UDP relay between them, with one transport
  key for all and DAVE off. It forwards a camera only to those who asked. It
  can close someone's connections with one of Discord's codes, drop them
  without a word and let them resume, stop hearing them, damage a viewer's
  next frames past what a resend repairs, or hold a viewer's video up and let
  it all go at once.
- `line.rs` is each person's internet line, which loses, delays and reorders
  datagrams by seeded dice, or is cut.
- `person.rs` is a person: a tone for a voice, a camera or a stream of
  numbered pictures (`picture.rs`), and what they heard and were shown. A
  picture that comes damaged, builds on one that never came, or belongs to a
  camera already replaced fails the test.

Its tests talk both ways, over good lines and bad ones, move the call to
another server, change the network under it, turn a camera off and on and
start a stream again a hundred times each, lose a still screen's picture
twice, and let an old camera's keyframes come late, after it was turned off
and on. They wait for things to happen, for up to 20 s, and never measure how
long they took, but for the practice call below. The pictures are no real video: what a tile shows after a
camera went off and on is tested in `discord_video.rs` of the core, with
real H264.

### A call cut a hundred times

`tests/fake_server/calls/network_cuts.rs` cuts a call a hundred times. Four
tests, `a_call_cut_again_and_again_comes_back_part_1` to `_4`, share the cuts
out and run side by side. `a_call_cut_a_hundred_times_comes_back_each_time`
makes them all in a row, some three minutes, so that what each leaves behind
adds up: `scripts/check` without `--fast` runs it, and so do
`scripts/test-fake-discord --long` and `scripts/test-fake-discord
hundred_times`. Each speaks and films in the fake's Lounge,
watches Bob's camera, shares a screen and watches Bob's stream, and cuts them a
hundred times between them: the call's connection just after it came back,
later, again while it comes back, with its session gone (4006) or its server
away; each stream's, one time in four with its session gone; and the gateway's.
After each cut what was cut has to go through again. Then only the connections
in use may be open (`/_control/voice-open`) and, on Linux, have threads, with
memory and files as after the first third; once she leaves, none.

A full disk, one that answers late, a folder that can't be written to and a
lost graphics card have their tests beside what they'd break: `layout/disk.rs`,
the service's `kept_file.rs` and `cache/own_files.rs`, and
`tests/signin.rs` and `tests/shell.rs` of the window.

### The practice call

`practice.rs` there is one long call that tests itself, in a process of its
own. Each round starts and ends with nobody in it, over lines that lose 2% of
the datagrams, reorder as many, and delay each by 15 to 30 ms. Two people
talk and film; a camera and a stream go off and on; an old keyframe comes
late; one leaves and joins again; a socket drops and is resumed; the voice
server changes; a moderator moves someone; a computer sleeps for 2 s (the
call's thread stands still while the others' datagrams go on coming); and
another device takes an account over. It fails when:

- a voice isn't heard within 5 s of any of these;
- someone is heard twice at once, or alike in both ears (the microphone is
  sent widened);
- a new picture never shows, or an old one shows after it;
- after a round, the heap holds over 1 MiB more than after the first (it
  settles about 500 KiB above, after some twenty long rounds), or more files and sockets (2; on Windows 16 handles) or threads are left.

The normal tests run four rounds of 25 cameras and 25 streams, in about 50 s.
`scripts/practice-call [MINUTES]` runs rounds of a hundred each for as long as
asked, an hour by default, then the other half for as long again:
`a_practice_call_goes_on_whatever_discord_does` in the core's
`discord_voice/tests.rs`, a whole call against `testing/fake_discord.ts`. There
Discord's gateway takes part: the voice server drops the call, moves it and
gives its session up (4006), a moderator moves it to another channel and back,
the first time while the call still comes back from the five minutes the clock
says the computer slept, Bob's camera goes on and off, and another device takes the call over, which ends it without an error. Nobody
may be listed twice. `scripts/test-fake-discord` runs one round of it.
`a_moved_call_goes_on_however_discord_says_it`, beside it, has the fake name
the new server after the old one closes, before it (`&named=before` on
`/_control/voice-move`) and twice (`&named=twice`), and has the account's own
voice state cross the move (`&crossed`). `/_control/voice-kick?crossed` has a
mute cross a kick, and `voice-move?named=refused` names a server that refuses
the call while the old one would still take it.

The report, a row per round, goes in `target/practice-call/DATE.md`, with the
tests' output beside it; the script exits with 1 when a round goes wrong.
`BACKCORD_PRACTICE_MINUTES` and `BACKCORD_PRACTICE_REPORT` are what it sets for
the tests.

`tests/screen_reader.rs` reads the same sources for a button that shows an icon
or a sign alone with no `.by_keys` or other wrapper, and for one whose name is
empty: an icon button hides its tip with `tipped`, and an `action` that shows
"+" has its name from `said`. Those that are right as they are stand in its
tables with the reason.

`tests/labels.rs` reads the window's and the kit's sources for each literal
`tr("...")` label and fails for one with no line in
`crates/backcord-iced-kit/src/i18n.tsv`, which would show in English in the
Italian window. It also fails for a key whose Italian has numbered places
(`{0#ora|ore}`) and which isn't given straight to `tf` or `format!`: filled by
hand it would show them. The other languages' tables are checked in the kit's
`i18n.rs` ([languages](languages.md)).
