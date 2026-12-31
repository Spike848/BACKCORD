# The tray

Closing the window leaves BACKCORD running in the system tray: the session, a call, notifications, ringing and sounds go on. The
tray icon is BACKCORD's logo in marigold, with a red dot cut into its
corner while a mention or a DM waits unread, as Discord counts them. Like
Discord's own tray icons, it shows a red disc with Discord's headphones
struck through instead while deafened, or its microphone struck through
while muted (in a call, or for the next one), either taking the dot's
place. Clicking
it opens the window. Its menu, as Discord's, has Open BACKCORD; with Discord
online, Online, Idle, Do Not Disturb and Invisible, the status ticked (they set
it as the account panel's menu does, Forever); Mute and Deafen, ticked while on,
which toggle as the account panel's buttons do (in a call, or for the next one
out of one); Disable All Notification Sounds, ticked while on, which toggles as
Settings → Notifications' switch does; Disconnect during a call; Settings, which opens the window on
Settings; Check for updates, which opens About and looks, in a build that
finds its own; and Quit. The labels follow BACKCORD's language.

Settings → Advanced has "Close to tray", on unless turned off
(`close_to_tray` in `layout.json`). Off, or with no tray to show the icon,
closing the window quits BACKCORD; the setting's description
says when there's no tray. A tray that starts after BACKCORD, or comes back,
still gets the icon.

## The taskbar's menu

On Windows a right click on BACKCORD's taskbar button lists up to six
conversations under Recent, those opened last and then the latest DMs, and
under them Mute or unmute, Deafen or undeafen, and the four statuses
(`jump_list.rs` makes the list, `src/jump_list.rs` hands it to Windows, on
a thread of its own, once the conversations or their names changed and every
five seconds at most). One
left or deleted since takes no row. Windows keeps the
list in a file and shows it whoever sits there, so it names no conversation
while App Lock is on or Stream Proof hides them, or with Settings →
Notifications → "Recent conversations in the taskbar's menu"
(`taskbar_places`, on unless turned off) off. One removed from the list in
Windows stays off it until it's opened again or BACKCORD starts anew. An
account's window of its own leaves the list to the main window.

Each row starts BACKCORD with `--open-link` or `--jump WORD` (`mute`,
`deafen`, `online`, `idle`, `dnd`, `invisible`) on the same
`--data-dir`, which that start hands to the BACKCORD running, without
bringing its window forward for a word. With none running, it opens.

## Starting again

