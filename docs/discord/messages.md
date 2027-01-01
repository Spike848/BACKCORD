# Channels and messages

BACKCORD shows Discord live from its own Discord connection. Every server, channel
and DM is visible without copying anything into Matrix.

BACKCORD lists the linked account's Discord servers in the rail with their
channels. Channels the account's roles and channel overwrites keep it out of
show greyed out with a lock, as in Discord; channels hidden from it appear the
same way only with Plugins' Show Hidden Channels, which is off by
default; a server never opens on one by itself while it has a channel the
account can read. Opened for the first time, a server shows its first text
channel, as in Discord, and a voice one only when it has no other. Discord obfuscates such channels: it sends them named `___hidden___`
with little else, so BACKCORD shows the name it saw before, when the account
could see them, which its cache keeps, and else "Hidden channel". Server text channels are listed under their Discord categories and
open in BACKCORD's timeline. Clicking a category's heading collapses it, leaving
the open channel, unread ones and voice channels with people in them, as in
Discord; BACKCORD remembers which categories are collapsed, per server. History
loads from Discord 50 messages at a time (`GET /channels/{id}/messages` with
`before` the oldest loaded message and `limit=50`) as the timeline scrolls near
its top, one page at a time per channel, until a short page shows the channel's
first message is there; and new messages, edits, deletions and reactions arrive
live. A jump to a message that isn't loaded shows the messages around it; see
[jumping to a message](#jumping-to-a-message). Opening a channel subscribes to
its server, as the web client does, because Discord sends large servers'
messages only to subscribers. BACKCORD sends, replies, edits, deletes, reacts
and sends files through Discord's cloud uploads. Mentions show as text, and
timestamps (`<t:SECONDS:STYLE>`) as Discord's client writes each style (`t`,
`T`, `d`, `D`, `f`, `F`, `s`, `S`, `R`), with the app's date format and
12-hour clock where Discord's follows the locale. `R` counts as Discord's
does (seconds under a minute, minutes up to 59, then hours, days, months
and years), in Italian when the app's dates are ("tra 5 minuti", "2 giorni
fa"). A timestamp is a mention of its own (`MentionTarget::Time`):
the window writes it again each time it lays the message's text out, in
the text's colour on a faint pill of it, with its full date (`F`) over it
while the pointer is on it, as Discord's client does, and lays out again
each minute the messages loaded with an `R` one, so "in 5 minutes" counts
down. A tag with another style, or a time it can't place, shows as
written. A slash command's mention (`</name sub:id>`) shows as
`/name sub` on a pill, as a mention does, and a click writes the command
in the channel's composer for its list to find (editing a message keeps
the command's id), as a click on "used
/name" does; the server's
pages (`<id:customize>`, `browse`, `guide`, `linked-roles`) show by their
names, the first three on a pill that opens the page, and a game's profile
(`<@$id>`) as `@game`, or by its name with Game Mentions on. These, and a
channel or role the server doesn't have ("#unknown", "@unknown-role"), are
`MentionTarget::Tag`, which keeps the whole tag, so editing a message
writes each back as it was. The profile
editor's preview writes its bio's the same way. Two custom emoji of one name
are told apart across a message's text, embeds, components, reactions and
poll, the later as `:name~1:` (`render::custom_emoji`), and its reactions
are matched by the emoji's id, not its name. Custom emoji and
stickers show as pictures, every attachment shows, images with previews
scaled by Discord's media proxy, and channels the account can't send in are
read-only. Reacting follows Add Reactions instead, as in Discord's
client: a channel the account can't send in, such as an announcement channel,
still takes reactions, and without Add Reactions it can add to a reaction
already on a message or take its own back. A timeout, or an archived thread
it couldn't open again, takes reacting away. A click on a reaction waits for
the one before it on the same reaction to reach Discord, and the account's own
reaction counts once however its events arrive, so clicking fast can't push a
count past the real one. Bots and webhooks have an APP tag after their name, with a tick in it for an app Discord verified (`public_flags` 1 << 16). An
author's name takes their highest coloured role's colour, once their roles are
known: live messages carry them, and for history BACKCORD asks Discord for the
authors' member profiles. A profile that's opened and a member list that
arrives teach them too, and the open channel and the thread beside it
re-render with the colours. When that role has a gradient (its
`colors.secondary_color`, and a holographic role's `tertiary_color`), the
name's letters run through its colours, left to right.

BACKCORD keeps the open channel's messages in memory, and those of the 40
channels open before it, so going back to one shows it at once. A closed
channel keeps its newest 200 messages as metadata and follows new messages,
edits, deletions and reactions while it's kept. Opening it again shows those
without asking Discord, as long as it kept up: its latest page came, and no
live event went by without it since, as when the connection drops for a new
session (a resume replays what was missed) or BACKCORD falls behind on
events. Otherwise it loads the latest page in the background and fits it
in: messages kept within the page's
span that it lacks were deleted meanwhile, and when a full page starts after
the newest message known when live events stopped, more came than a page
holds, so what's older goes, even with live messages come since; those don't
go to disk until the page does. Scrolled up in the open channel, the older
messages stay as a window instead, as a jump's, and what was missed loads
below them. The UI
keeps the same 40 channels' last timeline and member list (the newest 200
messages of the eight closed last, 100 of the others), so going back shows
them before the chat side answers, without "Loading messages...". Channels with
the same readers (`Server::readers`) have one member list on Discord, so they
hold one here too, the last that came (`Shown::readers`,
`Application::remember_view`). Channels also
go to disk, as the startup cache below describes, so a channel opened after a
restart shows its saved messages while the latest page loads and fits in the
same way. While BACKCORD is still connecting, at the start or after switching
account, the open channel's newest page is asked for at once (`Load::Early`),
so new messages show without waiting for READY; a failure then says nothing,
and the latest page is asked for again once online, as live events only
follow from there. A latest page that fails is asked for again by itself while
the channel is open and online, after 1 s, then twice as long each time up to
a minute, and never sooner than Discord asks. The error shows at the third
failure, or at once when Discord asks for more than 10 s; a lasting refusal,
such as a channel it won't show, shows at once and isn't asked again.

All channels share one cache for decoded preview pixels, with least
recently used eviction: 8 MiB, and on a display sharper than one to one twice
that times the square of the scale previews are asked for at (below), up to
48 MiB. Only messages in or near the timeline viewport
request previews, and previews show as loading until then; evicted previews
can be decoded again from the disk cache. The UI drops decoded preview
handles when closing a channel, so remembered UI timelines do not pin pixels
outside the shared cache.

A preview is asked for at the size it shows times the display's scale and the
zoom (`message::set_picture_scale`), rounded up to a quarter and at most 2, as
Discord's client asks at the display's pixels, a moving one too. A moving GIF,
PNG or WebP shows its first frame once that much of its file came, looked for at
64 KiB and at each doubling (`EarlyFrame` in `discord_text/render.rs`), and plays
when the rest is in. When the window moves to a sharper display or zooms in,
the messages loaded ask for theirs again at the new scale
(`OpenChannel::sharpen`), those on screen showing as they are until then.
Two to four decode at once, by half the computer's cores, and pictures over
about five megapixels, wherever they show, only while those decoding take no
more than 72 MiB together (`Room` in `backcord-core/src/still.rs`). A still picture is
turned upright as its EXIF says, and one with a wide colour profile (a phone's
Display P3, Adobe RGB) is turned into sRGB, once shrunk
(`backcord-core/src/still.rs`, `icc.rs`), as browsers show them; a profile
made of tables, or for CMYK or grey, is ignored. Until it comes, its place shows the thumbhash Discord sends with the
picture (`placeholder`, version 1), decoded to at most 32 px a side
(`backcord-core/src/thumbhash.rs`) and drawn large. Eight previews download at
once, those in the middle of the view first and a GIF's still before its video
(`in_view_first` in `discord_text/render.rs`); at most five are GIFs' videos, which
show nothing until they're whole. One whose row leaves the view, or whose channel closes, is called off, so
it holds no turn; but up to two of 1 MiB or more that are over half in go on out of
view (`FINISHING` in `discord_text/open_channel.rs`), so coming back doesn't download
them again. One that fails but may work later goes again after 1, 2 and 4
seconds, and those that still failed again once the connection is back
(`OpenChannel::retry_failed`). The GIF picker's pictures have eight turns of their own, the tiles that
came into sight last going first; one asked for again while on its way moves
ahead rather than downloading twice.

The open channel renders each message for the timeline once, with its
author's name, colour and avatar and its mentions as names, and keeps it. A
new message, an edit, a reaction or a preview that arrived renders only that
message again; a change to someone's name, avatar or roles, to the
server's roles or channel names, or to who's blocked, renders them all.
Learning someone seen for the first time, as a busy channel's new posters
are, changes no name shown, so it renders only their message. A closed
channel drops its rendered messages, since they hold its previews.

