# Side by Side

Plugins → Side by Side, off unless turned on, adds **Open beside** to the
menu of a channel or DM (`MenuChoice::OpenBeside`, after Open in New Tab and
Open in New Window). The conversation shows at the right of the open one, in
the same window. The code is `crates/backcord-iced/src/split.rs` and the
core's `application/aside.rs`; the card is in
`settings/pages/chatwin_page.rs`.

## One place beside, two uses

It has no timeline or composer of its own: it shows where a thread does
(`thread.rs`, [Forums and threads](client/threads.md)), with that list,
composer, draft, reply, files, scroll and motion as it opens and closes, and
the backend's second open channel (`Command::Aside`).

- `AppState::split` is the conversation kept beside; `AppState::aside` is
  what shows there now. `split_shown` says they're the same.
- `Application::settle_split` runs after every action and event. It shows
  the conversation kept once it has a place and nothing else is there, and
  hides it once it has none. With none kept it's one look, so the plug-in
  costs nothing while nothing is beside.
- A thread, or the New Thread form, takes its place while open. Closing that
  brings it back. Its own Close forgets it.
- Opening another channel of the server leaves it there. Opening the
  conversation itself hides it until another one opens.

Dragging the edge sets its width, kept apart from a thread's
(`split_chat_width`): half the column until then, never under 320 px, and
never more than leaves the open conversation 420 px where there's that much.
A double click on the edge goes back to half. The conversation is kept in
`layout.json` (`split_chat_room`) for the next start; Settings Backup leaves
that out, as it does the open tabs.

## When it waits

`split::folds` hides it, still kept, and leaves Open beside out of the menu:

- where the conversation's column is under 520 px (a small window or a large
  zoom), so a thread's full cover isn't used for it;
- while it or the open conversation asks something first: an age, a spoiler
  channel, or Password Protect. Only the open conversation has room to ask.

A chat window of Pop Out Chat never has one.

## Only the same place

`AppState::can_split` takes a text channel of the open one's server, or a DM
beside a DM; not a voice channel, a forum, a thread, a message request or a
Matrix room. Much of the window goes by the **open** conversation's server: beside
another server's channel, Kick in someone's menu would act in the wrong
server. To lift the limit, each of these has to take the room of the message
it's for, as `AppState::room_of` finds it:

1. `person_menu.rs` and the core's member actions: the server for roles,
   nickname, Timeout, Kick and Ban.
2. `application/profiles.rs`: `show_profile` and `show_role`.
3. `emoji_sets_in` and `may_react_with`: whose emoji a message may use.
4. `mention_candidates` and the member search: people, roles and channels.
   `AppState::mention_beside` already does this for a DM's people.
5. `Command::HearServers`: Discord sends a large server's messages only
   while it's listened to, so both servers would have to be.

Then `same_place` can go, with a test for each that the action names the
right server.

The member list and the profile panel are hidden while it shows, as they are
beside a thread. Search results cover it, and nobody typing is shown in it.