Starting BACKCORD while it runs on the same data folder brings the running
one's window forward, making it again if it was closed to the tray, and the
new start ends (`src/instance.rs`). A start can carry one link (see
[Links from other apps](#links-from-other-apps)), which the running BACKCORD
opens. A start with `--background`, as at sign-in, just ends.

A start with `--account USER_ID`, as Discord's desktop client takes it,
links that saved account (one Switch Accounts keeps) before the window
opens, so a shortcut can start each account; `--open-account USER_ID`,
which opens another account's window in Discord's client, does the same,
as a BACKCORD shows one account at a time, and two different ids are
refused. The account linked stays when it's the one named, when BACKCORD
keeps no login for that id, or when its own login isn't kept to switch
back to (`token::link_at_start`), each said in the log. Handed to a
BACKCORD already running, the start only brings its window forward. Settings → Advanced → "Allow multiple windows"
(`multiple_windows` in `layout.json`, off unless turned on) starts another
BACKCORD instead, with its own window and tray icon. Each folder is its own:
another `--data-dir` always starts. The preview never asks. The setting is read only
when another BACKCORD has the folder: any other start reads `layout.json`
once, for its window.

The first start holds a lock on `instance.lock` in the folder, which the
system lets go of when the process ends, so a crash leaves nothing to clean
up. It listens on `instance.socket` beside it on Linux, or, when that path is
too long for a socket, on `backcord-` and a hash of the folder's canonical
path in `$XDG_RUNTIME_DIR`; on Windows on a named event, `Local\backcord-`
and a hash of the folder's canonical path. Letting go of the folder before a
restart or an update removes the socket, so a start in that moment waits for
the next BACKCORD rather than being handed to the ending one. A later start
that finds the lock taken asks for the window there, trying for 5 seconds
while the first may still be starting or restarting with another renderer,
and ends with an error if nothing answers: it never runs on the folder
without the lock. On Linux it passes on the activation
token and link the desktop launched it with (`XDG_ACTIVATION_TOKEN` on Wayland,
`DESKTOP_STARTUP_ID` on X11), so the window can take the focus: a window made
again takes it through winit, and a shown one through BACKCORD's own
`xdg_activation_v1` on winit's Wayland connection. On Windows the later start
lets any process take the foreground, which the first then does. Its link
waits as a small file in `instance-links` for the first to take and remove;
a new first start clears any left there by one that has gone.

## Links from other apps

The desktop hands BACKCORD a link after `--open-link`: Windows runs
`"…\backcord.exe" --open-link "%1"`, and the desktop entry
`backcord --open-link %u`. Windows puts the link into that command line as it
comes, quotes included, so one link can split into several arguments. Nothing
after `--open-link` is read as an option, and when more than one argument
follows it, BACKCORD starts, or shows the running one's window, without the
link (`src/main.rs`). Such a start, unless it's a restart, also drops the
environment that marks a chat window or an account's own window, which a
browser opened from one hands on. A link given on its own, as in
`backcord https://discord.com/channels/…`, opens too. Every argument under
`discord:` or `backcord:` counts as a link; one naming no place BACKCORD has,
such as Discord's library or settings, only starts BACKCORD or shows its
window, as every link does in a Matrix-only build. The link passes on as the
URL standard writes it, a space percent-encoded, so it stays one word on the
socket. BACKCORD opens the place once Discord is online, and a first start
waits for its snapshot in the same way. A link from one of Discord's sign-in
or recovery emails (`https://discord.com/reset#token=...`, `/revert`,
`/authorize-ip`, `/login/one-time`, `/report-review`, or the same path
under `discord://`) opens on the sign-in's recovery screens instead, while
no account is linked. A link that comes while a dialog is
open waits until it closes, so a link from another app or a web page never
swaps what an Authorize, Redeem or Join click is for. The restart a changed renderer setting
makes doesn't open it again; the one after a failed GPU start does, as nothing
opened it yet.

Settings has no switch for `discord://` links: they stay with the app the
desktop gives them to, Discord as a rule. A claim an earlier BACKCORD made
from Settings stays, and goes on following this BACKCORD's folder at each
start; `backcord.exe --release-discord-links`, which uninstalling runs, gives
`discord://` back as it was (`src/protocol.rs`).

- **Windows**: the claim is the current user's
  `Software\Classes\discord` command. The one there before is kept, in its
  own registry type, under `Software\BACKCORD\DiscordProtocol`. The installer
  registers only `backcord://`; uninstalling runs `backcord.exe
  --release-discord-links`, which gives `discord://` back, and removes the key.
- **Linux**: the claim is the person's own `mimeapps.list`, in
  `$XDG_CONFIG_HOME` or `~/.config`, and it's on while its
  `[Default Applications]` name BACKCORD's entry first for
  `x-scheme-handler/discord`. Claiming keeps each scheme's line as it was, or
  that there was none, in `discord-protocol-previous` in the data folder;
  turning the switch off puts that line back or takes BACKCORD's out, and
  leaves a default someone chose since. The list is written where a link to
  it points, as home-manager or a dotfiles folder links it, keeping its
  permissions; one that can't be written, as in a read-only store, fails the
  switch and stays as it was. BACKCORD's desktop entry declares only
  `x-scheme-handler/backcord`. gio and xdg-open follow a default to an entry
  that doesn't declare the scheme, so the claim works, and without a Discord
  app installed the desktop doesn't fall back to BACKCORD for Discord's links.

## Starting at sign-in

Settings → Advanced → "Start when you sign in" starts BACKCORD with
`--background` when the person signs in to their computer (`src/autostart.rs`).
The entry is the setting, not `layout.json`: on Windows a value named
`BACKCORD` in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, on Linux
`io.github.spike848.BACKCORD.desktop` in `$XDG_CONFIG_HOME/autostart`. Each
window reads it, so turning BACKCORD off in Task Manager's Startup apps (an odd
first byte in `Explorer\StartupApproved\Run`), or a desktop setting
`Hidden=true` or deleting the file, shows as off. Turning it on here clears
Task Manager's record too. Each start, outside the preview, rewrites an entry
that's on with this BACKCORD's path, so moving its folder or an update keeps it
working; a portable update put in place as BACKCORD quits names its own file
there at once (`autostart::follow`). The entry names the data folder this BACKCORD runs on with
`--data-dir` when it isn't the usual one, taken from the folder it started on,
not from the raw command line, which a link handed after `--open-link` could
add to; an AppImage's entry
names the AppImage, not its temporary mount, and one of a Nix package its
wrapper, which finds the libraries BACKCORD loads. The preview, and platforms
without either, don't show the switch. The Windows installer's "Start BACKCORD
automatically when Windows starts" writes the same value, and uninstalling removes it.

`--background` restores the saved session and goes to the tray without
showing the window, or shows it when there's no session to restore, since
signing in needs it, and when the start brings a link to open. Windows knows at once whether the icon went into the
notification area; without it the window shows. On Linux the bus says a
moment later, and a tray that's missing, or goes while the window is closed,
opens the window. The renderer starts with the first window, so one made
late, from the tray, with a GPU that fails ends BACKCORD as a first window's
does, and BACKCORD starts again on the CPU with its window showing
([renderers](client/window.md#building-and-running)).

## The window

`crates/backcord-iced/src/shell.rs` holds the window. BACKCORD runs as an iced
daemon, which lives without one. Closing the window drops it, its renderer,
its widgets and every picture and icon made to draw, rather than hiding it.
What only the window used stops with it (`App::forget_window`): Settings
close as their own button closes them, with the microphone meters and the
camera test that Voice settings run; an open menu, the picker and a card go;
the call's popup goes with the microphone its level reads, and the call's
cameras make no frames until the window is back. Half a second later
BACKCORD gives freed memory back (`release_memory` in `src/desktop.rs`):
`malloc_trim` on Linux; on Windows `HeapCompact` on the process heap, which
Rust allocates from, and `SetProcessWorkingSetSize(-1, -1)`, which empties
the working set. Task Manager's Memory column is the private working set,
which the window's pages would otherwise stay in; they come back from the
standby list if touched.

The core's state stays, and so does each area's own (the rail, the sidebar,
the timeline, the composer), so a new window shows them without asking the
core again.

Opening makes the window again at the size of the last one, maximized if
that was, on the same conversation, and everything else from the
application's state. BACKCORD's event loop runs until quit, so Quit, the
renderer restart and closing without a tray end it.

Without a window, backend events still apply. After each burst BACKCORD rings for
an incoming DM call, or stops, and updates the tray icon. A notification
clicked while the window is closed opens it on that conversation.

## Linux

The icon is a StatusNotifierItem through [`ksni`](https://crates.io/crates/ksni),
pure Rust over the zbus BACKCORD already has for notifications, with ksni's
async-io and blocking features, so it adds only `ksni`, `task-local`,
`arc-swap` and `crossbeam-queue` to `Cargo.lock`. It connects to the session bus BACKCORD is given. A thread
(`backcord-tray`) registers it and sends it the unread dot and the call as they
change, since each update waits on the bus; ksni's own thread answers the
tray. ksni follows the StatusNotifierWatcher: BACKCORD counts the tray as there
while the watcher is.

KDE Plasma, and most bars such as Waybar, run a watcher. GNOME needs the
AppIndicator extension; without it closing quits.

On Wayland a window comes to the front only with an xdg-activation token
from input the compositor saw. KDE Plasma sends one just before a click on the
icon, Open BACKCORD, Settings or Check for updates, and BACKCORD raises the
window with it, as it does with
a later start's token. Without one, as with Waybar, BACKCORD asks the compositor
through winit's `request_user_attention`, and the compositor decides:
Hyprland marks the window urgent, or focuses it with
`misc:focus_on_activate`.

## Windows

The icon is `Shell_NotifyIconW` through `windows-sys`, already in the tree for
winit, on a hidden window of the UI thread, whose messages winit's loop
dispatches. A left click opens BACKCORD; a right click shows the menu at the
pointer with `TrackPopupMenu`. When Explorer starts again it sends
`TaskbarCreated`, and BACKCORD adds the icon again. Windows sends it too as
the main display's scale changes, with the icon still there, which then can't
be added again: it's only told anew (`put_back`). If the notification area
won't take the icon, closing quits; BACKCORD offers it again each time what
the icon shows changes.

The bar is a cross-build and Wine (`scripts/build-windows`, see
[the Windows beta](windows-beta.md)). On real Windows, check:

- the icon is crisp at 100%, 125%, 150% and 200% scaling, and its dot shows
  for an unread DM or a mention;
- a left click opens the window, at its size and place, on the same
  conversation; a right click shows Open BACKCORD, the statuses with the
  current one ticked, Mute, Deafen, Disconnect in a call, Settings and Quit,
  which closes when clicking elsewhere;
- a call keeps going with the window closed, and Disconnect ends it;
- Task Manager's Memory column drops when the window closes, and stays down
  for a minute;
- after restarting Explorer, the icon comes back;
- the icon goes when BACKCORD quits, and doesn't linger until hovered;
- with "Start when you sign in" on, signing out and in starts BACKCORD in the
  tray with no window, and Task Manager's Startup apps lists it; turning it
  off there shows as off in Settings;
- the installer's "Start BACKCORD automatically when Windows starts" does the same, an update
  installs over a running BACKCORD, and uninstalling leaves nothing in Startup
  apps;
- uninstalling while BACKCORD is in the tray quits it and removes
  `backcord.exe`, and a portable BACKCORD beside it goes on running.

The registry side is checked under Wine: `autostart::windows::tests`, ignored
since it writes the current user's Run key, passes with a throwaway
`WINEPREFIX`, and the installer installs, updates over Task Manager's "off",
and uninstalls under `xvfb-run` in one, leaving the data folder.

## Testing

`scripts/ui-session start --tray` runs `testing/tray_host.rs`, a minimal
StatusNotifierWatcher, on the session's private bus. It refuses to run
outside the isolated display, where it would stand in for the desktop's tray.
`do 'tray menu'`, `'tray click Disconnect'`, `'tray activate'` and
`'tray icon NAME'` act as a tray would, `'tray off'` and `'tray on'` take the
tray away and bring it back, and `'window close'` closes the window as its
close button does. `testing/measure_tray.py` measures memory through these.
