# Chat windows (Pop Out Chat)

Plugins → Pop Out Chat, off unless turned on, opens a conversation in a
window of its own: a server's channel, a DM, a group, a thread, a forum post.
The code is `crates/backcord-iced/src/chatwin.rs`; its card and settings are
`settings/pages/chatwin_page.rs`.

## Opening one

With the plug-in on, the main window offers:

- **Open in New Window** in the menu of a channel, DM, group or thread
  (`MenuChoice::OpenInNewWindow`, after Open in New Tab);
- a button in the conversation's header, for the one on screen;
- Ctrl+Shift and a click on a conversation in the sidebar;
- Shift and a middle click there, which without Shift opens a tab.

Asked for a conversation that already has a window, the main window tells
that window to come to the front instead of opening a second, back at that
conversation if it shows another by then; what was being written in the other
stays its draft. Several conversations each have their own.

## What a chat window is

A chat window is another BACKCORD process, as an account's window is: the
main window starts its own program again on the same data folder, with the
conversation's id in `BACKCORD_CHAT_WINDOW` and the renderer it draws with.
It is the whole client, so the timeline, the composer, replies, reactions,
files, typing and read state all work as in the main window, and Discord
keeps the two in step as it does two devices of one account: each is a
session of its own on the gateway. It costs what a second BACKCORD costs in
memory.

It differs from the main window in what `chatwin.rs` changes at its start:

- It shows the conversation alone: no server list, channel list or account
  card (`Layout::conversation_alone`, set in the layout it reads by
  `chatwin::layout` and never written). The header's member list button
  works as ever.
- Its frame is the desktop's, titled with the conversation's name.
- It takes the size, place and Stay on Top kept for its conversation in
  `chatwin.json` in the data folder (`places`, by conversation id), and
  keeps them there as it's moved; its least size is smaller than the main
  window's. The pin in its header is Stay on Top or Remove From Top.
- It never writes `layout.json` (`layout::store` and `forget` do nothing
  in it): what's changed in its Settings lasts until it closes.
