# The window and the desktop

## Building and running

A plain build makes the `BACKCORD` executable: the window with Discord and
both its renderers, tiny-skia on the CPU and wgpu on the GPU.

```sh
nix develop path:./nix --command cargo build --profile fast
target/fast/BACKCORD --preview
```

With `--features matrix` it carries Matrix too, and signs in with Matrix
instead of linking Discord. `--data-dir`, `--preview`, `--stream-worker`,
`--preview-worker`, `--background`, `--release-discord-links`,
`--connect-directly` and a `LINK` work in both. `--connect-directly` leaves the
proxy and VLESS Tunnel out of that run ([Security](settings.md)); the banner's
Connect directly starts BACKCORD with it. The two workers are BACKCORD's own processes, which it starts
itself ([architecture](../architecture.md)). They, chat windows and account
windows without a proxy or tunnel of their own connect as the BACKCORD that
started them does, told in `BACKCORD_WORKER_NETWORK`.

The renderer is chosen once as BACKCORD starts (`graphics::plan`):
Settings → Advanced → Render with the GPU, on by default, unless
`--renderer gpu|software` says otherwise for that start.
The window system allows one renderer per process, so a changed setting
applies from the next start, which Advanced's Restart BACKCORD makes. In a
call, that button and every other that restarts BACKCORD say they leave it
(`updates::restart_label`), as the updater's does.
`renderer::choose` lets only the chosen renderer start (each vendored one
has a switch, as iced's own choice between them reads only
`ICED_BACKEND`), before any picture is made, as each takes pictures in its
own format: tiny-skia premultiplied BGRA, wgpu straight RGBA. A GPU that
can't start ends the window (`Exit::UseSoftware`); `main` starts BACKCORD
again on the CPU with the reason, and that start says so in a banner
(over the conversation, the call, and the sign-in screen's card). The next
start tries the GPU again; the second failure in a row (`gpu_failures` in
`layout.json`, which a window opened with the GPU clears) turns the setting
off. On Windows, a machine whose only adapter is WARP, which draws on the
processor, counts as one without a GPU, as tiny-skia is faster. wgpu opens the Vulkan loader, `libvulkan.so.1`, as
the window opens; the dev shell and the Nix package put Nixpkgs' on the
library path. On Windows it draws with DX12 rather than Vulkan, presenting
through DirectComposition, whose swap chains keep their alpha, so the game
overlay's transparent window shows what's under it (Vulkan's and a window
handle's swap chains are opaque there). A see-through window it draws is
made without the sheet Windows keeps behind every other
(`iced_runtime::sheet`), which could come out black. A start that opens a window looks
for the adapters, which starts the graphics driver, on a thread of its own
(`iced_wgpu::start_ahead`) beside what the start reads from disk, and makes
the likely card's device and pipelines there too, and the fonts are read on
another; one in the
tray leaves the driver alone until a window is about to open. On Windows that's
when the pointer rests on the tray's icon for a moment or presses it
(`TrayChoice::Near`), with no window of BACKCORD's open: the card is made ready
the same way (`App::make_ready`), so the click finds it done, and let go of
again (`iced_wgpu::let_go_ahead`) if no window opened within ten seconds. The tests draw with tiny-skia, as
wgpu is off until chosen.

A graphics driver that resets or is updated while BACKCORD runs takes
wgpu's device with it. `iced_wgpu` then draws nothing more
(`device_lost`) and tells the window (`Heard::GpuLost`), which a second
later closes every window it has open, as iced lets go of the device only
once none is, and Direct3D 12 makes no other on that card while it's held.
Then a thread looks for a graphics card, less and less often, for up to a
minute (`iced_wgpu::wait_for_card`), as an updated driver is gone for some
seconds, and the same windows open on it (`App::gpu_lost`): minimized or
behind another app if it was, without counting as looked at, Settings still
open, the videos popped out at their sizes, each in its own place, Picture in Picture and the
overlay too. A window asked for meanwhile, from the tray say, opens then.
With no card after that minute, BACKCORD starts again on the CPU, as when
the GPU can't start. A GPU with no memory left for a frame counts as lost
too: the windows made again hold none of the old one's. The process goes on, so a call, the drafts and
the place read in the conversation do as well. Lost three times in five
minutes, BACKCORD starts again on the CPU instead, in Safe Mode if it was,
and joins the call going on again, muted and deafened as it was, with Rejoin
Voice off too, as nobody asked for that restart. The call, a voice channel's or
a DM's, waits in `layout.json` (`lost_call`) for up to two minutes
(`App::lost_call_sync`): a DM's is joined only while someone else is still in
it, as an empty one would ring them, and not while it rings here. The camera
and what was shared stay off, Instant Screenshare or not. A call in a chat
window comes back in that window, whichever of the two lost the card
(`chatwin.md`).

Minimized for ten seconds, the window's renderer gives back its pictures'
textures, the buffers they and everything else drawn went through, the
last frame's layers and the textures of videos upscaled or smoothed, AI
Smoothness's weights a minute later (`Event::LongMinimized`: a screenshot
asked of a window without pixels, which the vendored renderer takes for
that); its next frame uploads again what it shows. NVIDIA's driver keeps
memory let go of until commands come a second or two later, so a thread
sends it a few that do nothing.

Each frame the CPU renderer presents tells the compositor only what
differs from the frame before (a scrolled list's part of the window, say),
so a compositor that copies the window's buffer into a texture on each
commit copies no more than that.

`BACKCORD_LOG=debug` also turns on the frame trace (`frames.rs`, log
target `backcord::frames`): for each frame the CPU renderer presents, how
long it waited for a buffer, told what changed, drew and presented, the
area drawn and the area the compositor was told changed; and for each
frame a list's motion takes a step on, when that frame was asked for, how
late the step was taken, where the list was and how far it moved. Times
are microseconds since the window began, so a frame's lines line up. Off,
it reads no clock.

Under the private test display, `scripts/ui-session start --bin
target/fast/BACKCORD` runs a built binary on the preview, and with
`--discord` against the fake Discord. It reads the
window-control file (`BACKCORD_UI_TEST_CONTROL`, `control_file.rs`):
`stats` logs the allocator's figures, `trim` gives back
free heap, `hide` and `show` hide and show the window, `close` and `quit`
end it, `destroy` drops the window without giving its memory back,
`open` and `create` open it as the tray's Open BACKCORD does, `theme ID`
chooses a theme and keeps it, `lose-gpu` takes the GPU's device for lost,
as when its driver resets, and `stage`, `stage-aside` and `pick` go to
the core.

### Crash reports

A Windows release has no console and its panics would end it without a
word. `main` installs a panic hook (`src/crash.rs`) right after the log
starts: every panic, on any thread, goes to `backcord.log` with its
message, file and line, its thread, a backtrace
(`Backtrace::force_capture`) and the build's line (`build_info`, as
`--version` prints it). A panic on the window's thread, the main thread,
which ends BACKCORD, is also written as a report of its own (unless it's
wgpu's own as a frame finds the GPU lost, which ends nothing) in the data
folder, `crash-YYYYMMDD-HHMMSS.txt` (local time), of which the newest five
are kept. Before it's written, anything shaped like a secret is replaced
by `[hidden]` (`crash::scrub`): a Discord token, a long run mixing
capitals, small letters and digits, and the word after `token`,
`password`, `secret`, `authorization`, `cookie` or `ticket` (after a
`Bearer`, `Bot` or `Basic` too), the name and password in an address
(`socks5://name:password@host`), and a key in hex, of 32 digits or more. A
commit's hash stays. The text a failed cut was made in, which Rust puts in
its panic's words and which can be a message's, gives way to its size
(`crash::without_sliced`); where it was cut stays.

### Hangs

A window that stops answering leaves no panic. The event loop tells
`iced_runtime::work` (a patch in vendor/iced_runtime and vendor/iced_winit)
as an event brings work, each step of it and its end; `hangs.rs` hands that to
`backcord_core::hang_watch`, with the name of the `Message`'s variant as one is
taken in. A thread of its own looks every two seconds while there's work and
sleeps without a timer while there's none, so a window at rest wakes nothing.

Work that takes two seconds or more goes to `hang-YYYYMMDD-HHMMSS.txt` in the
data folder while it still goes on, written again as it lasts and once it's
over, and to `backcord.log` as a warning. The newest five are kept. A file has
the build, the system, when it began, how long it took, the step (building the
view, laying out, drawing, showing a frame, a message) and the kind of message:
never a text, a name or an id. Which function was stuck isn't in it. Settings'
Performance lists them, the problem report has a line for each, and Storage's
Clean deletes them with the crash reports.

Not noted: the time the computer slept (`clock::awake`) or the process stood
still (the watcher overslept by as much), work a debugger held, a frame that
waited for the screen while no window shows, and a window that opens, with the
graphics driver's start, its first view and its first frame in it; until a
first window has shown a frame, nothing is. The system's own loops, as a
window is moved or resized, aren't work either. The preview has no watcher.

### Slow frames

With Performance's Note slow frames for a week on (`slow_frames`, off unless
turned on), `backcord_core::slow_frames` counts, for each day and build, the
frames drawn while something moved, those late by more than half a frame of
the screen's (as the log's late frames, `perf.rs`), the times one piece of work
took the window from 100 ms up to the two seconds that make a hang, and what
held it up, with how many times, how long in all and the longest. A cause is
the longest of a frame's parts, a message's kind among them, or "Unexplained"
when nothing was at work for longer than that. Only late frames of more than
33 ms have one, and those a piece of work held up have that work's. It's a
`&'static str` of the program by its type, so no text, name or id can get in;
no time of day is kept. A window nobody sees isn't counted.

