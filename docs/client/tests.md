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
  can close someone's connections with one of Discord's codes, stop hearing
  them, or damage a viewer's next frames past what a resend repairs.
- `line.rs` is each person's internet line, which loses, delays and reorders
  datagrams by seeded dice, or is cut.
- `person.rs` is a person: a tone for a voice, a camera or a stream of
  numbered pictures (`picture.rs`), and what they heard and were shown. A
  picture that comes damaged, builds on one that never came, or belongs to a
  camera already replaced fails the test.

Its tests talk both ways, over good lines and bad ones, move the call to
another server, change the network under it, turn a camera off and on and
start a stream again a hundred times each, and lose a still screen's picture
twice. They wait for things to happen, for up to 20 s, and never measure how
long they took. The pictures are no real video: what a tile shows after a
camera went off and on is tested in `discord_video.rs` of the core, with
real H264.

`tests/labels.rs` reads the window's and the kit's sources for each literal
`tr("...")` label and fails for one with no line in
`crates/backcord-iced-kit/src/i18n.tsv`, which would show in English in the
Italian window.
