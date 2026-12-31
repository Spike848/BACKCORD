# Application core and client UI

The whole of it on one sheet, with every module and function:
[BACKCORD internal architecture](architecture/README.md), made from the code by
[`architecture/source/refresh.py`](architecture/source/refresh.py).

BACKCORD's Cargo workspace has six packages; five make up the one process. The root `backcord`
package is the executable: the command-line entry point and what the desktop
gives the window (the tray, notifications, links, keybinds, updates).
[`crates/backcord-core`](../crates/backcord-core) holds application behavior and the
native Matrix, Discord and voice backend.
[`crates/backcord-discord`](../crates/backcord-discord) holds the Discord protocol:
login, the gateway, the HTTP API and voice.
[`crates/backcord-iced`](../crates/backcord-iced) is the window, written in
[iced](https://iced.rs); see [the client](client/README.md).
[`crates/backcord-iced-kit`](../crates/backcord-iced-kit) is what its screens are
built from (the theme, controls, forms, dialog frames and its own widgets),
knowing nothing of the core.
[`testing/hosts`](../testing/hosts) builds the stand-ins `scripts/ui-session`
runs beside BACKCORD: a tray and a recorder of its test display.

```mermaid
flowchart LR
    UI[iced window] -->|Actions| App[Application model]
    App -->|State| UI
    App -->|Effects| Adapter[Client event loop]
    Adapter -->|Commands| Backend[Discord, Matrix and voice backends]
    Backend -->|Events| Adapter
    Adapter -->|Apply events| App
```

## Where things live

The window is `crates/backcord-iced/src`, one module or folder per area
(`timeline/`, `message/`, `composer.rs`, `sidebar/`, `call/`, `settings/`
and so on; [how the client is built](client/structure.md) lists them), with
its tests in `tests/`. The menus a right click opens are in `menus.rs`,
`place_menus.rs` and `person_menu.rs`. The widgets, fonts and icons are
`crates/backcord-iced-kit`. The root crate's `src/` holds `main.rs` and one
module per part of the desktop, which `desktop.rs` hands the window as its
`Desktop`.

The Discord connection is `crates/backcord-discord/src/service.rs`, with its
parts in `service/`: `tracker.rs` and `tracker/` keep the account's servers,
voice, DMs, friends and settings current from gateway events, `publisher.rs`
sends out snapshots of it, and `member_lists.rs` keeps the member lists
beside channels. The methods of `Discord` the core calls are by area
(`messages.rs`, `searching.rs`, `purging.rs`, `app_commands.rs`,
`channels.rs`, `servers.rs`, `people.rs`, `profiles.rs`, `own_account.rs`,
`calls.rs` and so on), as are the requests of `api.rs` in `api/`, where
`failures.rs` has what a refusal means and `files.rs` the uploads, those
kept between a message's tries too, and downloads. `message.rs` parses a message; `message/` has the names
(`names.rs`), the notices, the pictures' addresses and the text. `cache.rs`
keeps it all on disk, with its parts in `cache/`. Each module starts with
`use super::*` and gives its siblings what they need through its parent. The
service publishes an `Arc<Snapshot>` on a watch channel;
at most one goes each 16 ms, or each 250 ms while the window is minimized or
in the tray and only a server's unread marks or member counts changed
(`Publisher::counted`): notifications, calls, DMs and all else keep their pace.
A passive update, which servers not on screen send every so often, goes out
only when the snapshot shows something new (`Publisher::perhaps`,
`Snapshot::same`).
`crates/backcord-core/src/discord_text.rs` receives it and passes it on as
`Event::Discord`, which `show_snapshot` in `application/discord_account.rs`
applies. `discord.rs` turns a snapshot into rooms and servers, making again
only those that changed.

Media in `crates/backcord-core/src/`: `playback.rs` is the video playing in
the conversation view, which `video_player.rs` plays in the stream worker.
`stream_worker.rs` runs Go Live and video playback in a child process,
`backcord --stream-worker`, so their memory goes when they stop; in
`stream_worker/`, `job.rs` has what the two processes tell each other,
`capture.rs` films, `sink.rs` encodes and sends, `showing.rs` has what a paused
stream shows and the part of it viewers see, `over.rs` lays what's drawn over it, `areas.rs` smears what it hides, `inset.rs` lays the camera
in its corner (`stream_camera.rs` hands it over from the call), `board.rs` draws the shared
whiteboard, `playout.rs` shows a watched
stream, `rehearse.rs` tries the encoder before going live and `worker.rs`
starts and ends the process. `video.rs`
reads video files, `encode.rs` encodes Go Live and the camera, and
`decode.rs` decodes a watched stream, each through C in `native/*.c`.
`audio_io.rs` and `audio_io/` are BACKCORD's own sound devices.
`preview_worker.rs` reads a PDF, Office, ZIP, SVG, BMP, ICO or TIFF file's
preview in a child process, `backcord --preview-worker`, which ends after one file
or 30 s. `confine.rs` holds what workers may use: 2 GB for a preview, with
low integrity on Windows; there, 4 GB and no other process for a worker that
plays a video or watches a stream, and 12 GB for one that shares; one that plays
a message's video has low integrity too. [Where other people's media is
decoded](media-isolation.md) has the whole map. BACKCORD reads at most 64 MB for one line of
a worker's reports (`LONGEST_REPORT`), past which it takes them for ended.
`decode_limits.rs` has the size limits of pictures.

