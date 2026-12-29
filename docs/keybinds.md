# Keybinds

Keys held together that do something in any app, as Discord's keybinds:
push to talk, push to mute, toggling mute, deafen and the input mode,
talking with priority, and the call's camera, Go Live, soundboard, voice
channel chat and leaving. They work in Discord and Matrix calls alike
(priority only in Discord's).

## In settings

Settings → Keybinds lists them as Discord's page does. "Add a Keybind" adds
one doing nothing (Unassigned) with no keys, as Discord's does; each has an
action, its keys with "Record keybind", a remove button, and Discord's words
for what the action does, and a switch that turns it off without losing
its action or keys (Discord's Disable keybind; kept as `"disabled": true`,
and not watched meanwhile). The actions offered are Discord's, in its
order:

- Push to Talk (Normal) and Push to Talk (Priority), which do something
  only in push to talk and are watched only then; Push to Mute; Voice
  Activity Priority, watched only in voice activity.
- Toggle Mute, Toggle Deafen, Toggle VAD (push to talk or voice activity),
  Toggle Stream Proof (BACKCORD's [Stream Proof](client/settings.md), in
  Discord's place for Toggle Streamer Mode), in a call or not.
- Save Clip, in a call while clipping is on and a stream is shared or
  watched; turning clipping on adds it with Discord's default, Alt + C,
  when there's none. Toggle Overlay and Toggle Overlay Lock act on the game
  overlay while it's open. See [Clips and the game
  overlay](client/calls.md#clips).
- In a call (out of one they do nothing, as Discord's): Toggle Voice
  Channel Chat (the chat beside the call's voice channel, which shows),
  Navigate to Current Call (the call shown, the window brought to the
  front from any app; unbound until given keys, as the window's own
  Ctrl+Shift+Alt+V does the same while it's in front), Toggle Camera, Toggle Screen Share, Toggle Stream Pause (this account's stream on a still picture, or going on), Pause Camera, Mic and Stream (all three off at once, and only what that changed back on; see [calls](client/calls.md)), Toggle Drawing on the Stream (its pen taken out, or put away), Mark a Moment (of this account's stream, for the [Clips page](client/calls.md#clips)), Disconnect From Voice Channel, Open
  Soundboard (pressed again, it closes) and Open Soundboard (Hold), open
  while its keys are down. Toggle Screen Share stops a stream; else it goes
  live again with what the share window last shared in this run, at the
  stream's quality, or with nothing shared yet opens the share window
  (Discord's starts only a game it recognises, which BACKCORD doesn't
  detect). The soundboard and the share window bring the window to the
  front, opened from the tray if it was there; the soundboard opens at the
  window's foot, not at the pointer, as the game overlay has no soundboard.

Priority: while Push to Talk (Priority) or Voice Activity Priority holds
and the call's Discord channel gives Priority Speaker, the microphone's op 5
carries the priority flag (4) as well as the microphone's (1), said again as
it changes mid-speech, and everyone in the call not sending with priority
plays about 12 dB quieter here (`backcord_discord::priority`), as others'
clients turn them down too. Someone else whose op 5 carries the flag turns
the rest down here the same way while they're heard. Without the
permission, Push to Talk (Priority) talks as push to talk does.

In the window, Ctrl+Shift+Alt+V shows the call this account is in, as
Discord's Jump to Current Call, and Alt+R records a voice message, as
Discord's Record Voice Message ([writing](client/writing.md#voice-messages)).
Ctrl+Shift+K opens the command palette, or closes it: the quick switcher
(Ctrl+K) at `>`, which lists the app's actions, Settings' pages, the
plugins' switches, the statuses, the themes and the accounts, finds any
setting typed, and runs the one chosen ([dialogs](client/dialogs.md)).
Toggle Command Palette is the same as a keybind, unbound until given
keys: from any app, with the window brought to the front. On the same
keys as the window's own, one press toggles it once. It isn't VS Code's
Ctrl+Shift+P, which pins the channel tab in front. Keyboard Combos lists
it.

Settings → Voice & video records the push-to-talk keybind, as Discord's page
does: it's watched beside the page's (see
[Discord's microphone](discord/voice.md#push-to-talk) for what push to talk
sends).

Where two keybinds that can run together have the same keys, both rows say
so in red and name the other, as does push to talk's on Voice & video
(`same_keys_note`): both still run. Those switched off, unassigned or never
watched together (push to talk and Voice Activity Priority) say nothing.

Recording takes the keys pressed together, up to four, and ends once they're
all up again; Escape, pressed first, stops without changing anything. On
Windows, Mouse 4 (Back) and Mouse 5 (Forward) record too. While anything
records, keybinds don't fire, so pressing a toggle's keys to record them
doesn't toggle it; ones held already go on until their keys come up.
`crates/backcord-iced/src/settings/keybinds.rs` has the page and records the
keys with the core's `Recorder` (`backcord_core::keybinds`); the client's
`keybinds.rs` starts the watcher, which is the root crate's
(`src/keybinds.rs`).

## Kept in layout.json

A key is kept by its scan code, as winit gives it, so it's the same key on any
keyboard layout, with its name and, for the portal below, its keysym. Mouse 4
and 5 have reserved values in the same field. The keys of a keybind are kept as
its last key, with the others before it in `with`:

```json
"push_to_talk_key": { "scancode": 50, "name": "M", "trigger": "m",
                      "with": [{ "scancode": 29, "name": "Left Ctrl", "trigger": "Control_L" }] },
"keybinds": [{ "id": 1, "action": "toggle_deafen", "keys": { "scancode": 32, "name": "D" } }]
```

A single key is kept as before keybinds had more, and a build from then
reads a combination as its last key: `layout.json` that fails to read loses
every setting, so nothing here may fail on an older or newer file. An action
from a later build reads as Unassigned. Each keybind's `id` names its shortcut
for the portal (`keybind-<id>`), so the desktop keeps what it allowed when
others are removed; the Voice page's is `push-to-talk`, as before.

## Matching keys

What a keybind is (its keys, its action, what `layout.json` keeps, the
recorder and the notes on where keybinds work) is the core's
(`backcord_core::keybinds`), which both clients read. `src/keybinds.rs`
turns key events into keybinds on whichever thread hears
them, looking through the few keys bound; it allocates only when the
keybinds change.

- A keybind fires when its last key goes down with the others held. Other
  keys held as well don't stop it, so push to talk works while moving in a
  game. A key going down again before coming up is a repeat and changes
  nothing, so a toggle happens once a press.
- In a combination, Ctrl, Shift, Alt and Super hold on either side, and
  settings name them without one ("Ctrl + Shift + M"); a modifier alone is
  the side recorded ("Right Ctrl").
- Among the keybinds one key completes, a toggling one gives way to one that
  holds all its keys and more, so Ctrl+Shift+D doesn't also fire Ctrl+D, as
  Discord's do. Holding ones always hold.
- Two push-to-talk keybinds hold until both are up.
- Losing the keys, as when the window loses the focus or the X server goes,
  lets everything go.

Push to talk and push to mute set `backcord_core::push_to_talk`'s atomics
from that thread, so the microphone never waits on the window. Toggles go to
the window's event loop and run as its mute and deafen buttons do, sounds
included; Toggle VAD changes the Voice page's input mode. While a running
game's rule (Per-game settings) or Input Mode per Channel's decides instead,
it turns the mode in force until the game closes, or the call leaves the
channel or the rule changes, and stores nothing.

## Hearing keys in other apps

| Desktop | How | Checked |
| --- | --- | --- |
| Wayland | The xdg-desktop-portal GlobalShortcuts portal: one session binds a shortcut for each keybind, described by its action and offering its keys as the preferred trigger in the shortcuts specification's words (`CTRL+SHIFT+m`), and runs it from Activated to Deactivated. The desktop matches the keys, may ask to allow each shortcut or give it others, and the page says what it gave each. KDE Plasma, Hyprland and GNOME from 48 have the portal | Against a stand-in portal on a private bus (`the_portal_binds_the_keybinds_and_runs_them`); not on a real desktop |
| X11 | XInput 2's raw key events on the root window, which come whatever window has the focus and leave the keys to it | Under Xvfb, with xdotool typing (`x11_hears_the_keys_whatever_has_the_focus`) |
| Windows | A low-level keyboard hook (`WH_KEYBOARD_LL`), and a mouse hook (`WH_MOUSE_LL`) when Mouse 4 or 5 is bound, on a thread of their own, which see releases, unlike `RegisterHotKey`, and pass every event on | Keyboard under Wine 10.0 with `SendInput` (`the_hook_hears_the_keys_go_down_and_up`); scan codes and the mouse in unit tests; not on real Windows |

On Windows the hook names a key as winit does, so it matches what the window
recorded: a key with a scan code of 0, as keyboard software and remappers
send, takes it from its virtual key in the focused window's keyboard layout,
and every code goes through winit's own mapping. Before this the hook missed
such keys altogether, in other apps and in BACKCORD. Windows' made-up Left
Ctrl that AltGr sends holds nothing.

Windows may never send a key-up: the secure desktop (UAC, the lock screen)
takes the keys, and Windows keeps input into a program run as administrator,
such as some games, from the hook, as Discord warns of its own. So the hook
checks with `GetAsyncKeyState`, by the virtual key the key last went down
with: a held key that goes down again but reads up lost its key-up, the other
keys of a combination are checked as its last key goes down, and while push to
talk or push to mute holds, a timer checks every 250 ms and lets go of a key
that's up. `BACKCORD_LOG=debug` logs a few key events that might be a bound key
heard as another (a scan code of 0, or a bound key's virtual key with another
scan code); other keys are never logged.

A changed keybind or voice mode starts a new hook. It asks
`GetAsyncKeyState` which bound keys are down already, so that a toggle's key
still held doesn't toggle again as it repeats; the keys of push to talk and the
others that hold are left out, and their next repeat takes the hold up. A push
to mute still held is taken up at once (`take_up_mute`), since a mouse button
never repeats, once the old hook's thread is done letting go of it.

BACKCORD says so when it happens. The hook's thread asks Windows to tell it as
another program comes to the front (`SetWinEventHook`,
`EVENT_SYSTEM_FOREGROUND`: nothing is polled) and reads whether that program's
token is elevated, a token Windows won't show counting as one. The status then
is `Reach::EverywhereBut` with the program's file name: the Keybinds page and
push to talk's note say keybinds don't work over it and what helps, and in a
call a notice says it once per program. A program that can't be asked at all
isn't told of. Run as administrator itself, BACKCORD hears every program's keys
and asks for none of this. Not tried on real Windows yet.

The hooks heard nothing while BACKCORD's own window had the focus, in every
release up to 0.4.1 (issue #249): keybinds worked with another app in front
and stopped as BACKCORD came to the front. winit registers the process for raw
keyboard and mouse input as its event loop starts, for device events BACKCORD
never reads, and Windows calls no low-level hook of a process registered so
while one of its windows has the focus. So the hook's start removes that
registration (`RIDEV_REMOVE`), and logs it. As a second line, the window's own
key and side-button events go to the hook's thread, which runs keybinds by
them until a hook has heard a bound key with BACKCORD focused. Windows hands a
key to the hook before the window, so each key counts once. If that ever
happens the log says "the window's keys stand in". Wine calls the hooks
whatever is registered, so neither half shows there: the raw-input cause
comes from other programs' reports of the same symptom, not from a run on
real Windows.

Where none of these works, as on a wlroots desktop such as Sway, which has no
GlobalShortcuts, the window's own key events stand in, so keybinds work while
BACKCORD is in front, and settings say so, as Discord's browser client does.
The watcher runs while any keybind is set, in calls or not, and with the
window closed to the tray: a thread blocked on the X server or in the hooks'
message loop, or the portal's task on the network runtime. Changing a keybind
starts it again, which on Wayland is a new portal session.