- It has no tray icon, notifications, sounds, taskbar badge, keybinds (but
  push to talk's, for a call held in it) or
  update check, and doesn't claim the folder or take links handed to
  BACKCORD (`src/main.rs`). The risky plug-ins, the tools, the presence
  plug-ins, Custom Activity, Music Rich Presence, the status cycler, Auto
  Bump, Fake Typing, Questify, BadgeFarmer, scheduled messages, reminders,
  Message Logger's log and ghost pings, Media Only and Text Only,
  Relationship Notifier, Name History, Presence Lab, Send Trail, the custom
  plug-ins, Auto Delete's queue, Mutual Scanner, Saved Groups, Stalking, Streaks, I Remember You, Break Timer, Bundle Alerts and Alert History are off in it, and Floating Notes has no pencil there: they stay the main window's, so nothing runs twice. What
  changes how a message is written or sent (Silent Typing, signatures,
  text replacement and the like) stays as set.

## Files both write

User Notes and Flags, Local Nicknames and Mark User, Friend Tags, local
avatars, banners and disguises, Local Edits, Private Bookmarks, bookmark
folders, Pin for Me's messages, birthdays, saved searches and the inbox's To do
can change
in either window. Each writes only the entry changed: it reads the file
again and writes it holding a lock (`own-files.lock`,
`discord-private-bookmarks.lock`) in the data folder
(`cache::change_own`, `cache::change_private_bookmarks_soon`,
`cache::change_bookmark_shelf_soon`, `cache::change_birthdays_soon`,
`cache::change_to_do_soon`), off the window's thread. A file that can't
be read isn't written over; the change waits and is tried again. The other
window shows it within a few seconds as the account next updates, a private
bookmark or a folder as the inbox's Bookmarks opens, a saved search as the
search box takes the keys, To do's lists as it opens, and a pin as either
changes one. Only the main window notes how far a chat to read later was read.

Message Logger's log is filled by the main window, but opened, trimmed and
cleared in either: each takes in what the other wrote before it writes the
log or deletes files (`message_log.rs`'s `take_theirs`).

Word Suggestions' words (`word_suggestions.json`) are written by the main
window alone, whole; what a chat window learns lasts until it closes.

The account as last seen (`discord-account.json` and what changed since) is
saved by the main window alone, which has the same from Discord and has the
messages of the chat windows' servers sent to it too. Saved by both, each save
had the other process write the whole account again. What only a chat window
learned (a member list shown there, a name looked up) lasts until it closes.
Once the main window ended or is on another account, the chat window saves it
as it closes, unless it was saved in the last 20 seconds, as the main window
does on its way out (`cache::main_window_ended`): one that was killed, or was
offline as it quit, leaves the newer copy to it.

Opening a chat window reads which pictures are kept and tidies nothing: the
videos played before, downloads left halfway and the pruning of GIFs,
messages and profiles wait for the main window's next start
(`cache::at_start`).

## The two processes

The main window keeps a pipe to each chat window's standard input and reads
its standard output:

- `front` on the input brings the window forward;
- `lock` and `idle`, with App Lock's time without use and the password's
  salted hash after them, lock the window: at once, or if it was idle as
  long itself. `unlock` opens it, once the password was written in the main
  window. A chat window starts locked as any BACKCORD does, and hears `unlock`
  at once when the main window is unlocked as it opens it. While locked its
  title is only BACKCORD. The chat windows of another account's window go by
  its App Lock, or by the main window's when it does (`account_lock.rs`);
- `lockset`, as the window opens and as one changes, carries App Lock's
  settings as JSON (`chatwin::LockSet`): whether it's on, its time and the
  password's salted hash, which goes on this pipe only, never in an argument,
  the environment or a log. It's sent only while the main window is unlocked
  (`chatwin::tell_lock_set`). A locked chat window stays locked and opens with
  the new password; App Lock turned off opens it. A line it can't read changes
  nothing;
- `secret`, with a chat, its password for Encrypted Messages and whether
  it sends encrypted as JSON, says the main window just set or removed one:
  the chat window uses it at once, in memory alone (`secret::told`), and what
  waited there in the clear isn't sent. The password goes on this pipe only,
  never in an argument, the environment or a log. Encryption Password… in a
  chat window says to set it in the main one;
- `guards`, as the window opens and as one changes, carries Security's
  switches that change what's sent, kept or shown (`chatwin::Guards`):
  Encrypted Messages, Image Metadata, Anonymous File Names, Invisible
  Characters, Clean Delete, OPSEC and the like. A `secret` or `guards` line
  a chat window can't read closes it, and one the main window can't write
  ends it, rather than have it send in the clear;
- `commands`, with their names as JSON, says which commands the custom
  plug-ins have, as the window opens and as they change;
- `hushed`, with the account's id and JSON, says how it was last left muted
  and deafened, as the window opens and as that changes
  (`chatwin::tell_hushed`): a call begun in the window starts so;
- `rejoin`, with a call as JSON (`layout::LostCall`), has a window opened again
  after a graphics card was lost join the call it was in (below);
- `hidden`, with a number, says that every other window hides its chats, as
  the window asked for the time numbered so (`Hide`, below): it may share a
  screen;
- `games`, with their names as JSON and whether it looked for them yet, says
  which games run, as the window opens and as that changes
  (`chatwin::tell_games`): the per-game settings of a call in the window go
  by them. The window's own session looks for none, starts no local RPC server
  and shows no game on the profile, which the main window's session does. An
  Activity open in the chat window counts there as before;
- `close` ends it: the main window is on another Discord account now
  (`chatwin::close_others`), and the chat window is the one's before. What
  it was sending goes first, as when BACKCORD quits. The list of windows open
  is emptied, so none opens again as the next account's;
- `ended` ends it too: the account was signed out in the main window
  (`chatwin::signed_out`), the only one that does it: Log Out in a chat window
  says to do it there. The chat window writes nothing more of it on the way
  (`cache::let_go`), or it would put back what Log Out deleted;
- the input closing means the BACKCORD that opened it ended, by any path, and
  the chat window ends too;
- the window writes `focus 1` or `focus 0` as its conversation comes to the
  front or leaves it (`chatwin::tell_main`): locked, or with another
  conversation or a screen such as Settings shown, it isn't in front. While
  it is, its messages neither sound nor notify in the main window
  (`chatwin::hushes`); calls still ring;
- the window writes `call`, the word below and `1` or `0` as it joins a call or
  leaves it. An update that's ready in the main window waits for that call as
  for its own (`updates::in_call`), and not for a window that ended;
- the window writes `ask`, a word made for it as it was started and a line of
  JSON (`chatwin::Ask`) for what only the main window does: a custom
  plug-in's command typed here (`Command`), and a timed message about to be
  sent or not sent after all (`Timed`, `Untimed`), and how a call here left
  the account muted and deafened (`Hushed`), which the main window keeps and
  tells the other windows, the Discord call the window is in (`Calling`),
  that it lost the graphics card for good (`Lost`), that its chats are hidden
  (`Covered`), and that it shares a screen or is about to, or no longer does,
  so the other windows hide theirs (`Hide`; see Stream Proof in
  [Settings](settings.md)). A line without the word,
  past 64 KB, or with anything but a channel's id and a time Timed Messages offers, or an
  account's id, does nothing.

The custom plug-ins run, and the messages of Auto Delete and Timed Messages
wait and go, in the main window alone; a chat window never reads or writes
their files. A timed message sent here goes in its time with this window
closed. What a chat window announced and hadn't sent as it ended is forgotten
two seconds later, so no other message goes in its place. Discord sends a large
server's messages only to a session that asked for them, so the main window
asks for those of the chat windows' servers (`chatwin::hear_servers`) as one
opens or closes and each time it connects, whatever it shows itself. If the main window
ends first, the chat windows end too: the messages already queued are in
`discord-auto-delete.json` for the next start, and one sent in the moment
between isn't deleted.

A chat window opens its conversation as soon as it's listed, from the list
kept on this computer before Discord answers (`Application::open_window_room`),
and shows nothing until then: the first DM, which the main window starts on,
would be loaded and could be marked read. A thread that isn't listed is asked
for once the account is online; a conversation that can't be opened says so.
Until it's online the window hushes nothing in the main one. What the main
window keeps on disk for both isn't read ahead again: the GIF picker's home
(unless GIF Provider has another provider, whose home isn't kept), the servers'
icons and the Shop's catalog. Each is read as its picker or the Shop opens.

Changes to `chatwin.json` wait in memory and one thread writes them
(`chatwin::keep`), so the window never waits for the disk: a place a second
after the window stops, the rest at once, and all of it before BACKCORD ends.
The main window and each chat window are processes of their own, so each holds
`chatwin.lock` from reading the file to writing it. It also lists the windows open (`open`). A window closed by its
own close button leaves the list; one that ends with BACKCORD stays in it.
With the gear's **Open chat windows again at startup** on, the main window
opens those listed once the account is online, one after another a moment
apart (`chatwin::open_next`); with it off, the list is
emptied then. **New chat windows stay on top** is Stay on Top for a
conversation that has no place kept yet.

A chat window that loses the graphics card for good (`window.md`) says so and
ends, and the main window opens it again on the CPU (`chatwin::open_lost`).
When it's the main window that starts again on the CPU, its chat windows end
with it: the one in a call is kept in `layout.json`'s `lost_call`
(`window`), and the next start opens it again, with **Open chat windows again
at startup** off too. Either way the window joins its call as the main one
does (`App::lost_call_sync`): within two minutes, a DM's only while someone
else is in it, muted and deafened as it was, sharing nothing. The main window
doesn't join it itself.

Closing the main window does what it always did: to the tray, the chat
windows stay; quitting ends them.

The login is the main window's. A chat window doesn't switch accounts: Switch
Accounts there says to do it in the main window. When Discord ends the login
(a new password, signed out from Devices), a chat window closes by itself,
as after `ended`, and the main window alone signs out and shows the sign-in.

## Limits

- Each chat window is a gateway session and a client's worth of memory.
- Per-game settings hold in a chat window's own call too, by the games the
  main window finds (`games`, above). The rules are those of when it opened,
  as every setting is.
- A call answered or started in a chat window lives in that process and ends
  with the window, but for a graphics card lost (above). An incoming call
  shows in the main window and in each chat window. Rejoin Voice is the main window's: a chat window opened during
  its call doesn't take the call over.
- Where the desktop doesn't let a program raise its own window (Wayland
  without an activation token, Windows' focus rules), asking again for an
  open chat window may only mark it as wanting attention.
- Tabs can't be dragged out into a window.
- Against the test server (`scripts/ui-session start --discord`) the login
  is kept in memory, so a chat window starts at sign-in; the preview's opens
  the preview.

## Tests

`tests/chatwin.rs` goes through the menu, the keys, the windows opened again
at the start, and a chat window's layout, title, place and what it leaves
alone, with nothing started (`chatwin::SPAWNED` keeps what was asked for, and
`chatwin::TOLD` the lines written to the windows, `chatwin::SAID` those a chat
window writes).