`vendor/` holds, patched, iced's two renderers, window shell (`iced_winit`), runtime and
futures, cosmic-text, cryoglyph, webrtc-sys, matrix-rtc-livekit, davey, deep_filter,
nnnoiseless and tungstenite, plus Twemoji's pictures and x264's and FFmpeg's C source; see
[dependency sources](building.md#dependency-sources). LiveKit itself comes
from crates.io, not `vendor/`.

Two experiments stay in the tree: `experiment.rs` behind `--call-experiment`
and `voice_demo.rs` behind `--voice-demo`, both in backcord-core and
dispatched from `src/main.rs`.

## Shared application behavior

[`application.rs`](../crates/backcord-core/src/application.rs) owns navigation,
remembered channels, per-room drafts, replies, the message being edited, delete confirmation,
selected timelines, account and trust status, history loading, call controls and
voice-switch confirmation. The Matrix backend saves drafts in the encrypted session
store (Discord's keeps them in `discord-drafts.json`, encrypted for the login, and the reply, the edit under way and the attached files' paths in `discord-unfinished.json`) and sends through the SDK's persistent send queue, which owns retries.
Its local preview uses the same model and emits no network effects.

A client sends an `Action` to `Application::dispatch` and applies backend events
with `Application::apply`. These methods return effects for starting a session
or sending a backend command. `AppState` supplies ordinary Rust data for rendering,
including shared timeline storage through `Arc<Vec<Arc<ChatMessage>>>`, whose
rows a backend sends again unchanged when they didn't change. Its rooms and
servers are `Arc`s shared with each network's own lists, which keep a room
or server while it stays the same. `dispatch`
(its `match` is in `application/dispatch.rs`, the one for events in
`application/apply_event.rs`)
routes each action to a method in the module for its area, under
[`application/`](../crates/backcord-core/src/application); the `mod` lines at
the top of `application.rs` list them. `action` has the `Action`s, `state` what
the window reads from `AppState`, and `dialogs` the types of dialogs and pages.
For example, `compose` holds the
composer, `aside` shows a Discord thread, or the conversation Side by Side
keeps, beside the open channel, and
`places` builds the menus of Discord servers, categories and channels.

The window ([`crates/backcord-iced`](../crates/backcord-iced)) owns input widgets,
password masking, focus, filtering, scroll position, list virtualization,
device selectors, window state, theme and icons. It holds the application in
its `Client` (`client.rs`), and after each batch of the backend's events
`sync.rs` takes in only what changed. A programmatic composer update uses the
new room's draft, so it cannot overwrite that draft with the previous room's
text.

Timeline rows retain text, attachment dimensions and message actions for all
loaded history. The timeline ends at the newest message, or is a window of
older messages that doesn't reach it (`AppState::detached`): `Action::Jump`
to a message that isn't loaded sends `Command::Around`, and the backend
shows the messages around it in place of the timeline, answering with
`Event::HistoryLoaded` before the window's `Event::Timeline`, so the
application can leave timelines meant for what showed before.
`Command::Earlier` and `Command::Later` add a page at either end, and each
`Event::HistoryLoaded` says whether the timeline reaches the room's first
message and its newest. `Command::Present` shows the newest again: Discord
keeps them beside the window, following live events, and Matrix rebuilds
its live timeline from the SDK's event cache. Neither loads them again. A
Discord channel read far above its newest message becomes such a window by
itself, so what it holds stays bounded. The UI reports visible item ids, with six rows of margin on
each side, through `Action::VisibleMessages` and `Command::VisibleMessages`.
Discord and Matrix download and decode previews for those items and release
distant decoded handles. A report goes out at once after a quiet spell and at most every 50 ms
while the view moves; reports reject old rooms,
and refresh when temporary message ids become server event ids even if the
row count stays the same. Discord's recent channels share an LRU cache
of decoded previews (their pixels, and a GIF's file where it isn't on the disk), 8 MiB and up to 48 MiB on sharper displays; closing a channel clears its own preview handles
and the remembered application's handles. Active rows can hold additional
images outside the cache budget.

Virtualized server, DM, member, friend and message rows carry avatar URLs.
The window asks for a picture as a row that shows it is built
(`pictures.rs` in the client), and missing pictures are fetched in one batch.
backcord-core decodes pictures into the renderer's own format
(`set_pixel_buffers`), so the window draws a picture from the core's pixels
rather than a copy, and knows as it decodes one whether it's opaque all
over. A picture drawn at another size is copied once: by the view itself
when it's an avatar or emoji (256 across or less), else on the fitter's
thread. Until the copy comes, its place shows what the last view drew of
the picture, stretched, as after a zoom step or a resize, so no picture
goes bare for a frame; one drawn for the first time shows the picture itself
where it has its place's shape, else its placeholder. A moving picture drawn at a new size likewise shows the frame it
was at until its player at that size has one. Moving pictures' frames decode on
at most eight threads they share (`pictures/decoding.rs`), three to eight ahead of
the one showing, the picture nearest running out first; a pass of 1 MiB or less
(6 MiB in the Shop) is kept as drawn and replayed without decoding, within a
bound for all of them (`Room` in `pictures.rs`). A larger one that loops is kept as
what changes from frame to frame, packed without loss (`pictures/tape.rs`, `pictures/packing.rs`), 4 MiB
each and 16 MiB in all at most, and holds only 160 ms ready, four frames at the least. A longer one, as
most GIFs in a chat are, or one that finds no room there, as the last of a full call's tiles, goes to a file of
its own in the system's temporary folder (core's `spill.rs`),
up to 128 MiB each and 384 MiB in all, and only the frame it's at stays in memory: the file is sealed with a
key made for it and never written, goes as it's closed or as BACKCORD ends, and isn't made with under
2 GiB free. A thread of its own writes it (`backcord-tapes`), so a slow disk holds no picture up. Past
that, or where the file can't be written or read, the picture decodes each pass. A thread
is woken once a picture is down to about half its frames ready, with 80 ms and two frames left
at the least, and fills up all of its pictures. Small ones share a thread rather than each
waking its own; one whose frames take 8 ms or more to decode waits there until the quick ones are full, and
no new one joins it while another thread has room. A player no view shows any more rests at its
frame for 30 seconds, 32 MiB in all, and goes on from there when it shows again; one of those threads lets
go of it then, though the window stands still or is in the tray. One
view copies about 32,000 pixels of small pictures itself (`VIEW_FIT_PIXELS`);
the rest show from their own pixels until the fitter's thread has made their copies. Frames are made at the
display's pixels where the picture has them. A moving picture decodes only its first
frame before it shows: a GIF's, PNG's or WebP's timings come from its frames' headers, a
video's (a Tenor GIF's MP4) from its packets (`video.c`'s `backcord_video_times`). A GIF
that plays from a video shows its still while the video downloads, as Discord's poster does. `perf.rs` logs
the copies the view made and how long they took. A still background picture is
kept packed too, in bands of rows that up to eight threads unpack at once in
the frame that uploads it (`packing::still`). The pointer coming onto an
image in the timeline and resting there a moment (`AHEAD_WAIT`) fetches it at
viewing size for the viewer, one at a time, so a click opens it at once; the
pointer moving to another calls it off, and a click before it came waits for
it rather than downloading it twice. An original (Original Images) isn't
fetched ahead of the first click. A one-second timer releases animation decoders and their
last frames after they stop being used, and stops itself when no decoders
need checking.

## How a UI change flows through the code

A visible change usually touches each of these steps:

1. **View.** Each area of the window is a module of `crates/backcord-iced/src`
   with a free `view` function that draws it from the state (`AppState`,
   through `Ctx`) with the kit's widgets. iced builds the whole view again
   after every message, so a view only reads. Colours come from the theme
   (`Ctx::theme`). [How the client is built](client/structure.md) has the
   rules, and [adding a screen](client/structure.md#adding-a-screen) the
   steps for a new one.
2. **Input.** A widget's press, text or key becomes the area's `Event`, which
   is one variant of the app's `Message` (`app/message.rs`). `App::update`
   hands it to the area's `update` function.
3. **Application.** The area's `update` turns the event into an `Action` and
   dispatches it through the `Client`, which calls `Application::dispatch` and
   executes the returned effects. `dispatch` is in
   `crates/backcord-core/src/application.rs`; `application/action.rs` beside it
   has the `Action`s, and `application/dispatch.rs` routes each to the module
   for its area in `crates/backcord-core/src/application/`.
4. **Backend.** An `Effect::Backend(Command)` goes through `Backend::send` to
   the chat actor in `crates/backcord-core/src/chat.rs`, which routes it to the
   network its room id names, or to voice. The commands are in that file, the
   `Event`s in `chat/event.rs`, `ChatMessage` in `chat/message.rs`, and the
   other types they carry in `chat/`, a file per area. Matrix lives
   in `matrix_chat.rs` and `matrix_voice.rs`; Discord in `discord.rs`,
   `discord_text.rs` with its modules in `discord_text/`, `discord_voice.rs`,
   `discord_audio.rs` and `discord_link.rs`, all under
   `crates/backcord-core/src/`. The Discord protocol itself is in
   `crates/backcord-discord`, and `src/event.rs` there names the gateway's
   events. Backend events come back through `Application::apply`.
5. **State to window.** After a dispatch or a batch of events, `sync.rs`
   takes in what changed (the core counts changes to its rooms, servers and
   people lists, and shares messages by `Arc`), and the next view draws it.

BACKCORD's own sound outside LiveKit's calls goes through
[`audio_io.rs`](../crates/backcord-core/src/audio_io.rs): Discord voice, the input
meter, ringing, BACKCORD's sounds, a watched stream's or a video's sound, and what
other applications play for Go Live. It opens a microphone or speakers by the
device id LiveKit lists, `None` being the system's default, and reads or writes
on the caller's thread in the caller's own buffers. On Linux that's
PulseAudio, or PipeWire's PulseAudio server; on Windows it's WASAPI in shared
mode, with WebRTC's device ids naming its endpoints.

Each `ChatRoom` carries its `network` and its `capabilities`, such as
whether its messages can be forwarded or its channels sit under
categories, which its backend sets
([`network.rs`](../crates/backcord-core/src/network.rs)). The application and
the UI ask a room for these rather than reading its id; code that holds
only an id reads its network with `Network::of`.

## What wakes BACKCORD at rest

A timer lives only while what it's for goes on. One that looks for something
compares off the window's loop (`Subscription::with` and `filter_map`) and
sends a message only when there's news: each message builds the whole view
again. `tests/plugin_audit.rs` counts what the timers send and lists each one
with its reason (`LOOKS`); `tests/frame_guard.rs` lists the quick ones.

| Timer | Period | Runs while |
| --- | --- | --- |
| Gateway heartbeat | as Discord asks | connected |
| Games running (`game_detection.rs`) | its `interval()` | detection is on |
| Release check (`updates.rs`) | 6 h | the check is on |
| Performance readout (`perf.rs`, core) | 1 s, 5 s behind other windows | it's in the title bar and the window shows |
| Window unseen, asked again (`src/window_unseen.rs`) | 1 s | locked, cloaked or the display is off |
| Held keybind (`keybinds.rs`) | 250 ms | a keybind is held |
| App Lock (`app_lock.rs`) | 15 s | armed and open |
| Reminders | 10 s | one is ahead |
| Scheduled messages (`composing.rs`) | 10 s, 1 s near one | one is ahead |
| Runs of Media Only and Text Only (`auto_purge.rs`) | 15 s | a run is ahead |
| Changed messages to disk (`discord_text.rs`) | 20 s | an open channel has some |
| Status plug-ins (`status_plugins.rs`) | 5 s | one is on; Wellbeing's day is written every 5 min |
| Player read for the Dynamic Island and System Media Controls (`local_media.rs`, core) | 1 s | on; the Island only while the window shows, which wakes only as something else plays |
| Controller Navigation (`controller.rs`) | 30 ms, 3 s with no controller | on, and the window is in front |
| What only shows: DevTools, Backy's and Security's pages, Idle Games, the plug-ins' dialogs, an update's download | 200 ms to 10 s | it's open and the window shows; DevTools has the window built again only for something new, or on Stores for its live figures; as the window comes back, `App::seen_again` (`shell.rs`) reads at once what goes by them |
| Music and media presence | 20 s | a source that must be asked is chosen |
| Permission for a while (`hardening.rs`) | 1 s | one goes on, Settings are open and the window shows; else one sleep to its end |
| Progress of an export, a mass action, a rewrite | 0.5 to 1 s | it goes on; the window wakes as the count changes |
| Music Previews' end | 500 ms | one plays |
| Quests' progress reports (`discord_text/quests.rs`) | 5 s | a quest has them |
| Questify's own look (`questify.rs`) | 5 s | it does the quests by itself |
| Update waiting for a chat window's call | 2 s | one waits |
| Folder mirror | 2 s, 10 s when idle | on |
| Window stops answering (`hang_watch.rs`) | 2 s | the window's thread has work; at rest its thread sleeps until woken |
| Parts unused for ten minutes let go (`sleep_parts.rs`) | 5 min | someone uses BACKCORD, then ten minutes and an hour after |
| Settings' Memory (`memory_table.rs`) | 10 s | Settings' Performance and the window show |

What another thread keeps for the window wakes it by itself, once a second at
most, with no look between: Stalking's notices, custom plug-ins' notifications
(`moments::news`). A known moment is slept to by the clock, in steps of a
minute at most, as Windows doesn't count the time the PC slept
(`moments::sleep_until`): a slowmode's end, a permission's, Spotify Lyrics
Status' next line, voice automations, the time to bring people back.

A paused video's sound thread sleeps until a control comes (`rest` in
`video_player.rs`); its picture thread looks once a second once the decoder has
all it may queue (`settled`), and ten times a second before, for the download
and what may fail. A control wakes both at once.

## Native backend ownership

[`backend.rs`](../crates/backcord-core/src/backend.rs) starts the chat actor and owns
its command sender, background task and runtime reference. The client retains
this handle for the session, independently of the selected text or voice channel.
Incoming events arrive through a Tokio receiver, so each UI framework can choose
how to wake its event loop.

The window takes that receiver's events in batches, as messages on iced's own
loop. No timer polls the network or redraws an idle window. The client keeps
one backend across navigation and drops its event receiver before releasing
the backend.

The actor owns one Matrix session and its sync service. The voice controller
leases that same client and encrypted store. Encryption and device trust checks
remain authoritative in the backend. Explicit logout stops voice and sync before
revoking the session; failed logout retains the account. The actor carries out
both networks' commands, so what waits for the homeserver goes in tasks beside
it: earlier and newer pages of a Matrix room, a jump and the way back from it,
its members, reactions, deletions, files, answers to invitations, the check of
the account's identity and a recovery, which sync waits for. A move of the open
room's window takes the place of one on its way. A Space's rooms are read again
only once they changed. Dropping the backend on
the client thread cancels its work without revoking saved credentials.

The core has no UI-framework dependency. Its native services still
depend on Tokio, SQLite, OS credential storage and libwebrtc. A browser client
will need platform implementations for those services. This split shares app
behavior without claiming the native backend already runs on the web or Android.

## Adding another native UI

1. Depend on `backcord-core` and render its `AppState`.
2. Dispatch user actions and execute returned effects. For a start effect, retain
   the `Backend` handle and receive its events. For a command effect, call `send`.
3. Feed rejected commands to `Application::backend_failed` and closed event streams
   to `Application::stopped`, then render the updated state.
4. Keep widget-specific work in the client. `selection_version` identifies a room
   change or re-selection; `reset_version` identifies a return to sign-in. Compare
   timeline `Arc` identities to detect timeline replacement without copying it.

Framework experiments can use the shared preview first and connect to the same
native backend afterward. They must preserve the model's behavior rather than
implement their own drafts, send handling or voice lifecycle.

## Checks and packaging

`scripts/check` checks the whole workspace, including the headless build
(`--no-default-features --features matrix,discord`); see
[building](building.md#checks). Ignored chat and voice tests belong to
`backcord-core`, so select them with `cargo test -p backcord-core`.

Library tests keep disposable fixtures under the workspace's
ignored `.local` directory even though Cargo runs them from the crate directory.
Windows runtime checks are in the [Windows guide](windows-beta.md).