`slow-frames.json` in the data folder has the last seven days, 20 causes for
each and the rest under Others. A thread of its own writes it at the first slow
frame ten minutes after the last write, and the end does (`save_last`): no
timer. It's read before its first write or as Performance opens, not by the
start. It isn't in Settings Backup or sync, whose files are made of
`layout.json` alone. While on, the problem report has its sums; Storage's Clean
and the page's Delete delete it. Off, a frame looks at one flag. A chat window
of its own and the preview note nothing.

On Windows a start from Explorer that can't open the window says so in a
message box (`main::tell_failed_start`), which offers to open the folder
of `backcord.log`; when it's that another BACKCORD has the data folder and
doesn't answer, it says to end that one. The log has the whole error.

A start reads `layout.json` once for the renderer, the app's icon and the
window (`Layout::hand_over`); one whose GPU failed reads it again, as that
changed it. Each start keeps a copy of it as it read it
(`layout.json.last`), from the bytes it parsed (`layout::disk::Found`), on a
thread of its own that recovery, App Lock's change and the end wait for
(`layout::finish_last`); only
one with a secret in the clear, or put back from a copy, is read again. What a kill straight after mustn't lose, how the account
was left muted, is noted in `layout.json.now` without waiting for the disk
(`layout::store_now`), stands over `layout.json` when read, and goes once that has
it. A `layout.json` that isn't a JSON object is set aside
as `layout.json.unread` and that copy put back, or, without one, BACKCORD
starts with the defaults (`layout::recover`); a banner says which, until
dismissed (`banners::settings_banner`). A missing file is a fresh start.
The same banner says that the settings can't be saved, as on a full disk or
in a folder that can't be written to, once two writes in a row failed
(`layout::on_unsaved`); the changes wait, are tried again every ten seconds
and as BACKCORD ends, and the banner goes once they're written. On Windows, a
folder whose drive was pulled out counts as unreadable, not as deleted: a
change waits for the drive and goes into the settings there
(`kept_file::disk_gone`). Any other file of the data folder that finds no room on
the disk has the banner say so once in a run (`kept_file::on_full`, `Recovered::Full`).
A start does side by side what doesn't need the rest (`lib.rs`'s `run`): the
graphics driver starts, the saved account's files are read while the fonts
load and the settings apply, and Custom App Icon's picture, a file of any
size, is read on a thread of its own, waited for by the first that draws it.
What an update left is looked for on another, and the tray's icons with a
badge are made as each is first shown.