Unread dots and mention counts follow Discord's read states, mutes and
@everyone and role suppression, including passive updates from large servers.
A message that calls on this account is highlighted in the timeline, as in
Discord: one that mentions it, one of its roles in the server, or @everyone
or @here, from a message's `mentions`, `mention_roles` and
`mention_everyone`, which count only what the author may mention. The
account's settings for the server can suppress @everyone and @here, and
roles. A ping reply puts the account in `mentions`, so it is a mention,
highlighted always, as Discord's client does. A reply to its message with the
ping off is highlighted too, but only while it's new: after the last message
read when the channel or thread opened, by snowflake.
Each server in the rail shows its mentions as a count, and the DM button
counts DM mentions and the friend requests waiting for an answer. A voice
channel's unread chat marks its server in the rail only by mentions, as
Discord's client does.
Reading an unread channel marks it read, as Discord's client does: once its
newest message is in view, with the window in front and the "New" divider
placed, so opening a channel at its divider and leaving it doesn't. A
channel whose new messages don't show, deleted, of a kind BACKCORD leaves out
or hidden as blocked, has no divider once its newest page has come, and reads
then. A muted channel, forum or DM shows no unread mark, but while it has
something to read (`ChannelMarks::behind`) opening it, its menu's Mark as read
and a notification's read it the same way, so it isn't unread once unmuted.
A category's Mark as read reads the threads under its channels too; Mark All
as Read leaves message requests as they are, read only by opening them.
With the "Mark messages read on Discord" setting, on by default,
BACKCORD acknowledges it on Discord within a second; reads still waiting
that second when the connection drops or BACKCORD closes go then
(`ReadAcks`' `Drop`), so they reach the account's other devices.
A channel read while disconnected is acknowledged at once too. A read Discord
didn't answer, made then or during an outage the session resumes from, goes
again once connected or resumed (`UnsentReads`, up to 1,000 channels): under
the same account only, and not where another device read further or the channel
was marked unread since.
Reads within that second go together: one channel as its own
acknowledgement (sent once more after 2 s when the network failed), several, as when a server is marked read from its menu, in
one `POST /read-states/ack-bulk` of up to 100 channels, as the official
client does. More than 100 go as batches one after another, 300 ms apart,
each sent again after 2, 4, 6 and 8 s when Discord turns it down, without the
channels read or marked unread since, and a group waits for the one before
it.
Before it does, BACKCORD notes the channel's last read message, from READY's read
state or the last acknowledgement since, and the "New" divider goes above the
first message after it from someone else. Snowflakes order messages, so the
divider finds its place even when the last read message was deleted. When
every loaded message is unread, the 50 around the last read one load in
place of the newest, as a window of older messages that opens at the
divider; when even those are all newer, the divider goes above the oldest.
An unread channel that shows nothing yet, neither kept in memory nor on
disk, asks for the 50 around the last read one together with the newest 50,
so it opens at the divider after one round trip rather than two. When the
messages kept on disk reach back to the last read one, they're what shows
around it, at once, and only the newest page is asked for. The divider waits
for that page, which may bring newer messages, and until then nothing reads
the channel; offline, it goes in from what's kept. A page around it with
fewer than half a page from it on reaches the newest message, as Discord's
client takes it, so it shows as the newest rather than as a window.
The open text channel lists its members on the right as Discord's sidebar
does: under hoisted roles, then online, then offline, with offline members
faded. Each shows a status dot for online, idle or do not disturb, their name
in their highest coloured role's colour, and their custom status or what
they're playing below it. BACKCORD shows the list's first 100 rows, headings
included. Discord keeps one list for all channels with the same readers, and
its id says who they are: `everyone` when @everyone sees the channel and no
overwrite hides it, else a MurmurHash3 of the overwrites that allow or deny
seeing it, as Discord's client computes it. BACKCORD keys its lists by that id, so
moving between such channels shows the same list and asks Discord for
nothing, and an update applies only to the list it names. BACKCORD keeps the last
40 lists. An INVALIDATE, by which Discord stops sending rows, leaves them as
they were, to show when their channel is again. One Discord still sends
shows without asking again. Any other kept list shows at once while
BACKCORD subscribes again, as Discord's client does on every channel
change, and Discord's sync replaces it, so a list on screen is always live.
A list on screen that Discord stops sending is asked for again once it's
10 minutes old. When no list comes within 8 seconds of opening a channel, the panel
says Discord didn't send one instead of loading on, and the header says
"Members" until a count is known. A build without Matrix shows the Discord
account's name, avatar and connection in the bottom-left panel.

BACKCORD starts from Discord as it last saw it, kept in the data directory by
`backcord_discord::cache`, and Discord's answers replace it as they arrive:

- `discord-account.json` holds the account's name and avatar, its servers
  with their channels, roles and emoji, its DMs, friends, friend requests and
  status. It also holds the names BACKCORD learned (users, server nicknames,
  server avatars and members' roles), which messages and member lists show
  people by, and the member lists shown lately. Every message Discord sends
  from any server teaches BACKCORD its author, so it keeps the 20,000 people it
  learned most lately and forgets a quarter of them, those learned longest
  ago, once there are more. It's compressed with zstd before it's encrypted
  (`cache/packed.rs`), and written at most every 20 seconds while connected,
  and less often when it's large: 20 seconds for each MiB it takes, up to
  two minutes. Between two whole saves only what changed since the last is
  written, to `discord-account-latest.json`: the servers and their marks that
  changed, the people learned, changed or looked up, the member lists that
  changed, and all of the rest with the unread state. It names the whole
  save it goes with and is read only with that one, both at once on two
  threads; once it's over half as large, the whole account is written again.
  The main window alone saves it, not its [chat windows](../client/chatwin.md),
  unless they outlive it. It's saved once more as
  BACKCORD closes, after its window is gone, which waits for that at most a second (`cache::finish_saving`): a
  save that takes longer stops, and as each is written beside the file and
  then put in its place, the file stays as the last one left it. When
  Windows signs out or shuts down, which ends BACKCORD without closing its
  window, a hidden window hears it and the same is saved first
  (`src/session_end.rs`). While it's written the names are held one list at a time, so
  nothing that shows a name waits for the whole file. Calls and who is in voice aren't saved. Beside the
  servers it keeps each server's version, and the unread state with the
  versions of the read states and notification settings. On the next start
  BACKCORD shows it all at once and identifies with the saved status and those
  versions. READY then sends only what changed, which goes over what was saved
  ([a smaller READY](README.md#a-smaller-ready)). A cache from before the
  versions gets everything, as before. A saved member list shows at once, even before BACKCORD
  connects, and Discord's sync replaces it. The list on screen is kept with
  them when the connection drops, so it shows again at once after
  reconnecting.
- `discord-messages/` holds, for each channel shown lately, its newest 100
  messages, written within 20 seconds of a change, when the channel leaves
  the 40 kept in memory, and when BACKCORD closes. The 300 channels used last are
  kept. Opening a channel shows its saved messages, and the latest page fits
  in as it does for a channel kept in memory. Search on This PC looks through
  them, and Search Inside Files in the text files Message Logger saved
  ([search](people.md)).
- `discord-to-do.json` holds the saved searches and the inbox's To do
  (`cache/to_do.rs`), encrypted, and is written and read as the next one is;
  its rooms are ids, whose names aren't kept.
- `discord-bookmark-shelf.json` holds the folders of the inbox's Bookmarks
  and Pin for Me's messages, and `discord-birthdays.json` Birthdays' days, with
  whose reminders were shown last (`cache/shelf.rs`), encrypted; each goes with
  the last in it. One that can't be read is tried again each minute. They, `discord-private-bookmarks.json` and the scheduled messages
  are written off the window's thread (`cache/soon.rs`), for the login and
  with the key of when they changed, tried again until they are, and as
  BACKCORD closes. The bookmarks' two are read off it too
  (`DiscordCommand::KeptBookmarks`, `KeptShelf`), again when one changes
  meanwhile, and so are the scheduled messages (`KeptScheduled`): what's
  scheduled or taken back while they're on their way is kept all the same,
  and none goes until they came. A notice says so once when one can't be written, or when
  the account was signed out of first and the change is lost. While another
  BACKCORD changes the bookmarks' files, a change waits, but for the last
  write.
- `discord-saved-places.json` holds the places saved with Move People
  (`cache/seats.rs`): for each, its server's id, its name, when, and user and
  channel ids, no one's name; and the plans, which have the names of the places
  they load in turn. It's encrypted, one login's alone, and written as
  the bookmarks' files are; without a key nothing is saved, and the dialog
  says so. It's read as Saved places first shows in the dialog, and Settings
  Backup leaves it out.
- `discord-media/` holds avatars, server icons, emoji, stickers and banners,
  and the media proxy's previews of attachments and links, up to 8 MiB
  each (`cache/media.rs`), laid out as Discord Phoenix lays out its media
  cache. A file is named by a hash of its address without the proxy's
  signature (`ex`, `is` and `hm`), so a picture signed again is found, and
  without `size`, with the size asked for after it. Sizes fall in classes
  four times as wide (up to 64 px, 256, 1024 and on); a class keeps one file,
  the largest asked for, which serves the smaller sizes in it and those of
  the class below down to a quarter of its own, so an avatar shown at 32, 64
  and 128 px is kept once, and keeping the larger deletes the smaller. Every
  picture decodes to the size its place draws, so a larger file shows the
  same. The previews' `width` and `height` stay part of the name: they decode
  at the size they come.
  A still picture (JPEG, or a WebP or PNG that says it doesn't move) decodes
  as soon as it's downloaded, its file written meanwhile, and until that ends
  whoever asks for it gets it from memory (`keep_picture` in `cache/pictures.rs`, up to
  8 MiB at once). One that moves waits for its file, as its frames are read
  from there.
  Files of 64 KiB or less go in `small/`, the rest in `large/`, each with
  its own budget: a quarter of the cache's size for the small tier, the rest
  for the large, so the few large previews and animated stickers that take
  most of the bytes never push out the thousands of avatars and emoji. The
  size is 512 MiB unless Settings › Advanced sets 256 MiB to 4 GiB
  (`discord-media/budget`). A tier past its budget loses its least lately
  shown files down to three quarters of it as soon as it passes, while
  BACKCORD runs, and a file not shown for 30 days goes at the next start
  whatever room is left. Which files are kept is indexed in memory, about 40
  bytes each, read from the folders off the start's thread; until then a
  picture is found by its exact name. Showing a picture sets its file's time
  at most once an hour. The previews are encrypted, in
  `accounts/<login>/`: a start with another login deletes the other logins'
  folders, which it couldn't read, and a refreshed token renames its folder.
  Pictures BACKCORD kept before in `discord-pictures/` and
  `discord-previews/` move in as they're asked for, and 14 days after the
  first start that found them the rest go. Clear in Settings › Advanced empties
  the index at once; a thread of its own moves the folder aside and deletes
  it, or where a file in it is open, deletes the files one by one. A picture
  kept meanwhile stays, and a clear that BACKCORD's end cuts short goes on at
  the next start (`discord-media/clearing`). A moving picture
  whose file a larger one replaced reads that one, and a preview whose file
  went downloads again when it next shows. Attachments' own
  files aren't kept.
  Settings › Advanced can move the folder to another disk
  (`cache/media/place.rs`), as `BACKCORD-pictures-XXXXXXXX` in the one picked,
  with a `backcord-pictures` file that says it's one. Every file is copied
  beside its place and its length checked before the new folder takes its name
  and `discord-media-place.json` names it; a copy that fails is deleted and
  nothing changes. The cache goes on from there at once, and the old folder is
  deleted at the next start. A start gives that disk 300 ms to answer: without
  it, or when it goes while BACKCORD runs, pictures are kept in
  `discord-media/`, and the folder is used again once a start finds it. The
  portable copy leaves the name of the place out, so two never share a folder;
  "Reset everything" deletes the folder too.
- `discord-build-number` holds the web client's build number as its page
  last gave it, which BACKCORD sends with every request and the gateway's
  identify, as the web client does. A start with it kept connects at once
  and reads the page meanwhile, keeping what it finds for the next start;
  without it, the page is read before connecting.
- `discord-desktop-version` and `discord-native-build` hold the desktop
  app's version and native build as Discord's update server last named them,
  and `discord-install-id` the random id BACKCORD asks it with, made once,
  as the app's updater keeps its own.

The files are readable only by the user and aren't encrypted. Each names its
login by a SHA-256 hash of the token, so another linked account starts empty,
and unlinking deletes that login's; the other accounts', set aside in
`discord-logins/`, stay. A login Discord refused, or one signed out of keeping
its data, has its files set aside too, and the account's next login takes them
back and relabels them (`token::claim`): those noted with the saved account,
and those of a login nobody noted whose account file names the same user. A
refreshed login is saved first, then the files are relabelled, so BACKCORD
closing in between leaves them to be taken back the same way. Several
BACKCORDs on one folder may be on different accounts: each reads, writes and
deletes only files labelled with its own login, in place or, while another's
is there, in `discord-logins/` (`cache::place_of`), and what was written for
an account switched away from meanwhile goes there too. A small file is on the disk (`sync_all`) before it takes
the place of the last. What couldn't be read when it was wanted is moved to
`<name>.unread-…` before anything is written there, and joined back in once it
reads; one that reads but holds no JSON is kept as `<name>.unreadable-…`.
A file is written beside its own and then
swapped in; a write that fails deletes what it wrote, and one cut short by
BACKCORD closing goes at a start an hour or more later. A file the system
won't read when it's wanted (an antivirus holding it) is asked for again for
a moment, then left as it is, neither written nor deleted, until it reads or
BACKCORD starts again. When its folder is gone, as when a cleaner deletes the data folder
while BACKCORD runs, the write makes the folder again. While Discord is
unreachable, an open channel shows what was saved, waits, and loads once
BACKCORD is back, rather than showing an error.

- Discord servers appear in the server rail with a Discord badge, and Discord
  DMs appear in the DM list with the same badge. A build without Matrix leaves
  the badge off, since everything in it is Discord's.
- A build without Matrix leaves out the composer's line about encryption and
  keys, since everything in it is Discord's; what stops sending still shows
  there. The account's dot in the bottom-left shows its Discord status: idle,
  do not disturb, or the grey ring when invisible or disconnected.
- Discord servers keep the order the account's server list has in Discord,
  from `guild_folders` in its settings, and follow it when it changes
  elsewhere. A server the settings don't list yet, such as one just joined,
  goes first. A move is made to the list as the session holds it
  (`settings::ListChange`), so two one right after the other both stay, and
  Discord's word of a list moved again since doesn't put it back.
- Folders show in the rail as in Discord. Closed, a folder is a tile of its
  colour holding its first four servers' icons, with the pill, unread dot
  and mention count of all its servers; its tooltip is its name, or its
  servers' names when it has none. Clicking opens it: a folder icon in its
  colour, its servers below it on a strip of that colour. BACKCORD remembers the
  open folders on this device, in `layout.json`, as Discord's client keeps
  them per device. Settings entries with an id are folders, read with their
  name and colour (`GuildFolder` fields 2 to 4, each in a wrapper); one
  without is a server on its own. A folder's menu offers Folder colour
  (`folder_colour.rs`): its name, Discord's twenty preset colours, a colour
  pad with the colour's code, and Reset for Discord's default (`#5865f2`,
  written as no colour). Save sends `DiscordCommand::SetFolder` by
  Discord's folder id; the service (`set_folder`) changes that entry's name
  and `color` in the list as moves do: shown at once (`Request::ServerList`),
  then written in one `PATCH /users/@me/settings-proto/1` of the whole
  `guild_folders`, 800 ms after the last change, as moving a server is.
- A server out of reach in a Discord outage (`GUILD_DELETE` with
  `unavailable`, or READY listing it so) stays in the rail, faded, as last
  known, until its `GUILD_CREATE` brings it back. Only a `GUILD_DELETE`
  without `unavailable`, as when the account leaves, removes it.
- Server icons and avatars come from Discord's CDN, which needs no login.
  BACKCORD asks for each one once it shows: in the rail, beside people in a
  voice channel of the open server, in the call, or beside a message. A
  member's server avatar wins over their own. BACKCORD decodes them at 128px
  before the UI sees them. Once more than 400 have arrived, or 32 MiB of
  them, those off screen go, and BACKCORD asks for them again, from disk,
  when they show. Custom emoji stay, since the picker asks for hundreds at
  once, until they take 8 MiB with no emoji picker open: those nothing shows
  go then, as when a picker closes (`picker::thin_emoji`).
  Initials show until a picture arrives or when it fails. A download that
  may work later, when the CDN is out of reach, fails or answers 429, is
  tried up to eight times, one that got no answer without counting; every
  download then waits together, 2 seconds
  and doubling up to five minutes, so a CDN in trouble hears from BACKCORD
  rarely. After a server error (5xx) only that picture waits, as the others
  may be fine. The connection coming back ends every wait and tries those given
  up again (`Pictures::came_back`), as does asking for others five minutes
  later. One Discord refuses, such as a 404, isn't tried again. A server
  without an icon keeps its initials, and a person without
  an avatar gets Discord's default avatar for their account.
- Who reacted comes as Discord's client asks for it: `GET
  /channels/{c}/messages/{m}/reactions/{emoji}?limit=3&type=0` for a
  reaction's tooltip, and `limit=100` with `after`, the last user id, for each
  page of the Reactions window. Users come by id; those not known in the
  server are asked for over the gateway first, so the names are server
  nicknames, as Discord's client shows them. A moderator removes someone's
  reaction with `DELETE …/reactions/{emoji}/0/{user}?location=Message&burst=false`.
  Super reactions are listed apart: the same request with `type=1`.
- Super reactions (Discord's burst) are with Nitro. The reaction picker has
  Discord's Super Reaction toggle beside its search (Enable Super Reactions;
  without Nitro it's greyed, its tooltip offering Nitro); with it on, a pick
  sends `PUT …/reactions/{emoji}/@me?location=Message&type=1`, and taking one
  back `DELETE …/reactions/{emoji}/1/@me?location=Message&burst=true`. A
  message's reactions carry `count_details` (`normal`, `burst`),
  `me_burst` and `burst_colors`; MESSAGE_REACTION_ADD and _REMOVE say
  `type: 1` (and `burst_colors`) for a super reaction. The plain `count` and
  the super count are kept apart, and a super reaction shows as a chip of its
  own after the emoji's plain one, edged and glowing in the first burst
  colour, with its own count; a click on it adds or takes back this
  account's. There are no burst credits to count: Discord's own help says
  Nitro makes Super Reactions unlimited, and no endpoint of the user API
  (docs.discord.food) gives credits, so BACKCORD has no "no Super
  Reactions left" message. The chip's tooltip names who gave it, and the
  Reactions window lists them (`chat::super_key`). A super reaction that arrives, or
  this account's own, plays its burst over the message, as described
  under reactions in [the timeline](../client/timeline.md).
- A moderator (Manage Messages) clears a message's reactions as Discord's
  menu does, each asked first in Discord's words: Remove Reactions, a
  submenu of its reactions, sends `DELETE …/reactions/{emoji}`, and Remove
  All Reactions `DELETE /channels/{c}/messages/{m}/reactions`; the
  gateway's MESSAGE_REACTION_REMOVE_EMOJI and _ALL take them off. The X
  over a message's embeds, for its author or a moderator, asks "Remove All
  Embeds" (Shift skips it) and sends `PATCH /channels/{c}/messages/{m}`
  with `{"flags"}` holding the message's flags and SUPPRESS_EMBEDS, as
  Discord's client does; the MESSAGE_UPDATE that follows has no embeds.
- Messages support text, replies, edits, deletions, reactions, mentions and
  attachments. Up to ten files go with a message, uploaded to Discord's
  storage first and then named in the message. As in Discord's client,
  each file asks `POST /channels/{id}/attachments` for its upload URL and
  then `PUT`s itself there, all files at once. One refused for good stops
  the others; after a passing failure the others finish, and stay for the
  message's next try by itself, which sends only what's missing
  (`api::Kept`): a file or a setting changed between them goes again, and so
  do all of them once if Discord no longer has them. When the message isn't
  sent after all, it says so at once, and those that went are deleted
  meanwhile. Two files at a time are read and made ready, in their order
  (`two_at_a_time`). The `PUT`s go as bodies counted in 64 KiB pieces
  (`backcord_discord::upload_progress`), a file over 4 MiB read from the
  disk 1 MiB at a time as it goes (`Contents`) unless Image Metadata or Auto
  ZIP changes it, so the message says how far its files went: "Processing (n/total)..." until each has its upload URL,
  then the share of their bytes sent. A `PUT` whose connection takes no bytes
  for 90 seconds, or gets no answer 5 minutes after the last, fails. They go
  through a client of their own, whose HTTP/2 pings may take those 90 seconds
  too: behind a file on a slow line, one took longer than the 10 other
  requests give it, and closed the connection. Each file
  is limited as
  Discord limits it: 20 MB without Nitro, 50 MB with
  Nitro Basic or the old Nitro Classic, and 500 MB with Nitro, by the
  account's `premium_type`. A server boosted to level 2 allows 50 MB and one
  at level 3 100 MB to everyone, whichever is higher. Discord sends the
  server's `premium_tier` in READY and GUILD_UPDATE, and the account's
  `premium_type` in READY and USER_UPDATE. The web client's own constant
  without Nitro is still 10 MiB, but `getMaxFileSize` raises every limit to
  at least 20 MiB (`Math.max(0x1400000, …)`) before it checks a file or names
  the limit, so 20 MB is what it enforces.
- Link previews and bots' cards show from the embeds Discord adds to a
  message: Discord's servers read the linked page's Open Graph tags, often a
  moment after sending, and the preview arrives in a message update. A card
  shows the site, author, title, description, fields and footer behind a bar
  of its colour, the author after its round 24px icon and the footer after
  its 20px one (`author.proxy_icon_url`, `footer.proxy_icon_url`: the media
  proxy's copies, none without one), with its picture large for articles and videos and small
  beside the text otherwise. The rules are Discord's client's: the card is as
  wide as its text and pictures need, up to 520px, but one with a video, or
  a picture 300px wide or more, is as wide as that and its padding; a picture fits
  400 by 300 (400 by 450 for a TikTok or an upright YouTube video), on the
  whole card's width under the thumbnail, as the footer is; inline fields
  share a row by three, thumbnail or not; the site, the author and the title
  each open their address; a white `color` is no colour; the `timestamp` reads
  after the footer as a message's time does; and every embed under the
  address of an earlier one adds only its picture to that one's card. The
  title and the fields' names are bold, show a list's, heading's or quote's
  mark as typed (`markdown::parse_name`), and write a person's or a role's
  mention as typed. `||spoilers||` in a card are covered until clicked, apart
  from the message's own. In the iced client the card on a dark theme is a
  darker ground (#242429) with a 1px line (#313137) round it that its 4px bar
  covers at the left, the bar #3a3a40 when the embed gives no colour; the
  padding is 10px above, 16px below, 12px at the left and 16px at the right,
  each part 8px under the one before, the description, fields
  and footer in the text colour, a large picture 16px under the text,
  and 3px under the card as measured against the next message. A video the media proxy has (`video.proxy_url`),
  or a file on Discord's own CDN (`video.url` on `cdn.discordapp.com` or
  `media.discordapp.net`),
  plays in place, as an attached one does, under the card's thumbnail as its
  poster, whatever the card's type: vxtwitter's posts come as `rich` cards
  with one. A gallery's or thumbnail's file from another site saves and
  plays from the proxy's copy too, never from the site itself. A card with no thumbnail or image takes the proxy's first frame
  of the video (`format=webp`) as its poster, and plays on black while it
  has none. A `video` or `article` embed with no title or author (another
  site's MP4, a message's attachment linked) shows its video or picture as
  an attached one, without a card, a video's its
  link left out of the text when it's all the message says, as an image's
  is. Others, such as YouTube's, show a play mark on the poster and
  open in the browser. Other pictures, the thumbnail beside the text too,
  open in the image viewer, where a right click on the picture
  offers Copy Image, Save Image, Copy Link and Open Link, as the message's
  menu does. Copy Image takes the file as it was sent, 100 MB at most, upright
  and in sRGB; an HEIC, AVIF or JPEG XL, which BACKCORD doesn't decode, from the
  media proxy's WebP, as the viewer does with Original Images on too. A linked image or GIF
  shows with the message's images, without its address when that's all the
  message says. Pictures come through Discord's
  media proxy (`images-ext-*.discordapp.net`), so BACKCORD never contacts the
  linked site, and embeds of a message marked to hide them don't show.
- Discord's own links to a server, channel, message or person open that
  place in BACKCORD, DM links included; an invite opens Join a Server first,
  an event link shows the scheduled event with its Interested button
  ([Event links](servers.md#event-links)), and a gift link
  (`discord.gift/…`, `/gifts/…`) shows the gift and redeems it on the click,
  never from opening the link (`link.rs`, `gift.rs`). A gift code drops the
  dashes that may group it, as Discord's client reads it. A gift that needs
  a payment source, or is from a promotion, offers its link in the browser
  instead, since only Discord redeems those. A dialog closed while its gift
  is redeeming and opened again shows it still redeeming, and Discord's
  answer. The same reader takes web, `discord://` and `backcord://` links
  handed to a start. Only Discord's own hosts and snowflake ids match, so a
  look-alike stays an ordinary web link. Discord pages BACKCORD has no screen for, such
  as the shop and server templates, still open in the browser, as does a
  link BACKCORD can't show: to a server the account isn't in, or any while
  Discord is offline (`AppState::opens_discord_route`).
- An authorization link (`/oauth2/authorize`) shows what the application
  asks for, in the words of Discord's page, and authorizes it only on the
  click, in the server picked (`link.rs`, `oauth.rs`). A red line warns of
  the `rpc` scope, which controls the Discord client, and of a bot asking
  for Administrator; a bot's permissions no role switch names count as
  "N more". A link that locks its server shows that server and can't be
  moved to another: if the account can't add apps there, the dialog says so
  and offers no Authorize. Like Discord's client, BACKCORD sends only the
  fields it read (`client_id`, `scope`, `response_type`, `redirect_uri`,
  `state`, `nonce`, the PKCE pair, `integration_type`), rebuilt into each
  query, with the server and permissions in the body; a link naming one of
  them twice opens in the browser, as do links without scopes (install
  links, whose scopes Discord's page reads from the application), links
  asking for `webhook.incoming` (which needs a channel picked) and links
  with a scope BACKCORD can't describe. Afterwards BACKCORD goes where
  Discord's answer (`location`) says: a page of Discord's own ends the
  dialog at "Authorized", a web page opens in the browser, and any other
  address, such as an app's `myapp://`, is shown to copy and never opened,
  as no link in a message starts another program (`links::openable`).
- Animated GIFs, APNGs and animated WebPs play, in messages, as stickers and in
  the image viewer. The media proxy keeps GIFs as GIFs; other pictures come as
  WebP, a still PNG without loss (`quality=lossless`; its preview in a
  message compressed with Smaller pictures on disk on, off unless turned on,
  while the viewer's stays without loss), and otherwise asked for
  with `animated=true` as Discord's client does, so an animated
  one, such as vxtwitter's AVIF GIFs, stays animated rather than turning into
  its first frame. An animation keeps its first frame in memory, and its file
  in `discord-media/`, or in memory when it isn't kept there, as one over 8
  MB isn't. Its frames decode a few ahead of the one showing, the next
  pass's first ones before this pass ends, on threads all
  moving pictures share, reading the file; out of view it rests at its frame for up
  to 30 seconds, so scrolled back to it goes on. Decoded whole, a few seconds of a GIF take tens
  of megabytes, so only a small one is kept to replay: 1 MiB as drawn, or 4 MiB of
  what changes from frame to frame. Frames of
  10 ms or less play at 100 ms, as browsers do; any other keeps its own time, and
  a redraw that comes late skips to the frame due rather than play slower. Tenor
  and Giphy links arrive as MP4 "gifv" embeds, which play the same way, silent
  and looping, from the proxy's copy of the MP4 (`video.proxy_url`), as do
  Imgur's `.gifv` links, a GIF's video with no still its own first frame: up to a
  minute of it, decoded by the FFmpeg, libvpx and dav1d inside libwebrtc
  (`native/video.c`). One that can't be decoded shows its still picture. It's
  named and saved as its video, not its picture.
- Attached videos show their poster, which the media proxy makes from the
  first frame (`proxy_url?format=webp`), with a play button, or black when
  Discord gave the file no size; they play in
  place, with sound, under a bar to pause, go back or ahead 10 seconds
  (Discord's Rewind 10 seconds and Skip ahead 10 seconds), move through
  them, change the speed (Playback speed: 1x, 1.25x, 1.5x, 2x, 0.5x,
  0.75x, around), mute (the wheel over the button or its slider turns the
  volume 5%) and show them full screen. At another speed the worker's
  clock runs that much faster or slower and the sound keeps its pitch,
  stretched as a voice message's is (`Control::Speed`); the next video
  starts at 1x. A narrow cell leaves out the speed, then rewind and skip,
  then the time. The window minimized or closed to the tray pauses the
  video playing, and "Video paused because the window is not visible"
  shows over it until it plays again. Full screen, as the image viewer shows a picture, the
  video is enlarged to fit the window with its bar under it. Its keys are
  Discord's player's, full screen and in its cell while the pointer is on it
  (and no field has the keys): Space or K plays or pauses it, Left and Right
  move five seconds, Up and Down turn the volume 5%, M mutes or unmutes it,
  F shows it full screen or brings it back, as Escape does. A right click on it offers Save Video, Copy Link and Open Link. The worker draws its pictures at the size they show: playing,
  the next ones come at a new size; paused, the one showing is redrawn,
  which moving back to it would hold up while playing. MP4, MOV, M4V, WebM
  and MKV play, with H264, VP8, VP9 or AV1 pictures in 4:2:0, 4:2:2 or 4:4:4 at
  8 or 10 bits, or 4:2:0 at 12, and AAC, Opus, MP3, Vorbis or FLAC sound
  (of 1 to 768 kHz, as any sound file: one that claims less would take
  gigabytes resampled);
  HEVC (H.265), which iPhones record, plays at 8 or 10 bits where BACKCORD
  builds FFmpeg's HEVC decoder for Go Live (`vendor/ffmpeg-src`, Linux and
  Windows on x86-64): libwebrtc's FFmpeg reads the file and `native/hevc.c`
  decodes its pictures, with the file's `hvcC`, or each clip's own in a file
  of joined clips. Elsewhere it says there's
  no decoder. What an edit list trims off a video's start is decoded for the
  pictures after it, but never shows. A damaged packet is skipped, whatever
  the codec. A file is a video by its `content_type` (`video/mp4`,
  `video/quicktime`, `video/webm`, `video/x-matroska`, `video/x-m4v`),
  or, typed as nothing or `application/octet-stream`, by its name's
  `.mp4`, `.m4v`, `.mov`, `.webm` or `.mkv`
  (`message::plays_as_video`); others, such as an AVI, show as files, as in
  Discord's app.
  One that can't play says why over its poster, in Discord's player's
  words (`video::Unplayable`, from what `native/video.c` found opening
  it): "This video file looks damaged" when its headers can't be read;
  "This video can't play on this device" with "This device has no decoder
  for HEVC (H.265) video." (or another codec's name), or for pictures
  larger or in a form BACKCORD can't show; "This video couldn't be played"
  with "The H.264 decoder failed on it. Try again, or download it." when
  the decoder fails before a first picture. Under it Download saves the
  file and Open in Browser opens its link, as Discord's player offers when
  it can't play one; a click elsewhere on it tries again. A
  download that fails says so instead: "BACKCORD couldn't download this
  video."
  A video filmed on its side stands upright, turned as its file says
  (`native/video.c`); one its file says to mirror isn't mirrored. An HDR video,
  as recent phones film (PQ or HLG), is drawn for an ordinary screen: its
  brightness, up to 1000 nits with white at 203, is pressed into the screen's,
  and its BT.2020 colours become BT.709's.
  Dragging along the bar shows the keyframe before each place at once, while
  the picture there is decoded; a single click waits for the picture itself.
  A WebM's transparency shows, at 8 bits: it's a second video, in each block's
  BlockAdditional, whose brightness is the picture's alpha, which
  `native/video.c` decodes with a second libvpx decoder when a packet has one.
  The file downloads into `discord-videos/` beside the account file, and
  plays as it arrives. It downloads in parts, with HTTP Range requests, as
  a browser plays a video (`playback.rs`): from its start, and from any byte
  the worker waits for more than 1 MB past the part arriving, which the
  worker reports (`Report::Needs`) and is told of as bytes arrive
  (`Control::Arrived`). An MP4 whose index comes after its pictures, as OBS
  and many recorders write them, so opens once its last bytes arrive rather
  than the whole file, asked for as soon as the boxes in its first 4 KB say
  where they are (`played::index_at`), and moving ahead plays from there; the
  gaps fill in after. A part asked for where the worker waited runs at least 1 MB before
  another wait moves the download. A server that ignores ranges sends the
  whole file, which then downloads from its start as it comes. A part that
  fails, or brings nothing for 10 seconds, is asked for again from where it
  stopped, up to five times in a row, waiting half a second and then twice as
  long each time; a file Discord refuses, or a 429, isn't asked for again. An
  attachment's link that ran out (its `ex`), or that Discord answers is gone,
  is renewed once (`discord_text/link.rs`, `POST
  /attachments/refresh-urls`), as it is to save, copy, view or preview the
  file. A preview whose link ran out and that isn't on disk is asked for
  anew before it downloads, those that come on screen within 40 ms in one
  request of 50 at most, and the last 512 signatures given are kept in
  memory, by file, for its other links. Opening, copying or searching a
  picture's link, a link's Open Link and Copy Link, and a click on a link,
  masked or not, take a new one too when it ran out
  (`links::use_link`, `Action::AttachmentLink`), waiting 5 seconds at most
  before the old one is used. Saving an attachment streams it to disk, 500 MB at most, beside the
  file chosen, which changes only once all of it came. The video stops when its channel, or its
  thread beside the channel, closes; its file stays (`played.rs`), so
  playing it again downloads only what's missing. The files of the last 64
  videos and sounds, 512 MB at most, are kept until BACKCORD closes, the least
  lately played going first; they're known by their links without the
  signature. After running out of what arrived, the clock waits for half a
  second of sound with a picture, or a full queue, so it doesn't stop again at
  once; pictures over 100 ms late aren't converted, three in a row at most.
  Pictures wait as their planes, 3 MB each at 1080p rather than the 8 MB of
  their pixels, and get their colours as they're shown, straight into the
  frame the window reads. The graphics card's planes are the ones that wait,
  not a copy, and a shown picture's room is the next one's. A picture of
  another kind (deeper than 8 bits, HDR, 4:2:2 or 4:4:4, transparent or
  turned) waits as its pixels.
  Sound at another rate than 48 kHz goes through a windowed sinc filter
  (`video_player::Resampler`). Sound plays on the
  call's speakers through `audio_io.rs`, on Linux and Windows. Over the
  mute button a slider sets how loud, as does the wheel; its travel is
  squared, so its middle sounds about half as loud. Turning it to nothing
  mutes, and unmuting brings back the level it had. The next video plays as
  loud, until BACKCORD closes.
- A voice message, a message flagged `IS_VOICE_MESSAGE` (`1 << 13`) whose
  only attachment is its Ogg Opus recording, shows as a pill instead of a file
  card, mixing Discord's phone and desktop players: a round button that plays
  or pauses it, its waveform as 32 round bars, and how long it plays. The
  bars come from the attachment's `waveform`, base64 of up to 256 loudness
  bytes, each bar the loudest of its stretch; the length from its
  `duration_secs`, in whole seconds rounded up, as Discord's client has it.
  Playing, the bars fill up to where it has played and the time counts down
  what's left of the recording, at any speed. The time keeps the width of
  its widest, so the pill doesn't change width as it counts. While the
  pointer is on the pill, or its volume is open, a speed button and a volume
  button show after the time; with animations off they always show. The
  speed button goes from 1x to 1.5x to
  2x and back. The volume button mutes and unmutes, keeping the volume to
  unmute to, as Discord's does; the pointer on it opens an upright slider
  over it, as Discord's desktop player has, from 0 to 100%, squared as a
  video's is. The slider stays while the pointer is on the button or on it,
  and goes once the pointer has left both; the wheel over it turns it 5%.
  Once pressed it takes the keys: Up and Down turn it 5%, Page Up and Page
  Down 20%, and Escape closes it. Moving it unmutes, and 0 mutes.
  All of them apply to the one playing at once and to the next, until
  BACKCORD closes. The recording, as a sound file sent, plays as it
  downloads, as a video does and by the same code
  (`playback::download`): from its first bytes, from wherever it's moved
  to before the rest arrives, and from disk when it was played lately. A
  voice message's length comes from its message, so its file's end isn't
  read for it first. It decodes a packet at a time on a thread of its own (`voice_message.rs`), is sped up
  at the same pitch by WSOLA, as FFmpeg's `atempo` does (BACKCORD's FFmpeg
  has no filters), and plays on the call's speakers through `audio_io.rs`,
  on Linux and Windows. One plays at a time: playing another stops it, as
  does closing its channel, or its thread beside the channel. Paused, it
  plays on from there; at its end it goes back to its start. Pressing the
  waveform moves it there, and it follows the pointer while held, as in
  Discord: playing, it pauses while held and plays on once let go; paused,
  it stays paused; another voice message waits there paused in place of the
  one playing. Moved, its thread seeks the
  recording 80 ms early, Opus's pre-roll, and leaves out what's before the
  time.
- Sending one, as Discord's apps do: `POST /channels/{id}/attachments` for
  its recording, `voice-message.ogg`, then `POST /channels/{id}/messages`
  flagged `IS_VOICE_MESSAGE`, with no content and that one attachment, its
  `duration_secs` and base64 `waveform` beside it
  (`Discord::send_voice_message`). It goes as a message with a file does
  otherwise, showing at once and offering Retry if it fails, as a reply when
  the composer holds one. BACKCORD offers it in DMs, and in channels where
  this account may attach files and send voice messages (`ChatRoom::voice_messages`);
  [the composer](../client/writing.md#voice-messages) records it.
- A message that finds no connection shows "Not sent yet" and goes by itself
  once there's one again (`Offline` in `discord_text/open_channel.rs`), for up
  to an hour, after which it shows as not sent, with Send again and Delete. It keeps its turn,
  so those written after it wait behind it and go in order; Cancel takes any
  of them out. Only a request nothing answered waits (`api::lost`): one Discord
  refused never goes again by itself. When the connection broke with the
  request on its way, or an answer came cut short, Discord may have it, so it
  goes again only within two minutes, under the same nonce, which
  `enforce_nonce` has Discord answer with the message it took; after that,
  also when the computer slept through the two minutes (`Offline::too_late`,
  by `clock::since_boot`, as Linux's `Instant` leaves the sleep out), it
  fails as one that may have been sent (`Sends::why_unanswered`). When it broke
  while files went, or their storage failed (a 5xx or 408), no message was
  posted (`Lost::Upload`): they go again, up to five times.
- A message to a channel not on screen, as a reply from a notification or a
  scheduled one, goes through that channel all the same
  (`Channels::sending_in`), in its order, and shows there on opening it. The
  application hears of every message not sent yet as that changes
  (`Event::Unsent`), and lists those of other conversations over the composer
  with Go to, Send again and Delete, or Cancel for one that still waits
  (no Send again for a server left;
  `unsent.rs`), each a line of plain text
  that names people, roles and channels as its own server does
  (`render::said_in`), as its notification does. A text behind one whose files
  are going, or that Send Queue holds, says "Goes after the message before
  it" and can be cancelled.
- What waits outlives quitting (`discord_text/waiting.rs`): a message with
  no connection, those behind it and one Send Queue holds back are kept in
  `discord-waiting.json`, encrypted for the login as the drafts are, as they
  start waiting. The next start shows them
  in their channels as "Not sent. BACKCORD closed before it went.", with Send
  again, Edit (a text) and Delete, and notifies once for each conversation.
  None goes by itself then: it could be hours later. When only the chat
  starts again in the same process (after a panic, or an account switched
  back to), those that never went wait on for the time they have left, and
  those that may have gone say so; each message is kept with a random id of
  the process that wrote it (`waiting::PROCESS`). Those that failed are
  kept too, with why, until Send again or Delete. A message is no longer in
  the file as one that never went before it goes to Discord; one that goes
  though the file couldn't be written is remembered (`waiting::WENT`), so a
  chat started again doesn't send it by itself. One that waited,
  lost its answer, is sent again, goes with files or has had no answer for half a second
  (`ANSWERED_WITHIN`) is there as "It may have been sent" while it's on its
  way, and any other is as BACKCORD closes or Windows signs out
  (`waiting::flush`), so a crash loses only one sent in the last half
  second, whose text the draft on disk mostly still has. Send again uses the
  nonce the message had, which Discord answers with the message it took for
  a few minutes; later it posts another, so the row says it may have been
  sent. A message that comes with that nonce takes the row away. Slash
  commands aren't kept, and scheduled messages are kept by their own list. Switching accounts leaves them to the account they're
  from. Of a message with files, the files' paths, sizes and times are kept,
  not copies: one changed or gone by then has the row say so. A pasted
  picture among them stays in its temporary folder (`waiting::waits_in`). Of several BACKCORDs on one
  folder, such as chat windows, the one holding `discord-waiting.lock` keeps
  them; the others' wait in memory, and a crash loses those.
- Markdown shows as Discord's client shows it. Bold, italics, underline,
  strikethrough, inline code, lists and links are runs of styled text
  (`crates/backcord-iced/src/markdown.rs`; a bio has no lists, headings or
  subtext, see [people](people.md)), read by
  Discord's own rules, not CommonMark's (`markdown/inline.rs`): styles open
  and close inside words, `*like this *` is italic, of two styles that open
  together the longer wins, and what doesn't close shows as typed. A list is
  lines of `- `, `* ` or `1. `, two spaces more nest one, and its first item
  says whether it's numbered. A masked link shows as typed when its text
  holds an address or a mention or is blank, or when it goes anywhere but to
  a web page. The underscores in a custom emoji's name are none of it,
  `:__:` and `:_name_:` too (`parse_among`), nor in the plain text of quotes
  and notifications (`chat::held_names`), where a name's own marks are
  escaped (`Names::render`). A tag in code, or after a backslash, shows as typed
  (`read_tags` in `backcord-discord/src/message/text.rs`). Headings (`#` to `###`),
  subtext (`-# `), quotes (`> ` lines, or `>>> ` and the rest) and code fenced
  by three backticks are blocks that `blocks.rs` in `backcord-core` splits out
  by Discord's rules, read from its web client, before anything else changes
  the text. Each is then drawn apart, spaced as Discord's client spaces them,
  with its mentions, emoji and spoilers. Code shows as typed, in the system's
  monospace font, without highlighting; inline code at 85% of the size of the
  text it's in, in a box with a thin edge whose sides' room moves the text by
  it (`Ctx::laid_runs`) and is no part of what's copied (`Piece::pads`).
  Spaces where a line wraps all hang at its end, so the next starts at the
  left; those after a written line break stay. Discord shows headings and lists only
  in messages from 22 March 2023; BACKCORD shows them in older ones too. Rules
  (`---`) and lines under a line (`===`), which Discord doesn't have, show as
  typed. Embeds' descriptions and field values, pinned messages and search
  results show blocks too, a found message's up to 8 lines each. A reply's
  quote of the message above shows it on one line. A quote's and a
  notification's plain text keeps as typed what only CommonMark would read:
  `<tags>`, `&amp;`, a `---` line, under a line of text too, a line such as
  `[news]: https://a.example` and the shrug's arm
  (`plain_pieces` and `held` in `backcord-core/src/chat/text.rs`). Texts kept apart from the
  timeline as Discord sent them (the message log, Backy's history, Channel
  Preview, the data package's found messages) show their emoji, mentions and
  times by name too (`Application::written`).
- Spoilers, `||like this||`, show under an opaque cover that a click lifts.
  A covered run is drawn blank on a ground of its own colour, with a link to
  `backcord:spoiler/{item}/{n}` that the click follows
  (`Ctx::run_span` in `crates/backcord-iced/src/markdown.rs`). Selected while
  covered, however little of it, it copies whole as written, `||` included
  (`Part::stand_ins`). A spoiler in
  a reply, a forward's or a deletion's dialog
  or a notification reads "(spoiler)". Attachments named `SPOILER_...` or
  flagged as spoilers, and pictures linked inside a spoiler, show blurred with
  a "Spoiler" label until clicked; a file's card hides whole under one. Revealing lasts while BACKCORD runs. Media
  Discord marked as sensitive (`flags` of an attachment, an embed or an
  embed's media: 1 << 4 explicit, 1 << 6 gore, 1 << 7 self-harm;
  `message::Sensitive`) is covered or blocked as the account's own filters say
  (`AppState::redaction`, or `redaction_in` for one from another
  conversation, see [people](people.md)): "Sensitive" until clicked,
  or "Blocked", which no click lifts. One's own is never covered. The eye
  on a file waiting in the composer marks it as a spoiler, which blurs its
  thumbnail; BACKCORD uploads it as `SPOILER_` and its name, as Discord's client
  does. Matrix has no spoiler for a file, so its rooms don't offer the eye.
  Sending, an emoticon typed as a word of its own (`:)`, `<3`, `;P`...)
  goes as its emoji, outside code, as Discord's "Automatically convert
  emoticons in your messages to emoji" does (`backcord-core/src/emoticons.rs`,
  Discord's emoji shortcuts). It follows the account's own setting,
  `text_and_images.convert_emoticons` in its settings protobuf (on unless
  turned off), read as it changes; BACKCORD doesn't write it.
  What goes is trimmed, and shows at once as the message that will come
  back: the same renderer lays it out (`OpenChannel::publish`), with its
  emoji, times, name style and silent mark. An edit starts from the text as
  sent (`AppState::as_typed`): a time as its tag, and a mention no name finds
  as its tag too, so saving keeps both.
  The pencil on a waiting file opens Discord's Modify Attachment: its
  Filename, which it's uploaded under, a picture's Description (Alt Text),
  up to 1,024 characters, and Mark as spoiler where the room has spoilers.
  The description goes as `description` beside the file's
  `uploaded_filename` in the message's `attachments`, as Discord's client
  sends it, and comes back on the attachment.
- An edit can take files off (`attachments` naming by `id` those kept) and
  add new ones (Add Attachments): they're uploaded first as a message's
  are, then `PATCH /channels/{c}/messages/{m}` sends `attachments` with
  the kept ids and, after them, the new ones as `{id, filename,
  uploaded_filename}` (`Discord::edit_adding`); if the edit fails, the
  uploads are deleted. Ten files at most, kept and added together.
- Custom emoji show as pictures: in messages, as reactions and in the emoji
  picker, which lists them by server after the frequently used ones, the open
  server's first. In a message each is a run of its own in the text
  (`markdown::with_emoji`), which keeps the picture's room on the line, so
  the text wraps and selects round it, and the picture is drawn there; a copy
  gives back its `:name:`. A message's Unicode emoji are text, drawn from
  Twemoji's pictures. They need no font at runtime:
  `crates/backcord-iced/build.rs` makes one colour bitmap (CBDT) font of all
  of them (`emoji_font_tables.rs`), which the program carries and every text
  falls back to after DM Sans, so an emoji is as cheap as a letter. An
  emoji of one character answers to its own code point, so text that keeps
  it as typed, as the composer's draft does, draws Twemoji's picture too,
  and a sequence, such as a flag or a skin tone, is joined into its one
  picture by the font's ligatures. A
  `:shortcode:` sent without taking its completion goes out as its emoji, as
  from Discord's client, and one that comes unexpanded draws as it. A
  picture is 22px in the 16px text, and 48px in the large text a message of
  emoji alone shows (its custom ones are asked for at 128px rather than 64
  where the display's scale passes 1.25): up to 30, none styled, quoted, escaped or in a list. Each bitmap has a transparent margin, so a picture that
  reaches its edge keeps its own fading edge when the renderer scales it.
  A click on an emoji, custom or Unicode, opens its card: its name
  between colons, a line saying what it is, and, for a server's, the server it
  is from, which opens on a click. `GET /guilds/{guild.id}/preview` says how
  many of the server's members are online and whether Discover lists it, so
  the card shows "3,999 Online" beside "Discoverable Server". It is asked
  for once for each server and kept; until it answers the count is left out,
  and the note follows whether BACKCORD has the server as a Community. An
  emoji of a server that can't be reached, one this account never joined or
  one that's gone, draws no server: its card says it is from a server that is
  either invite-only or unavailable, as Discord's does. The card
  follows the emoji through a link on its run
  (`backcord:emoji/` and the emoji's code points, or `c/`
  and a custom emoji's id), as a mention follows its own.
  The picker, suggestions and reaction buttons show the picture itself; a
  quiet square holds each place until its picture arrives. A message of only
  emoji, up to 30, shows them large, as Discord does. Without Nitro, the
  picker offers only the open server's emoji, none animated, and sending
  turns `:name:` into Discord's `<:name:id>` only for those; Fake Nitro
  sends the others as links to their pictures ([Fake Nitro](#fake-nitro)).
- The emoji picker's Favorites and the start of its Frequently used are the
  account's own, as every Discord client of it shows them: `favorite_emojis`,
  `emoji_frecency` and, for a reaction's picker, `emoji_reaction_frecency` in
  `FrecencyUserSettings`, the second settings protobuf. They come with the
  favourite GIFs' request when Discord connects, and through
  USER_SETTINGS_PROTO_UPDATE, where a partial update's missing field keeps what
  BACKCORD had. They're ranked when they come, as Discord's client ranks them
  (`rank_emojis`, the top 42), which weighs a use by its age otherwise than a
  place's. This computer's reaction counts follow them. The settings name a
  custom emoji by its id, shown greyed if it's locked here and not at all if
  the account has left its server, and a Unicode emoji by Discord's name, such
  as `slight_smile`; `crates/backcord-core/src/emoji/names.rs`, which
  `scripts/discord-emoji-names` writes from emojibase-data (MIT, whose licence
  packages carry), holds those that differ from GitHub's shortcodes, which the
  `emojis` crate knows. A flag comes from its country's two letters. BACKCORD
  doesn't change them yet.
- Stickers show as pictures 160px square, as Discord draws them, whatever size
  their picture came at: the 160px one the CDN gives, decoded at that size
  rather than the timeline's preview. PNG and APNG stickers come from the CDN
  and GIF ones from the media proxy. Lottie stickers render locally from the
  CDN's JSON with ThorVG, one frame at a time, and follow the same animation
  playback setting as GIF stickers. Only a Lottie sticker's address
  (`ready::lottie_sticker`) decodes as Lottie; other pictures never reach
  ThorVG's parser, whatever their bytes.
- Messages from people this account blocked show collapsed as "Blocked
  message", which "Show it" opens, and they don't notify or show typing.
  BACKCORD learns the blocked from READY's relationships (type 2) and keeps them
  current from RELATIONSHIP_ADD and RELATIONSHIP_REMOVE.
- A reply's quoted line jumps to the original and highlights it for a
  moment, as described under [jumping to a message](#jumping-to-a-message).
  It says the original was deleted when `referenced_message` is `null`,
  and once the original is deleted while the channel is open, unless Message
  Logger keeps it (`OpenChannel::stop_quoting`); it jumps nowhere then. A message without the field, such as the update that brings a
  link's preview, didn't look the original up, so an update keeps the quote
  it had. A reply never seen with it looks the original up once it's on
  screen: from the messages loaded, or else with
  `GET /channels/{id}/messages?limit=1&around={id}`, as Discord's client
  does, since user accounts can't ask for one message by its id. Any other
  message in the answer means the original is gone. Replies ask one after
  another, with one request for an original at a time; if Discord doesn't
  answer, the line says it couldn't be loaded and still jumps there, and asks
  again once the connection is back or the next time the channel opens. So
  does a forward's original whose author got no answer; one Discord refused
  isn't asked for again.
  The quote reads "@Name" in the author's role colour
  (`Reply.color`, from the member's roles when the original is known), in
  regular weight, before 13px text in the secondary colour, with any custom emoji
  in its first line shown inline at 16px (falling back to `:name:` until loaded).
- A picture in a message sits straight on the message background: a
  transparent PNG or GIF shows no backdrop, as in Discord. Only the
  loading skeleton draws a fill.
- The context menus (channel, server, member and message) use Discord's
  shades (`menu`, `menu_line` and `danger_text` of the kit's `Theme`), a
  255px minimum width (224px for a message's), icons only on the rows
  Discord gives them, and a greyed
  "Mark as read" first row when there is nothing to read.
- Desktop notifications follow the person's Discord settings: each channel's,
  category's or server's level (every message, mentions only or nothing),
  falling back to the server's default, with mutes leaving only mentions. DMs
  notify unless muted; message requests and spam don't. Apps' answers to
  slash commands and context menu commands notify as people's messages do;
  notices (joins, pins, calls, boosts and the rest below) don't. A message carrying an activity invite
  (its `activity` type 1, 3 or 5 and its `application`'s name, or an
  `activity_instance`) notifies in Discord's words for it, such as "{user}
  invited you to play {game}". A message Discord refuses to send notifies
  "Your message failed to send!" (`Event::SendFailed`). Nothing notifies
  while the account's status is Do Not Disturb. They show while BACKCORD
  isn't in front, titled with who wrote where, and clicking one opens the
  conversation. On Linux they go to the freedesktop notification service; on
  Windows they're toasts ([Windows](../windows-beta.md#notifications-on-windows)).
  Each also plays BACKCORD's message sound, or its mention sound, unless it's in
  the conversation in front; see [voice](../voice.md#sounds).
- The notification plug-ins, kept on this device alone and unknown to
  Discord (`backcord_discord::notify_rules`, set from Settings > Plugins
  and the menus; each off unless turned on), decide in
  `Tracker::verdict`, which `Live::Notify` carries on as its `verdict`:
  - Message Notifier: every message from someone listed notifies, whatever
    the server's, channel's or DM's mute and level.
  - Silence Users: someone listed never notifies, and their messages and
    mentions neither count as mentions nor make a read channel or DM unread
    (`Unreads` remembers such a channel as read but for them, so this holds
    across restarts), though their messages show as anyone's; opening the
    channel still marks it read on Discord, which never learns that they
    were silenced, so Discord's other clients show them unread.
  - One Ping per DM lets a DM, a group DM or both notify only for the first
    message after it was read: while it's unread, the rest wait, except
    mentions of this account (unless turned off) and messages from the
    people it leaves out.
  - Bypass Do Not Disturb: while the status is Do Not Disturb, messages
    from the people, in the channels (a thread by its channel too) and DMs,
    or in the servers listed still notify as the account's settings say,
    and the core lets them through (`Told::bypass`).
  - Keyword Notify: a message (not a bot's or webhook's, nor this
    account's, unless chosen) in a server not left out that says one of
    its words, whole and in any case unless Match case, or matches its
    regular expression (the `regex` crate, 1 MB at most compiled)
    notifies as a mention, whatever the mute and level. Each is listed in
    the core's `keyword_hits` (the newest 100 since BACKCORD started), the
    inbox's Keywords, even when nothing notifies, as in Do Not Disturb
    (`Told::quiet`).
  - Anti Ping: in servers, a mention notifies only where every message
    does, and then as a message, not a mention, unless the server or its
    author is let through; the server's channels count only the mentions
    let through (`Unreads::channel`), from the next change to them. DMs
    stay as they are.
  - Mute Topics (`quiet_topics.rs`; the window's half is `mute_topics.rs`):
    a conversation, which is a message and the replies under it, however
    deep, and the thread it started, is quiet until its end; and so are a
    chat's messages (its threads' too) that say one of the words muted there,
    whole and in any case. A forum post's first message mutes itself and its
    replies, not the post. A message that writes this account's mention, one
    of its roles' or @everyone, where the server's settings don't suppress
    them, still notifies unless chosen otherwise, but a reply's ping doesn't;
    Message Notifier and Keyword Notify win over it. One Ping per DM tells of
    the first message not muted, though those muted before it left the DM
    unread (`all_quieted`). Nothing changes in what
    shows or counts as unread. Discord marks no topic on a message, so one
    sent without Reply and without the words notifies as ever. Replies are
    followed as they come, 500 to a conversation, in memory alone, so after
    a restart only those to its first message, and to replies seen since,
    are known. No timer waits for an end: it's compared as messages come, and
    one more than a day off (a clock put back) is over too.

  Blocked people, message requests and spam come first: nobody notifies
  through them. Nor does a message sent with `@silent` (flag `1 << 12`)
  notify, though it counts as unread. Quiet Hours is the window's: see
  [settings](../client/settings.md).
- Discord's notices, the message types other than people's and apps'
  messages, show in Discord's words (`message::notice_of`, by the types and
  their wording on docs.discord.food and in Discord's client): someone added
  to or removed from a group or thread (1, 2; the person in `mentions`, a
  link to their card; one who removed themself "left the group."), calls (3,
  "You missed a call from {} that lasted {}." for a call neither started
  nor joined by this account, by `call.participants`), a group's or thread's
  new name and a group's new icon (4, 5), pins (6), joins (7, one of
  Discord's thirteen greetings, by the `timestamp`'s milliseconds modulo
  13), boosts (8 to 11, "{} has achieved Level 1!" with the server's name for 9 to 11, and
  the count in `content`), a followed announcement channel (12), Server
  Discovery's notices (14 to 17, without an author's name), threads (18),
  AutoMod's alert (24: "AutoMod flagged a message from {}. Rule: {}", with
  the words flagged, its embed's description, in a card; its other fields
  don't show; an `auto_moderation_notification` embed is AutoMod's word of a
  raid or its activity alerts instead), role subscriptions (25, from `role_subscription_data`), a
  Stage's start, end, speaker, raised hand and topic (27 to 31, the topic
  in `content`), an app upgraded to premium (32), security actions on and
  off, raids and false alarms (36 to 39, the end of the security actions in
  `content`), a server product bought (44, from `purchase_notification`),
  closed polls (46: the question, which leads to the poll, and a card with
  the winning answer, its share and votes, or that nobody won, and View Poll,
  from its embed's fields, `message::poll_closed`), join requests (52 to 54,
  without who applied, whom only the request names), HD streaming (55),
  reports to moderators resolved (58 to 62), an invite to a group Nitro
  subscription (64), a voice hangout (65) and an accepted friend request (67).
  An invite reminder (22) and a thread whose first message is gone (21) have
  no author's name. Discord's types shown as their content (26, 35, 40, 42,
  47, 49) show as messages, and so does a gift (41), as the link in its
  embed. A Nitro promotion (48), what Discord's client only makes for itself
  (50, 51, 66) and types it documents no form for (68) don't show. Discord
  keeps notices of who came and went, calls and renames in a group (1 to 5),
  a thread's first message (21), and Nitro referrals and group invites (35,
  64), which offer no Delete. A thread's notices say "thread" where a group's say "group", and
  "changed the channel name" for its new name.
- Mentions in messages are links on a light fill, in the role's colour for a
  role and the theme's mention colour for anyone else, as Discord shows them:
  a person's mention is not in their role's colour, though their name in a
  message and in the suggestions is. A person's opens their profile
  card beside the mention, and a role's lists the members BACKCORD has seen with it (from member lists, messages
  and member requests), each opening their card in turn.
- Typing `@` suggests who to mention: the channel's listed members, those who
  wrote lately, and server members a search by name finds (the gateway's
  member request with a query, as Discord's client does), matched without
  regard to accents or fancy letters, names that start with it before those
  that hold it, and of those alike whoever wrote last first
  (`AppState::mention_suggestions`; the list worked out to know whether to
  search is the one the window shows); then the roles
  anyone may mention, and every role with @everyone and @here for those
  allowed to mention everyone. Sending turns each `@Name` into Discord's
  `<@id>` or `<@&id>`.
- Typing `#` in a server channel suggests the server's text and voice
  channels this account can see, in Discord's order, under CHANNELS, voice
  channels with a speaker. Sending turns each `#name` into Discord's `<#id>`;
  of channels whose names differ only in case, the one written so, and of two
  written alike, the first listed. A `<#id>` of a channel in the message's
  server shows as a mention, and clicking it opens the channel, a voice
  channel's chat without joining its call. Any other shows as
  `#unknown`, a role the server doesn't have as `@unknown-role`, and someone
  unknown as the `<@id>` it is, as in Discord's client. In a server, those
  the open channel's messages, embeds and topic name with no name known are
  asked of the gateway once a run, up to 100 at a time
  (`service/unnamed.rs`), and show by name once it answers; someone who
  isn't in the server stays an id. Those Discord refuses or holds back
  (RATE_LIMITED) are asked for once its wait ends, a hundred a second and
  up to 1000 kept, as are the authors of messages loaded meanwhile.
- Who else is typing shows above the composer, for ten seconds after Discord
  last said so or until their message arrives. Writing tells Discord Alice is
  typing, at most every eight seconds, unless a setting turns it off.
- **Custom typing indicators.** Discord's Nitro perk (beta since October
  2026, set from its mobile app; the desktop client's canary has it too):
  someone typing alone shows their own line,
  "Sam is yapping...", with their three emojis in place of the dots, moving as
  they chose (Pulse, Ring or Wave). It comes as `typing_indicator_style` with
  each `TYPING_START` and on user objects, as Discord's protobuf
  `UserData.UserTypingIndicatorStyle` has it: `emojis` (`custom_emoji_id`
  with `animated`, or `unicode_emoji`), `animation` (0 none, 1 pulse, 2
  ring, 3 wave) and `typing_suggestion`, an index into Discord's words
  (typing, yapping, venting, oversharing, barking, babbling, daydreaming,
  meowing, purring, chirping, keysmashing, thinking, squeaking); one Discord
  adds later reads as "typing" (`backcord_discord::typing_style`). As in
  Discord's client, the emojis show only when there are three, and anyone
  else typing too brings the plain line back. A custom emoji from a server
  this account isn't in shows by its picture from Discord's CDN. In a server,
  one from another server shows only where its owner may use external emojis
  in the channel (a thread's, its parent's); without, the line keeps its word
  and drops the emojis, as the desktop client's `TYPING_INDICATOR` emoji check
  does (`Server::hide_external_typing_emojis`). The lines, in English and
  Italian, are Discord's own ("sta ciarlando...", "si sta sfogando...",
  "sta premendo tasti a caso..."), from its client's strings. The account's
  own comes with READY's and USER_UPDATE's user (`Account::typing_style`).
- Clicking the account's avatar or name, bottom left, opens a menu of Online,
  Idle, Do Not Disturb and Invisible, as in Discord. BACKCORD saves the choice in
  the settings below and sends it with opcode 3. Do Not Disturb holds back
  BACKCORD's message notifications. Closing BACKCORD takes the person offline, like
  closing the Discord app.
- The same menu ends with Edit Profile, which opens the [main profile's
  editor](people.md#editing-ones-main-profile), as Edit profile in My account does.
- The custom status shows under the account's name. "Change custom status" in
  that menu, or "Set a custom status" in My account, sets it: an emoji from the
  picker, words, and when it clears (never, 30 minutes, an hour, four hours,
  or at midnight). Discord keeps it in the account's settings, a protobuf
  (`PreloadedUserSettings`, field 11), which arrive in READY as
  `user_settings_proto` and change in USER_SETTINGS_PROTO_UPDATE. BACKCORD reads
  only the status and custom status from it, and changes either with `PATCH
  /users/@me/settings-proto/1`, whose body sets nothing else. Discord resets
  what such a body leaves out of a top-level field, so each change of the
  status, the custom status or [game sharing](people.md#game-detection)
  sends the whole `StatusSettings` with the one field changed, fields
  BACKCORD doesn't know included: a new custom status keeps Do Not Disturb.
  As in Discord's client, a change starts from the `StatusSettings` READY
  or the last update brought, never from a GET, and joins the changes still
  on their way, each PATCH carrying all of them, so changes made quickly
  keep the order they were made in. A new status drops the old one's
  `status_expires_at_ms`, so it stays until changed, unless it's chosen
  for a while (For 15 Minutes to For 3 Days, as in Discord), which sets
  `status_expires_at_ms` to its end; when that comes, the session shows
  Online and writes it back to the settings, as Discord's client does,
  including when BACKCORD starts after the end. It sets
  `status_created_at_ms` to now, or keeps it for the same status; a new
  custom status says when it was set in its `created_at_ms`. A cleared one
  is left out, and an update whose `status` has no custom status clears it,
  as when another device clears it or it runs out there. Each session shows the status to others itself, so BACKCORD sends it with
  opcode 3 once connected, whenever the settings change, and clears it when
  it ends. The settings don't say whether its custom emoji moves, so
  `Tracker::own_custom` looks it up among the servers' emoji and the
  presence says so, or everyone else would see it still. A custom emoji in a
  status needs Nitro.

## Bots' buttons, menus and forms

A bot's buttons and select menus under its message work in the timeline and
in a thread, and the form (modal) a bot opens shows as a dialog. Each sends
`POST /interactions` from the linked account's gateway session, as Discord's
client does (docs.discord.food, "Receiving and Responding"): type 3 for a
button or a pick in a menu, with the message, its flags and the control's
`custom_id`, and type 5 for a form submitted, with the form's id and what was
entered. Discord answers 204, then tells over the gateway, by the nonce the
request carried, that the app answered (INTERACTION_SUCCESS), failed
(INTERACTION_FAILURE) or opened a form (INTERACTION_MODAL_CREATE). Only a
click or a submit sends one, and none is sent again on its own.

- A message's controls wait while one of them waits for its bot, and only
  that message's, as Discord's client queues one interaction a message;
  another bot's message can still be used. The gateway's word, by nonce,
  ends the wait. Once Discord took the request, BACKCORD waits 15 seconds
  for it, which a reconnect can lose; with none, the bot "did not respond",
  in Discord's words. Discord itself fails a bot after 3 s.
- A failure says why under the message's controls, as Discord's client
  does: "This interaction failed", "The application did not respond" for a
  bot that didn't answer in time, or "Slow down! You're clicking too fast."
  when Discord refused the request for that (429). The line stays until the
  channel changes or a control of that message is used again. Another
  refusal says "This interaction failed"; a request that couldn't be sent
  gives BACKCORD's reason.
- The app a control names is the message's `application_id`, or else its
  author's id, which a bot's user shares with its app, as Discord's client
  sends it; BACKCORD asks nothing more just to send a click. A menu's picks
  go as `values`, with the menu's kind as `type` beside them.
- A button's emoji (`emoji`, a partial emoji) shows before its label, and a
  menu's box shows its picks with theirs: a custom one by its picture from
  Discord's CDN (`emojis/{id}`, animated when it says so), a Unicode one
  drawn from Twemoji. A row's buttons go on to more lines when they don't
  fit, as Discord's client wraps them.
- A select menu opens as a dropdown under itself, above when there's no room
  below, with each option's emoji and description. A menu of one option
  sends the option clicked at once, and closes; clicking the one it already
  has only closes it. A menu of several sends when it closes, by a click
  outside or Escape, and only if what's picked changed and is as many as it
  takes. Menus of people, roles and channels have a search field.
- `INTERACTION_MODAL_CREATE` opens the app's form wherever BACKCORD is, since
  Discord sends it only to the session that asked, even after its control
  stopped waiting; when it leaves out the server, the control's room, or
  else the form's channel, gives it. A form shows its text (TEXT_DISPLAY, as
  Markdown, as a message's, sent back as `{"type": 10}` alone, as Discord's
  client does), text inputs, select menus (the same dropdown,
  taking what's picked rather than sending it), radio groups (RADIO_GROUP,
  sent as `value`), checkbox groups (CHECKBOX_GROUP, as `values`), checkboxes
  (CHECKBOX, a `value` of true or false) and file uploads (FILE_UPLOAD), each
  with its label's description. A file upload's files are uploaded first, as
  a command's are (see "Sending apps' commands"), `data.attachments` naming
  each by its place, and the upload's `values` holding those places as
  numbers. A radio group left alone goes as `"value": null`, as Discord's
  client sends it. A part BACKCORD can't fill shows as such,
  and the form can't be sent from BACKCORD; a form BACKCORD can't read at all
  says so. A form that fails, or isn't complete, stays open with what was
  entered and why, in the form, until something is changed: for a text too
  short or too long, how long it must be.
- The people, role, mentionable and channel menus offer the people, roles and
  channels BACKCORD knows, and searching people asks Discord for the server's
  members who match. Channel menus keep to the bot's channel types, visible
  categories included, and a default pick shows its name, or its id when the
  name isn't known. An optional single pick can be cleared.
- Link buttons open their address. A premium button says "Open Store" and
  opens the app's store's checkout for its SKU (see [App
  purchases](shop.md#app-purchases)), `{app}` the message's application, or
  the bot's own id when the message doesn't name one; a subscription opens
  the SKU's store page in the browser instead,
  `discord.com/application-directory/{app}/store/{sku}` (Discord's own docs,
  "Managing SKUs").
- Pictures in a gallery or beside a section are read by a screen reader by
  their alt text (`description`), as an attached picture's is.
- An app that answers with a web page in a window
  (INTERACTION_IFRAME_MODAL_CREATE) says to use Discord for it.
- BACKCORD doesn't unarchive a thread before a control in it is used, as
  Discord's client does, and doesn't count a bot's reply carrying the nonce
  as its answer; Discord sends `INTERACTION_SUCCESS` as well.
- An app's answer only this account sees (message flag EPHEMERAL, `1 << 6`)
  shows "Only you can see this · Dismiss message" under it, and can't be
  replied to, reacted to, pinned, deleted or forwarded. Discord sends it to
  this account's session alone, perhaps without `guild_id`, so it's placed in
  the server of its channel rather than taken for a DM's message, and it
  counts as neither unread nor read up to. Its channel's history never lists
  it: it stays until it's dismissed or BACKCORD closes, and it's never kept on
  disk. Dismiss message hides it for good without asking Discord, which has
  no endpoint for it.
- An answer still to come (flag LOADING, `1 << 7`) shows "{app} is
  thinking…" until Discord updates the message with the answer. Once the
  message is 15 minutes old it says "The application did not respond"
  instead, as Discord's client gives up then; a row already drawn changes
  when it's drawn again.

## Apps' commands

The commands apps offer come from Discord's application command indexes
(docs.discord.food, "Application Commands"): `GET
/guilds/{id}/application-command-index` in a server,
`/channels/{id}/application-command-index` in a one-to-one DM with a bot,
and `/users/@me/application-command-index` for the apps the account
installed for itself. As in Discord's client, no other DM's or group DM's
is asked for. They're merged in the place's order, then the account's; a
command in both is the account's copy, with its app as the place's index
has it. Each is fetched only once the person types `/` in the composer or
opens a message's or a person's menu there, never ahead, and kept until
Discord's client would count it out of date:

- every one asked for before a new gateway session (READY) began, one
  asked since being of the new session already, as the news may reach the
  kept indexes after the session's first use; every one after a gateway
  backlog that may have missed a change;
- a server's on GUILD_APPLICATION_COMMAND_INDEX_UPDATE naming a version
  other than the one kept, and with it the DMs with that server's apps'
  bots;
- the account's own on USER_APPLICATION_UPDATE or USER_APPLICATION_REMOVE.

APPLICATION_COMMAND_PERMISSIONS_UPDATE changes nothing, as in Discord's
client. Typing `/` again in the same server asks nothing. An index out of
date is fetched again on its next use, and the one kept is used if that
fails. One that couldn't be had isn't asked for again for 5 seconds, as
Discord's client waits; while Discord is still building one (202), it's
asked again 5 seconds later, up to three times. Up to 16 indexes are kept,
the one used longest ago going first. A DM's that Discord refuses leaves
the account's own. An index changing while an open picker shows it or
waits for it is asked for again. The window holds those of the rooms on
screen alone (`AppCommands`): one that comes late for another is let go.

A command is offered where the person may use it, step by step as Discord's
client decides:

- Its `contexts` take the place: a server's channel, the DM with its own
  app's bot (`bot_id`), or any other DM or group DM. A command without
  `contexts` goes in servers and in its bot's DM, unless its
  `dm_permission` is false.
- An age-restricted (`nsfw`) command shows only to an account Discord lets
  see age-restricted content (`nsfw_allowed`), and there only in an
  age-restricted channel (a thread takes its channel's), in a server marked
  explicit or age-restricted (`nsfw_level` 1 or 3), or in DMs when the
  account's settings offer such commands there (`view_nsfw_commands`).
- In a server, an owner or administrator may use every command, and so may
  the account on a command installed for it (from its own index, with
  `USER_INSTALL` among its `integration_types`). Otherwise a command of an
  app installed in the server needs View Channel, Use Application Commands
  and Send Messages in the channel (Send Messages in Threads in a thread).
  Then the channel's override, first the command's, then its app's: the
  channel's own (a thread takes its channel's), else all channels' (the
  server's id less one). Then the command's own override for this account,
  its roles (any allowed, else any denied) and @everyone, which decides;
  without one, the app's, which can only refuse. Last, the command's
  `default_member_permissions` must all be held; `"0"` leaves it to
  administrators. A timed-out member's permissions are those a timeout
  leaves, View Channel and Read Message History, so a server's commands go.

Message and user commands are for those menus (see "Apps" below); the
composer offers the slash commands:

- Typing `/` at the start of a channel's composer opens the picker over it,
  as Discord's does. It lists the slash commands the person may use there, a
  subcommand as its own row, as `config set`, in sections: Frequently Used,
  each app's in the index's order, then Built-In, a rail of their icons
  beside it. Typing narrows them to one list, the closest first: by a word
  of the name, a name with a subcommand's, as `config s`, or, last and from
  two letters on, the app's name. Up, Down, Page Up, Page Down and the
  pointer choose, Tab, Enter or a click picks, and Escape closes it until
  the `/` goes, also while it says the commands are coming or that none
  match. A command's whole name and a space picks it, as in Discord's
  client; what follows, as in a command pasted whole, goes to each option it
  names (`city: Rome room: 4`), or else to the first; text that names no
  command goes as a message. A command written whole before they came is picked as they do.
  Enter sends nothing while the room's commands are still coming,
  and Up doesn't edit the last message while the picker or a command is
  open.
- With nothing typed after the `/`, the five commands used most lately
  come first, and in their app's section too, as Discord's "Frequently
  Used": the account's
  `FrecencyUserSettings.application_command_frecency` (field 7 of the
  second settings protobuf, keyed by the command's id, which a subcommand's
  name or a server's id may follow; a command's keys count together),
  fetched the first time the picker opens, unless the start's read of the
  same settings has them (`frecency::Kept`), and followed in
  USER_SETTINGS_PROTO_UPDATE, ranked as places are. A command sent here
  counts at once, and the last 200 are kept on this device by account
  (`command_uses` in `layout.json`); BACKCORD doesn't write the counts back.
- A picked command shows on the composer's own line, after its app's icon and its name: a pill for each required
  option and each optional one added, then "+N more" for the rest: there the
  list offers them, by name as typed, and a name with a colon adds it. Enter
  runs the command from there while nothing is typed or lit. Each pill is as wide as its name, value and error up to the composer's width,
  wrapping onto more rows as needed, and the focused one's value is
  written inside it. Tab and Shift+Tab move
  between them, as do Left and Right past the value's ends and a click on a pill. Escape closes the list, the options
  to add too, then stops writing the command.
  Backspace in an empty option takes its file off, then an optional option
  itself, and goes to the one before; in the first it puts the command's name
  back to pick again. Each channel keeps the command half written in it while
  BACKCORD runs, up to 16.
  The `/word` typed to find it isn't kept as a draft, and neither is what an
  option holds: the room's draft is a message's only, waits behind the
  command (one written with the thread beside, say) and shows once it's gone.
  A draft starting with `/` is read again as its channel opens or as it comes
  from the disk, asking for the commands, so Enter doesn't post one written
  while they loaded. A thread or conversation beside has the same list, and a
  command of its own (`Action::CommandBeside`), which runs in that thread: both
  composers may hold one at once, and a thread's waits with it when it closes.
  One put whole in either while its commands load waits for them
  (`may_be_command`), and Enter asks for a list that isn't here
  (`send_from`); paths, built-in commands, Custom Commands and, offline or
  with the list refused, any text go. A new thread's first message is read
  the same way as the thread's timeline comes: one that may be a command
  stays in its composer. A message
  waiting behind a command another takes the place of (Use Command, Bot
  Commands) comes back once that one is picked, sent or deleted
  (`settle_behind`). A message
  that comes back to the composer (Undo Send, Edit on one that didn't go)
  takes its place. A name two apps share, with a space, picks the one
  listed first.
- An option with `choices` lists them, a boolean lists True and False, and
  user, role, mentionable and channel options list the people, roles and
  channels mentions would offer. A user or mentionable option asks Discord
  for the server's members named as typed, as a mention does, unless it
  already offers enough; a mention or id pasted in names one not listed. A
  channel option keeps to its `channel_types`, by each channel's own type,
  as the command was picked. An option with `autocomplete` lists the app's
  answer to what was typed (see below). A file option opens the file picker
  on Enter or a click, and takes one pasted, dropped or chosen with the +
  (of several the first, and a notice says so). A picture or video too large
  is made smaller first with Compress Large Files on, never split, a notice
  saying so meanwhile; it's dropped if the command was left or the option took
  another file by then. In a text option, people,
  roles and channels named and emoji go in Discord's form, as in a message.
- Discord leaves the checks to the client ("This validation is client-side
  only"), so Enter runs the command only when each option passes them:
  required options filled, whole numbers and numbers within `min_value` and
  `max_value`, text within `min_length` and `max_length`, a choice's name or
  a known person, role or channel. Until then each wrong pill says why in the
  theme's danger ink, its edge as any other's, and the first takes the
  composer. The wording is BACKCORD's; Discord's isn't
  documented.

### Built-in commands

Discord's own commands follow the apps' in the picker (as text is typed,
those of an equal fit), with Discord's
descriptions, each labelled "Built-In" where an app's name would be, and
the heading says BUILT-IN when only they fit: `/shrug`, `/tableflip`,
`/unflip`, `/tts`, `/me`, `/spoiler` and `/nick`
(`backcord_core::built_in`, application/slash.rs). `/nick` is offered in
a server's channel alone, `/tts` in DMs and where the account holds Send
TTS Messages in the channel. They're text, not interactions: picking one
writes its name and a space, which stays the composer's text, the picker
closed, while it starts with that name. Enter on one written out sends:

- `/shrug`, `/tableflip` and `/unflip`: what follows, a space and
  `¯\_(ツ)_/¯` (which Discord's Markdown shows whole, backslash and all),
  `(╯°□°)╯︵ ┻━┻` or `┬─┬ノ( º _ ºノ)`; the face alone with nothing
  after the name.
- `/me`: what follows in italics, `_text_`; `/spoiler`: `||text||`;
  `/tts`: the text with `"tts": true` in `POST /channels/{id}/messages`,
  which Discord keeps only with Send TTS Messages or in a DM. These three
  send nothing without text after the name.
- `/nick name`: `PATCH /guilds/{id}/members/@me` with `nick` (null with
  nothing after the name, which resets it), once the account is seen to hold
  Change Nickname or Manage Nicknames, else the notice says "You do not have
  the Change Nickname permission on this server." Then it says how it went
  in Discord's words: "Your nickname on this server has been changed to
  …", "Your nickname on this server has been reset." or "Your nickname could
  not be changed on this server." Discord's client shows these as a message
  only the account sees, its name in bold; BACKCORD shows its notice.

An app's command of the same name comes first, as in Discord's client: its
name and a space pick the app's once the index came, and its row lists
before the built-in's. The built-in's is used when its row is picked, or
when no app's command has the name.

### Apps

A message's menu and a person's offer the open channel's message commands
(type 3, `MESSAGE`) and user commands (type 2, `USER`) under "Apps", a
submenu of them by name with their app's name under each, as Discord's
does.
The same rules decide which the person may use there as for slash commands.

- A message's menu has Apps on a Discord message that was sent, not on one
  still sending or failed, an answer only the account sees or one still
  thinking (flag LOADING), or BACKCORD's
  "Sending command…" row. It opens beside the menu on hover or a click, on
  the left near the window's right edge. A message in the thread beside the
  channel has none: Apps offers the open channel's commands.
- A person's menu has it before Invite to server and friendship, in the open
  server channel or DM; a DM's own menu in the list has it while that DM is
  open. Matrix people have none.
- Opening either menu asks for the channel's index if it isn't kept, and
  Apps shows once it comes: a person's menu open meanwhile is built again.
- A choice runs the command at once on that message or person, with no
  options; it is sent and shows as sending as a slash command does (below).

## Sending apps' commands

An app's command is sent as Discord's client sends one (docs.discord.food,
"Create Interaction"): `POST /interactions` of type 2 from the gateway
session, with the command's `id`, `name`, `type` and `version` and the whole
entry of the command index as `application_command`. A chat command carries
its `options`, a subcommand or group nesting its own; a context-menu
command carries its `target_id` instead: the message's id or the user's.
An app answers one with a type 23 message, which shows as a reply when it
names the message it ran on (docs.discord.food gives `referenced_message`
for type 23 as for replies). Like Discord's client, every command says
`analytics_location: "slash_ui"`, which docs.discord.food gives as
"executed from the chat bar", a context menu's too, and its `data` always
has `options`, empty for a context menu, and the `guild_id` of a command
made for one server. `application_command` is the index's entry exactly as
Discord sent it. Only sending the command sends one. A 429 sends it once
more after Discord's wait, as Discord's client sends a command or a form
again; a click on a bot's control or an autocomplete isn't.

- Files are uploaded first, as a message's are (`POST
  /channels/{id}/attachments`, then the file to the address it gives), and
  the JSON names them in `data.attachments` as `{id: "0", filename,
  uploaded_filename}`, as Discord's client does; a file option's value is
  that place, as a number. Up to 25 files. Uploads a refused command didn't
  use are deleted.
- As with a bot's buttons, Discord answers 204 and tells the rest over the
  gateway by the nonce: INTERACTION_CREATE gives the interaction's id, which
  the answer's message names in `interaction_metadata`, then
  INTERACTION_SUCCESS or INTERACTION_FAILURE, or a form. A deferred answer
  is a message with the LOADING flag and no content, which a MESSAGE_UPDATE
  fills in.
- Until the answer comes, the channel shows a row from the app saying
  "Sending command…", Discord's client's own words for a command in flight,
  by the command's nonce. The answer's message names the
  interaction INTERACTION_CREATE gave (`interaction_metadata.id`) and takes
  its place; INTERACTION_SUCCESS, or a form, ends it too. A command Discord
  or the app refused, or that Discord never confirmed, says why there
  instead, with Retry, which sends it again with a new nonce, and Cancel.
  The row is BACKCORD's own and lives only while BACKCORD runs.
- An option whose app completes it (`autocomplete`) asks the app for its
  choices with a type 4 interaction, debounced as Discord's client does it:
  the first ask, as the option takes the composer, goes at once, and those
  within 500 ms of another once typing pauses for as long. It carries the
  same data, without files, the option typed in marked `focused` with its value as text. Only the newest answer
  (APPLICATION_COMMAND_AUTOCOMPLETE_RESPONSE) is shown; a keystroke within
  the pause, or one after an older autocomplete was sent, drops the older
  one. Text the app already answered for that option shows its answer
  again without asking, as Discord's client keeps them, until another
  option's value changes, which the answer may go by. A choice shows its
  `name_localized` where it has one. A failed or
  unanswered autocomplete keeps the choices shown.

## Who used an app's command

An app's answer names the interaction it answers in `interaction_metadata`
(docs.discord.food, "Message Interaction Metadata Object"), or, on older
messages, only in the deprecated `interaction`, which BACKCORD reads
without the other. Over the answer, where a reply would quote, a line says
who used which command, as Discord's client heads one:

- A slash command (`command_type` 1, or the deprecated object): "Ann used
  **/config set**", the name with its subcommand group and subcommand as
  Discord sends it, with Ann's avatar and role colour. A form's answer
  (type 5) names the command that opened the form, from
  `triggering_interaction_metadata`; the person is the one who sent it.
- A user command (2): "Ann used **High five** on @Bob", from `target_user`.
- A message command's answer (type 23, `command_type` 3) quotes the message
  it was used on instead, as a reply: `referenced_message`, which Discord
  sends with it, else the message `message_reference` or
  `target_message_id` names, looked up as a reply's original is.
- A button's or menu's answer quotes the message with the button, by
  `interacted_message_id`, when Discord didn't make it a reply itself; the
  message the button updated, which names itself there, quotes nothing.

Clicking the name opens the person's card. Clicking a slash command in a
channel's timeline, where one may write, opens a menu on what it was used
with: each option's name and value, asked of Discord then, once a message
(`GET /channels/{id}/messages/{id}/interaction-data`, docs.discord.food, "Get
Message Interaction Data"). A role given to an option that takes people and
roles is named from the server's roles, and a file by its name only if
Discord sends it (`resolved`, which those docs don't list for this answer),
else by its id. Its Use Command writes `/` and the name in the
composer, as typing it would, a command half written there making way once
Clear is chosen, so the picker offers it again; subcommands are
left for the picker.
The names are the server's, as the timeline's are. Discord's exact
wording for a user command's target, and whether its client writes a
clicked command in the composer, aren't documented; BACKCORD's follow the
docs' fields and Discord's client as remembered.

## GIFs

The GIF button left of the emoji button, or Ctrl+G, opens a picker with two
tabs, GIFs and Emoji, as Discord's does; Ctrl+E opens it on Emoji. The two
share the window: its left edge drags it wider, and each tab fits what it shows
to that width. Discord finds GIFs through Klipy, and BACKCORD asks Discord as
its desktop client does:

- The home is `GET /gifs/trending?media_format=tinywebp&locale=en-US`:
  trending terms, each with a picture, and one trending GIF. It shows a
  Favorites tile, a "Trending GIFs" tile and the terms, 110px tall, two to a
  row. A term searches for itself; Trending GIFs lists `GET
  /gifs/trending-gifs`.
- Typing searches with `GET /gifs/search?q=` a quarter second after the last
  key, as Discord's does. Results come in Discord's masonry: columns at
  least 200px wide with 12px gutters, each GIF going to the shortest. Within
  1180px of the end, or with nothing found, `GET /gifs/suggest?q=&limit=5`
  offers other terms, as
  buttons under the results ("Your perfect GIF is in another castle").
- A click sends the GIF's page URL as a message, as the answer to the
  message being replied to, if any, while what was being written stays, and a
  search's pick is reported with `POST /gifs/select`
  `{id, q}`. Discord unfurls the URL into a gifv embed, whose picture BACKCORD
  plays. Shift and a click puts the URL in the message instead.
- A favourite's thumbnail is kept in `discord-gifs/`: a video, or a file up to
  256 KiB, as it came, and any other as a VP9 WebM at the tile's width, which
  keeps its frames and timing. One whose GIF is no longer
  favourited goes when Discord's list comes at a start, and past 200 MiB the
  least lately shown go.
- A start fetches ahead, in the background, four at a time, the favourites
  missing that need no encoding, up to 150 MiB in all: videos up to 8 MiB,
  named by their address, and other files up to 256 KiB. Most favourites are
  Discord's media proxy of a file, so these downloads come from Discord, though
  outside its API's rate limits. A larger GIF is left for its tile, which
  downloads and encodes it when it first shows: encoding every favourite at a
  start would take hundreds of MiB. One too large or gone gets a `.skip` file,
  so later starts don't ask for it. A host answering 429 ends the fetching until
  the next start, and the log counts what it came to.
- The first GIF of each of the home's trending terms is kept in
  `discord-gif-home/`, fetched when the home's answer comes and pruned to what it
  then offers, so those tiles animate from the disk; a tile and the fetching
  ahead that want the same one download it once. Nothing else of the home is
  kept: the Favorites tile shows a favourite, which `discord-gifs/` holds, and
  the Trending GIFs tile loads as it shows. The answer itself is kept beside
  those pictures in `discord-gif-home.json` with the time it came, and a start
  within a day shows it without asking Discord at all, whose trending terms move
  daily. The favourites and the home are asked for once at a start, before the
  picker is opened; if either fails, opening the picker tries again.
- Discord's GIF endpoints take no page cursor — `/gifs/search` gives "as many as
  Discord gives at once" — so trending and search show one page, as Discord's own
  picker does, and there is nothing further to scroll for.
- Only the GIFs in sight, and a screen either side, load and play; they come
  from Klipy's or Tenor's media hosts, decoded at the display's pixels, and go when the
  picker closes. Dragging the picker wider moves and stretches the tiles
  already shown; a quarter second after the width stops changing, a picture
  whose tile grew by more than a tenth, and that filled its old tile, is
  fetched again at the new size, the old one showing until it comes.
- Favourites are kept as Discord's are, in the second settings protobuf
  (`FrecencyUserSettings`, field 2): a map from each GIF's page to its
  picture, size, format and order. `GET /users/@me/settings-proto/2` reads
  them, the first time the picker opens or a star is pointed at, and `PATCH`
  writes all of them back; USER_SETTINGS_PROTO_UPDATE with type 2 brings
  changes made elsewhere. A star at a tile's top right, or at the top left of
  a GIF in a message, adds or takes one out; a new one gets the highest
  order, and the Favorites view lists the newest first, searchable by name.
  A message's picture has the star when it moves: a gifv embed, or an
  attachment or image embed whose picture Discord flags `IS_ANIMATED` or
  serves as `image/gif`, or one named `.gif`. As in Discord's client, the
  star keys it by the gifv embed's page, an image embed's own link, as when
  a favourite saved under a direct link to its file is sent, or the
  attachment's address. An address on Discord's CDN or media proxy under
  `/attachments/` or `/ephemeral-attachments/` loses its `ex`, `is` and
  `hm`, the signature that expires; any other stays as it is.
- Favourites show at once, without waiting on Discord or the GIF providers.
  BACKCORD keeps the list on disk, shows it when the picker opens and replaces
  it when Discord answers; a star used meanwhile shows at once and is
  applied to Discord's list once it comes, so a change made on another
  device stays. Each favourite shown gets a thumbnail in `discord-gifs/`,
  50 MB at most, the least lately shown going first:
  - Tenor's own small MP4 when the GIF is Tenor's: its links name the
    format with a code, `AAAP1` for that MP4.
  - The picture itself, when it's a video or no larger than 64 KB, which
    keeps a small GIF's transparency.
  - Otherwise a VP9 WebM of it at the tiles' width, made once, off the UI
    thread, with the VP9 encoder already in BACKCORD's libwebrtc. It's about
    a fifth of an animated WebP at the same quality, and a fifth of its
    decoding work. A transparent GIF goes over the panel's tone, as VP9
    keeps no transparency.

  The picture downloads to disk as it comes, so a full-size GIF of tens of
  megabytes takes no memory, and the thumbnail plays from its file.

## Mark Unread and message links

A message's menu offers Mark Unread and Copy Message Link after Pin, and
Copy Message ID last, after Delete, as Discord's client orders them, on any
sent message of a Discord channel, thread or DM. Alt+Enter on a message,
Discord's key for it, marks it unread too. Copy Message Link copies
`https://discord.com/channels/{server or @me}/{channel}/{message}`, and Copy
Message ID the message's snowflake. Discord's client shows Copy Message ID
only with Developer Mode on; BACKCORD has no such setting, and offers it as
it offers Copy ID on channels, servers and people.

Mark Unread does what Discord's client does: the channel is read up to the
newest loaded message before the one chosen, or up to the millisecond before
it when none is loaded, and `POST
/channels/{channel}/messages/{that one}/ack` says so with `{"manual": true,
"mention_count": n}`, where n counts the loaded messages after it that call
on this account; in a DM every one from someone else counts, as BACKCORD
counts DM mentions everywhere. Discord sends back
`MESSAGE_ACK` with `manual` and that count, which sets the channel's read
state as any acknowledgement does. BACKCORD sets it at once, drops a read of
the channel still waiting to go, or in a bulk batch not yet sent or being
sent again, so an older read can't mark it read after, and puts the "New" divider above the
message. Lost with the network, it goes once more after 2 s, and again once
connected or resumed (`UnsentReads` holds it as it does reads), when the
channel is unread here again over what READY says. With "Mark messages read
on Discord" off it stays in BACKCORD, as reads do. The channel then isn't
read again while it shows, even with its newest message in view, until
another channel or thread opens, as in Discord's client.

Discord's client also marks a thread it isn't in, or an archived one, after
joining it or opening it again; BACKCORD offers Mark Unread only in threads
this account is in that aren't archived. Bookmark Message follows Mark
Unread; see [Bookmarks](#bookmarks).

### Unread counts and DMs' latest messages

Discord keeps only up to where each channel was read, not how many
messages are unread there. With Unread Count Badge on
(`unread::set_counts`), `Unreads` counts each written message from
someone else that MESSAGE_CREATE brings after the read state
(`unread::Count`, never saved): `more` when the channel was already
unread before the first counted, or Discord told of a newer message without
sending it (PASSIVE_UPDATE, a new READY). Sending there, MESSAGE_ACK and
reading it clear the count, and so does a new READY with the channel read
elsewhere; the server's marks carry it while the channel is unread.

Message Peek (`peek::set_on`, on for Ghosted and Waiting for You too) keeps the latest message of every DM as a
message request's is kept (`Tracker::preview`, its spoilers hidden and
then cut to 120 characters,
`Preview::own` for this account's): from MESSAGE_CREATE and
MESSAGE_UPDATE, and for the 15 latest DMs whose message isn't known,
`GET /channels/{id}/messages?limit=1` once each, one after another
(`Tracker::peeks_wanted`, sent through the requests' supplemental data's
path). MESSAGE_DELETE of the one kept asks again at once. An older message
edited is never taken for the latest (`Tracker::preview_edited`), and Message
Peek turned off and on again asks again.

### Message link cards

Under a message, a card shows for each Discord message its text links to
(`https://discord.com/channels/{server or @me}/{channel}/{message}`, on
`ptb.`, `canary.` and `discordapp.com` too), as Vencord's MessageLinkEmbeds
does: each once, at most two, and none for a link in code
(`discord::message_links`). It shows the linked message's author by their
avatar and name in their colour, when it was sent, its text cut to four
lines with its Markdown as a message's, its first picture or video's poster,
and its channel ("#news", or a DM's name); a click on it goes there as the
link itself does (`JumpInRoom`, or the browser for a place BACKCORD can't
open).

The core finds each in the same pass as [invite
cards](servers.md#invite-cards) (`request_link_cards` in
`application/link_cards.rs`), only for the messages on screen and in the
thread beside, once whatever shows it later. A message the timeline or the
thread beside has loaded is taken from there; any other is asked of Discord
with the same `GET /channels/{channel}/messages?limit=1&around={message}`
a reply's original is (`Discord::linked_message`, which waits a moment for
the author's server profile as search results do), and its pictures follow
as a pin's do. `AppState::message_cards` keeps what came of it by the
message's id: still loading (a grey placeholder card), the message, or
unavailable, for one gone (Discord answers with another around it) or in a
channel this account can't read, which Discord refuses (a grey "Message not
available" card). Plugins' Message Link Previews, on by default,
turns the cards off (`Action::HideMessageLinks`): then none shows and none
is looked up.

## Bookmarks

A message's menu offers Bookmark Message after Mark Unread, as Discord's
client does, on any sent message of a Discord channel, thread or DM, and
Remove Bookmark on one already bookmarked. Discord keeps them for the
account, so they're the same on its other devices: `PUT
/users/@me/saved-messages/{channel}/{message}` with `{}` saves one and
`DELETE` on the same path takes it away; Discord answers with
SAVED_MESSAGE_CREATE (the saved message, its `message` and `save_data`)
and SAVED_MESSAGE_DELETE (`channel_id` and `message_id`), which BACKCORD
follows, so a bookmark made or removed on another device shows at once.
`GET /users/@me/saved-messages` lists them, each with its message (null
once it's deleted or can't be seen) and its `save_data`; those with a
`due_at` are [reminders](#reminders), which Bookmarks leaves out. BACKCORD
asks for the list once in each gateway session, so a menu knows which
messages are bookmarked: a new session doesn't say what other devices changed
before it, while a resumed one does and asks nothing. It asks again each time
the inbox's Bookmarks or Reminders tab opens or reloads. A bookmark made or removed shows at once; if Discord says no, a
notice says so and the list is fetched again.

The inbox's Bookmarks tab lists them, the newest bookmarked first, each with
its channel and server, Remove Bookmark, and the message as the inbox shows
messages; a click shows it in its channel. One whose message is gone says
"A message you bookmarked could not be found.", as Discord's does, and can
be removed. With none, it says what Discord's empty tab says.

Two settings of Chat, both off until turned on, keep more on this computer
only (`application/bookmark_shelf.rs` in the core, `bookmark_shelf.rs` in the
window); Discord has neither and hears of neither:

- **Bookmark Folders** puts a row of folders over the tab: All, then each
  folder, New folder and, on the one shown, Delete folder, which leaves its
  bookmarks among all of them. A bookmark's card has a button that puts it in
  a folder. At most 50 folders, their names 32 characters long. A bookmark
  removed and added again is back in its folder. Reminders have none.
- **Pin for Me** adds Pin for me to a message's menu. The latest pin shows on
  a line over the chat's messages, where a click goes to it and its X unpins
  it, with a list of the others behind their count; at most 50 a chat. A pin
  is a copy of the message as it was, its spoilers hidden, and stays when the
  message changes; while the open chat has loaded that part of its history
  and the message isn't there, deleted or hidden, the pin doesn't show. Nor
  does any while Password Protect, an age gate or Stream Proof hides the chat.

## To do

A tab of the inbox that's there while one of five plug-ins is on
(`settings/pages/inbox_to_do_page.rs`, each off until turned on, their switches
in `mi1_on`), with a button for each list that's on. The core keeps them
(`application/to_do.rs`), the window shows them (`inbox_to_do.rs`), and Discord
hears of none of it. Stream Proof hides them with the messages, and Password
Protect keeps its locked places, and their threads, out of every list. Only
the rows near the view are built, and only their pictures loaded. A chat put
off or a task made from a menu is told of with a card, "Added to To do", whose
Open goes to its list (`notices.rs`); none while To do is open.

What can't be read from disk isn't taken for nothing: the list says so, and
it's read again every minute until it can be. A change with no login to keep
it for isn't made, and a notice says so, as for the bookmarks' folders and Pin
for Me.

- **Today Page** (`inbox_to_do/today.rs`) gathers what the day has under a
  heading each: the servers' events under way or starting today, the reminders
  due by its end or late, and, while their own features are on, the scheduled
  messages, the birthdays and the tasks still to do. A click opens the
  server's Events, the message, the scheduled message's dialog, the person's
  card or the task. It's worked out from what BACKCORD already holds as the
  inbox is drawn: no request, no notification, no timer.
- **Read Later** adds Read later to a channel's, thread's, DM's or group's
  menu, and Remove from Read later once it's there. While such a chat is open
  the last message seen is noted, and kept five seconds later, as the chat is
  left or as BACKCORD ends; it only moves forward. Continue opens the chat at that message, and
  Done takes it off the list. At most 100 chats.
- **Message Tasks** adds Make a task to a message's menu, and has a field for
  tasks of one's own. A task made from a message keeps a copy of it, its
  spoilers hidden in the words, and a click goes to it. Ticked, a line grows
  over its words and it slides down under Done, which Clear done empties; the
  pencil writes its words anew. At most 500, those done longest ago going first; one too many
  stays in its field.
- **Drafts Page** lists every half-written message, of the Discord drafts kept
  on disk too. A click opens the chat; the bin deletes the draft, and Undo puts
  it back. The drafts deleted wait until BACKCORD closes or the account is
  left, the last first; one where something was written since waits until that's
  gone. Neither shows this account typing.
- **Waiting for You** lists the one-to-one DMs whose latest message is the
  other person's, the longest wait first: not message requests, people blocked
  or Discord's own. It has the latest messages Message Peek keeps, so a DM whose
  latest isn't known isn't there. No reply needed takes one off until something
  newer comes, and takes Ghosted's ghost off it as well.

## Reminders

Remind Me follows Bookmark Message in a message's menu, as in Discord's
client, with Discord's times in its submenu: in 30m, in 1h, in 4h, Tomorrow
at 9:00am and Monday at 9:00am (the next Monday), a day's time being this
computer's, then Custom..., which opens Set Custom Reminder: a date
(`YYYY-MM-DD`) and a time (`HH:MM`), checked before Create Reminder, which
refuses a time gone by. A reminder is a saved message with a `due_at`: `PUT
/users/@me/saved-messages/{channel}/{message}` with `{"due_at": ...}` (ISO
8601, UTC) sets it, and Discord keeps one save a message, so a bookmark given
a reminder becomes one and Bookmark Message turns a reminder back into a
bookmark. On a message with one, the menu offers Edit Reminder, the same
times, and Remove Reminder, `DELETE` on the same path. Each shows at once,
and SAVED_MESSAGE_CREATE and SAVED_MESSAGE_DELETE bring those made, moved or
completed on the account's other devices.

The inbox's Reminders tab, after Bookmarks, lists them, the soonest due
first, each with its channel and server, "Due in 2h 05m" or, past it, "Due
10m ago" in red, Snooze Reminder, which opens the same times at the pointer
and moves it there, and Mark Complete, which takes it away as Discord's does
(`DELETE`). One whose message is gone says "A message you set a reminder for
could not be found.". With none, it says what Discord's empty tab says.

As the next reminder nears, from 40 seconds before it's due, the window looks
every 10 seconds; one that came due since notifies once, as a notification titled "Reminder Due"
with "author: message", as Discord's does, unless Do Not Disturb is on. A
reminder already due when the list first comes after starting isn't told
of again, but stays in Reminders, overdue. Those known
notify on time while Discord is offline too. They wait 15 seconds at most
while the list is being fetched, and after the window didn't look for 30, as
when the computer slept, so one completed on another device meanwhile
doesn't notify; one made there that fell due meanwhile notifies once, as the
list comes. When the computer's clock is put back by more than 30 seconds,
those due from then on notify as it reaches them, told of before or not
(`AppState::next_reminder_at`). An hour that comes twice as summer time ends
is read as the first still to come, and one skipped as it starts as an hour
on; Edit's own time stays exact until it's typed over
(`server_events::local_ms_after`).

## Recent mentions

The inbox's Mentions tab lists `GET /users/@me/mentions` with `limit=25`,
the last 7 days' messages that mention this account, newest first: with
`roles` and `everyone` as Discord's filters "Include @role mentions" and
"Include @everyone mentions" say, and with `guild_id`, the open channel's
server, while "Include all servers" is off. Each message comes with its
`guild_id`, which names its room; those of a server left go with it. One in a
thread the sidebar doesn't list, not joined or archived, shows with the
thread's name when Discord has told it, else "Thread". A change of filters asks again, and an
answer for filters no longer chosen is dropped. Marking the top item read
takes the newest mention shown off the list at once and sends `DELETE
/users/@me/mentions/{message}`, which Discord answers with
RECENT_MENTION_DELETE; a failure is only logged, and the next load shows
the list as Discord has it. So does the X on each mention, for that one.

The Unreads tab asks for the newest messages of each chat it lists, four
chats at once, and each shows as it answers (`Event::InboxRoom`). Closing the
inbox or choosing another tab asks about no more of them
(`Action::LeaveUnreads`): the command carries a `Wanted`, true as long as the
core holds its `Wait`. Each of the two tabs shows its last list at once, less
what was read since, until Discord's answer takes its place.

## For You

The inbox's For You tab lists Discord's notification center: `GET
/users/@me/notification-center/items` with `limit=50` and
`with_mentions=false`, as the Mentions tab has those, each time the tab
opens or Refresh is pressed. An item shows Discord's own words for it
(`body`, less the `**` round names), whom it's about (`other_user`), what
the message it's about says and when it came; `icon_url` shows only from
Discord's own CDN. A click marks it read (`POST .../items/{id}/ack`) and
goes to what it's about: the friend requests, the person's card, the
message, or its `deeplink` when that is on discord.com. The X takes it away
(`DELETE .../items/{id}` with `item_type` `regular`). Failures of those two
are only logged. The gateway's notification center events aren't followed,
nor is the bulk ack used, as their fields aren't documented
(`discord_text/for_you.rs`, `application/for_you.rs`).

## Stickers

A Stickers tab in the same picker, beside GIFs and Emoji, and a sticker button
of its own between the GIF's and the emoji's. A search field heads it, as
Discord's client's does: what it holds keeps the stickers whose names hold it,
and Enter sends the first of them. The collections run down its left —
Frequently Used, the open server's, the others' in the rail's order, then
Discord's default packs — and the
grid shows the one the rail chose under the collection's name, in columns of
96px tiles as Discord's client draws them, 4 of them at the 498px the picker
opens at. A click sends one. The picker's left edge drags it wider as it does
for the GIFs and the emoji, and the grid takes another 96px column as it goes;
the width is the same for all three tabs and comes back at the next start
(`picker_width`).

- Frequently Used lists the 8 stickers this device sent most, by how often it
  sent them, kept in `layout.json` as the frequent reactions are. Its rail
  button and its heading carry a clock, BACKCORD's own drawing, rather than a
  system emoji.
- A collection's rail button is its picture, 32px: a server's icon, or a
  pack's first sticker. A server's heading carries the same icon at 16px
  before its name, which is written as it is named, not in capitals.

- A server's own stickers are the guild object's `stickers`, as READY and
  GUILD_CREATE carry them and GUILD_STICKERS_UPDATE replaces them, which is
  where Discord's client reads them: nothing asks for a server's list. One
  with `available: false`, which the server's boosts no longer cover, isn't
  listed, as Discord's client leaves it out. The picker makes its lists from
  the snapshot as it opens, follows a change while it is open, and lets go of
  them as it closes.
- The default packs are `GET /sticker-packs`, with the sticker packs' ids,
  names and stickers. BACKCORD keeps them in `discord-sticker-packs.json`,
  public and unsealed, which unlinking deletes, and shows them at once at a
  start within a day of
  Discord's answer; past that it asks again, which the snapshot asks at every
  start and the picker asks as it opens.
- The pictures of every sticker the picker offers — the collection buttons'
  too — are fetched ahead into `discord-media/` through
  `DiscordCommand::PrefetchPictures`, as a start and a changed list bring
  them, which downloads and keeps without decoding or holding anything, so the tiles read them from the disk instead
  of waiting on the CDN, and cost no memory until they show. The prefetch's
  workers leave out what the disk already has as each one's turn comes
  (`discord::Prefetch`), so the window's thread never looks there for them
  and nothing kept is read for nobody. A tile's picture
  is decoded at 96px when it shows, a Lottie sticker's JSON with ThorVG as
  stickers in messages are, and let go of when the picker closes or the tile
  scrolls out of sight.
- A click sends `POST /channels/{id}/messages` with `sticker_ids`, a message of
  the sticker alone as Discord's client sends it; the gateway's MESSAGE_CREATE
  shows it, as it shows a poll. A sticker that couldn't be sent says why in
  the channel.
- Discord's default packs are anyone's to send, and the open server's own
  stickers too; another server's, and every server's in a DM, need Nitro and
  show greyed with a lock until then, as Discord's client has them
  (`SENDABLE`, `SENDABLE_WITH_PREMIUM`). A favourite or frequent sticker from
  a server this account left is no one's. In a server's channel that denies
  Use External Stickers, another server's are locked even with Nitro, as
  Discord's client locks them; until the server's roles are known they
  aren't.
- A sticker sent closes the picker as closing it does, and the renderer's
  caches go a second later.

## Sounds in messages

A message can carry soundboard sounds: Discord lists them in its
`soundboard_sounds`, and its text names each in a tag,
`<sound:GUILD:SOUND>` (`message::sound_tags`). Each shows as a button with
its emoji and name in place of its tag; one the list leaves out is called
Sound. A click downloads it from Discord's CDN, as the soundboard does, and
plays it on the calls' speakers as loud as voice messages, times its own
volume; nobody else hears it, and it needs no call. Editing the message keeps
the tags. A notification of a message that is only sounds says "Sent a
sound", and a reply quotes a sound by its name. BACKCORD doesn't write them yet: Discord doesn't document the tag, nor
who may send another server's sounds.

## Fake Nitro

Plugins' Fake Nitro, off by default, does what Vencord's fakeNitro
does with messages, in the core's `fake_nitro.rs`, and nothing that tells
Discord this account has Nitro (no better stream quality, no fake
`premium_type`):

- The emoji picker and the `:` suggestions offer every server's emoji as
  usable (`Application::emoji_sets`), but not the picker for a reaction or a
  call's effect, where a link can't go (`Application::reaction_emoji_sets`). Sending writes those this account may
  really use as `<:name:id>`, and each other one as a link to its picture,
  `https://cdn.discordapp.com/emojis/{id}.webp?size={size}&quality=lossless&name={name}`
  (`.gif` for an animated one), at the size chosen, masked as
  `[name](https://…)` unless Use masked links is off, with a space either side.
  Edits do the same. Discord embeds the picture for those who see it as a
  link; the channel needs Embed Links for that, which BACKCORD doesn't check.
- The sticker picker unlocks another server's stickers, but a Lottie one,
  which has no picture. A click on one this account may not really send
  sends a message of the link to its picture instead,
  `https://media.discordapp.net/stickers/{id}.png?size=160` (`.gif` for a GIF
  sticker), masked under its name as emoji are; an APNG sticker shows still.
- With Show received emoji links as emoji, on by default, a link to an
  emoji's picture on Discord's CDN or media proxy (`/emojis/{id}.webp`,
  `.png`, `.gif`), bare or masked, shows as that emoji in the text of a
  message, a search result or a reply's quote, as `<:name:id>` would, named
  by the link's `name`, else the mask's text, else `emoji`; animated for a
  GIF or `animated=true`. The picture Discord embedded for it goes, and a
  message of the link alone, whose text Discord leaves out, gets the emoji
  back from that picture. Code and links in angle brackets stay as written.

## Jumping to a message

A reply's quote, a pin, a search result and the banner over the messages
jump to a message. A loaded one scrolls into view. Otherwise BACKCORD asks for
`GET /channels/{id}/messages?around={id}&limit=50`, as Discord's client does,
and the messages around it show in place of the timeline: a window of older
messages, with "You're viewing older messages" and "Jump to present" in a pill
over its end. Discord answers around a snowflake even when no message has it,
so a deleted message's place shows, and BACKCORD says it couldn't find the
message. A jump into another channel opens that channel at the message.

Scrolling down the window loads the 50 `after` its newest message, and up,
the 50 `before` its oldest, a page at a time. Discord sends at most half a
page from before the snowflake, and as its client does, BACKCORD takes fewer
than that, less one (under 24), as the channel's start, so a window around
the first unread message of a new channel asks for nothing before it.
Otherwise it learns where the channel starts from a page before. It learns
that the window reached the newest message from a short page after, or once
it reaches the newest messages BACKCORD kept.

While the window shows, the channel's newest messages wait beside it, at
most 200 as a closed channel keeps, and follow new messages, edits,
deletions and reactions; edits, deletions and reactions show in the window
too, but new messages don't go in it. The channel stays unread, and isn't
marked read, until the newest show. Jump to present, sending a message, or a
page that reaches them shows them again without asking Discord, and the
window goes. Leaving the channel lets the window go too, and only the
newest go to disk. Pages loading for a window that a newer jump or the
present replaced are dropped when they come.

The window holds what was asked for, not every page between it and the
present. Growing upwards past 200 messages, it lets go of its newest, but
those on screen and 100 below them; growing downwards past 300, of its
oldest, but 50 above the screen. Both load again, and the row being read
stays where it is, at the window's foot too: the next page goes below the
view, which doesn't follow it. A jump asked for while another's window is on
its way takes its place, even to a message that's loaded.

A channel scrolled up far above its newest message becomes such a window
too (`OpenChannel::let_go_below_view`): once it holds more than 600
messages, by the pages scrolled past or the messages that came since, and
more than 400 from the screen down. So one left scrolled up for hours in a
busy channel holds about 400 messages, not every one that came. The thread
beside the channel shows no windows, and holds what it loaded until it
closes.

### Jumping to a date

Jump to Date, BACKCORD's own, from a conversation's menu or the search
box's popout (see [search](people.md)), shows a calendar from 2015-05-15
to today. A day picked shows the conversation's first message sent from
that day's local midnight on, highlighted a moment as a jump's is, or its
last one before it when nothing came after. When the messages loaded hold
that moment it's among them; otherwise BACKCORD asks for
`GET /channels/{id}/messages?around={snowflake}&limit=50` with the
smallest snowflake of that midnight (`(ms - 1420070400000) << 22`), which
Discord answers with the messages before and from it whether or not one
has it, and the window of older messages shows as for a jump to a
message. Matrix rooms don't offer it.

## Forwarding

Forward, in a message's menu or with F on it, opens "Forward To", as
Discord's client has it: a search of the conversations the message can go
to, a checkbox on each, the message as a quote, and "Add an optional
message...". Up to five can be chosen, after which the rest grey out and
the heading says "Maximum 5 places at once." Send, or Enter in the
message field, closes the dialog and forwards to each in parallel; with
one chosen, that conversation opens.

Each forward is `POST /channels/{target}/messages` with no content and a
`message_reference` of type 1 (FORWARD) naming the original's message,
channel and server, with `X-Context-Properties` of `{"location":
"forwarding"}`, as Discord's client sends it. Discord copies the original
into the new message's `message_snapshots`, which BACKCORD shows under
"Forwarded", its original's place, author and time at its foot. Discord takes no text with a forward (error 160011), so the
message added goes after it as one of its own, with the same location, to
each conversation the forward reached. A slowmode channel this account
doesn't bypass gets the forward alone, as the dialog warns, since the
second message would wait out the slowmode. `@silent` at the start of the
message added notifies nobody of either. Where only some of several messages
went, the dialog opens again for the others alone (`ForwardFailure::Partly`),
so none is posted twice.

Messages forward as Discord's client allows: those written, by a person or
an app's command, with no poll, call or activity, and none of the flags it
doesn't forward, such as an ephemeral answer; forwards and voice messages
forward again. In a server, the account needs Read Message History in the
channel, and the server mustn't list `FORWARDING_DISABLED` among its
features. Targets are the DMs, group DMs, channels and threads this account
may send in, but not forums, whose posts start with a title, nor Matrix
rooms. As in Discord's client, a target that can't take the message lists
greyed with why (`Application::forward_refusal`): an age-restricted
channel for an account whose `nsfw_allowed` is false ("You can't forward
messages to this age-restricted channel."), an unrestricted one for a
message from an age-restricted channel ("Messages cannot be forwarded
from age-restricted to unrestricted channels."), and a channel whose
permissions turn off what the message carries: a voice message without
Send Voice Messages, files without Attach Files, embeds without Embed
Links ("… are disabled in this channel."). A search also finds the
friends this account has no DM with (up to eight); one chosen
(`discord::person_target`) gets the forward in the DM `POST
/users/@me/channels` opens first, as starting a DM does. Once each conversation answers, BACKCORD says "Message forwarded.",
or opens the dialog again with those it failed in chosen, the message
added kept, and Discord's reason, so Send retries them. If the forward went
but the message added didn't, a notice says where.

The dialog lists places in the order Discord's client does. Before a
search, it lists those chosen, the latest first, as they were when the
search last changed; then the last eight conversations opened this
session; then those this account uses most. It shows fifteen at most, and
not the conversation the message is in, unless it's chosen. "Uses most" is
Discord's frecency: `guild_and_channel_frecency`, field 12 of the
`FrecencyUserSettings` that GET `/users/@me/settings-proto/2` returns,
fetched when a Discord message is first forwarded or the quick switcher
first opens ([chat UI](../chat-ui.md#implemented-behavior)), and kept up
to date by USER_SETTINGS_PROTO_UPDATE. The start reads the same settings for
the favourite GIFs and emoji: what they say of places and commands is kept
until first asked for (`frecency::Kept`), following the updates, and dropped in
a new session or when one may have been missed. What's written back whole, such
as the favourites, is always read afresh. It maps each channel's id to how
often it was used and the times of the last ten uses. A use counts 100 on
its day, 70 a day later, 50 at two or three days, 30 up to a week, then 10; a
place's frecency is its uses in all times that sum, over the number of
recent uses. Each conversation opened in BACKCORD counts as a use, added
again to each count that comes, as Discord's client does until it saves
its own. BACKCORD doesn't save them.

A search lists every place whose name matches, ranked as Discord's search
ranks them. Names and the search are compared folded
(`backcord_core::name_search`): in lower case, accents dropped, fancy
letters (small capitals such as ᴄᴇɴᴇʀᴇ, mathematical, fullwidth, circled
and enclosed ones) as plain ones, and whatever isn't a letter or digit,
such as a dash, an emoji or a decoration's ꧁ ꧂, as one space between
words. A channel or group DM scores 10 for its whole name, 8 for its
start, 6 for a word's start, 5 for a part, 4 for the search within it
with its spaces left out, 3 when each word is in its name or server's
name, and 1 for its letters in order. A person's DM scores 10 for the
start of their name or username, 7 for a word's start, 4 for a part, 3
for the spaces left out or each word, 1 for its letters in order. Only a
place that matched is weighed: its score is raised by up to double for a
place used most, by up to 0.3 for one opened lately (the latest most), 0.2
for unread mentions or 0.05 for unread messages, and a person's by 0.2 more
for a friend and 0.1 for the DM. `@` searches people only, `#` channels
only. Choosing a place clears the
search. Discord's search also finds people with no DM yet and opens one
to forward to; BACKCORD lists only DMs that exist.

Discord's client also greys out a channel where the original's files,
embeds or stickers couldn't be posted, and an age-restricted one. BACKCORD
lists those, and Discord's refusal shows when the forward fails there.
Mentions and custom emoji in the message added go as typed.

## Notification settings

Discord keeps the account's notification settings per server, and one set
for DMs: READY lists them in `user_guild_settings`, and
USER_GUILD_SETTINGS_UPDATE replaces a server's
(`backcord_discord::notifications`). Each holds the server's mute, with
`mute_config`'s `end_time` when it ends, its level (every message, mentions
only, nothing, or the server's own default, `default_message_notifications`),
whether @everyone and @here, and role mentions, call on the account, whether
muted channels hide, and `channel_overrides`: each channel's and
category's own mute and level, where 3 means the category's or server's.
BACKCORD publishes each server's settings with the server, shared between
snapshots until Discord changes them, and marks each channel muted when it
or its category is. A muted channel shows faint, as a muted DM does, and a
server set to hide muted channels leaves them out of the channel list, but
for the open one and those that mention the account, whose count the rail
shows. A mute with an end lifts by itself then: the session wakes at the
soonest end and publishes again.

`PATCH /users/@me/guilds/{guild}/settings` changes them, with `@me` for DMs.
The body names only what changes, and Discord keeps the rest; a channel's or
category's goes in `channel_overrides`, keyed by its id rather than listed:
`{"channel_overrides": {"<id>": {"muted": true, "mute_config":
{"selected_time_window": 900, "end_time": "..."}}}}`. A mute for good is
`selected_time_window` -1 and no end, as Discord's client sends it, and a
level is `message_notifications`. `Action::ChangeNotifications` asks for a
change to a server, by its server id, or to a channel or category, by its
room id: a mute for one of the DM menu's times, a level, or one of the
server's switches. A server's menu and its header's dropdown offer the
server's own.

Discord's "@mentions + Unreads" is no level of its own: it is Only
@mentions (`message_notifications` 1) with the unread flag for every
message, `flags` 1<<11 (`UNREADS_ALL_MESSAGES`) for a server, 1<<10 for a
channel or category, and the other one, 1<<12 or 1<<9, cleared. Choosing
it sends both together, and any other level clears both flags, so unreads
follow the level again, as Discord's client sends them. BACKCORD keeps
showing every unread channel whatever the level, so it differs from Only
@mentions only on Discord's own clients. A server also has Suppress
Highlights (`notify_highlights`, 1 for suppressed, 2 for on), Mute New
Events (`mute_scheduled_events`) and Mobile Push Notifications
(`mobile_push`, on unless Discord says otherwise): BACKCORD shows and
changes them, and Discord's clients act on them. A channel's or category's
override is taken off with `message_notifications` 3, `muted` false and
no `mute_config`, its unread flags cleared.

Clicking a server's Notification settings row opens Discord's
Notification Settings dialog (`Action::OpenNotificationSettings`,
`application/notification_settings.rs`): Mute with what it means, the four
levels, Suppress Highlights, Suppress @everyone and @here, Suppress All
Role @mentions, Mute New Events and Mobile Push Notifications, then
Notification Overrides. Those list each channel and category with a mute
or level of its own (`Application::notification_places`, in the channel
list's order: channels outside a category, then each category and its
channels), each with the four levels, Mute and an X that takes the
override off; "Select a channel or category" adds one, at the level it
follows. Each change is sent at once, as the menus' are.

A server text channel and a category offer their own mute and level, as
Discord's do, built alike in `crates/backcord-iced/src/place_menus.rs`
(`Notify`):

- The bell in the channel's header opens a menu of "Mute channel", whose
  submenu mutes for 15 minutes, 1, 3, 8 or 24 hours, or until unmuted, or
  "Unmute channel" with when the mute ends, then the levels: "Use category
  default", or "Use server default" outside a category, under which the
  level it follows shows, then All messages, @mentions + Unreads, Only
  @mentions and Nothing,
  the chosen one checked. The bell is slashed while the channel is muted,
  itself or through its category.
- Right-clicking the channel offers the same: "Mute channel" with its times,
  or "Unmute channel", and "Notification settings", whose second line is the
  level that applies and whose submenu lists the levels.
- Right-clicking a category's heading, or the Menu key on it, offers "Mute
  category" or "Unmute category" and "Notification settings", for the
  category's own override; a muted category's channels show muted. The
  heading names its first channel, and BACKCORD finds the channel's category
  (`Application::category_of`); an empty category's heading names the
  category itself.

### New Server Settings

Settings' Notifications, with Discord linked, offers New Servers: Mute
Server, Suppress @everyone and @here, Suppress All Role @mentions, Mute New
Events and Mobile Push Notifications (`new_servers` in `layout.json`,
nothing chosen at first, Mobile Push Notifications showing on). Each one
chosen is set in a server this account joins, by invite or from any other
client, with one `PATCH /users/@me/guilds/{guild}/settings` as soon as its
GUILD_CREATE comes (`backcord_discord::service::set_new_server_settings`,
`service/new_servers.rs`): the mute for good, as Notification Settings
sends it, `suppress_everyone`, `suppress_roles`, `mute_scheduled_events`
and `mobile_push` false; what isn't chosen stays as Discord has it. Only a
server just joined counts: one the session didn't know yet, whose
`joined_at` is under ten minutes old and that this account doesn't own.
The servers READY lists, at startup or on reconnecting, one back from an
outage, and one this account made keep their settings.

## Reaction notifications

Notifications offer Discord's "Someone reacts to my messages": All
Messages, Only Direct Messages or Never. Discord keeps it in the account's
settings, `PreloadedUserSettings.notifications` (field 7), as
`reaction_notifications` (its field 7, `ReactionNotificationType`: 0 all,
the default, 1 only DMs, 2 never). Choosing one reads the settings with
`GET /users/@me/settings-proto/1` and PATCHes the whole `notifications`
back with it changed, since a PATCH replaces each top-level field whole;
USER_SETTINGS_PROTO_UPDATE brings it back, and another device's change
too.

BACKCORD's desktop notifications follow it: a MESSAGE_REACTION_ADD whose
`message_author_id` is this account, from someone else, notifies as
"Reacted 🎉 to your message", titled with who reacted (their server
nickname, or the name the reaction's `member` carries) and opening the
conversation; in a server only with All Messages, in a DM unless Never.
Nobody blocked, no message request or spam, nothing in a muted DM, server,
category or channel, and nothing in Do Not Disturb notifies. Discord's client lists these in its inbox and pushes
them to phones; BACKCORD shows only the desktop notification.

## Polls you can't vote in

A poll's card in a server where this account is still a pending member
(its member's `pending`, until it completes the server's form; see
[joining a server's rules and
questions](servers.md#joining-a-servers-rules-and-questions)) takes no
picks and has no Vote or Remove Vote, and says under its answers, as
Discord's client does, "You must complete the verification steps required
by this server." Show results and who voted still work; once Discord's
GUILD_MEMBER_UPDATE says `pending: false` the card takes votes. Discord's
notice also has a title (`POLL_GUILD_MEMBER_UNVERIFIED_TITLE`) whose
English text isn't in the Phoenix strings, so the card shows only the
sentence above. The server's verification level (a verified email or
phone, an account or membership old enough) isn't checked before voting:
a vote Discord refuses for it says "Couldn't vote: …".

Discord's other notices for polls, "You can't vote on this poll yet!",
"You have to join the community before you can use polls.", "You can't
remove your vote unless you're a member." and "You can't see votes on
this poll yet!", are for lurking: previewing a server without joining it,
as Discord's client does from Discover or an invite to a server that
allows it, which joins it as a lurker for that gateway session alone
(`lurker` and `session_id` on the join, as Phoenix sends them, and
`{"lurking": ...}` when leaving). BACKCORD never lurks: joining by invite or from Explore
servers makes it a member (`POST /invites/{code}`), and Explore reads
DISBOARD rather than Discord's Discover, so every server it lists is one
this account is in and these notices can't apply. Leaving sends
`{"lurking": false}` as Discord's client does for a member. A poll in a
forwarded message can't happen either: Discord forwards only messages
without a poll, and a forward's `message_snapshots` carry no `poll`.
Pins, search results and a thread's start show a poll's card that
nothing is done in, with "View original message to interact".

## Writing without permission

In Discord mode, in a channel the account can read but not write in (no
`SEND_MESSAGES`, a locked thread or an archived one), the composer is one
disabled bar in place of the box and its toolbar, with Discord's words "You do
not have permission to send messages in this channel.", or in a locked thread
Discord's notice for it ([closing and locking a
thread](servers.md#closing-and-locking-a-thread)).
A timed-out account keeps its own banner.

## Cancella tutto

A DM's menu (one-to-one or group, not a message request) and a server's
menu in the rail offer **Cancella tutto** while Discord is connected, before
View Icons and Copy link. It asks first, in red, then deletes every message
this account sent there, newest first, one at a time: in a server, in all
of its channels and threads. Switching accounts, signing out or unlinking
stops every deletion running, Solo media and Solo testo too
(`Application::stop_every_deletion`): they went on deleting with the
account left, with no Stop left to press. One started again while the last
of its place is still ending says so instead of waiting without end.

It finds them with Discord's search (`GET /channels/{id}/messages/search`
for a DM, `GET /guilds/{id}/messages/search` with `include_nsfw=true` for a
server), `author_id` this account's, newest first, 25 at a time; each next
page asks with `max_id` the last page's oldest, so a message the index still
lists after its deletion doesn't come back. It deletes `DEFAULT` (0) and
`REPLY` (19) messages with `DELETE /channels/{id}/messages/{id}`, each
waiting for Discord's limits ([`crate::limits`]) and 250 ms more. A 429, a
5xx, or Discord answering that it is still indexing (202) waits all that
Discord asks for, however long, and asks again, up to 12 times in a row;
Discord refusing one message (a system message, an archived thread, a
channel no longer open to the account) skips it, with the rest of that
thread or channel unasked where nothing there can go, and one already gone (404)
counts as neither deleted nor refused. The notice says how many went so far and how it ended; while it runs,
the menu offers **Stop deleting** with the count, which stops it after the
deletion going on. One runs at a time in each place.

The service's `Discord::delete_own_messages` does the work;
`discord_text/delete_all.rs` runs it and keeps each run's stop, and the
core's `application/delete_all.rs` the dialog and the counts.

## Delete all DMs

Bulk Actions offers **Delete all DMs**, once the word it shows is typed: it
deletes every message this account sent in its DMs and groups, open or
closed. Nobody is unblocked.

It starts with the open chats, those a data package lists, and the people
blocked and friends without an open DM (`AppState::wipe_targets`). Discord
lists closed DMs nowhere, but READY's read states name the channels this
account read: the run asks for each one that isn't listed nor marked as a
server's (`Discord::unlisted_reads`, `GET /channels/{id}`), and adds those
that are DMs or groups. Discord doesn't say it keeps a read state for every
closed DM, so a data package may still find more. The DMs with friends and
people blocked not found so are opened last (`Discord::dm_to_wipe`), at most
8 in 10 minutes, as many as BACKCORD allows, and closed again.

Twenty chats go at once, as Discord limits each channel's deletions on
their own. In each, the whole history is read and this account's messages
deleted one after another, pin notices and poll results too
(`Discord::sweep_own_messages`), as fast as that channel's limits allow. All
the run's requests stay under 40 a second, of the 50 Discord allows an
account, and wait while Discord refused 500 lately, as BACKCORD stops every
request at 1000 (`crate::limits::Refusals`). The search isn't used: its index misses messages.

A chat Discord refuses is skipped and named at the end; with no connection
it waits 30 s and goes again, up to 20 times in a row, then pauses, with
**Go on now** and **Cancel it**. A chat Discord's servers keep failing on is
skipped, two in a row pause the run.

The chats left, and the channels still to look at, are kept beside the
cache in `delete-all-dms-<user id>.json` (`wipe_queue.rs`), and the run goes
on when that account connects again. Stop forgets them at once; switching
accounts or signing out keeps them. Starting anew takes a paused run's chats
too. `discord_text/wipe_dms.rs` does the work, and the core's
`application/wipe_dms.rs` the start, the stop and the counts.

## Delete my messages in servers

Bulk Actions offers **Delete my messages in servers**: the messages this
account wrote in the servers ticked, between two days, with some words, with
files or links, pinned ones only when asked for. It only ever deletes
messages whose author is this account, one at a time with
`DELETE /channels/{id}/messages/{id}`. Bots can't use it, as Discord gives
them no search.

- **Count first.** `Discord::count_own` asks each server's search for how
  many there are and deletes nothing. The button to delete shows only once a
  count ended with something, and takes just what was counted: any change to
  the form forgets the count. In each server the newest message the count
  found is the last that may go (`CountedServer::before_id`), so what's sent
  after the count stays even when this computer's clock runs ahead. A server
  that couldn't be counted is named and left out.
- **Days** are read as `2026-12-31` only, on this computer's clock, the last
  one whole. One that can't be read stops the count; it never means "any
  day".
- **The check.** The search is only a hint: each message must pass
  `OwnFilter::matches` (`own_filter.rs`) before it's deleted. Its author is
  this account, it's a `DEFAULT` or `REPLY`, its id is between the days,
  every word is in it, and it isn't pinned; what the answer leaves out counts
  against deleting. The session is checked to be still that account's before
  each request.
- **Limits.** One server at a time, 250 ms after each deletion on top of
  Discord's own limits, and in turn with Delete all DMs' requests
  (`wipe_turn`). Every `Retry-After` is waited in full. A channel that
  refuses (403, or an archived thread, 50083) isn't asked about its other
  messages, and no thread is reopened.
- **Files and links** both on are two searches, one after the other, as one
  search would want both in the same message.

A server Discord refuses, or keeps failing on, or whose index isn't whole,
is named at the end with the channels that refused; two failing in a row
pause the run. With no connection it waits 30 s and goes again, up to 20
times, then pauses. A server where Cancella tutto runs is left to it.

The servers left are kept in `delete-in-servers-<user id>.sealed` beside the
cache (`wipe_queue.rs`), encrypted with this computer's key as it holds the
words looked for, and the run goes on when that account connects again.
Without a key nothing is kept, and a run doesn't outlive BACKCORD. Stop
forgets it at once; switching accounts or signing out keeps it.

This and Delete all DMs share `discord_text/wipe_runs.rs`. One BACKCORD at a
time runs an account's job, by a lock beside its file
(`wipe_queue::Files::hold`); another window says so, and a chat window
neither starts nor resumes one. Stop in any window deletes the file, and the
run looks for it every 2 s and before each server; a save never makes it
again. The core stops a run itself, beside the command, so it stops while
the backend starts again.
`service/own_in_servers.rs` asks Discord, `discord_text/wipe_servers.rs`
runs it, the core's `application/wipe_servers.rs` has the form, the count and
the run, and `settings/pages/wipe_servers.rs` shows them.

## Media Only and Text Only

Media Only ("Solo media") and Text Only ("Solo testo") are two plug-ins
under Messages and chat, both off by default. While one is on, a Discord
channel's, thread's, DM's or group's menu (a thread's More too) offers
**Media Only every…** or **Text Only every…**, with 1, 5, 15 and 30
minutes, 1 hour, 6 hours and 1 day, and the plug-in's own time when its
dialog has one (1 to 10080 minutes); the chat's own is ticked. A chat runs
one of them at a time: choosing the other stops the run going on and
starts the other from the whole history. **Stop Media Only** or **Stop Text
Only** forgets the chat, and says how many the run going on deleted. The
chat's header shows which runs and how often. A DM or group that Backy
Send Trail protects (all DMs, its channel, its person or anyone in the
group) offers them greyed, "Protected in Backy", and one protected after it
was asked for stops at once and is forgotten. The chats asked for are kept in
`layout.json` (`auto_purges`) and run again after a restart; turning a
plug-in off stops its runs and keeps its chats for when it's on again.
Each is kept with the account that asked for it and runs with that one's
login alone: with another account it waits, and so does one kept from
before accounts were told apart, until it's started again, which makes it
this account's and reads its whole history. The menu's Stop and the
plug-in's dialog say it's paused.

What counts as media is `backcord_discord::purge_kind::has_media`: an
attachment, a sticker (`sticker_items`), an embed of type `image`,
`video` or `gifv`, or a forward (`message_snapshots`) carrying one.
**A message with words and media counts as media**: Media Only keeps it,
Text Only deletes it. A link's card (`article`, `rich`) and a poll are
text. A message with a link and no media sent less than a minute ago is left
to the next run, as Discord adds the link's embed a moment later. Only
`DEFAULT` (0) and `REPLY` (19) messages are deleted, never a
pinned one; a thread's messages are its own channel's, so a run over a
channel never reaches them, and a thread asked for is a chat of its own.
By default only this account's messages go; "Others' messages too, where I
may" deletes others' as well, only in a server channel where the account
has Manage Messages, never in a DM or group. Turning it off stops the runs
of that plug-in going on; the next delete this account's alone.

The core (`application/auto_purge.rs`) starts each run due while the account
that asked for it is connected and knows the chat. The window looks every
15 s while a chat has a plug-in on, and wakes only once a run is due
(`AppState::next_auto_purge`) or Backy protects the chat by now. With the
computer's clock put back by more than 30 seconds since a chat's last run,
the next is due at once (`AutoPurgeChat::due`). A run (`Discord::purge_kind`, through
`discord_text/delete_all.rs`) reads the chat with `GET
/channels/{id}/messages`: the first time the whole history, 100 at a time
with `before`, newest first; after that only the messages `after` the
newest the last whole run read, kept with the chat. It deletes as Cancella
tutto does, one at a time, waiting for Discord's limits and 250 ms more,
a 429 or 5xx waiting and asking again, a refusal skipping the message. A
run stopped early doesn't move the newest message read, so the next one
reads the same again. The notice says how many each run deleted, or why it
stopped. Deleting many messages from a user account goes against
Discord's terms: the dialog says so in red, as Auto-bump's does. There is
no undo: deleted messages don't come back.

## Henchmen: react with all

While Summon Henchmen is on, a Discord message with reactions has
**Henchmen: react with all** and **Henchmen: take the reactions back** in
its menu. Every saved account but this one comes, less those unticked in
the Summon Henchmen button's menu (`henchmen_skip`), at most 20; they
needn't be summoned, and the saved accounts are listed first when they
weren't yet. The open channel gives the message's reactions as Discord's
API takes them (`name:id` for a custom emoji), super reactions alone left
out. The accounts start one after another, each 0.5 to 2 s after the one
before at random (`hench_react::starts`), and the notice says how many
come with how many emoji. Each signs in with its saved login over REST
only (`backcord_discord::hench_react`): it asks `GET /channels/{id}`
first, and does nothing when it can't see the chat (not in the server or
the group). Then it tries every reaction, other servers' custom emoji
too, since Discord lets anyone add to a reaction already on a message
without Nitro: it adds, or takes back, each one after another with `PUT`
or `DELETE /channels/{id}/messages/{id}/reactions/{emoji}/@me`, a pause
of 0.8 to 1.5 s at random between them (`hench_react::pause`), waiting
for Discord's limits; a 429 waits as long as Discord says and goes again,
up to 5 times, and an emoji Discord refuses (an unknown emoji, a missing
permission) is logged and skipped. The last notice says how many of the
accounts reacted, and whether Discord refused some reactions.

## Backy's pages: Backy Scanner, Backy Presence Lab, Backy Send Trail, Stalking

Backy's tools are four pages of Settings › PLUGINS, under Plugins and
Tools, each with Backy, the capybara in his flames, as its icon: **Backy
Scanner** (the mutual scan, `backy/mutual.rs`), **Backy Presence Lab**
(`backy/lab.rs`), **Backy Send Trail** (`backy.rs`) and **Stalking**
(`backy/stalking.rs`). A search finds each by its title and by its
tool's own name (Mutual Scanner, Presence Lab, Send Trail). Each is off
unless turned on, works only from what Discord already sends this client in
normal use and keeps what it finds on this computer, sealed for the login;
nothing is uploaded. None makes a request of its own: no member list
request, no cache warmup. The requests on the pages are Backy Scanner's,
each made by the user's click: **Load profile**, one profile, and
**Export and analyse**, Member Export's collection of a chosen server's
members and its profile requests.

Each page is a dashboard (`backy/kit.rs`) in the theme's colours alone: a
hero card with Backy's mark (his 48-pixel drawing in the accent), its
title, subtitle, what it does and its tags; then panels (rounded 14, a
faint edge) with a head and copy, stat tiles, bar gauges, chips in small
capitals, badges by tone, cards per person, match or run, search boxes,
tabs and a run button. The avatars and server icons Backy Scanner and
Backy Presence Lab show are asked for as the member lists' are
(`backy::pictures`, in `App::pictures_shown`).

**Backy Presence Lab** (`backcord_core::presence_lab`, its page
`backy/lab.rs`) keeps a list of people this account chose to follow, each
with their name, avatar, notes and an Active/Paused switch. They're added
from a picker of the people BACKCORD knows
(`Application::known_people`: friends first, then DMs, then, as a name
is typed, the members, messages and voice channels named), by a typed
user id (`Application::known_user`), or from a person's menu, **Add to
Backy Presence Lab**. While it's on and a person is active,
`Application::show_snapshot` hands it each snapshot, and each stretch
they're in a voice channel, as the snapshot's voice states (READY's,
GUILD_CREATE's, passive updates' and VOICE_STATE_UPDATE's) say, is a
session: server, channel, start and length. Someone already in voice when
the data comes, or when followed or made active, has their session opened
at once (`presence_lab::catch_up`, `Application::presence_lab_catch_up`).
Pausing, unfollowing or turning it off ends the one going on. With **Log
presence changes** on, `backcord_discord::sightings::on_saw` hands it every
presence the gateway delivers, those of READY_SUPPLEMENTAL and GUILD_CREATE
at connect time included, and each status a person changes to and each
activity they start is one too; those heard before the lab is read are
kept and taken in once it is. Sessions can be written in by hand (server
and channel names, start, length, notes) and removed. The page goes: hero
(people, active, sessions, this week), the live cadence strip (today
against the busiest day), four tiles (observed time, weekly sessions,
average length, people followed), three gauges (readiness, coverage,
session load), the week's strip beside who was seen most, the activity
history searched and grouped by day, Lab settings with **Clear local
lab**, the people followed with their 14-day strips, and the session
logger. It lives in `discord-presence-lab.json`, at most 20,000 sessions;
what changed since that was written, up to 250 sessions, goes to
`discord-presence-lab-latest.json` alone, and into the whole as BACKCORD
closes or leaves the account, or at the next start: a BACKCORD before 1.9.9
reads the whole alone. As an account is left, a thread writes it, with that
account's login and key, and what the next account reads or writes there waits
for it: the window doesn't. Send Trail, Mutual Scanner and the counts kept per
account do the same (`backcord_core::left_account`). One the disk doesn't take
is tried again after 2, 10 and 60 seconds and whenever that log is next read or
written, then let go of with a line in the log.
While it's off the lab isn't read from disk: the page adds nobody and no
session, and says it needs turning on rather than that it's empty.
Operators and entry delay, jitter, dwell and neutral profile settings,
for orchestrating several accounts, are left out.

**Backy Scanner**, the mutual scan (`backcord_core::mutual_scanner`,
`backy/mutual.rs`), lists, for the servers chosen, the members BACKCORD already holds
(`Names::known_members`, as Mutual Server Members reads them) who share
another server or a mutual friend with this account: the servers each is
known in (`Names::servers_of`), the friends list, and the mutual servers
and friends of every profile fetched while it's on (`learn_mutuals` in
`application/profiles.rs`) and of the profiles BACKCORD kept from before
(`cache::kept_profiles`, read once as the account's data comes). Its page
goes: hero (match mode, selected servers, saved runs, profiles known);
**Server scope**, the servers filtered by name or id, each chosen or not,
with Select visible and Clear; **Live run**, its switch, Include bots and
Skip existing friends, **Refresh from cache** (rebuilds the list at once
from memory), Clear scanner data and the last run's badges; then three
tabs. **Live matches**: a card each, avatar and name, "N mutual" or
Profile not loaded, Already your friend, Bot, the servers in common, the
mutual friends, and **Load profile**, which, as a click on the name,
opens that one profile large and fetches it
(`Action::ShowScannedProfile`); its mutual friends fill in once it comes,
the list made again with no run kept. **Run history**: each run (when,
servers, matches), searched by server. **Profile cache**: what each
profile said, searched by name or id. Runs and what profiles said live in
`discord-mutual-scanner.json`, what changed since it was written in
`discord-mutual-scanner-latest.json` until BACKCORD closes, as Presence Lab
does, read only while it's on: off, the page reads
no export in, and says it needs turning on rather than that it's empty.

Backy Scanner also drives Member Export (`settings/pages/tool_plugins.rs`).
A chosen server's **Export and analyse** collects its members as Member
Export does (`member_collect::collect`, below; not connected, the members
BACKCORD holds of it, `Application::mutual_export`) and runs Member
Export's Include profiles on them: `member_profiles::fetch`, one profile
after another through the account's API, which waits out Discord's limits,
with its progress ("Members: N of ~M", then "Profiles: N of M") and Stop
on the page, and what the collection found against the server's count
kept in the page's note. The same
answer's `mutual_guilds` and `mutual_friends` are kept with each profile,
and Member Export's JSON gains `server_id`, `mutual_servers` (ids) and
`mutual_friends` (id and name; null for a member whose profile didn't
come); its CSV gains `server_id` and `mutual_servers`. Once the profiles
are in, the export's JSON is read back in (`mutual_scanner::import`, through
`Application::mutual_import`): what each profile said is kept as an opened
profile's is, the members are scanned, a run is kept under the server's
name, and the file is then saved as Member Export saves it. Switching
accounts or signing out ends the export: its profile requests stop, and
nothing of it is read in or saved for the next account. **Import an
export…** reads in a Member Export JSON file made before the same way, its
run kept under the file's name. The matches of an export read in are made
again as profiles say more, until the next Refresh from cache.

**Member Export** (Settings › Tools) saves every member of the server whose
channel is open, not only the member list's loaded rows (a group DM's
list is saved as loaded). Turned off as it runs, it asks for no more and
offers to save what came. `backcord_core::member_collect` keeps the
connection, the progress, Stop and the last run stopped, which only the
same account carries on from; the collecting is
`backcord_discord::member_harvest`, through `Discord::collect_members`:

- The members BACKCORD already knows of (`Names::known_members`: member
  lists, message authors, voice channels) are in from the start.
- With Manage Server, Kick, Ban or Manage Roles
  (`Discord::may_list_members`), Discord's moderators' list,
  `POST /guilds/{id}/members-search`, 1000 a page, each page `after`
  the last member (joined, id), until a page comes back short. Refused,
  it falls back to the rest.
- Otherwise the channel's member list is walked first: op 37 with the
  ranges `[0, 99]` and `[from, from + 99]`, `from` stepping by 100 until
  a SYNC comes back short (`Gateway::subscribe_rows`; the SYNC is caught by
  `MemberSearches::list_update`), and the usual rows are asked for again
  after. Then Request Guild Members (op 8) by name, which a user account
  can't send empty and which answers at most 100 a query: every username
  character (`a`–`z`, `0`–`9`, `_`, `.`) and every other first character
  of a name seen, breadth first; a query answered with 100 is asked again
  one character longer (each username character, and those the names it
  found have next), up to 32, until none comes back full. Members are kept
  once, by id. A query Discord holds back (RATE_LIMITED) waits 15 s, and
  one unanswered three times is given up and counted.
- Every request waits 1.5 s after the one before (`Pacer`): 40 a minute,
  a third of the 120 commands a minute a gateway connection may send,
  leaving the rest to everything else.
- Stop keeps what was found and what was left to ask; the next export of
  the same server carries on from it. The card shows "Members: N of ~M",
  M the server's `member_count`, and at the end how many were found of
  it and, when fewer, why: without the permissions Discord hides some
  members from non-moderators' searches and its count is approximate.

### Stalking

**Stalking** (`backcord_core::stalking`, `backy/stalking.rs`), its own
page under Backy Send Trail, is a port of a GPL-3.0 client mod's Stalker
plug-in (credits in `THIRD_PARTY.md`); the name is ironic. Its page opens
with a monitoring warning, and the first time it's turned on (off unless
turned on) the same warning asks first, with a line on what it asks of the
API, Cancel and Enable Stalking (`stalking_warned` in `layout.json`). Its settings are Stalker's, by
Stalker's own names in `stalking_switches` and with its defaults:
stalkContext, notifyCallJoin, notifyCallLeave, notifyOffline,
notifyOnline, notifyDnd and notifyGoOnline on, notifyIdle off,
enableLogging off, logMessages off, logMessagePreview, logActivities on,
notifyActivities off, logCustomStatus, logClientStatus and
logVoiceStateChanges on; the targets are user ids written apart by commas
(`stalking_targets`), or added and taken away from a person's menu with
**Stalk** and **Unstalk** while stalkContext is on.

It makes no request. While someone is stalked it hears every presence
through `sightings::hear` (READY_SUPPLEMENTAL's, GUILD_CREATE's, member
lists' and PRESENCE_UPDATE): status changes notify as Stalker's
`status.ts` does (notifyGoOnline from offline whatever the four others
say), and log; activities started, changed and stopped, the custom status
and the devices (`client_status`) log, and an activity started notifies
with notifyActivities. The first presence of someone, while Discord
settles (15 s after it connects), or of someone already known online as
they're chosen, only notes it; after that someone never heard from was
offline. Voice comes from each snapshot's voice states
(`Application::show_snapshot` hands them over): joining or moving
notifies (a click opens the channel) and leaving notifies, as
notifyCallJoin and notifyCallLeave say; with logging, those log with who
else is there, and mute, deafen, server mute and deafen, camera, stream
and stage changes log with logVoiceStateChanges. A target's MESSAGE_CREATE,
heard from Surveillance's feed (`live_watch::on_event`), logs with
logMessages, its first 100 characters with logMessagePreview. Notices go
to BACKCORD's notifications titled Stalking (none in Do Not Disturb). The
logs hold Stalker's entries, a file a day per target,
`Stalking/<account id>/@username_userid/stalker-log-YYYY-MM-DD.sealed`
beside the account cache. Each entry is sealed on its own with the key the
cache's files are, in the OS credential store (`cache/entry_log.rs`), and
added after the others, which aren't written again: a write cut short loses
its entry alone, and the day goes on in `…-1.sealed`. The folders' and
files' names (whom, and which day) are in the clear. Without the key nothing
is logged, and the page says so. A plain log, Stalker's JSON array in
`stalker-log-YYYY-MM-DD.json`, is read too; once the account is known each
is sealed beside as `….json.sealed`, and deleted once that is on disk and
reads back the same. One that can't be sealed, or isn't a JSON array, stays
as it is. **Open Stalking Folder** opens the folder, where the logs can be
deleted; **Export Logs** asks where, and saves every entry there in the
clear, as one JSON array in Stalker's shape, the oldest first. Logging out
of an account leaves its logs. The section's **Stalking log** reads the
newest 2,000 entries back, newest first, searched by name, event, channel
or server. They're read off the window's thread as the page opens and at its
next look once one was written: the list before stays until they come, an
answer to an older ask or for another account is let go, and the search is
worked out as the query or the logs change, not at each view.

### Alert History

While Alert History is on (off by default), `backcord_core::alert_history`
keeps the notifications raised, told or kept quiet by Focus Mode, a break and
the like: who, where, the words, when. The inbox's History lists them, newest
first, and a click opens the chat. What Do Not Disturb, a mute or a level
stops on Discord's side raises none, so it isn't listed. They stay for 7, 30
or 90 days (30 unless chosen; fewer lets go of the older at once, on disk
too), in two files per login beside the cache, sealed as Send Trail's are (`cache/tool_logs.rs`); unlinking the account
deletes them. A message deleted on Discord loses its text there too, unless
Message Logger is on; one deleted while BACKCORD is closed, or while the
plug-in is off, isn't known of and keeps it. Off, nothing is written and what
was kept stays until Clear history. Under App Lock nothing of it shows.

### Backy Send Trail

With **Record what I send** on (off unless turned on), each MESSAGE_CREATE
whose author is this account (forwards included, an app's ephemeral answer
not) is recorded by `discord_text/send_trail.rs` into
`backcord_core::send_trail`: its id, channel and server, when it was sent
(from its snowflake), what it said and a one-line preview, its files'
addresses, its `discord.com/channels/…` link, the channel's and server's
names, a DM's people and the message it replies to. The trail stays on
this computer, sealed for the login in `discord-send-trail.json`, at most
20,000 records, the newest of them, up to 250, written alone to
`discord-send-trail-latest.json` until BACKCORD closes, as Presence Lab
does; nothing is uploaded. A MESSAGE_DELETE, or each id of a
MESSAGE_DELETE_BULK, takes a record out, recording on or not.

Its page goes: a hero (tracked, visible, selected, DM threads
known), the Recording panel (its switch, the purge target, Protect all
DMs, the protected DM channels and people, the activity button), then
**Selective outbound purge**: the trail newest first, 50 to a page,
grouped on cards by where each went (`server › #channel` or the DM, its
count), searched by words and filtered by one destination, a kind (text,
with media, forwarded, replies) and a period (today, 7 days, 30 days, all
time). **Purge selected** asks first, then hands the picked messages to the same deletion
Cancella tutto uses (`Discord::delete_listed_messages` shares its
`DELETE /channels/{id}/messages/{id}`, its waits on a 429 or a 5xx and its
skips), one at a time and 850 ms apart, with a live card and Cancel. What
Settings protect never goes: the purge target (all, DMs only, servers
only), Protect all DMs, and the DM channels and people listed by id.
**Clear history** empties the trail on this computer alone. With **Show the
activity button** on, a clock by the Inbox opens Backy activity: a
320-wide panel under the title bar at the
window's right, its title, then the purge running or done over a line,
its name, state, progress, bar and Open tool (Backy Send Trail's page),
or "No tools are running.";
a click outside closes it.

## Message Logger and ghost pings

Message Logger asks Discord for nothing: it reads the gateway's
`MESSAGE_CREATE`, `MESSAGE_UPDATE`, `MESSAGE_DELETE` and
`MESSAGE_DELETE_BULK` before the channels take them in
(`discord_text/logger.rs`). A delete carries only the ids, so what the
message said comes from a loaded channel or from the newest 1,000 messages
that came live, whatever their channel, but never an app's answer only this
account sees; an update with other `content`
logs what it said before. A deleted message's own files (its first
`attachments`, as many as `attachment_ids`) are fetched from their CDN
`url` with `Discord::download_now` as it's deleted: Discord stops serving
a deleted message's files after a while, so one deleted long after it came
may log none. One whose `mentions` hold this account, or with
`mention_everyone`, not its own, deleted, is a ghost ping: a notification
(`Event::Notify`, "Ghost ping: …") and a mark in the log. Whom it mentions is
asked as it's deleted, for the account linked then. Role mentions
aren't counted. The files kept that no entry names go only once the whole
log was read; Clear log takes them all. The fake's `/_control/ghost-ping` makes Bob post a
mention with a picture and delete it at once
(`message_logger_logs_a_ghost_ping_and_tells_of_it`). The log's settings
and window: [Plugins](../client/settings.md#plugins).

## Auto Delete

Auto Delete, an Extra Feature, off by default, deletes this account's
messages once they're as old as its dialog chooses: 30 seconds to 7 days,
5 minutes unless chosen. Each MESSAGE_CREATE of this account's, sent here or
on another client while it's on, waits in a queue
(`service/auto_delete.rs`): plain messages and replies, not ephemeral ones,
nor the notices of calls and pins. One task for as long as the service runs
deletes them as they fall due, one at a time, with the same request as a
message's Delete; one Discord no longer has is as good as deleted. A delete
that fails is tried again a minute later, and given up after the third
time. The queue goes to disk as it changes, `discord-auto-delete.json`,
encrypted for the login as the account is, so the messages due while
BACKCORD was closed go as it next starts. A [chat window](../client/chatwin.md)
queues and deletes nothing: the main window does. The queue is one account's: on a
switch, what isn't on disk yet goes with that account's files and waits for
it. Turning Auto Delete off forgets
the queue: the messages still waiting stay, those due and not yet asked for
too. When it was last turned on or off is kept (`auto_delete_since`), so a
queue read from disk later, as another account's is once it connects, loses
the messages sent before then too. A message further off than it ever was,
as the computer's clock was put back by more than 30 seconds since, goes its
time after Discord got it (`settle_again`); one kept by an earlier BACKCORD,
without how long it waits, goes when it was to.

## Auto-bump

Auto-bump, an Extra Feature, off by default, sends DISBOARD's `/bump`
(application 302050872383242240) as this account in the channel whose ID its
dialog holds, two hours after the last bump and one to five random minutes
more, as Discord's client sends any app's command (see "Sending apps'
commands"): `POST /interactions` of type 2 with the entry of the
server's command index for `/bump`, no options. Automating a user
account's commands goes against Discord's and DISBOARD's terms, and the
dialog says so under its switch; it is the person's choice.

- The channel's ID is 17 to 20 digits (`auto_bump::channel_id`); anything
  else shows an error under the field and turns nothing on. A channel this
  account can't see in one of its servers, a server whose command index
  has no DISBOARD `/bump`, or one this account may not use there
  (`CommandIndex::may_use`), stops Auto-bump with the reason, checked as
  soon as Discord is connected (`Discord::bump_target`) and again before
  each bump.
- It's kept with the account that set it up (`auto_bump_user`: the one
  connected as it was turned on or its channel written) and bumps as that
  one alone. With another account it waits, and so does one kept from
  before accounts were told apart; the dialog says it's paused until it's
  turned off and on again, which makes it this account's.
- It runs only while Discord is connected: one task for as long as the
  account is linked (`discord_text/auto_bump.rs`) waits for the gateway to
  be online before checking and before each bump, and sleeps in steps of a
  minute, so a computer asleep past the time bumps soon after it wakes.
  The first bump goes two hours after the last one Settings kept
  (`auto_bump_last` in `layout.json`), or a few minutes after it's turned
  on when that's past or there was none.
- DISBOARD's answer is the message naming the interaction in its
  `interaction_metadata`, ephemeral or not, read from its content and its
  embeds' titles and descriptions (`backcord_discord::auto_bump::read`):
  "Bump done!" is a bump, and the next goes two hours and a few minutes
  later. "Please wait another 87 minutes" waits that long and a few minutes
  more; hours, minutes and seconds are read, in English or Italian. A wait
  it can't read, a failure (INTERACTION_FAILURE, a refusal, no answer
  within 30 seconds) tries again in 30 minutes. Any other answer shows in
  the dialog as DISBOARD wrote it, and the next waits two hours.
- Each change of its status (the last and next bump, the error, DISBOARD's
  answer) reaches `AppState::auto_bump` as `Event::AutoBump`; the window
  keeps the time of the last bump.

## Export Chat

A server channel's menu (a text channel, a voice channel's chat, a thread),
a DM's and a group's offer **Export chat…** while signed in to Discord,
before View Icons and Copy link (`AppState::may_export_chat`; the window
adds it, as it does Cancella tutto). Its dialog asks for the format (TXT,
HTML, JSON), how much (the whole chat, the newest so many, or from a day
on, typed as `dd/mm/yyyy`, which starts at that day's local midnight) and
whether files and pictures go in as links. One running when the chat's
backend stops ends as failed, and another can start: it stayed exporting
until BACKCORD restarted. **Export** asks where to save it
with the system's file dialog, opening in Downloads with the place's name
and the day (`general-2026-11-25.txt`); nothing starts until a file is
chosen.

It asks for the history newest first with `GET
/channels/{id}/messages?limit=100`, then `&before=` each page's oldest,
as Discord's client pages back (100 is the most Discord gives; the newest
so many asks for no more than it still needs). Each request waits for
Discord's limits ([`crate::limits`]); a 429 after the API's own retry, or a
5xx, waits all that Discord asks for, 5 s at least, and asks again, up to 12
times in a row; Stop ends the wait. A day stops it at
the first message older than the day's snowflake. The dialog shows how many
came so far with **Stop**, which ends it after the page going on and writes
nothing; closing the dialog leaves it going, and the notice then tells how
it ended. One runs at a time. Switching accounts, signing out or unlinking
stops it.

The file is written once it's all there, oldest first. TXT is a line a
message, `[dd/mm/yyyy hh:mm] Author: text` in the local time zone, with
mentions as `@name`, or `#name` for a channel (its server's names,
`Spool::know`), commands and the server's pages by name, custom emoji as
`:name:` and `<t:…>` timestamps as times; a notice (a pin, a join, a call) reads after the author's name, or
as its whole line where the name goes elsewhere or the server's own has none, and
each file is a line under it, indented, `name: url`. HTML is the same in a
page with a simple dark style, text escaped and files (pictures too) as
links, never embedded. JSON is Discord's message objects as it sent them,
without `attachments` when files are left out. It replaces a file already
there only once it's whole. When files are saved beside it, each is named by
its message's id and its own name, with a number between them when a message
has two of one name.

The service's `Discord::export_history` fetches the pages;
`discord_text/export.rs` runs it, keeps its stop and puts the file in place;
`chat_export.rs` in the core keeps the pages in a temporary file beside the
export as they come (`Spool`), so a long history never fills the memory,
makes the file's contents from it and names it; the core's `application/chat_export.rs` holds the dialog and the
count, and the window's `chat_export.rs` draws the dialog.

## Dates

A day divider reads 12px semibold. With a 12-hour clock dates are month-first
as in en-US ("November 4, 2026"); with a 24-hour clock they are day-first,
unless Settings chooses a date format. The chat header
puts a 4px round dot between the channel name and its topic.