As it ends, its window gone, BACKCORD writes what changed last (`save_last`:
the layout, the drafts, the logs, the entries Stalking's writer still has,
the account for a second at most), then waits up to two seconds for the call
it was in to be left (`voice::finish_calls`), which puts back the volume of
the applications turned down for it.
The smaller files kept for single features (Word Suggestions, Idle Games,
Message Statistics, the friend alerts, the plug-ins', the chat windows', the
call devices, Share Permissions) go through `backcord_discord::kept_file`: a
broken one is set aside as `<name>.broken`, and one that couldn't be read is
never written over. A file is written beside its place and then over it
(`kept_file::replace`), so a write that fails leaves the old one and nothing
beside it; exports to a file the person picks go the same way
(`small_tools::write_whole`). What the window's thread keeps there goes through
`kept_file::write_soon`: a thread writes it, tries again after 5 seconds and
then ever less often, up to a minute, and BACKCORD's end writes what's left.
Name History reads and writes its file on a thread of its own, and a name seen
while it's busy waits in a list (`name_history::saw`): it's seen with the names
the window reads locked. I Remember You's file is changed on one too
(`people_plus::note`), and its dialog, which says Reading… meanwhile, has it
read beside the window. Word Suggestions' words are written by one thread at a
time, the newest last, and what waits is written as BACKCORD closes
(`predict::flush`). BACKCORD's threads go by names that start with
`backcord-` (`backcord_discord::threads::on_its_own`).

The next start (not the preview) tells of the newest report no start has
told of yet (`crash::unseen`, which notes its name in `crash-told`): a
banner says "BACKCORD closed unexpectedly last time." over the
conversation, the call, and the sign-in screen's card, with Open folder,
Copy report (the report's text, read as it's pressed, off the window's thread) and Dismiss
(`banners::crash_banner`). Nothing is sent anywhere; whoever had it sends
it themselves. A stack overflow ends the program before any hook runs, so
it leaves none; the [larger stack](../building.md#windows) keeps the
window's thread from running out.

### Safe Mode and the culprit finder

Each start of the window (not the preview) is counted in the data folder
(`sysplus-starts`, `backcord_core::sysplus_safe`) and the count goes once
the start has lasted 20 seconds, or as the window ends as it should
(closed, quit from the tray, restarting, for an update too): only a crash,
a kill or a hang within those seconds is left counted. After three such in
a row, or with
`--safe-mode`, or from Plugins' Restart in Safe Mode, BACKCORD starts in
Safe Mode (`sysplus_safe.rs`): as the window opens every plugin card is
turned off through its own switch, custom (Luau) plug-ins aren't run, and
the default theme shows. None of it is written: `layout.json` keeps the
switches Safe Mode turned off as they were (`layout::sysplus_hold`), the
chosen theme and each custom plug-in's switch. A banner over the
conversation says "Safe Mode — plugins and themes are off", with Exit Safe
Mode, which restarts as usual, and Find the culprit.

Find the culprit, on that banner and at the top of Plugins, turns the
first half of the plugins that are on off and asks, in a banner, "Does the
problem still happen?". Yes leaves the half still on as suspects, No the
half turned off; it halves again until the problem goes with one plugin
off, which it names with Turn it off and Keep it on, or until the problem
stays with every suspect off, which no plugin makes. The plugins it turns
off are off in the settings, and its place is in `sysplus-culprit.json`,
so it goes on after a restart (its banner has Restart BACKCORD); as it
ends, or on Cancel, every plugin is as it was. Custom plug-ins are held
from running rather than switched off. Asked for in Safe Mode, it's kept
for the next start, a usual one, which turns the first half off. While it
asks, two starts in a row that didn't last are read as Yes, and the count
doesn't start Safe Mode.

## The window and the desktop

The client runs as an iced daemon (`lib.rs`, `shell.rs`): it lives without
a window, so closing to the tray drops the window, its renderer, its
widgets and every picture made to draw (`pictures::Pictures`), and the
tray's Open BACKCORD makes a new one at the size it had. A video popped
out of the call is a second window beside it (`call/popout.rs`, see
[calls](calls.md)): `view_of` and `title` tell them apart by id, and
the size each window opens at or takes comes as `ResizedIn` with its id,
so only the main window's sets the layout's. A size of nothing, as Windows
gives a minimized window, marks it minimized (`Shell::minimized`): what
only redraws it (the title bar's clock and readout, the Dynamic Island's
tick, World Clock) waits while it is, as in
the tray (`App::window_shows`). Back from it, or told the size it has
already, the window keeps its surface and so its last frame until the next is
drawn (`Window::configured` in the vendored `iced_winit`): made again, it
showed nothing for a moment. On a PC whose "Animate windows when minimizing
and maximizing" is off, Windows' animation is on for the one call that
minimizes, maximizes or restores BACKCORD's window and off again after it, unless
BACKCORD's own animations are off (`src/window_minimize.rs`). Open but not to be seen, on a virtual
desktop that isn't shown, behind the lock screen or with the display off
(`Heard::Unseen`, `src/window_unseen.rs`, on Windows), the window is
redrawn at most once a second (`widgets::unseen` in the kit), and a
stream's frames redraw nothing unless another window of BACKCORD's is open.
A lock is told apart from the rest too (`Heard::Locked`), for the stream's own
pause ([calls](calls.md)). Windows tells of each change; while the window is taken for unseen it's also
asked every second, so one never told leaves it still a second at most.
So does what lies under a call over the whole window, while its chat isn't
beside it. The readout is read each second on a thread of its own, or every 5
seconds while the window is in view but not in front, and only while the title
bar has it. A reading that shows as the same words redraws nothing; other
words are drawn alone, with no message (`window_bar::follow_readings`).
The window's size while it isn't maximized, and whether it was, are kept
in `layout.json` (`placement`, in the desktop's own units, so the zoom
doesn't change them) as either changes, and the next start opens with
them (`App::keep_placement`, `App::place_as_kept`); with none kept it
opens 1120 by 760. The test display's size (`BACKCORD_UI_TEST_SIZE`)
stands over what was kept, and nothing is kept of it.
Videos in windows of their own, popped out of a call or in Picture in
Picture, keep theirs the same way, on Windows: a size and a place for each
of the two kinds (`video_windows`, `video_windows.rs`), without whose video
it was, and out of backups, as they're this PC's monitors'. The next one is
made hidden, put there and shown. With Phoenix animations on, Reduce motion off
and on Windows these windows and the panels' below come and go softly: a still
picture of the screen covers the window's place, the window shows or closes
under it, and the picture fades out in 160 ms once the window's first frame is
drawn (`video_windows::told`), or after 350 ms without one. Picture in Picture
goes on top only after that. Nothing fades where BACKCORD is left out of
captures, nor as App Lock shuts or the account is left. Move to other monitor in their buttons
(`Desktop::to_other_monitor`) shows with more than one monitor, whose number
is asked as the window is drawn, never on a timer. A monitor of another
scale changes a window's size as it comes there, so it's fitted a second time.

The member list, the search's results and a DM's profile panel go in windows
of their own too (`panel_windows.rs`), by the button in each, or a right
click on its button in the header: more windows of the same process, as the
videos', drawn from the same `App`, with no copy of the state, nor another
connection. While one is out the main window doesn't show it
(`header::members_shown`, `search::beside`, `profile::panel_shown`) and the
chat takes its room; its button in the header, lit, brings its window forward.
It follows the open channel, says so where that has none, and keeps its size
and place as the videos' do, one for each of the three. What its widgets send
comes as `Message::InPanel` with its window's id, so a menu or a card opened
there shows there (`Panels::menu_in`, `cards_in`, `App::layers_beside`);
dialogs, the picker and the full profile open in the main window, which comes
forward. A menu or a card closes as another window takes the keys. With the
keys in one, Escape closes the menu, then the card, then the window; Tab and
the arrows go round what's in it, Discord's shortcuts work, and typing goes
nowhere. Someone in a voice channel is dragged from the list's window onto the
main window's channels: on Windows the press is let go of
(`Desktop::release_mouse`), so the window under the pointer hears the rest;
elsewhere the drop isn't heard there. They close with the main window, as App
Lock shuts (which brings them back as it opens), and as the account is left.
Stream Proof hides them and waits for their frames with the others'
(`App::own_windows`). None is offered in a chat window. With none out nothing
is kept; a pointer over one's list or its scrolling redraws that window alone
(`pictures::only`, vendored iced_runtime), and each keeps what's drawn going
from it to itself (`ghost::Own`), without the main window's glass.

Where the window was is kept with them on Windows alone
(`placement.position`, the frame's top left corner in the desktop's
pixels): Wayland doesn't say where a window is, and on X11 a monitor gone
since could leave the next one off screen, while Windows tells where the
monitors are. The desktop reads the place as the window opens, moves or
changes size (`Desktop::window_place`, `src/window_place.rs`), and says
none while it's maximized, minimized or full screen, so the place it goes
back to stands. A window with a place kept is made hidden, put there
(`Desktop::put_window`), maximized if it was, and only then shown, so it
never shows where Windows first made it. A place whose title bar would
show on no monitor, as after one was unplugged, is left for where Windows
made the window, and a window larger than its monitor's work area is
shrunk to it. With no such place, as at the first start, the window is
made hidden too, and moved and shrunk to its monitor's work area before it
shows (`Desktop::fit_window`): at 150% on a 1080p monitor, 1120 by 760
is taller than the screen. A window that fits is left as it was made.
What iced doesn't do, the root crate's desktop modules do:
`src/desktop.rs` fills in the window's `Desktop` (`desktop.rs`) with the
tray, notifications, the single
instance, starting at sign-in, Discord's links, the clipboard's pictures,
updates, the window's icon and, on Wayland, files dragged over it. They
tell the window what they hear through a `Tell`, from threads of their
own, which a stream hands to the event loop as messages; nothing polls.

- The tray (`shell.rs`): its icon, made 300 ms after a start's window opened
  (at once by `--background`, and by a window closed sooner), with the unread dot for a mention or an
  unread DM, and Disconnect in its menu during a call; Open BACKCORD, and a
  click on it, brings the window back with the click's activation token.
  Closing to it closes Settings as their own button does, and the call's
  popup with the microphone its level reads; the call's cameras make no
  frames and its clocks don't tick until the window is back.
  Closing the window goes to the tray when Close to tray is on and a tray
  shows the icon, and quits otherwise; with the tray gone, a closed window
  opens again. The window's memory is given back half a second after it
  closes, unless it's open again by then (`App::releases`), and once more as
  the last video or panel in a window of its own closes after it. A window closed while earlier messages were read opens on them
  again: the row at the view's top is kept (`Timeline::left_at`), and the
  new window's list goes back to it as it first says where it is, before
  its end could count as read. `--background` starts in the tray with a saved session, as
  starting at sign-in does, unless there's no tray to start in or the
  start brings a link to open.
- The taskbar's unread badge (`App::badge_count`, `src/taskbar_badge.rs`),
  as Discord's: the mentions waiting and a DM's unread messages unless it's
  muted, told to the desktop (`Desktop::taskbar_badge`) as the count
  changes. On Windows the taskbar button's overlay icon
  (`ITaskbarList3::SetOverlayIcon`), a red disc with the count, "9+" past
  nine, put again whenever Explorer makes the button anew
  (`TaskbarButtonCreated`, as for a window opened again from the tray);
  on Linux the Unity launcher API's `Update` signal (`count`,
  `count-visible`) for the desktop entry, which KDE Plasma's task manager,
  Ubuntu's dock and other docks draw. Settings › Notifications' Enable
  Unread Message Badge (`unread_badge`, on unless turned off) takes it
  away, and the tray's dot with it. Under App Lock there's no count, in an
  account's window of its own too, and it's back once unlocked; the tray's
  dot, which says no number, stays.
- The window's focus: the core hears each time it's gained or lost, and
  that there's none while BACKCORD is in the tray. The open conversation
  counts as read only with its newest message in view, the window in
  front and no screen over it, as Settings (`App::reads`), said with each
  of the timeline's reports, as the focus changes and as such a screen
  opens or closes, so what comes while BACKCORD is behind stays unread.
- New messages: a sound unless it's
  the conversation in front, with no screen over it; while BACKCORD isn't
  in front the taskbar
  flashes (winit's user attention: `FlashWindowEx` on Windows, the
  urgency hint on X11, an activation request on Wayland) unless Enable
  Taskbar Flashing (`taskbar_flashing`, on unless turned off) is off or
  Focus Mode, Stream Proof or Quiet Hours hold notifications back,
  and a notification shows, as Settings › Notifications allows. A click on the
  notification or the in-app card opens its conversation, closing Settings
  and a server's or a channel's unless they hold changes, and brings the
  window back. Those that do stay over the conversation, however many are
  clicked, and show it: the bar shakes, or the page says there are unsaved
  changes (`hold_unsaved`). A message's notification has a Reply field (Windows' toast,
  and KDE's inline reply where the notification service offers it) whose
  words go to that conversation without opening it
  (`Action::ReplyFromNotification`): made as the composer makes a message
  (Word Guard, the signature, `@silent`, emoji), then from the room's
  composer when it's on screen, else, for a Discord channel or DM, through
  that channel off screen (`Channels::sending_in`), Send Queue waiting out a
  slowmode. One Discord refuses shows the notification of a message that
  failed to send and says so in the window. A Matrix room off screen, a
  room this account can't write in, another message still sending, or
  what Secret Guard finds (it can't ask over a notification) keep the reply
  from going, which the window and a notification say. MCP Server's
  `send_message` goes the same way and tells the agent what can't go; one
  that goes is `sending`, as Discord answers after. A friend request that comes while
  BACKCORD runs notifies too ("Sent a friend request."), unless set to Do
  Not Disturb, with Accept and Ignore where the desktop shows buttons; they
  answer it without opening the window. Where the desktop shows buttons, a
  message's notification also has Mark As Read (`Action::MarkRead`), and a
  DM's Mute 1H (`Action::MuteDm` for 60 minutes); a ringing call's has Join
  Call, which answers it and brings the window back, and Decline. A
  conversation's messages share one notification, which each new one
  replaces, adding Discord's "{count} new messages"; once the conversation
  has been seen unread and is read, here or on another device, or is in
  front, its notification goes from the notification center
  (`Shell::notified`, the last 20 conversations, and `Notifier::read`).
  A message of this account's that Discord refused notifies "Your message
  failed to send!" with what it said, unless its conversation is in front.
  A reminder due tells in front of its conversation too, which says nothing
  of it. No DM While Streaming holds a DM's message back under App Lock as
  well (`App::held_while_sharing`). On Windows each data folder's BACKCORD
  groups its notifications apart (`notify::toast_group`), so another
  account's window in the same channel neither replaces them nor takes them
  away as it reads.
  A message whose author's picture isn't in memory waits up to 0.6 s for it
  (`Application::notice_picture`), so its notification isn't faceless; what
  comes without text says what it carries ("Sent a picture", "Sent a
  sticker"), in the window's language. A ringing call's notification stays up,
  as Windows' incoming calls do, and goes once the call stops ringing here:
  answered, declined, given up, or taken on another device (`Shell::rung`,
  `Notifier::rung`). App Lock takes every notification away as it shuts, the
  cards in the window too (`Notifier::clear`). A notification's picture is
  written from straight RGBA whichever renderer runs
  (`pictures::straight_pixels`).
  Settings › Notifications' Friend Gaming Activity, off unless turned on as in
  Discord, notifies "Somebody Playin'" / "{name} started playing {game}!"
  when a friend whose presence was known starts a game. An activity invite's
  notification says Discord's words for it ("{user} invited you to play
  {game}", "… to listen on Spotify", "… the group …", "… the channel …",
  "{user} has requested an invite to {game}", "{user} started an
  activity"). Do Not Disturb silences all of these, as it does every
  notification the core raises (messages, reactions, calls, friend
  requests, events, Relationship Notifier).
- In-app notifications (`notices.rs`): while BACKCORD is in front on
  another conversation, a message that notifies shows as a card in the
  window's bottom-right corner, with the author's picture, who wrote and what
  (its first three lines), as Discord's do
  (up to three, a newer one from the same conversation taking its card's
  place, each sliding in from the window's edge and back out after six
  seconds or as long as chosen, at its × or once clicked, those over it
  sliding to their new places); a click opens the
  conversation as a notification's does, and one whose conversation comes in
  front some other way goes by itself. What a menu puts in the inbox's To do
  is told with such a card too, which opens its list. A thin line at a card's foot counts
  its time down, but with Reduce motion; while the pointer is over the cards
  none goes, and each then has the time it had left. Settings › Notifications' "Show
  in-app notifications" (`in_app_notifications`, on unless turned off)
  turns them off. Relationship and event alerts, shown on the desktop in
  front too, don't make a card.
- Screen readers on Windows (`src/screen_reader.rs`): BACKCORD tells
  Narrator, NVDA or JAWS, through a UI Automation notification, which
  conversation opened, which page of Settings, which dialog, the label of
  the field, button, switch or slider Tab goes to in one and what it's set
  to, the server, channel, member or button F6 and the arrows go to, the row
  lit in a menu, the picker, the soundboard, the switcher or a list of
  suggestions, the message the
  keyboard steps to (see [the timeline](timeline.md)), an in-app
  notification's words, and, once Accessibility's "Read new messages to a screen
  reader" is on, each message that comes into the open conversation.
  Nothing is made or sent while no such program listens. A button that shows an
  icon or a sign alone is told by the words given to its wrapper, and
  `tests/screen_reader.rs` fails for one without. The window's controls can't be
  browsed by one: iced 0.14 has no accessibility tree. That would take
  AccessKit: roles and names in iced's widget operations (`iced_core`), its
  adapter made with each window before it shows (`iced_winit`; that one is
  vendored already, `iced_core` isn't). The keyboard's own hold on the controls (`widgets::press`) is
  there already.
- Focus Mode, Phoenix's (`focus_mode`, off unless turned on): no desktop
  notifications, in-app cards, message sounds or taskbar flashes, as Do Not
  Disturb, whatever
  the status; a call still rings. Settings › Notifications and the account's
  popover turn it on and off. Turned on from the popover in Do Not Disturb,
  it asks first, with Phoenix's words, whether to switch to Online: Okay
  does, No thanks stays; either turns it on.
- Per-game settings (`game_rules.rs`; Settings › Registered Games,
  `per_game`, off unless turned on): what's chosen for a game
  (`per_game_rules`) holds while detection, a game's Rich Presence or the
  Activity open here has it running (`own_activity::running`, told as it
  changes; nothing more is scanned, and nothing is listened to with no game
  chosen). Every game running counts, not the one on the profile alone, and
  what a session said goes with it. Of several with a rule, the one that
  holds back more decides notifications (none before mentions) and the input
  mode (push to talk before voice activity), and for the rest the first that
  chooses something, the game on the profile before the others.
  Notifications: No notifications holds
  back every alert as Focus Mode does, and a call doesn't ring; Only mentions
  and calls lets those through, so a direct message without a mention waits.
  Game Overlay: shown or hidden, whatever its own switch says. People's
  voices: 0 to 200%, over each one's volume (`volume::set_game`), streams
  aside. Input mode: before Input Mode per Channel and Voice's own; push to
  talk only where a key talks, or it would just mute. The microphone never
  opens by itself: a push to talk rule that ends in a call stays until the
  call does, a notice says so once, and Toggle VAD or Voice's Input Mode let
  it go sooner. With such a rule, calls also start in push to talk until the
  first look for games, for 10 seconds at most once online or in a call
  (`LOOKS_WITHIN`), so one joined again after a crash sends nothing before
  its game is found. Stream preset: what Go
  Live starts with, see [Go Live](../discord/go-live.md). None of them is
  written over the person's own setting: each is looked at where it acts and
  kept nowhere but in the rule, so the game's end, turning it off and a crash
  all leave everything as it was.
- Game Mode, Phoenix's (Settings › Advanced › Enable Game Mode,
  `game_mode`, on unless turned off): while this account shows a game it
  plays (found running, or set by a game's Rich Presence) and the window
  isn't in front, moving pictures show one frame in four at most, at the same speed
  (`pictures::game_mode`, `pictures/budget.rs`), and
  what redraws on a timer of its own (meters, clocks, the typing dots,
  the Dynamic Island's glow, a DM call's ringing pulse) does so at most
  four times a second (`widgets::paced`, `widgets::each_frame`). Video tiles, streams and the
  mic test's meter (`Gauge::steady`) keep their frames. A game BACKCORD doesn't show (its activity sharing off)
  doesn't count.
- Battery mode (Settings › Performance, `battery_mode`, off unless turned
  on; `pictures::battery_mode`), on Windows: while the computer runs on its
  battery, or Energy saver is on, what only decorates (flames, those of a
  call's buttons too, snow, Cursor Buddy, confetti, glows, the Dynamic
  Island's too, names that flow, the typing dots, Audio Scope's trace, the
  games' pictures, the bones of what loads, the cubes of a camera on its way,
  a shader background) asks for at most
  thirty frames a second (`widgets::spared`, `widgets::each_frame`,
  `video::next_frame`), a moving background for fifteen, and small moving
  pictures (avatars, decorations, emoji) show one frame in two
  (`budget::small`). Nothing stops, and scrolling, menus, larger GIFs,
  videos, cameras, streams, meters, a DM call's ringing pulse and the bars of
  what plays (`video::next_unspared_frame`) keep their frames. Windows tells of each change
  (`src/power.rs`, `Heard::OnBattery`); nothing polls, and a computer that
  stays plugged in is told nothing. Game Mode goes before it.
- A later start of BACKCORD on the same data folder hands over to the
  running one and ends: the window comes forward with that start's token,
  and a Discord link it brought (a `LINK` on its command line, or a
  `discord://` link the desktop opened) opens once Discord is online and
  nothing is open over the window, as a link clicked in a message does. A
  link from one of Discord's sign-in or recovery emails, such as a password
  reset's, opens at once on the sign-in's recovery screens while no account
  is linked, and in the browser otherwise.
  Each start installs the desktop entry and keeps the link handler and
  autostart entry pointing at this executable, outside the preview.
- The title bar (`window_bar.rs`; its title is in the window's middle, or
  under 1400 px between the buttons and readouts): on Windows, and on desktops that give
  windows a title bar (`frame.rs` names them, GNOME and KDE among them),
  BACKCORD draws its own; elsewhere, as on Hyprland and sway, it doesn't.
  Performance's "Use the system title bar" switches, and the window is made
  again to take the change. The bar holds Back and Forward through the
  conversations visited (16 px arrows in 24 px boxes), the place's name
  (on the Friends page "Friends", with the people icon), the Inbox
  (Unreads and Mentions
  of the rooms the core knows, a click going there, in a panel 600 px wide or
  as wide as a narrower window allows, Bookmarks, with their folders while
  Bookmark Folders is on (`bookmark_shelf.rs`), Reminders (of both only the
  cards near the view are built, at the heights they were drawn),
  Relationship
  Notifier's Friend Alerts, which Clear alerts empties, and while Keyword
  Notify is on its Keywords, which Clear keywords empties, and while Alert
  History is on its History, which Clear history empties, and To do while
  one of its five plug-ins is on (`inbox_to_do.rs`); its tabs share the
  panel's width while they fit, and past it scroll sideways, by the wheel, a
  drag or the arrows, fading at a cut edge, the chosen one gliding into view
  (`widgets/tab_row.rs`)) and Help (18 px
  glyphs in 32 px boxes), and minimize,
  maximize and close, drawn as 10 px strokes the way Discord's frame draws
  them; its ground moves the window after a 3 px drag, the pointer's
  moves heard over the whole window once it's pressed
  (`window_bar::drag_subscription`), since a quick drag leaves the bar at
  once, and a
  double click maximizes it, and its edges resize it. It goes while the
  window or a video is full screen. The content under it is laid out in
  the room below (`widgets::Below`), so overlays placed by the layout's
  sums or at the pointer needn't know it's there, and `App::window` is
  that room's size. Alt+Left and Alt+Right, and the mouse's back and
  forward buttons, go back and forward too, whichever bar there is.
- Zoom: Ctrl with + or - steps through the core's `zoom` levels, no
  further in than the window's room allows, and Ctrl+0 goes back to 100%;
  Accessibility's Automatic forgets it (`Event::ZoomAutomatic`), so it
  follows Windows' Text size again;
  Ctrl and the wheel step too (a notch, or 60 px of a touchpad), taken
  round the whole window (`widgets::CtrlWheel`) so nothing under the
  pointer scrolls;
  the level is kept in `layout.json` and shows a moment at the top, also
  after a step that couldn't change it. iced
  scales the whole window by it. A step lays the window out at its new
  room in the same frame as the new scale (`App::window`, and the
  Friends screen's Activity panel, which is made only while it has
  room), and no picture goes bare meanwhile: one drawn at a new size shows
  what was drawn before, stretched, until its copy at that size comes
  (`pictures::Fitter`), and a moving one the frame it was at; a call's
  video keeps its last frame, scaled, until frames at its tile's new size
  come. The window opens at its size in the
  desktop's pixels whatever the level, and a level kept on a larger screen
  starts no further in than the first window's room allows, the kept
  level staying for the larger screen. The level
  multiplies the display's own scale: on Windows the scale of the monitor
  the window is on, read as it opens, moves and changes size
  (`Desktop::monitor_scale`), since a window held to the primary display's
  density (Windows' HIGHDPIAWARE setting) names that density on every
  display and is told no change; elsewhere the window's own.
- Scrolling (`widgets::scroll_view`, every list that scrolls): a wheel's
  notch moves 60
  px over 180 ms (150 with Phoenix animations), fast at first and slowing on Flutter's power curve; a
  notch while one moves adds what was left of it; a wheel spun past 12
  notches a second scrolls each notch farther, in proportion, at most six
  times, its recent notches weighing less by e every 200 ms. A touchpad
  moves the list with the fingers, less their first event and 8 px, and
  once they lift faster than 50 px a second it goes on at their speed
  (the last three moves' speeds blended 0.6, 0.35 and 0.05, oldest first)
  and slows to a stop on Android's fling spline. iced hands the wheel on
  without winit's phases: a notch comes as lines and a touchpad as
  pixels, the fingers lifting as a move of nothing, which is how the
  phases are told. What's inside a list has the wheel first (a field with
  lines out of view, a smaller list) and the list what's left, except while the fingers move
  it or while the pointer stays where it last scrolled it, for 800 ms. A
  press on it stops it; put somewhere (a jump, the end, another room) it
  drops its motion, and moved by (rows measured above what's read) it
  keeps on. Frames are asked for only while it moves. On Windows, it
  scrolls as smoothly with another program in front: while the window
  (or the overlay, Picture in Picture or a popped-out video)
  shows, BACKCORD opts out of Windows' power throttling
  (`quiet_call::window_shown`), and the window's thread runs above ordinary
  ones (`quiet_call::raise_window_thread`). A list held to its
  foot (the timeline, the thread beside) counts the other way round. No
  rubber band at the ends.
- No list shows a scroll bar, in any window or theme (the user's choice):
  iced's own is left without width (`widgets::no_bar`). The wheel, the
  touchpad, the keys and Autoscroll move a list. A theme file's `scrollbar`
  and `scrollbar-hover` are still read and kept, but nothing paints them.
- Autoscroll (`widgets::Autoscroll`, round the whole window): a middle
  click (outside a text field, where it pastes) on a list that has more than
  fits scrolls it towards the pointer, still within 10 px of the click and
  faster the farther (8 px a second for each px past, more by 0.05 for
  each px squared, at most 12000), until the next press, a key or the
  wheel; held and moved away, until it's let go. The pointer's events go
  to nothing under it meanwhile, the press that ends it included, and a
  circle with arrows marks the click. It scrolls the list found at the
  press on each frame it asks for, and asks for frames only while the
  pointer is far enough from the click to scroll; the timeline and the thread
  beside, anchored to their foot, scroll the other way round.
- Updates (`updates.rs`, which runs with Settings closed; About shows
  it, `settings/updates.rs`): with the check on, a look at the
  releases at start and every six hours, and Check for updates on About; a newer
  release shows in About with its notes, Update and restart (which
  downloads and checks it, its progress shown and Cancel offered, then
  ends the window so `main` finishes it) or, where this copy can't replace
  itself, Download, which opens its page, and as a banner under Settings' sections. A look nobody asked
  for tells of a newer release once in a notification that opens About.
  Go back one version (`updates/go_back.rs`) finds the version before at a
  press, and asks, with what that one doesn't read, before it's downloaded
  ([going back](../packaging.md#going-back-one-version)). With Go back if a new
  version doesn't start on, one that keeps failing does so by itself, before any
  window ([its trial](../packaging.md#a-new-version-that-keeps-failing)), and
  the version that's back says so in a banner
  (`banners::went_back_banner`). Try another
  BACKCORD (`updates/other.rs`) starts a program the person picks in this
  one's place, and goes back with one press
  ([trying another](../packaging.md#trying-another-backcord)).

## Theme

`theme.rs` holds the theme every widget paints with: one struct of the
theme's colours, which `themes.rs` fills from the
core's palettes (`backcord_core::theme`, see [themes](../themes.md)), turned
into iced's colour type once (`themes::theme`), plus the colours
`Theme::worked_out` works out from them
(the menu's ground and outline, the composer's ground and placeholder, a
destructive row's text, the selection, a mention's colour) and iced's own
theme for the few styles iced draws itself. Views take it by reference;
nothing else in the client names a colour, but for Discord's own (the
crown, blurple, role and name colours, the nameplates' two grounds).

It's the theme `layout.json` names, with the person's custom themes from
the same file; with none it's BACKDOOR, whose look also fills the settings
of Themes never set (`Prefs::defaults`, see
[themes](../themes.md#built-in-themes)). Settings' Themes chooses
another (see [settings](settings.md)), as does the
window-control command `theme ID`: either writes `theme` into
`layout.json`, leaving the rest as it was, and swaps the struct. A switch
costs no picture: the client's icons
and dots are drawn per colour and the ones of the old theme go, but
avatars, emoji and attachments are the same buffers; the names styled for
the other ground (dark or light) are made again as they show. Text laid out
with the theme's inks in it (mentions, a notice's names, the topic) is laid
out again in the new ones: the timeline's and the thread's rows at once,
keeping their heights, and found cards, pins and a forum's guidelines as
each is next taken in.
