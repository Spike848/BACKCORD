# DMs, friends and profiles

## DMs

DMs and group DMs are listed under the DM button after Matrix DMs, the latest
conversation first as in Discord, with the other person's avatar or the
group's icon and a Discord badge. They open, send and keep their messages
like server channels, under the room id `discord:@me:<channel>`, which takes
`@me` for the server as Discord's links do. Every unread message in a DM
counts as a mention, and a muted DM shows neither, as in Discord. A DM
without a read state counts as read, since Discord keeps one for each DM
with something to read. A one-to-one DM shows its person's status dot, with
their custom status or what they're doing under the name. As in Discord's
DM list, a presence comes from friends' presences, and for anyone in a DM or
group DM also from the servers the account shares with them:
READY_SUPPLEMENTAL's `merged_presences`, a server's PRESENCE_UPDATE and
member list rows. BACKCORD keeps servers' presences only for people in a DM,
not for every member (`Tracker::in_private`). Someone with none shows the
grey offline ring. These follow PRESENCE_UPDATE live. The header of an open
one-to-one DM shows the same dot on their avatar, and their custom status or
what they're doing in a bubble beside the name. A group DM
shows how many are in it; Edit Group shows an icon chosen for it before
it's saved. A group DM lists its members by name, with their
presence, and a crown on whoever made it (the channel's `owner_id`), named
"Group Owner", as a server's member list crowns its owner. BACKCORD downloads the pictures of the first
150 DMs listed; the rest keep their initials.

Friend requests, message requests and spam have their own screen. A
"Requests" entry below Friends at the top of the DM list opens it in place of the
conversation, with a badge counting the people waiting for an answer: an
incoming friend request (spam excluded), a message request, or both.
Message requests come from people outside the account's DMs. The screen
lists each person once, under "Requests": their friend request, with Accept
and Ignore, and under it the latest message of their message request, which
opens the conversation; an unread one is marked New. Discord's own client
keeps the two apart, friend requests under Friends and message requests on a
screen of their own; BACKCORD puts them together, as one person's asking.
Friend requests this account sent follow under "Sent". Those Discord marks
as spam, friend requests and message requests alike, fold away under
"Spam", so a person Discord misjudged can still be found. The entry stays
highlighted while a request from the screen is open. Opening one shows its messages with Accept and Ignore in place of the
composer: replying waits for accepting, as in Discord. Accepting makes it an
ordinary DM; ignoring removes it, and the sender isn't told. Requests count
no mentions, spam isn't marked unread, and BACKCORD never opens a request on its
own when it picks a conversation.

A request's message comes as Discord's client loads it:
`GET /users/@me/message-requests/supplemental-data` with up to 25
`channel_ids`, repeated, answers `[{channel_id, message_preview}]` with a
message object each. BACKCORD asks once for each request it hasn't a message
for, after connecting and when a request arrives; MESSAGE_CREATE and
MESSAGE_UPDATE in a request replace it with a newer one, and deleting the
one shown asks again.

The pen in the DM list's header starts a DM: it lists the account's friends
(from READY's relationships), then anyone else BACKCORD knows by name, and
opening one posts to `/users/@me/channels`, which finds the DM with them or
starts one. BACKCORD opens it once its CHANNEL_CREATE lists it.

## Friends and requests

"Friends", at the top of the DM list, opens the friends list in place of the
conversation. It lists the account's friends from READY's relationships by
name, each with their status dot and custom status or activity, under two tabs
in the header: Online, for those online, idle or on do not disturb, and All. A
search field filters it by name, and "Add Friend" in the header selects a tab
of that name, a pill tinted with the accent, and shows the add-friend page in
place of the list: a title, and the username with "Send Friend Request" at the
right in one 58px box. A Pending tab goes to the requests screen. The other
tabs close the page, as does going to a conversation, a server or the requests
screen (the core drops `add_friend` when the screen changes); where the
friends list isn't showing, Add Friend opens the dialog. A button at the
header's end starts a new group DM, as the pen does: the friends ticked
there make the group. The field ignores accents. Under it a note, "Looking
for accounts you've blocked or ignored?", links to the settings and can be
closed. Each row has a message button and, beside it, a kebab that opens the
friend's menu. Discord sends presence for friends in READY_SUPPLEMENTAL's
`merged_presences` and in PRESENCE_UPDATE, so the list keeps up with them.
Clicking a friend, or the message button on their row, opens the DM with them,
or starts one as the pen does and opens it once Discord lists it. A friend in a
voice channel of a server this account is in shows where, as Discord's Active
Now does, both here and in their one-to-one DM's row: a green speaker, the
channel and the server in place of "Online" or an empty line, or, beside a
custom status or activity, the speaker alone, with the channel and server in
its tooltip. Clicking it goes to the channel without joining it. It comes from
the voice states the channel list already keeps, so it shows only servers both
share and channels this account sees. DM calls stay out, as in Discord.

When the friends page is at least 1000px wide, Active Now sits in a 360px
column at its right, as on Discord's friends page, and the list keeps to the
left of it. Its cards follow Discord's NowPlayingViewStore: friends in one
server's voice channel share a card, then those in one game party (the
activity's `party.id`), and every other friend has their own; two friends
playing one game apart get two cards. Each counts by their first activity,
which gives a card when Discord can name it: Spotify, a Twitch or YouTube
stream, an activity with an application, or an Xbox game by its name, never
a Hang or a game without an application. A card without one needs a voice
channel. Cards of more than one person come first, then those in voice, then
those doing something, with Spotify's after the rest, and then by name.
A voice card is headed by its friends' names ("Ann, Bob, and 1 other") and
what the one latest at it is doing, or "In a Voice Channel", with a row for
the server and channel and who is in it, which opens the channel; a party's
card has a row of who is in it. A card shows how long they've been at it
from the activity's start, ticking once a second only while the friends page
shows a timer, and a row with Rich Presence's details and state where an
activity has them. Clicking a card's head opens its first friend's menu. The
cards are made only while the friends page shows, as Discord makes them only
while its column is mounted, from the presence and voice states the list
already keeps (`crates/backcord-iced/src/active_now.rs`); nothing more
is asked of Discord. Unlike Discord's, Active Now doesn't leave out a
server's AFK channel or someone streaming without an activity, which BACKCORD
doesn't track, sorts by display name rather than username, and doesn't add
people Discord ranks close to the account who aren't friends.

The person beside the pen, in the same header, adds a friend by username: `POST
/users/@me/relationships` with `{"username": ..., "discriminator": null}` and
`{"location":"Add Friend"}` as the context. Discord's codes 80004 (nobody by
that name), 80000 (they take no requests from strangers) and 80007 (already
friends) get their own words. Discord refuses requests to bots and apps, so
their menus, profile cards and DM headers offer none.

Friend requests show on the requests screen, from READY's
relationships (type 3 sent to this account, 4 sent by it) and kept current by
RELATIONSHIP_ADD and RELATIONSHIP_REMOVE. One sent to this account is
accepted with the check or ignored with the cross; one it sent is cancelled
with the cross. A profile card offers "Send friend request" to someone who
isn't a friend, or "Accept friend request" when they asked first, and the
header of a DM with them offers the same. Sending is
`PUT /users/@me/relationships/{id}` with an empty body, and accepting is the
same with `{"confirm_stranger_request": true}`: Discord calls a request a
stranger's, `stranger_request` in the relationship, when it comes from
someone with no friend and no small server in common, and answers 80013 to an
acceptance that doesn't say so. Ignoring or cancelling is `DELETE` on the
same path, each with the X-Context-Properties
header Discord's client sends: `{"location":"User Profile"}` when sending
from a profile, `{"location":"Friends"}` otherwise, as base64. Discord
doesn't let a client send many requests quickly, and BACKCORD only sends one when
the person clicks. Requests Discord took for spam are listed too, marked
"Maybe spam".

### Friend suggestions

The Add Friend page ends with People You May Know: `GET /friend-suggestions`,
`[{suggested_user, reasons, mutual_friends_count, contact_names}]`, asked for
as the page opens and never otherwise. Once read, the gateway's
FRIEND_SUGGESTION_CREATE adds one and FRIEND_SUGGESTION_DELETE takes one
off (`own_people::parse_suggestion`, `application/own_people.rs`); before
that they change nothing, and READY's count goes unread. Each has
their username, the name they were found by and the friends in common. Add
Friend sends `PUT /users/@me/relationships/{id}` with
`from_friend_suggestion`, Dismiss `DELETE /friend-suggestions/{id}`; both take
them off the list, and a failure says why and leaves them there. BACKCORD never
uploads contacts. Those who became friends, were asked or blocked meanwhile
don't show.

### Relationship alerts

Plugins' Relationship Notifier, on by default, tells of a friend
request someone sent this account (one in the snapshot's requests that
wasn't there before, from someone who wasn't a friend) and of one it sent
that was accepted (a sent request whose person is now a friend), and of
what others took away from this account, as Vencord's RelationshipNotifier does: a
friend who removed it (or blocked it, which Discord sends as the same
RELATIONSHIP_REMOVE), a friend request it sent that was declined or one it
got that was withdrawn, a group DM it was removed from (CHANNEL_DELETE) and
a server it was kicked or banned from or that was deleted (GUILD_DELETE
without `unavailable`; with it, an outage, the tracker keeps the server).
`application/relationships.rs` compares each online snapshot's friends,
requests, group DMs and servers, by id, with those it knew
(`relationship_alerts::Known`), so the gateway events reach it through
the tracker's lists. What this account removed itself isn't told of: the
app notes the id of each friend, request, group or server a command it
sends removes (Remove Friend, Block, cancelling or ignoring a request,
Leave Server, Leave Group, Delete Server, closing a group) and lets it go
once seen gone or on none of those lists, or once Discord refuses; a friend now blocked or a request now a friendship went
by its own doing too. Done from another device, it can't tell.

Each alert is listed first in the inbox's Friend Alerts, with the person's,
group's or server's picture and name, what happened and when, and
notified as messages are (not while set to Do Not Disturb, and only with
desktop notifications on), in front too; its click opens the DM with the
person, when there is one. A request that came is only listed when the
friend request's own notification, with Accept and Ignore, tells of it. Settings choose which of the four kinds are
told of, and whether a start tells of what went while BACKCORD was
closed: each account's lists and its last 200 alerts are kept by user id in
the data folder's `relationship-alerts.json`, and an account's first
online snapshot is compared with them. The file isn't encrypted, as
`layout.json` isn't.

Those this account blocked are listed at the end of Settings, Discord, as
Discord's client lists them under Ignore & Block: "Blocked accounts" with
the count, then each by avatar, name and, under a display name, username,
five at first and five more with each "See N more". It comes from READY's
relationships of type 2, kept current as above, and shows only while
someone is blocked. Unblock on a row is the menu's `DELETE`.

## Privacy and safety

Settings' Content & Social and Activity Privacy pages (and Chat, for
`convert_emoticons`), and each server's
menu's Privacy Settings, change two fields of the account's settings
protobuf (`PreloadedUserSettings`): `privacy` (field 8) and
`text_and_images` (field 6). BACKCORD reads them from READY's
`user_settings_proto` and USER_SETTINGS_PROTO_UPDATE into
`Snapshot::privacy` (`backcord_discord::privacy`), and changes one by
reading the settings (`GET /users/@me/settings-proto/1`) and sending that
field whole with `PATCH /users/@me/settings-proto/1`, the fields BACKCORD
doesn't know kept as they were, since Discord resets what a PATCH leaves out
of a top-level field.

- DMs from server members: `default_guilds_restricted` for servers joined
  later, `restricted_guild_ids` for each server. Turning the first over
  asks, as Discord does, whether it goes for the servers joined already;
  Yes puts every server in the list, or empties it.
- Friend requests: `friend_source_flags`, a `UInt32Value` of
  MUTUAL_FRIENDS (2), MUTUAL_GUILDS (4) and NO_RELATION (8); left out, all.
- The spam filter: `dm_spam_filter_v2` (unset means non-friends).
- Sexual media: `explicit_content_settings`, Show, Blur or Block for
  servers, DMs from friends and DMs from others (unset blocks it in DMs from
  others and shows it elsewhere). Gore (field 32) and self-harm (field 35)
  have filters of the same shape, which BACKCORD reads and follows but doesn't
  change yet; unset, it blurs them, its own choice. Media marked as several
  takes the strictest.
- Who sees the full profile: `profile_visibility`.
- Activity: `default_guilds_activity_restricted_v2` for servers joined
  later, `activity_restricted_guild_ids` and
  `activity_joining_restricted_guild_ids` for each server, and
  `allow_activity_party_privacy_friends` and `_voice_channel` for joining
  without asking.

The window shows a change at once and puts it back if Discord refuses it.

## Reports

A message's menu (Report Message, in red, on other people's messages), a
person's menu (Report User, in the member list, a DM, a call, a mention) and
a profile's More menu (Report User Profile) open one dialog (`report.rs`, the
layer `Report`, state in `application/reporting.rs`). It asks only what
Discord's own menu says: `GET /reporting/menu/message` or `/user` (Reports
V3) gives `root_node_id`, `success_node_id`, `fail_node_id` and `nodes`;
each node's header, subheader and info, its children (the choices), its
elements (checkboxes, a dropdown, a free text with its limit, a text, a link,
a preview of the message or the user) and its button (next, submit, done,
cancel). Nothing about the categories is written in BACKCORD.

The submit is a `POST` to the menu's `postback_url`, only to
`/reporting/message` or `/reporting/user` (the discord crate refuses any
other path). Its body is `version`, `variant`, `name`, `language`,
`breadcrumbs` (the node ids walked, the first included), `elements` (each
answered element's name to an array of strings) and `channel_id` with
`message_id`, or `user_id` with `reported_user_id`. Discord refuses a user
report without `user_id` (its `UserProfileReportSubmission` says "none is
not an allowed value"), though docs.discord.food names only
`reported_user_id`; both carry the person's id. The other fields are from the
menu response or from docs.discord.food and Discord's own client strings.

After Discord takes it, the dialog shows the success node, and its
block_users, ignore_users and delete_message elements as buttons: Block and
Ignore (the same actions as the person's menu) and Delete Message (on one's
own message only). A refusal shows the fail text and lets one try again.

Not done, and why: mute_users, leave_guild, deauthorize_app and
share_with_parents are not offered; free_text's `rows`, `pattern`,
`require_all_options` and `default_selected` are ignored; a menu with a node
or an element kind BACKCORD doesn't know shows what it can, and a report that
needs one it can't answer says so instead of sending. Only the user report's
`user_id` was checked against the real Discord: the dropdown and free text answers as one-element arrays, the
breadcrumbs, and the `postback_url` form are read from the docs, and the
fake (`testing/fake_discord.ts`, `GET /reporting/menu/…`, `/_control/reports`)
only checks the body against what its own menu names.

## A DM's menu

Right-clicking a DM offers, besides Profile and copying, these:

- Pin keeps a DM or group DM at the top of the list. Discord's desktop client
  doesn't pin DMs, so BACKCORD keeps the pins in `layout.json`, on this device.
  A DM that closes loses its pin once Discord closed it.
- Add to Favorites puts it in the account's
  [Favorites](servers.md#favorites), beside channels from any server, which
  Discord keeps; Remove from Favorites takes it out.
- Start call joins the DM's call, as the phone in its header does.
- Add note writes this account's note on the other person:
  `GET /users/@me/notes/{id}` fills the dialog, a 404 meaning there's none,
  and `PUT` with `{"note": ...}` saves it, an empty one removing it. A note
  read is kept in memory, so opening a profile again asks nothing:
  USER_NOTE_UPDATE changes it, and a new session forgets them all.
- Add friend nickname, for a friend, is `PATCH
  /users/@me/relationships/{id}` with `{"nickname": ...}`, or null to remove
  it. RELATIONSHIP_UPDATE carries it back, and BACKCORD shows a friend by their
  nickname in the DM list and the friends list, as Discord does.
- Close DM is `DELETE /channels/{id}`; Discord answers with CHANNEL_DELETE,
  and the DM returns when either side writes. A call going on in it goes on,
  until it's left as any other. A Discord DM's row in the list
  has an x for it, shown while the row is selected or pointed at, as Discord's
  list has; a group's x is Leave Group, asked first.
- Remove friend is `DELETE /users/@me/relationships/{id}`, and Block is `PUT`
  on the same path with `{"type": 2}`, each after the person confirms, with
  `{"location":"ContextMenu"}` as the context. Unblock is the same `DELETE`.
  From a profile's More button all three send
  `{"location":"user profile overflow menu"}`; see [profiles](#profiles).
- Ignore is `PUT /users/@me/relationships/{id}/ignore`, and `DELETE` stops it.
  Discord marks the relationship `user_ignored`, which BACKCORD tracks to offer
  the opposite.
- Mute is `PATCH /users/@me/guilds/@me/settings` with the channel's override:
  `muted` and a `mute_config` of `selected_time_window`, in seconds or -1 for
  good, and its `end_time`. Unmute sets `muted` false. USER_GUILD_SETTINGS_UPDATE
  brings the change back, and a muted DM shows faint and counts nothing unread.
- Leave group, in a group DM, asks first with Discord's dialog, whose box
  leaves without notifying the other members. Either way it's `DELETE
  /channels/{id}` with `silent` true or false, which Discord's client always
  sends; Discord posts no "left the group" message with true. CHANNEL_DELETE
  takes the group out of the list.
- Remove From Group and Make Group Owner are offered only to a group DM's
  owner, on another of its people: in their menu in the group's member list
  and its messages, and in their menu in the group's call, under their volume
  sliders. Each asks first. Remove From Group, in red, is `DELETE
  /channels/{id}/recipients/{user}`, and CHANNEL_RECIPIENT_REMOVE takes them
  off the member list; Make Group Owner is `PATCH /channels/{id}` with
  `{"owner": user}`, and CHANNEL_UPDATE moves the crown to them, after which
  this account is offered neither.

### Group DMs: invite links and cleaning up

- A group DM's Select Friends (the header's add-people button) ends, as
  Discord's does, with "Or, send an invite link": Create makes one with
  `POST /channels/{id}/invites` and `{"max_age": 86400}`, the only field
  a group's invite takes, so it lasts a day and never runs out of uses;
  the link shows in its box with Copy. A one-to-one DM's picker, which
  makes a new group, has none.
- Clean Up Inactive Group DMs, the "..." on the DM list's Direct Messages
  heading, lists the group DMs (not message requests) whose last message
  (`Conversation::last_message`, from READY's and later messages'
  snowflakes), or whose making when none was ever sent, is about six months
  old (183 days), oldest first or newest first, each with its icon, people
  and when it was last active. Ticked one by one or with Select All (a
  thousand at most, all of them listed), Leave N Group DMs Silently is one `POST
  /users/@me/channels/bulk-leave` with `channel_ids` (in thousands, if
  more), which tells nobody; each group's CHANNEL_DELETE takes it out of
  the list and the notice says "Left N Group DMs". Discord's own
  "Couldn't leave those Group DMs. Please try again." shows on a failure,
  the details in the log. The preview lists two groups of its own.

- [Invite to server](servers.md#invite-to-server) sends them an invite to one of this
  account's servers, chosen in its submenu.

Someone who isn't a friend is offered Add friend, Accept friend request or
Cancel friend request in place of Remove friend, unless they're blocked.
Right-clicking the other person's avatar or name in the DM's messages opens
the same menu. The person's choices show only in a one-to-one DM. A message request offers
neither pinning, closing, leaving nor muting, as it waits for an answer.

A group's Leave Group says when people this account blocked are in it, and
how many (`LeaveDialog::blocked`). In a one-to-one DM's Select Friends, once
those chosen are the people of a group DM there already is, a line names it
and Open goes there; Create Group DM still makes another.

## A DM's header

A DM or group DM's header has, as Discord's does, its call, its pinned
messages, adding friends, the profile or member list, and a search. Its call
is two buttons, Start Voice Call and Start Video Call, which joins and turns
the camera on once the call connects. Once someone is in the call, the first
reads Join Voice Call and the second goes, and in the call both go; Discord's
keeps a Join Video Call for a call already on video, which BACKCORD doesn't
offer. A server's text channel has, after its icon and name,
its topic, then on the right Discord's buttons in Discord's order: the bell
of its [notification settings](messages.md#notification-settings), its pinned
messages, the member list's toggle, bright while the list shows, and the
search. The Threads button comes before the bell; see [a channel's list of
threads](servers.md#a-channels-list-of-threads).

- The topic is the channel's `topic`, from READY and GUILD_CREATE, which
  CHANNEL_UPDATE changes. BACKCORD keeps it with the channel, shared between the
  server's snapshots (`Option<Arc<str>>`), and when a channel opens, renders
  its Discord markup as a message's: mentions by name, custom emoji,
  Markdown and links. It sends the result (`Event::Topic`) again only when
  the topic changes, or when it mentions someone and the names BACKCORD knows
  change. The header shows it on one line, after a rule, cut at the last
  word that fits; clicking it shows it in full under the header, with its
  links. A channel without one shows none.

- Pinned messages open under the pin, the latest pinned first, from `GET
  /channels/{id}/messages/pins`, whose `items` carry each `message`. BACKCORD asks
  each time they open, 50 a page (the most `limit` takes): while `has_more`
  is set it asks for the page `before` the last one's `pinned_at`, up to five
  pages. Each page shows as it comes, and their pictures as they arrive,
  a slow one holding back neither the others nor the next page. The first 50
  pins of the last three conversations whose pins were open are kept in
  memory, without pictures: they show at once until Discord's answer or
  refusal takes their place (`application/put_aside.rs`). In a DM, or a channel where the
  account has Pin Messages, a pin's card has an X beside Jump under the
  pointer: Discord's Unpin Message asks "You sure you want to remove this
  pinned message?" with the message and the tip that Shift skips it, and
  "Remove it please!" sends `DELETE /channels/{id}/messages/pins/{id}` (the
  same as Unpin in a message's menu). The card goes from the list at once;
  a refusal shows as the room's error and puts the card back in its place.
- Notices, such as that someone pinned a message, joined, started a thread
  or a call, or that a poll closed, show as Discord's client shows them: a
  row of their own with an icon in place of the avatar, the author's name
  in bold in their role colour, which opens their card, what happened, and
  when. A pin's says "pinned **a message** to this channel. See all
  **pinned messages**.", linking to the message its `message_reference`
  names and to the pinned messages.
- Search, as in Discord, looks through the DM in a DM, with `GET
  /channels/{id}/messages/search`, and through the whole server in a server
  channel, with `GET /guilds/{id}/messages/search`; the box says "Search"
  and the DM's or the server's name. Results come 25 a page, each of
  `messages` a list whose first is the one found, in the order `sort_by`
  and `sort_order` ask: `timestamp`/`desc` for Newest, which each new search
  from the box starts with, `timestamp`/`asc` for Oldest, `relevance`/`desc`
  for Most Relevant. They take the member list's or the profile's place,
  under "N Results" ("No Results", "1 Result", "Searching…" while the first
  page comes, "Search" where it failed, its count kept while the same search
  runs again) and the
  Sort menu, which searches again from the first page and does nothing
  while one is on its way; a search from the box starts at Newest. Pages
  are numbered under the results as Discord's are (25 a page, `offset`,
  no `limit`; Back, five numbers with the first and last and gaps, Next;
  at most 400 pages, with Discord's warning on the last), each new page
  from its top. The words searched for are highlighted in the results and
  in the channels' names, as Discord's highlighter picks them: split at
  anything but ASCII letters, digits and `_`, common words left out, and a
  word marked when its Porter stem is one of theirs (`search_words`), but
  not in code blocks. Results from people blocked or ignored are hidden
  behind Discord's "We've hidden 1 result from users you've blocked."
  row, which shows them. With the keys still in the box, Up and Down go
  through the results that show, the one they're on outlined and scrolled
  to, and Enter goes to its message (`search::steps_results`). On the first page, ten results or more of which
  three in four are bots' or webhooks', with no `authorType:` yet, Discord's
  hint adds `authorType: user` and searches. Nothing found says "We
  searched far and wide. Unfortunately, no results were found."; a failed
  search "We dropped the magnifying glass. Can you try searching again?";
  `doing_deep_historical_index` puts "Indexing" by the count. Results in
  a thread or forum post BACKCORD hasn't opened are headed by its name from
  the answer's `threads`, with its channel beside it. Discord indexes
  a DM or a server the first time it's searched, answering 202 with code
  110000; as its client does, BACKCORD waits the `Retry-After` header's whole
  seconds (5 s without one, 60 s at most a time), asks again with `attempts=N`, and after a
  sixth 202 stops and shows that Discord is still indexing.
  `doing_deep_historical_index` on a page says older messages are still
  being indexed.
- Search on This PC, BACKCORD's own, off until turned on in Chat, looks for the
  same in the messages kept in `discord-messages/` (`cache/kept_search.rs`,
  `DiscordCommand::SearchKept`) and lists the first 25 under "On this PC" until
  Discord's first page comes, or in its place when it doesn't, as offline. It
  asks Discord nothing and keeps no index: a thread of its own reads the
  files one at a time, and with the most there can be, 300 channels of 100
  messages, that is some half a second of work (worked out, not timed). It
  takes the box's words and filters; Most Relevant is the newest first. A
  picture is listed by its file's name, so none is downloaded. What may not
  show doesn't: the window names the channels to look in (`search/kept.rs`)
  and leaves out those Discord locks, message requests, those that ask first
  for their age limit or as spoilers, and everything Password Protect locks,
  even while it's unlocked; a sealed Encrypted Message is never matched, and
  what Hide Messages, Block Keywords or a block hides stays hidden. A deleted
  message shows only with Message Logger on, marked Deleted. While the setting
  is on, a message deleted or edited in a channel not in memory is taken out
  of its file, or changed in it, before the next search and as BACKCORD
  closes; a file another program holds then is changed at the next try, and
  what was deleted isn't found meanwhile. One deleted while BACKCORD was
  closed, or the setting off, can be found until its channel is opened.
  Threads not listed aren't looked in.
- Search Inside Files (`search_files_here`), off until turned on under Search
  on This PC and doing nothing without it, looks in the text of files that is
  here already too, and never downloads one: what a file's card previews now
  in the open chat (text files, and the words Office Preview and the names ZIP
  Preview show), and the text files Message Logger saved of deleted messages,
  of those still among a channel's kept messages and with Message Logger on.
  A message is found so when its files have the words it doesn't say itself.
  The first 10 are listed under "In files on this PC", over the others, each
  with the file's name and up to 160 characters of its line; they stay over
  Discord's first page, but for messages it found too. Of a saved file, sealed
  on disk, the first 512 KB are read, 32 MB in all for one search, on the same
  thread, which stops when another search starts. The rooms left out are the
  same, files marked as spoilers are left out, and under Stream Proof's blur
  none shows. A line is covered while Content Warning (its words in the
  message or the line) or Mass Mention Shield covers its message in the chat,
  and while Trigger Warning has a word of the file's name or link. PDFs aren't
  looked in: BACKCORD draws their pages and has no text
  of them.
- The box reads Discord's filters as its client's tokenizer does
  (`backcord_discord::search`). A key may start anywhere, even inside a
  word, any letter case, and its answer may follow a space: `from:` and
  `mentions:` an id of 17 to 19 digits, `@me`, an old `name#1234` or a
  username; `in:` a channel, voice channel or thread of the server by its
  exact name, `#` first if you like, in quotes with backslash escapes when
  it has spaces, or by id, every channel of that name; `has:` image, video,
  link, file, embed, sound, poll, sticker or forward, and `authorType:`
  user, bot or webhook, each in small letters, a `-` first for messages
  without it; `pinned:true` or `false`; `linkFrom:`, `fileType:` and
  `fileName:` any word; `before:`, `after:` and `during:` (or `on:`)
  today, yesterday, week (from Sunday), month, year, a month or weekday
  (of this year or week), a year since 2015, or a day as 2026-10-13 or
  2026-10. BACKCORD sends them as the client does, each name where it first
  comes, its values once each: `author_id`, `mentions`, `channel_id`,
  `has` (`snapshot` for forwards), `author_type`, `link_hostname`,
  `attachment_extension`, `attachment_filename`, `pinned`, and `min_id`
  and `max_id`, the snowflakes of the period's local midnights, the last
  date for each. An answer that doesn't check out, such as a username
  nobody has or `has:Image`, is words; the rest of the words, each once,
  are `content`. A box holding only keys asks nothing and isn't searched.
  `from:` and `mentions:` find a username among the people BACKCORD knows,
  then in a server through the gateway's member search.
- The box draws its filters as Discord's pills: each key in semibold and
  each answer that checks out joined to it, in Discord's token inks on
  Bonfire. Backspace or Delete takes a key, or a `has:`, `pinned:` or
  `authorType:` answer, whole; names, channels and dates go a letter at a
  time. It holds 512 characters at most, one line that scrolls sideways
  to the caret, and widens while it has the keys. Escape clears it, or
  when empty lets go of the keys.
- While the box has the keys, Discord's popout opens under it. Empty, it
  offers the Filters the place has ("From a specific user" `from:`, "Sent
  in a specific channel" `in:` in a server only, "Includes a specific type
  of data" `has:`, "Mentions a specific user" `mentions:`), which a click
  puts in at the caret, and the place's History: its last five searches,
  each started search kept as the client keeps them (one already there
  goes first, one that goes on from the newest replaces it), in
  `layout.json` per server or DM, with "Clear Search History". Over it are the
  place's Saved searches: the star beside a search in the History, or over the
  results, saves it, the pencil names it (48 characters; Enter or a click
  elsewhere takes the name, Escape doesn't), and its own star takes it out.
  They're kept encrypted in `discord-to-do.json`, at most 50 in all, and
  clearing the history leaves them. With words
  typed it offers "Search for" them, then the people and the server's
  channels the word under the caret may be, three of each under "From
  User", "In Channel" and "Mentions User", which turn the word into that
  filter. After a key it lists that filter's answers, ten at most with the
  first lit: `@me` and people for `from:` and `mentions:` (the place's
  members and authors and those the member search finds; in a one-to-one
  DM its other person), the server's channels, voice channels and threads
  for `in:` (the open one first), `has:`'s nine, `authorType:`'s three,
  `pinned:`'s two; a date's key shows a calendar from 2015-05-15 to today.
  An answer, a day or a history row searches at once. Up and Down light a
  row and wrap, Enter takes the lit one or searches, and a search closes
  the popout until the box is typed in again.
- In a Discord channel, DM or group, the empty box's popout also offers
  Jump to Date, BACKCORD's own (Discord's client has none), which the
  conversation's menu offers too: the popout shows a calendar instead,
  until a day is picked, the box is typed in or loses the keys, or Escape
  goes back to the rows. A day shows the conversation from that day's
  first message; see [jumping to a date](messages.md#jumping-to-a-date).
  A day can be written too, in English or Italian ("last Friday", "3
  settimane fa", "5 March", `2026-10-13`; `typed_day.rs`): it has a row, "Jump
  to" and the day in full, under Search for, or before it and lit, so Enter
  takes it, when the calendar was open as the typing began. Only a past day or
  today is one; 3/4/2026 is read day first in Italian and month first in
  English. The filters' own words (`during: friday`) mean what they did.
- Discord's Filters dialog opens from the popout's "More filters" (dates,
  author type, and more) and "Add search filters" rows and from the
  results' "Filters" button, which counts the search's filters ("Filters
  (2)"). It reads the box into From, In (in a server), Has, Mentions, Date,
  Author Type and Pinned, each with Discord's label and line under it;
  each but Pinned takes several, chosen from a list under it, and Date up
  to four rows of Before, After or During a day from a calendar. "Clear
  Filters (N)" empties them; "Apply Filters", lit once something changed,
  writes the box as Discord's dialog does, from, mentions, in, has, dates,
  author type and pinned, then the words, and searches, or closes the
  results when nothing's left. A filter that would take the search past
  512 characters isn't added: "Unable to add filter" / "You have reached
  the maximum length for a search query." / "Back to editing".
- A page of results seen a moment ago shows at once as it was, while it's
  asked for again: the last five of the same search, in the same order.
- A server's results are headed by the channel they're in, and the search
  stays open in the server's channels. Clicking a result in another
  channel opens it on the messages around the result
  (`Action::JumpInRoom`). In an unread channel the "New" divider still goes
  in, but neither takes the view from the result nor loads the messages
  around the last read one in place of its window. Another server, a DM or
  a voice channel closes the search.
- In a server, pins and results carry no member profiles, so BACKCORD asks the
  gateway for those of authors it doesn't know yet and waits up to five
  seconds for them; then they show with their server nickname, avatar and
  role colour.
- Clicking a pin or a result jumps to it in the timeline, as a reply's
  original does; see [jumping to a message](messages.md#jumping-to-a-message).
  Pins and results show their text and name their files, without
  downloading them.
- Adding friends to a one-to-one DM makes a new group of them and the other
  person with `POST /users/@me/channels` and their ids in `recipients`, as
  Discord's client does, and opens it; the DM stays as it was. In a group,
  each is `PUT /channels/{id}/recipients/{user}`, which CHANNEL_RECIPIENT_ADD
  confirms. A group holds ten people, this account included, so the picker
  stops there, and it offers only friends who aren't there already.

## Where someone is online

A presence's `client_status` says which platforms someone is online on,
each with its own status: `desktop`, `mobile`, `web`, `embedded` (a
console) and `vr`. It says no more: which desktop or phone system, or
which console, is in no one's presence. `platforms.rs` keeps them by user
id wherever presences are read (friends' and DMs' in the tracker, a member
list's rows and updates), and this account's own from SESSIONS_REPLACE,
whose sessions name their client; a status change on one platform alone
changes the row it shows in. Someone offline everywhere leaves it, and a
new gateway session starts it over, since Discord then names only who's
online. An ended friendship with no server in common forgets the
person's presence, which Discord says no more of.

Emulate Platforms has the gateway's identify (`client::identify_properties`)
say another platform's properties, from docs.discord.food's examples of
each client: low sends its `os`, `browser` (which Discord reads the
platform from: `Discord Client` the desktop, `Discord Android` and
`Discord iOS` a phone, `Discord Embedded` a console, `Discord VR` a
headset, a browser's name the web), `device` and `system_locale`; medium
adds the client's version, release channel and system version; high adds
its user agent, architecture and build numbers. HTTP requests keep
BACKCORD's own properties, which match the user agent they go with. It
takes effect at the next identify, not on a resume.

## Profiles

Clicking someone in a channel's member list or under a voice channel, or
following a Discord `/users/{id}` link,
shows their profile in a small card beside it, whose picture or name
enlarges it into a centred one. The card leaves the dates and the roles'
heading to the full profile, and ends in a box, "Message @name", as
Discord's does: Enter opens or starts the DM with them and sends what it
holds there, without touching the DM's own composer. The box shows only for
someone BACKCORD can message, never for this account;
right-clicking a DM and choosing "Profile" opens the full one. A one-to-one
DM shows its other person's profile in a panel on the right, with the bio
cut to three lines and the mutual servers and friends. Mutual servers show their icon and
the person's nickname there; clicking one opens a card beside it with the
server's banner, member count (from READY's `member_count`), channel count
and "Go to server". Mutual friends show their avatar and status dot;
clicking one opens their profile card beside it, or their full profile from
a full profile; the person icon in the DM's header
hides or shows it, and BACKCORD remembers the choice in `layout.json`, as it
does the member list's (`members_hidden`), one for every server and group DM.
BACKCORD fetches the
profile once each time the open DM changes to someone else. BACKCORD fetches it
from `GET /users/{id}/profile` with the open server's id, so the server's
nickname, avatar, banner, bio and pronouns win over the person's own, and the
profile lists their roles in role order, when they joined Discord and the server,
and the servers and friends the account shares with them. The full profile,
the DM's panel and the profile editor's preview show the dates under "Member
Since" in one row, as the client does: the Discord logo and the account's
date, then a bullet, the server's icon (its initial without one) and the date
of joining it; a profile not asked for a server has only the first. A
friend's full profile, not the DM's panel, also shows "Friends Since", from
`since` on their relationship in READY, RELATIONSHIP_ADD and
RELATIONSHIP_UPDATE, kept for friends alone. These dates read as
the client writes them, "Nov 5, 2026", whatever date format is chosen. Profiles are kept, at
most 32 of them. One opened again within a minute is given as it is; later
the kept one shows while Discord is asked again. It's asked for sooner once
what the gateway keeps of the person changes: their server nickname or
avatar, avatar, display name, server tag, decoration, nameplate or name style,
from USER_UPDATE, GUILD_MEMBER_UPDATE, a presence's user or a message, and for
this account any USER_UPDATE or GUILD_MEMBER_UPDATE of its own, as after an
edit in another client (`Discord::changed_profiles`). A profile on screen, the
one beside a DM too, follows such a change at once, or 10 seconds after it was
last asked for (`Event::ProfileChanged`). Discord
sends no event for someone else's bio, banner or theme, so one on screen is
also asked for again every five minutes while the window is in front, and as
it comes back in front after 75 seconds (`refresh_profiles`); what shows stays
until the answer comes. This account's own profile shares its
friends and servers with nobody, so, as in Discord's client, its card shows
no mutual line, its full profile no mutual tabs, and it has no Friends
Since. Presence and activity come from the member list, since the profile
doesn't carry them; one's own says the custom status the account has set,
or none, whatever its presence, as Discord's client does, since the list's
can be from before it changed. Their
custom status, or what
they're doing, sits in a thought bubble beside the picture, as in
Discord's: two lines at most, and all of it while pointed at. On someone
else's card with a message box, a click on the bubble replies to it, as
Discord's Reply to status: the box says "Reply to NAME's status", and what it
sends goes to their DM with the status quoted (`> ` lines) above it. One's
own card, small or full, has Edit Profile in place of the friend and
message buttons, which opens the [editor](#editing-ones-main-profile).
The small card and the DM's panel list what they're doing in full; the full
profile leaves that to its Activity tab. No presence comes for this account
itself, so, as Discord's client does, its own profile shows what this session
sends and what the first other active session of the account's shows, from
READY's `sessions` and `SESSIONS_REPLACE`: custom statuses left out, each
`type:application_id:name` once, sorted as anyone's are (this session's first
among equals), with one game at most (`activity::own`,
`Snapshot::own_activities`). On a small card each activity but a bot's has
a "..." menu, as Discord's: View All Activity opens the full profile on its
Activity tab, and on one's own game Manage Privacy opens Settings' game
activity section. Discord's client sends a Spotify or console activity's
Manage Privacy to its Connections settings, which BACKCORD doesn't have, so
those have none, as other kinds have none in the client. A song's times read
as the client's, `03:05` and `01:02:03`.

The card and the full profile of someone this account blocked or ignores
first say so, with Show Profile, which shows it until it closes
(`profile/bump.rs`). The panel beside their DM does the same, and asks
again once it shows someone else.

A card opens at once with what BACKCORD already knows (the name, picture,
decoration and status from the message, the member list or the friends) and
blank lines where the username and the bio go until Discord answers; it's
placed as if 360 px tall, so it doesn't move as the rest comes. When only
part of the profile came, it says so with Try Again
(`Action::RetryProfile`).

The More button of a card, a full profile and a DM's profile panel opens
the person's menu, as a right click on them does: a member's in a server, a
DM's in their DM, and elsewhere Message, the friend request, Block, or
Unblock for someone blocked, and Copy ID. A Discord user's menu, there
and from a right click, also offers Discord's Copy Profile Link
(`https://discord.com/users/{id}`), Copy Avatar Image Link and, once their
profile has come with a banner, Copy Banner Image Link, each picture at the
largest Discord's CDN gives (`?size=4096`, a GIF for a moving one). One's own profile has no Block, as
in Discord. What opens over a card or full profile, such as the note's
dialog, a mutual server's card or a masked link's question, gives the
keyboard back as it closes, so Escape closes the profile again. Block asks
first, as from a DM's menu, and unfriending, blocking
and unblocking from there send `{"location":"user profile overflow menu"}`,
as Discord's client does from its profile's menu, in place of
`{"location":"ContextMenu"}`. Blocking ends a friendship or a friend request,
as Discord does, and neither a profile nor a DM's header offers a friend
request to someone blocked. When Discord refuses, the card
keeps what the member list knew and says so. A linked profile with nobody in
a list to show first opens with the id as its name while that fetch runs.

A profile opened in a server where this account has Manage Roles, once
Discord's answer says they're a member there, gives and takes roles as
Discord's popout does: under the pointer a role this account may take away
(below its highest role, not managed by an integration) shows an X in its
dot, which sends `DELETE /guilds/{id}/members/{user}/roles/{role}`, and a
"+" after the roles opens a menu of those it may give, each sent with
`PUT` on the same path. The card shows the change at once, the role in its
place among the server's; GUILD_MEMBER_UPDATE follows from Discord, and a
refusal shows Discord's reason as the menu's Roles do. The person's voice
channel shows on the card, the docked panel and the full profile's side
as Phoenix's does, from the voice states BACKCORD already keeps (only
channels and calls this account can see): "In voice", "In a call" for a
DM's or a group's, or "In a stage", the server's icon, the channel and the
first three there, and Join Voice, Join Call or Join Stage; while this
account is in it, Open Voice, Open Call or Open Stage shows it. Someone live
has the stream's card in its place on the card and the panel.

A profile with a theme, Nitro's two colours, is drawn in them as Discord
draws it: the card, the full profile's panel, the account's card and the
editor's preview run from the first colour to the second under a wash. The
theme is light or dark by its first colour alone, as Discord's client decides
it: light when its red, green and blue, weighed 0.299, 0.587 and 0.114, come
to at least half of full. A light theme lies under 60% white, with text in
black at 96%, 88% and 76% for the strong, subtle and muted kinds, and tiles
and boxes in 24% white; a dark one lies under 60% black, with the same text in
white. BACKCORD's own theme, light or dark, changes none of it, as Discord's
light and dark themes don't (`Inks` in
`crates/backcord-iced/src/profile/look.rs`). A profile
without a theme is drawn in BACKCORD's colours.

The profile shows each of the person's activities as a card, as Discord's does:
what they're playing, streaming, listening to, watching or competing in, or
their Hang status, headed by what it is ("LISTENING TO SPOTIFY"), with its
large picture and the small one on its corner, its details and state, and their
party's size as "(2 of 4)". A game with a start shows how long it has run,
"42:10 elapsed"; one with only an end, how long is left; a song with both, a
bar under its words, as Discord's, with how far it's got on its left and how
long it is on its right. A Spotify song is titled by the
song, then "by" the artist and "on" the album; a podcast's episode, which
has no artist, by the episode, then "on" the show. Its title opens the song's
page, `https://open.spotify.com/track/{sync_id}` (or `/episode/` when the
activity's metadata says so); a stream has "Watch stream". The line under the
name goes when it only names one of these. The activities come with the
presence, from READY_SUPPLEMENTAL's `merged_presences`, PRESENCE_UPDATE and the
member list, and the DM panel follows them live. Their pictures resolve as
Discord's client does: an application's asset from `/app-assets/`, `mp:` keys
through the media proxy, and `spotify:`, `youtube:` and `twitch:` keys from
those services' image hosts, which downloads allow for this alone; keys with
anything but plain characters show no picture. A game Discord detected has no
pictures, so its card shows the game's icon, which BACKCORD asks for once per
game with `GET /applications/public?application_ids={id}`, those that show
within 40 ms in one request, 20 at most (`application_icons.rs`), and downloads
from `/app-icons/`. Application pictures stay in the picture cache. The timers tick
once a second, and only while a profile with one shows; the same clock ticks
every 15 seconds for
[busy voice channels' times](voice.md#how-long-a-channels-call-has-gone-on)
otherwise. Matrix members and
one-to-one Matrix DMs get the same card with their name, Matrix ID, avatar and
room role.

Someone's server tag shows as a small chip, as in Discord: the badge of the
server they represent, then up to four letters. It comes from the
`primary_guild` of their user object, which has the `tag`, the
`identity_guild_id`, a `badge` hash that BACKCORD fetches from
`/clan-badges/{guild}/{badge}.png`, and `identity_enabled`, which is true while
they wear it. It's false once they stop, and null until they take up a tag
their server changed; as in Discord's client, those and one without a tag show
nothing. The chip sits after the name on each message that starts a group,
after the name in the member list and in a one-to-one DM's row, and beside the
handle on a profile card. A tag without a badge shows its letters alone.
BACKCORD learns tags from every user object it sees, with the names and avatars,
so a tag changes on screen as soon as a message, a member list row or a profile
carries the new one; a user object without `primary_guild`, as a partial one
is, changes nothing, and `null` takes it away. They are kept with the names
across restarts, with the server each is from.

Clicking a tag in a message or on a profile card opens a small card about its
server beside it, as Discord's client does; in the member list a tag opens
nothing, as there. Tab reaches the tag on a profile card, and Enter opens it
there. The card shows the tag at once, with the server's name and icon when
the account is in it, while it asks Discord for the server's profile with
`GET /guilds/{id}/profile`. Its `name`, `icon_hash`, `member_count`,
`online_count` and `description` fill in the icon, name, online and member
counts and description, and the server's id gives "Est." and the month it
was made. The banner, games and traits Discord's card also shows aren't
drawn.

Discord shows the profile to the server's members, and to anyone for a
server it lists publicly; to anyone else it answers 50001 Missing Access, and
the card says "The server has limited who can see this profile." under
"Private Server", or the server's name when the account is in it. Any other
failure says "Unable to load server profile" under "Unknown Server", and a
click on it asks again. An answer, or Missing Access, is given again for a
minute, as Discord's client does, rather than asked for; a failure isn't
kept. A server the account is in has Go to Server, and its name opens it
too, as the server rail does. A server it's not in has no button, as BACKCORD
joins servers only by invite, where Discord's client offers Join for one it
lists in Discover. Escape or a click outside closes the card.

The card shows the person's badges, as Discord's does, in pills of pictures
under the name and handle, twelve to a row, more going on to the next row:
HypeSquad, Active Developer, a Nitro subscriber's and the like, in the order
the profile lists them. The account's own card in the account menu and the
profile editor's preview set them the same way. Discord's six and a "+n"
count belongs to its badge-management experiment, which is off by default. They come from the
`badges` of `GET /users/{id}/profile`: each has an `id`, a `description`, an
`icon` hash that BACKCORD fetches from `/badge-icons/{icon}.png`, and
sometimes a `link`. Pointing at one shows its description; clicking one opens
the [badge directory](#the-badge-directory) at it. A badge missing its
description or icon is left out, and
a profile with none shows no row. Badges show on profile cards only, not
beside names in messages or the member list. On this account's own profile,
[Badge Spoofer](#badge-spoofer) can show others in their place.

The badges that level up (playing time, game variety, streaming, account age
and Quests) say little in the profile: their `description` is only the kind,
"Spielzeit". Discord's tooltip for them shows more: a large picture of the
level, the kind in grey, the level's name in capitals and how far along the
person is ("1.816 Stunden gespielt"). That comes from `GET
/users/{id}/badges`, which works for anyone. Discord answers it more slowly
than the profile, so the card doesn't wait for it: `Discord::profile` returns
at once, and `Discord::badge_levels` asks afterwards, only when a badge has a
`simple_icon_url` or a link, and gives the card its levels as
`Event::BadgeLevels`. It also puts them in the kept and saved copy of the
profile, so the next opening has them from the start, and asks once for each
kept profile, as Discord's client keeps its answer. Each of its `badges` has a `name` (the kind), an `info_label` (the
progress), a `current_tier` naming one of its `tiers`, whose `name` is the
level and `complex_icon_static_url` the large picture, an SVG. A badge
without tiers, such as Quests, shows its own name as the title and its
`simple_icon_url`. BACKCORD matches an entry to a profile badge by the
level's `simple_icon_url`, which both lists carry, else by the icon hash in
`simple_icon_raster_url`; one the person doesn't own (`owned: false`) is
skipped. A badge with no entry, such as Nitro's, keeps the plain tooltip, and
so does every badge when the request fails. The SVGs are drawn by
`decode_svg`, with resvg, and only for addresses under Discord's
`/assets/content/`: an attachment or avatar never reaches it. A badge's icon is
decoded at 40px at most. The
card is `badge_level_tip` in `crates/backcord-iced/src/profile/body.rs`,
shown as the badge's tooltip above everything else, with
Discord's own values: 200px wide, 8px corners, the picture 64px high, the
kind and progress in 14px medium and the level in 16px black.

### The badge directory

Clicking a badge on a profile opens Discord's badge directory, as Discord's
desktop client does: at its left "{name}'s badges" with their avatar,
Discord's line under it and their badges as tiles, the one clicked chosen;
at its right the badge chosen, large, its name in capitals (with the tier
reached, as "NITRO STARTER"), a line with what it says of its owner and
when it was unlocked ("Subscriber since 19/11/26 • Unlocked 19/11/26"), a
box with how it's unlocked and, for one that levels up, "{name}'s Progress"
with every tier, its picture and name, and a lock with what it takes
("1 month", "6+ years") on those not reached. Another tile shows another
badge. View Your Badges lists this account's own (those owned, then under
Available to unlock those it can still earn, each "Not unlocked yet"), and
"{name}'s Badges" goes back; on this account's own profile it shows its own
and offers neither. A Nitro badge offers Get Nitro, which opens
`https://discord.com/nitro` in the browser, to an account without Nitro.
Its X, Escape or a click outside close it.

What it shows is Discord's: `GET /users/{id}/badges` (the request that
gives the tooltips their levels) and, for this account's own, `GET
/users/@me/badges`, asked as it opens and once for View Your Badges. Each
badge has a `name`, a `description` (how it's unlocked), an `info_label`
(what it says of its owner), `obtained_at` (when it was unlocked), its
`simple_icon_raster_url` or `simple_icon_url`, a large
`complex_icon_static_url`, `owned`, `is_earnable`, and for one that levels
up a `current_tier` and its `tiers`, each with a `key`, `name`, picture,
`milestone_text` and `owned`. Discord words these in the account's language.
Someone else's list keeps only those they own. The badge clicked is found in
it as the tooltips' levels are (the level's `simple_icon_url`, else the
picture's file, a tier's too), else by its name, else by its place. Until
Discord answers, or when it fails, the profile's own badges show, each with
its description. A date Discord doesn't give is left out, as in Discord's
client. The core keeps it as `AppState::badges`
(`application/badge_directory.rs`); the window is
`crates/backcord-iced/src/badge_directory.rs`.

## The Activity panel

Above a server channel's member list, as Discord's own client, the panel shows
what people are doing and did lately. Forums, DMs and group DMs have none, nor
does a server that turned it off with `ACTIVITY_FEED_DISABLED_BY_USER`; without
either that or `ACTIVITY_FEED_ENABLED_BY_USER`, only one with under 10,000
members shows it.

The feed comes from `GET /content-inventory/users/@me`, in Discord's ranked
order, and isn't any one server's: its entries are everything Discord thinks
this account's people did. A channel shows those whose author is a member of
its server and can see it, asking the gateway for members BACKCORD doesn't know
yet, and leaves out a live entry of someone listed offline. Each card has the
author, the title and a 48 px picture, with their presence's picture while it's
live and the feed's otherwise. Cards say:

| Entry | Icon | Time |
| --- | --- | --- |
| Game or Activity, live | controller, green | `for 12 min`, from the presence or else the entry |
| Music or show, live | music or TV, green | the same |
| Finished | the same, grey | `3h ago`, in Discord's steps |
| The week's top game | trophy | `Most played: 13h` |
| The week's top artist | trophy | `31 tracks this week` |

Times step by the minute, on a timer that runs while there are cards, where
Discord's client ticks seconds. Other content types and the feed's badges (new
player, streak, marathon and so on) don't show. Three cards show until the
header opens the rest, whose pictures aren't asked for until then, and the eye
in the header hides them all, as Discord's "Hide Activity Cards" does. BACKCORD
remembers that in `layout.json`, and clicking the header brings them back.

BACKCORD asks for the feed only while a server's channel shows, when the window
is focused, the gateway connected and someone used BACKCORD in the last 15
minutes, and not with the cards hidden once it has a feed. It sends the
`refresh_token` of the last answer, and asks again after
`wait_ms_until_next_fetch`, at least a minute. An answer with
`refresh_stale_inbox_after_ms` waits instead for the gateway's
`CONTENT_INVENTORY_INBOX_STALE`. A failure retries after 1, 2, 4 and 8 minutes
and then leaves the panel empty. A wait that ends while it can't ask leaves the
feed due, for the next time it can. The answer's shape comes from Discord's
client, as docs.discord.food doesn't cover this endpoint.

## The full profile's tabs

The full profile has tabs beside the card, in the client's order and by its
rules:

| Tab | Shows when |
| --- | --- |
| Board | It's one's own, or they have widgets |
| Activity | Always |
| Wishlist | It's one's own, or it's public and they're a friend or share a server |
| Mutual friends | It's someone else's on Discord, and not a bot's |
| Mutual servers | It's someone else's on Discord |

A bot's keeps Mutual Servers, as the client's bot profile has, and words an
empty one "No servers in common".

The tab is settled as it opens, as in the client: the one a card's mutual
line asks for, else the first, the Board when there is one, else Activity.
A Board that comes with Discord's answer afterwards doesn't take over, and a
chosen tab that goes falls back to the first for good. The mutual tabs read
"Mutual Friends" and "Mutual Servers" while the profile loads, and after a
failed one, then "No Mutual Friends" or "3 Mutual Friends"; the card's line
reads "1 Mutual Friend • 2 Mutual Servers", each part opening its own tab.
An empty tab shows rows the shape of what's coming till Discord has said,
then the client's words in its middle: on Activity, "You don't have any
activity here" on one's own, and on someone else's "Name doesn't have any
activity to share here" with a Message button; on a mutual tab, "You don't
have any friends in common" or "servers in common". Activity lists their activities, then, under "Recent
activity", from `GET /content-inventory/users/{id}/outbox` when the tab first
opens, what they listened to (`extra.entries[0].media`: its `title`, first
artist and `image_url`), watched (`extra.media_title`) and played
(`extra.game_name`), each with how long ago, from `ended_at`, else
`started_at`, else the snowflake of a listening session's `id`.

Board and Wishlist come only for the full profile, and only when their tab
opens, read-only: a small card and the DM's panel ask for neither. A
wishlist that failed is asked for again when its tab next opens, as is what
a tab waited for when the connection ended, and a
profile that arrives after a tab opened asks then. The client fetches a
wishlist when the window opens, and hides the tab if it's empty; BACKCORD
asks when the tab opens, and an empty one says so in a line. It leaves out
the wishlist's age check (`nsfwAllowed`) and Filter.

The Board comes with the profile: `widgets`, each `{id, data: {type,
...}}`. A game list's `data` holds `games: [{game_id, comment, tags}]`, read
as the client reads them, a game listed twice showing once and an unknown
type left out. Their headings are the client's:

| `type` | Heading | Shows |
| --- | --- | --- |
| `favorite_games` | Favorite Game | Its game and comment |
| `current_games` | Games in Rotation | Its games |
| `want_to_play_games` | Want to Play | Its games |
| `played_games` | Games I Like | Its games |
| `application` | The application's name, from `GET /applications/public` | A line that it only shows in Discord |
| `personal` | Personal | The same line |
| `clips_gallery` | Clips Gallery | The same line |

Games are named by `GET /games?game_ids=...`, at most 20 at once as the
client asks, when the tab first opens, and only if it has any. A game's
picture is `media.icon`, else `media.cover`, each `{type: "hash" | "url",
value}`, where a hash is at `/app-icons/{game}/{hash}.png`. One Discord
doesn't know is an "Unknown game", as in the client. A game's `tags` show
as chips under it on Favorite Game and Games in Rotation, by the names of
`chat::BOARD_TAGS`; one BACKCORD has no name for isn't shown.

The Wishlist is `GET /wishlists/{id}?source=user_profile`, which the client
uses for its own account's and for anyone's (one's own opens from the
[Shop](shop.md)'s Wishlist button too), the first id in the profile's
`wishlist_settings` `{id: {updated_at, visibility}}`, where visibility 0 is
private. Its only other route BACKCORD knows of, `POST
/users/@me/wishlist/items`, adds an item, which BACKCORD never sends: no
route that takes one off is known. With no
id there's nothing on it, and a 403 or 404 says it's private; a private list
of one's own loads, and says that. An item in `wishlist_items` is named by
`sku.name`, else `sku_name`, and pictured by what it is, `sku.product_line`,
else the item's `sku_product_line`:

| Line | What | Picture |
| --- | --- | --- |
| 1 | Nitro | None: the client draws its own, so the tile shows the Shop's glyph |
| 7 | Avatar decoration, by `type` 0 | `/avatar-decoration-presets/{asset}.png`, its still |
| 7 | Profile effect, by `type` 1 | `thumbnailPreviewSrc`, else `reducedMotionSrc`, `staticFrameSrc` |
| 7 | Nameplate, by `type` 2 | `/media/v1/collectibles-shop/{sku}/static` |
| 7 | Profile frame, by `type` 3 | `/media/v1/collectibles-shop/{sku}/{layer}/static`, the first layer not `responsive` |
| 7 | Bundle | `sku.preview_asset_paths.fg_static`, else the first thing in it with a picture |
| 14 | A game's item | `/app-assets/{sku.application_id}/store/{asset}.webp`, the asset being `tenant_metadata.social_layer.card_image_asset_id`, else `thumbnail_asset_id` |

A collectible's kind and `asset` are in `sku.tenant_metadata.collectibles.item`,
else the item's `collectibles_item`, or for a bundle's parts `bundle_items`
or `sku.bundled_skus`. An id, layer or asset goes in an address only when it's
letters, digits, `_` and `-` (the wishlist's own id only digits), so none
leads a request elsewhere. Each is read as the shop's catalog has it
(`wardrobe::items_of`), with a frame's layers and an effect's. `is_owned`
says it's owned. The client's card shows
only lines 1, 7 and 14; BACKCORD also shows others it can name, by the store
picture if they have one.

The page (`backcord-iced/src/profile/wishlist.rs`) says how many items there
are, has Browse the Shop, and under them square tiles, three to a row where
each is 96 px or more. A tile shows its item on nobody, with the Shop's own
previews: a decoration round a blank avatar, a nameplate on the middle one of
five blank members, an effect or a frame on a blank card, a bundle as its two
to four parts leaning together, else its picture. A tick marks one that's
owned. Under the pointer a tile lights, rises 3 px with [Phoenix
animations](../client/structure.md) (not with Reduce motion), and names the item with its
price where the Shop's catalog has been read. A click closes the profile and
opens the item's details in the Shop (`ShopInput::Open`), as soon as the
catalog has it; the Shop says when it isn't sold now.

One's own items drag into another order (`widgets::sorted::Sorted`). No route
that orders a wishlist is documented, so the order stays on this computer
(`wishlist_order` in `layout.json`, SKUs by account) and others see Discord's; what was
wished for since comes first.

Only the tiles in view and 300 px beyond are built and have their stills
asked for; those in view play as [the Shop's
cards](shop.md#moving-previews) do, with its clock for the effects
(`shop::sync_tiles`), and by the same settings. Their pictures are kept past
the core's trim while they show (`ShopInput::Wished`) and go with them.

## Avatar decorations and nameplates

What a person equips from Discord's shop shows as it does in Discord's client.
Both come on user objects, wherever Discord sends one: READY, messages and
their mentions, member lists, relationships, DM recipients and `GET
/users/{id}/profile`. `Names` learns them with the person's avatar hash and
keeps them with it, saved with the account and forgotten with the person; a
partial user object that leaves them out changes nothing, and `null` or no
nameplate among `collectibles` takes them off.

- **Avatar decoration**, `avatar_decoration_data: {asset, sku_id, expires_at}`:
  a picture 1.2 times the avatar's size, centred on it, as Discord's
  `--decoration-to-avatar-ratio` has it. It shows around the avatar on
  messages, in the member list and group DM member lists, on the profile card,
  on a call's tiles and in a DM call's offer to join (playing while they
  show: see [calls](../client/calls.md)),
  in the DM list for a one-to-one DM, and for this account on its card at the
  bottom of the sidebar and in My account. Not on the small avatar in a reply's
  quote or in a mention, where Discord shows none either. Where the status dot
  sits on an avatar, the dot is drawn over the decoration, on a ring of the
  row's colour, where Discord cuts a hole for it (`Ctx::face` in
  `crates/backcord-iced/src/pictures.rs`).
- **Nameplate**, `collectibles.nameplate: {sku_id, asset, label, palette}`: a
  strip behind a member's row, a one-to-one DM's row and this account's card.
  A DM's row shows it only while the row is selected, pointed at or focused, as
  in Discord's client, so a long DM list holds none at rest. Its gradient doesn't
  brighten under the pointer, and its picture starts fading in 5 pixels before
  the text's end. A member's row fills with a
  gradient in the palette's colour, `transparent` to 8% at 20% across, 8% to
  50%, then 20% at the right edge (30% hovered, 50% selected), with the plate's
  picture at the right end, the row's height tall, at 60% opacity (90%
  selected). Under the row's text the picture shows at 30% of that, fading to
  full 10 to 60 pixels after the text's end, where Discord masks the picture
  with `mask-image`; BACKCORD draws the row's colour over it in the same
  gradient (`PlateRow` in `crates/backcord-iced-kit/src/widgets/cosmetic.rs`).
  The account card's plate is a 10% to 40% gradient
  under the picture at 40% opacity, with no fade, filling the card and a pixel
  over its top and bottom. A row with a plate keeps 12 pixels free at its
  right, and an offline member's is faded with the rest of the row. The twelve
  palettes (`crimson`, `berry`, `sky`, `teal`, `forest`, `bubble_gum`,
  `violet`, `cobalt`, `clover`, `lemon`, `white`, `black`) have the colours
  of the client's own `darkBackground` and `lightBackground`, by the theme
  (`collectibles.rs`); a palette it
  doesn't know, such as `custom_palette`, shows the plate's picture without
  the gradient. Show nameplates in Performance (on unless turned off, kept in
  `layout.json` as `nameplates`) hides every plate: none is fetched or drawn.

Both pictures are served by `https://cdn.discordapp.com/media/v1/collectibles-shop/{sku_id}/static`,
a PNG: 288 by 288 for a decoration, 448 by 84 or 672 by 126 for a plate. The
client asks for `/animated`, an APNG, or `/video`, a WebM, and BACKCORD
asks for `/animated` (Discord's own client does on Linux and Safari), when
the [profile switches](#profile-switches) let them animate, as they do
unless turned off. Decorations, nameplates and moving avatars play for as
long as they're in sight, on every surface and whether or not the window has
the focus (`pictures::plays`; Messages' Animate, Reduce motion and a
minimized window hold them still). Discord's client plays a chat
decoration only while the pointer is on a message of the group, a list's
on its row, and all of them only with the focus. The animated picture is
fetched with its still,
and decodes the frame showing: `Picture`'s frames come from the kept file one
at a time, as a GIF's do, and a decoder is let go a second after its last frame
shows, so nothing animating off screen keeps anything. The pictures are kept in
the picture cache with avatars. Where the CDN's shop path has no such
decoration, its wearers' `asset` names the same picture:
`/avatar-decoration-presets/{asset}.png`, still with `passthrough=false` and
moving with `true` (`collectibles::preset`), which then shows at the shop
path's address. A decoration decodes at up to 160 pixels and a
plate at up to 448 by 84, where other pictures take 128, and the still ones stay
while the screen shows their person (`pictures_on_screen`).

What a member sets for one server alone, `avatar_decoration_data`,
`collectibles` and `display_name_styles` on a member object (member lists,
GUILD_MEMBER_UPDATE, messages' `member`), wins in that server, as in Discord's
client (`lw({userValue, guildValue})`); everywhere else their own show. A
member object that leaves a key out says nothing, and `null` takes the
server's off. `Names` keeps these beside the user's own, by server and user.

## Wearing collectibles

The profile editor's choice of a decoration, effect, nameplate or frame
lists what the account owns with `GET /users/@me/collectibles-purchases`:
products, each with `items` of a `type` (0 decoration, 1 effect, 2
nameplate, 3 frame) and a `sku_id`, a product that groups variants with
`variants`. The shop's come from the same catalog as the frames, the
categories whose `unpublished_at` hasn't passed; far larger, it's waited for
with what's owned there already. Wearing one, or taking it
off with `null`, is, as docs.discord.food has them, `PATCH /users/@me`
with `avatar_decoration_sku_id` or `nameplate_sku_id`, and `PATCH
/users/@me/profile` with `profile_effect_id` (Nitro only) or
`profile_frame_sku_id`, which no documentation names (a client plugin
that sets it sends it there); if that's refused, the same body goes to the
other. USER_UPDATE brings a decoration and nameplate to messages, member
lists and the account's card, and this account's kept profiles go, so every
card shows what it now wears. One clicked is first only chosen: the editor's preview wears
it, and Apply asks before it's sent. The
profile is asked for again after. One not owned is bought in the [Shop](shop.md), which
Go to Shop opens on it by its product's SKU.

## Arranging one's badges

The profile editor's Badges window asks for `GET /users/@me/badges`:
`{badges: [{badge_id, name, description, info_label, simple_icon_raster_url,
owned, hidden, is_earnable, ...}]}`, every badge Discord has, those owned in
the order the profile shows them. Saving is `PATCH
/users/@me/badges/settings` with `{display_order, hidden_badges}`, each a
list of badge ids, as Discord's client sends it (seen in its traffic); it
answers with both. Any badge can be hidden, Nitro's too; only Nitro may
reorder. The badges and the profile are asked for again after.

## Badge Spoofer

Plugins' Badge Spoofer, off by default, is Testcord's BadgeSpoofer
without anything that reaches Discord: that plugin inflates the levelling
badges through `/science` events and changes the HypeSquad house with
`POST /hypesquad/online`; BACKCORD only shows, on this account's own
profile and on this screen alone, the badges chosen in its dialog, which the
profile editor's Badges tile says only this account sees. Nobody
else sees them and the profile Discord keeps doesn't change.

Its dialog ticks Discord Staff, Partnered Server Owner, Moderator Programs
Alumni, HypeSquad Events, the Bug Hunter and the golden Bug Hunter, Active
Developer, Early Verified Bot Developer, Early Supporter and Completed a
Quest, and chooses one HypeSquad house, one Nitro level (Nitro, then
Bronze to Opal) and one boost level (1 month to 2 years), each none by
default. They show in Discord's order (staff, partner, moderator alumni,
HypeSquad, Bug Hunter, developer, early supporter, Quest, Nitro, boost),
each with Discord's own picture from `/badge-icons/{hash}.png`, the same
place a profile's `badges` come from, so they look like the real ones, and
with the link Discord's badge opens. Show my real badges too, on by
default, keeps the profile's own badges beside them in their places; a
chosen house, Nitro or boost badge takes the place of a real one of its
kind, and a badge both chosen and owned shows once.

`crates/backcord-core/src/badge_spoofer.rs` holds the badges and
`shown`, which puts them together; the window hands the core its settings
as `Action::SpoofBadges` and `AppState::shown_badges` gives a profile's
badges, which the profile's `Look` (`crates/backcord-iced/src/profile/look.rs`)
takes for the card, the full profile, the account's own card and the
profile editor's preview, made again when the settings change.

## LarpCord

LarpCord (credits in `THIRD_PARTY.md`) edits how this computer shows the
account's own profile, for each Discord account signed in or kept, in one
panel opened by the pencil on the title bar, by the Inbox. Nothing of it
reaches Discord: it's kept in `layout.json` (`larpcord_profiles`, by user
id, and `larpcord_saved`) and makes no request of its own.

The panel, top to bottom: the account, the saved profiles (newest first,
one chosen loads into the form, Delete forgets it), a preview card (banner,
avatar with its decoration, the name with a Client-side pill and an
Imported one, the username and the bio), then the username, display name,
avatar (an `https://` link or a picture file, kept as `file://` and its
path), Simulate Nitro with the banner and two profile colours (the second
makes a gradient), bio, pronouns, creation date (`YYYY-MM-DD`), the email
and phone My Account shows, the badges by public flag, the evolving Nitro
badge (1 to 72 months, Bronze to Opal; one chosen turns Nitro on), the
special badges (Quest, Orbs, the old username, gifting level and the
gifting tiers), the boost badge, the decoration and effect (from those the
Shop showed) and the connections (Website, X, GitHub, YouTube, Twitch,
Spotify, TikTok, Reddit, Steam, Bluesky, PayPal, with an optional
`https://` link). Save keeps it and turns it on for that account, Reset
forgets it and turns it off.

The name, username, avatar and decoration go through `Names`
(`backcord_discord::larp`), so the messages, the member list, calls and the
account's snapshot show them; the account panel, Switch Accounts and My
Account's username, email and phone take them in the window; the profile's
`Look` dresses one's own profile (`larpcord::dressed`) and shows the
badges chosen, with Badge Spoofer's pictures, and words for those it has
none of (Orbs, the old username, the gifting badges). The pictures chosen
are the only outside addresses BACKCORD downloads for it, and a
`file://` one only while LarpCord shows it.

A person's menu (not one's own) offers Import Profile into LarpCord, which
makes their profile as BACKCORD knows it (their name, username, avatar,
and once their profile came its bio, pronouns, banner, colours, badges,
effect and connections) this account's, keeping its email and phone; Save
Profile, which keeps it among the saved profiles; and, while this account's
profile is theirs, Remove LarpCord Import. A profile not yet fetched is
opened as a click on them would, and the rest follows as it comes.

While Stream Proof is on, everything shows as it really is except the
email and phone, whose stand-ins stay so the real ones never show on
stream.

## Profile effects

A profile names the effect its person equips, `profile_effect: {id,
expires_at}`, in `user_profile` (or `guild_member_profile`, which wins in its
server). The effect itself is the shop's. Every effect the shop sells is
known ahead: the catalog that lists the frames (see Profile frames below)
lists the effects too, and each one's layers go to
`discord-profile-effects.json` (a few hundred effects, some 150 KB), read
for one effect at a time when a card names one not among the last eight, so
the window holds none of the rest. An effect missing from it, sold since the
catalog came, is asked for once its card shows,
`GET /collectibles-products/{sku}` with the account's own login, as
Discord's client does. Either way BACKCORD takes the first item with
`effects`: its
`staticFrameSrc` (else `reducedMotionSrc`, else `thumbnailPreviewSrc`) and
`effects`, each layer with `src`, `randomizedSources` (one of which plays in
each layer in place of `src`, the same one in all), `loop`, `start`,
`duration` and `loopDelay` in milliseconds, `position` and `zIndex` (the
fields are camelCase, as the client reads them).

Discord's client plays an effect over the card for as long as its window has
the focus; BACKCORD does with or without it, from the card's opening, on the floating
card, the full profile, the DM's panel and the account's popover: playing
costs a fifth of a core on the software renderer, and nothing with Reduce
motion, when the still picture shows. An effect with no
layer that loops starts over at the end of its last layer, for as long as
the card is open.

The layers are APNGs on the CDN, 450 by 880 pixels, scaled to the card; each
picture decodes at no more than `EFFECT_SIZE`, and a layer's is asked for when
it first plays. An effect's pictures are the size of the card, so they go as
soon as its card closes (`let_go_of_effect_pictures`) rather than waiting for
the trim. The backend keeps the last eight effects (`Event::ProfileEffect`);
each card's profile points to one by SKU. A layer plays as many times as its
APNG's `acTL` says, then holds its last frame, as a browser does, and stops
asking for frames; a file that says 0 plays for as long as its layer shows.

## Profile frames

A profile names the frame its person equips in its `collectibles`, the item
of type 3 (`profile_frame` in some answers), in `guild_member_profile` before
`user_profile`. The frame itself is the shop's: BACKCORD asks for it with
`GET /collectibles-products/{sku}`, as for an effect, and takes the item with
`layers`, each `{id, type, order, anchor}` and a still at
`/media/v1/collectibles-shop/{sku}/{id}/static`; the client has no moving
version of these. The item also gives `inner_width`, `overflow_top`,
`overflow_bottom` and `overflow_horizontal`, which BACKCORD doesn't read:
it lays the layers out by the stylesheet's sizes below. `Discord::profile_frame` keeps each SKU's layers, a few
addresses, so a frame seen once comes with its card; the first time,
`Event::ProfileFrame` brings it after the card.

Every frame the shop sells is known ahead. Once a Discord account connects
with Show profile frames or Play profile effects on, `DiscordCommand::ProfileFrames` reads
`discord-profile-frames.json`, the frames kept from earlier sessions, and,
once that list is a day old, asks for the shop's catalog (ten seconds
later when there are kept ones to show, so the first channel loads first),
`GET /collectibles-categories/v2`: every category the shop has sold, some
3 MB and about a hundred frames, each frame's product as
`/collectibles-products/{sku}` gives it, a group's variants among them.
`/collectibles-shop` holds only the featured categories and answers a
`tab` of frames (`profile-frames`) with 400. The answer is read into a
frame's SKU and layers alone, keyed by its item's SKU, which a profile
names; a catalog that held none is asked for again at the next start.
What came, and each frame a profile showed since, goes back to the file, so a card wears its frame at once, the next start too. Only the layers'
addresses are kept; their pictures go to the disk's picture cache as cards
show them. The editor's preview of one's own profile, and the account's card,
take the frame its profile names, kept or asked for then.

The card draws the layers as Discord's stylesheet does, from 12px past each
side of a small card and 16px past a full one's: a `staple` once past the
end it's anchored to; a `rail` the card's height with its picture at its
anchor; a `border` repeated down the card. Frames are drawn 1312 wide, and a
staple keeps the same part over the card whatever its height, 412 at the top
and 212 at the foot, as Discord's frame maker lays them out, so a short one
hangs out less. The `back` layers go behind the card's contents and the
others over them. The full profile leaves out the staple at the foot, and
leaves room above and below the card for its top whatever the window's
height. Each layer is drawn from its picture as decoded, which is about a
card's width, scaled as it's drawn: a copy fitted to the size would be made
off the window's thread and be missing meanwhile, so the frame would blink,
and the room left above the card jump, as the window scrolls or moves to a
monitor of another scale. The profile editor's preview stands apart as a card of its own, 24
pixels from the styles and the tabs, more above where the frame's top reaches
past the card, and wears the frame as the full profile does, its layers kept
while the editor is open as a card's are while it shows; its Profile Effect & Frame tile shows the frame round a small blank
card. The card docked beside a one-to-one DM wears it too, as Discord's
sidebar does (its analytics name the frame's surfaces: the popout, the
profile modal, the sidebar and the account popout): its profile asks for the
frame as a card's does, and the panel's card narrows to leave 12 px each
side and drops to leave the top staple's reach above it (and the foot
staple's below), so the whole frame lies inside the panel's 320 px. Discord
shows frames on no member list, voice row or message. Each layer decodes at up to 460 by 1600 (`FRAME_SIZE`), as wide
as a card draws it.

A banner or avatar whose hash starts with `a_` moves: the card shows its
still WebP and plays the same address with `animated=true` (an animated
WebP, as Discord's client asks; `chat::moving_banner`) once it has come,
while animations play (`pictures::plays`), as a moving decoration does.
With animations off in Settings the moving one isn't asked for. A frame's layers and a moving banner go
when their card closes, as an effect's pictures do, rather than with the
next trim.

## Display name styles

A name can carry a style, `display_name_styles: {font_id, effect_id, colors}`,
on a user object or a member object (which wins in its server, as the
decorations do): a font, an effect and up to five colours. BACKCORD draws it
where Discord's client does: a message's author, a member list's rows, a
one-to-one DM's row and the profile card's name. `looks::name_look`
(`crates/backcord-iced/src/looks.rs`) makes the colours, as the client's
`lZ` does: lighter against a dark theme's background and darker against a light
one's, until they read, and against #333 for toon on either. A name with
its effect is painted whole as a picture (`paint::styled_name`), since iced's
text draws no gradients or strokes.

- **Fonts**, by `font_id`: 11 is the usual font, then Sakura 3, Jellybean 4,
  Modern 6, Medieval 7, 8Bit 8, Vampyre 10, Tempo 12, Monkey Bars 13,
  Mainframe 14, Headbang 15 and Journal 16, bundled in
  `crates/backcord-iced-kit/fonts` (see [its
  README](../../crates/backcord-iced-kit/fonts/README.md) for where each
  came from and its
  licence). A name in a script the font lacks shows in the usual font.
- **Effects**, by `effect_id`: solid 1, gradient 2 (the colours across the
  name from 10% to 90%), neon 3 (white letters edged in a lighter shade of
  the colour, with a halo), toon 4 (light bands edged in the dark shade),
  pop 5 (white letters edged in the darkest shade over a copy in the colour
  a little lower), glow 6 (a gradient, as Discord's client falls back to),
  prism 7 (the colours once round, back to the first) and gummy 8 (the
  letters in the colours in turn, spaces not counted; a name too long for
  its place is elided in the first colour). An effect this client doesn't know
  is drawn solid.
- **Colours** are made to read against the dark ground as the client does:
  lightened five percent of HSL lightness at a time, at most ten times,
  until they have a contrast of 3 with `#121214` (2.5 for gradient, glow and
  prism); the shades neon, toon and pop use are derived from the first with
  the client's HSL steps (`$0`).

In a server, a message's author and a member row show the style's font
alone, in the row's own colour, with none of its colours or effect, even
while pointed at (`in_server` in `looks::name_look`), so a busy channel
stays calm;
DMs, profile cards and the style's editor show all of it.

What still differs: names are drawn at rest, Discord's `STATIC` display type
and its default; the `ANIMATED` one (neon flicker, toon and pop bounce, prism
scroll and gummy squish, in the client's `_dfb989` keyframes) isn't drawn. Neon's halo is a stroke of the colour at 28% opacity,
where Discord blurs a `text-shadow`.
Toon's light bands are a guess at the gradient the client draws, whose
stops its stylesheet doesn't show.

## Profile switches

Settings → Performance → Profiles has a switch for each cosmetic that
downloads or animates pictures, as `CONTRIBUTING.md` asks, and one for
name styles (`Cosmetics` in `application/cosmetics.rs`). They're kept in
`layout.json`, unset meaning the
default, and what's off is left out before anything is fetched: the core
asks for none of its pictures (`pictures_on_screen`), and the rows the
window draws carry no address for it, so the window asks for nothing either.

| Switch (`layout.json` key) | Off | Default |
| --- | --- | --- |
| Play profile effects (`profile_effects`) | No `/user-profile-effects` or `/collectibles-products/` request for a profile's effect (`DiscordCommand::Profile`'s `effect`), and none of its layers; with Show profile frames off too, no `/collectibles-categories/v2` | On |
| Show avatar decorations (`decorations`) | No decoration on messages, member lists, DM rows, profile cards or the account | On |
| Show nameplates (`nameplates`) | No nameplate in member lists or on the account's card (`AppState::hide_nameplates`) | On |
| Animate decorations and nameplates (`moving_cosmetics`) | Their `/animated` APNG is never asked for (`animated_url` gives none), so only the still is fetched and decoded | On |
| Show name styles (`name_styles`) | Names in the UI's typeface and the theme's colour | On |
| Show server tags (`server_tags`) | No tag chip, and no badge picture | On |
| Show profile frames (`profile_frames`) | No `/collectibles-products/` request for a profile's frame (`DiscordCommand::Profile`'s `frame`), no `/collectibles-categories/v2` list of every frame (`DiscordCommand::ProfileFrames`), and none of its layers | On |

Every switch starts on, so profiles look as in Discord's client. The
switches are there for the cheaper side: an effect's layers are APNGs up
to 450 by 880 decoded frame by frame, and an animated decoration or
nameplate decodes each frame it shows, CPU and memory for looks alone,
and with effects and animation off none of that is fetched or decoded.
Decorations, nameplates and tags are a still each, decoded once, and name
styles use bundled fonts. Turning a switch off takes what it covers off
what's shown at once; turning effects on shows a profile's effect the
next time the profile is fetched.

## Editing one's main profile

Edit Profile, in the account's menu bottom left, or Edit profile in My
account, opens BACKCORD's version of the "Main Profile" tab of Discord's
Profiles settings (`application/profile_editor.rs`, the editor in
`crates/backcord-iced/src/profile/editor/`, which it shares with the [server
profile's](#editing-ones-server-profile)). It reads the profile with `GET
/users/@me/profile` and edits the fields Discord's tab has:

- Display Name, up to 32 characters. Left empty, the username shows.
- Pronouns, up to 40.
- Avatar, with Change Avatar and, when there's one, Remove Avatar, which
  goes back to Discord's default avatar.
- Without Nitro, Banner Color: the colour the card's banner shows, as
  `#rrggbb` or one of nine swatches, "Default" for none. With Nitro,
  Profile Banner, with Change Banner and Remove Banner, in its place.
- Bio, Markdown up to 300 characters, with what's left counted under it
  near the limit.

With Nitro, it also edits the profile's theme and the display name's style,
and anyone may choose the server tag to wear.

The main profile's editor is laid out as Discord's: a card up to 1200 by
800, its corners 12 round, of three columns. On its left, 241 wide on a
darker ground, its head the profile edited ("Main Profile" and its chevron,
which opens the main profile and each server's) with Hide Styles beside it,
is a column of what the profile wears, in Discord's order: the nameplate,
the avatar and its decoration, without Nitro the Banner Color well (with
Nitro the theme and banner tiles), the profile effect and frame, the display
name style with Discord's NEW, and the badges. Without Nitro, Discord's
offer is pinned at its foot, a lock over "Level up your look, only with
Nitro" and its button, where the card is 560 tall or more. In the middle,
the profile as it will show, a card of its own 400 wide; on the right its
Board, Activity and Wishlist tabs. The close is a rounded square at the
card's top right. Its avatar is 120 across and its banner 193 tall; a
server profile's banner stays 210. The tiles show what's set, never in
words: the effect and the frame worn show the little card they're drawn on
until their pictures come, and with their [profile
switches](#profile-switches) off. The profile names its effect by its SKU
alone, so the effect's pictures are asked for as the editor reads it. A
display name of characters that draw nothing would leave its style's tile
empty, so the username shows the style there. Hide Styles
folds the column away, sliding, and the Show Styles tab on the card's edge
brings it back; the profiles' switch then sits above the card.

A narrower window loses the tabs first, the preview then as wide as the
rest allows (300 to 480) in its middle, under a strip that keeps it clear of
the close; narrower still than the column and the least preview, the card
scrolls across. Whatever Themes' corner roundness, the column's left
corners round with the card's and the unsaved bar floats inside the
preview's foot, its corners as round; a name too long for its line, on the
preview, the nameplate or the name style's tile, ends in an ellipsis; the
username and pronouns, and the server tag with the badges under them, go to
a next line rather than past the card.

The name, the pronouns, the bio and the note are outlined while pointed at,
the name with a pencil at its end, and clicking one turns it into a field in
place; Enter, Escape or a click elsewhere on the card ends it. The note
opens the note's dialog, as on anyone's profile. Hovering the avatar or banner
darkens it under a pencil, and clicking it opens the file chooser, or a menu
of Change and Remove when there's one to remove; without Nitro the banner
opens the colour under it. The status bubble beside the avatar opens the
custom status. Once something changed, Discord's bar shows at the card's
foot: "Careful — you have unsaved changes!", with Reset, which puts back what
Discord has, and Save Changes.

The theme's tile has a handle for each of its two colours, top and bottom,
each opening a colour picker of saturation, brightness and hue with the
colour's code; one colour alone is used for both. The display name style's
tile opens Discord's window for it: a font, an effect (Solid, Gradient, Neon,
Toon, Pop, Gummy or Prism) and its colours, from Discord's presets or one's
own, with the name on a profile card, a message and a member row, in light or
dark, and Surprise Me. The window draws each name as names are drawn
everywhere else (`looks::name_look`, `paint::styled_name`), and
offers Discord's eleven fonts, bundled in `crates/backcord-iced-kit/fonts`.
The usual font in
Discord's usual white is no style at all. The server tag's chip under the
pronouns lists the servers this account is in that offer a tag, from their
`profile` in READY, searchable, and No Server Tag.

The Typing Indicator tile, under the name style's, is Discord's Custom Typing
Indicator (a Nitro perk, in beta since October 2026): in place of "is
typing...", three emojis that move (None, Pulse, Ring or Wave) and a word from
Discord's list ("is yapping...", "is meowing..."), which everyone in the chat
sees while its owner is the only one typing. The tile shows the line as it
stands, its emojis moving, and opens the window (`profile/typing_style.rs`):
its preview, and three slots of 40 px, each its emoji or a muted face. As in
Discord's editor, which has no field, a slot opens the expression picker, and
the emoji picked fills it and every empty slot. A custom emoji shows as its
picture alone, also from a server the account isn't in, an animated one
playing, and nothing until it comes; the preview moves them as the chat will;
the animation, which takes all three, as Discord's editor has it; the text,
its chips worded as Discord's picker words them ("is typing...", "is
yapping..."); Surprise Me, Reset (back to Discord's own line),
Cancel and Apply. Applied, it waits with the profile's other changes, and
Save Changes sends it as `typing_indicator_style` (`emojis`, `animation`,
`typing_suggestion`) in `PATCH /users/@me`, `null` after a Reset. The
editor starts from the account's own, as READY and USER_UPDATE give it. It
takes Nitro or Classic, not Basic: without, the tile does nothing and says so.

Discord's client checks the same Nitro as for server profiles: a banner, the
theme and the name style take `canUsePremiumProfileCustomization`, so
`premium_type` 2, and an animated avatar `canUseAnimatedAvatar`, so 1 or 2.
A GIF avatar without it says "An animated avatar takes Nitro." where the
client offers Nitro; the rest, the bio and the server tag included, is free.
The client's colour picker suggests colours from the avatar and has an
eyedropper; BACKCORD's takes the hex or a point on the picker.

Save Changes sends what changed, in up to three requests, as the client
does:

1. `PATCH /users/@me` with `global_name`, `avatar` and the name style as
   `display_name_font_id`, `display_name_effect_id` and
   `display_name_colors`, each `null` for none. A cleared display name goes
   as `""`.
2. `PATCH /users/@me/profile` with `bio`, `pronouns`, `banner`,
   `accent_color`, an integer, or `null` for the default, and
   `theme_colors`, the two colours.
3. `PUT /users/@me/clan` with `identity_guild_id` and `identity_enabled`
   for the Server Tag: the server's id and `true`, or `null` and `false`
   for none. The client's own code has `primary_guild_id` for `PATCH
   /users/@me` too, but its editor doesn't save the tag that way.

Discord answers each with USER_UPDATE, which brings the new name and
avatar to the account panel, messages and member lists. A picture goes
as for server profiles: the same crop and size, as a data URI, or `null`
to remove it. The avatar's menu also lists the last ones, at most six, from
`GET /users/@me/avatars` (`{avatars: [{id, storage_hash, description}]}`),
asked for as it first opens: a click wears one again, sent as `avatar_id` in
`PATCH /users/@me` once saved (one that moves takes Nitro), and its X takes
it off the list at once with `DELETE /users/@me/avatars/{id}`. The client never sends the bio, pronouns or banner to
`/users/@me`, though Discord's docs list them there.

A bio's custom emoji are `<:name:id>` or `<a:name:id>`, as in a message.
The editor shows each as its `:name:`, and saving writes a `:name:` back in
Discord's form: the bio's own emoji first, then any server's this account is
in. Discord decides whether the account may use it. A custom emoji written
or picked into the bio is kept with the bio's own, its picture asked for,
so the card's preview shows it, still or moving, as it will once saved. The
bio is saved as written, the spaces and lines at its edges too, which show as
the others do; one of nothing else is saved empty. Its mentions and times show
as a message's do, on their pills (`Profile::bio_mentions`); the preview reads
it the same way (`discord_text::written_bio`), but a person's mention shows
there as its tag. Emoji alone aren't large, as only a message's are, and
`- `, `# ` and `-# ` show as typed: Discord's client reads lists, headings
and subtext in messages alone (`markdown::parse_bio`). Quotes, code, links
and the inline styles show as a message's. A theme hidden in the bio (Fake Profile Themes' 3y3 code) stays in the field,
invisible, and counts towards its limit, so saving keeps it; the preview
leaves it out, as the card does. Another code pasted there takes its place
(`profile::newest_theme`).

Saving keeps the editor open, as Discord's does. Afterwards BACKCORD asks for
the profile again, once, for the editor, and drops the profiles it kept of
this account. The main profile's answer also fills the account's card,
which draws the tag, name style and theme from it, so it shows what was
saved without a second request. What was written or chosen while the save
and that answer were on their way stays, as a change still to save (a new
avatar or banner too, each by itself: the one that was saved isn't sent
again); the rest takes what Discord now
has. A save that fails part way, its first request through and a later one
refused, shows Discord's refusal, asks for the profile in the same way and
keeps all that's written, so what Discord took is no longer a change and
what it refused still is, and Reset goes back to what it has by then, the
theme and name style too. Save Changes waits until that answer comes.

The decoration, nameplate, effect and frame tiles open the choice of
[collectibles](#wearing-collectibles), saved as soon as one is applied. It's
laid out as Discord's client lays out its own ("Change Nameplate", "Change
Avatar Decoration" and so on): None and Shop, then what the account owns, then
"See What's in Shop", each with a lock, with no names under the pictures: a
tile's name is in its tip, and what's chosen is named by the buttons. A
search by name, which only BACKCORD has, comes first when there are more than
nine. A
nameplate is a member's row 224 by 42 with nobody on it, a decoration 64 px
alone, an effect or a frame on a little card, three tiles to a row. A
nameplate or a decoration plays under the pointer; an effect's and a frame's
tile stays still, as Discord's. The preview beside the list always plays: the
account's row among blank ones, the avatar large and at four small sizes, or
the whole card in its effect and frame. Under it are Cancel, and Apply or, for
one not owned, Go to Shop. The badges' tile opens
their [window](#arranging-ones-badges). What only BACKCORD
shows says so under its tile, "only visible to you": Plugins'
Local Decoration and the [Badge
Spoofer's](#badge-spoofer) badges, which saving never sends. Changing the username is Account Info's, with the password ([account
security](README.md#account-security)).

### The editor's tabs

The editor has Board and Activity; the wishlist, which is read only, is on [the full
profile](#the-full-profiles-tabs) alone. Activity shows what the
account's own profile lists it doing.

The Board's game lists are edited in place: each game has an X, and a tile
opens a window that adds games, at most 1 favorite, 5 in rotation, 20 liked
and 20 to play, Discord's limits. The window offers the games of `GET
/users/@me/widgets/suggested-games` (`suggested_games`, then
`suggested_wishlist_games`), or once a name is typed those of `GET
/games/autocomplete`, asked 0.4 s after the last key; their covers come from
`GET /games`, at most as many as it takes at once. The favorite has a comment, up to 100 characters
(BACKCORD's own limit: Discord documents none). A change shows in the preview and
waits for Save Changes with the rest of the profile (`ProfileChange::board`).
Games drag into another order there, and on one's own full profile, where a
move shows at once and is saved by itself (`Action::MoveBoardGame`), one save
at a time; one Discord refuses puts the list back and says why, and the
profile is read again. A refresh of the profile asked for before a move, or
while it's saved, leaves the board as moved (`ProfileView::board_moved`).

Saving is `PUT /users/@me/widgets`, `{widgets: [{id, data}]}`, which replaces
the whole board. So BACKCORD reads the profile again first and changes only the
lists edited (`widgets::edited`): other widgets, the tags BACKCORD has no name for and what
it doesn't know go back as Discord gave them, a list left empty goes, and
an answer that isn't a whole profile stops the save rather than clear the
board. Edit Tags, on the favorite and the games in rotation, opens the tags
to pick for the game clicked: the skill ones exclude one another, the rest
go together.

## Editing one's server profile

Edit server profile, in a server's menu, its header's dropdown and one's
own entry in its member list, opens BACKCORD's version of Discord's "Per-server
Profiles" settings page (`application/profile_editor.rs`, the same card
as the [main profile's](#editing-ones-main-profile)). Discord's client
offers it to everyone; it reads the profile with `GET
/users/@me/profile?guild_id=...` and edits:

- Server Nickname, up to 32 characters, with no pencil without Change
  Nickname or Manage Nicknames.
- Pronouns, up to 40.
- Avatar, with Change Avatar and Reset Avatar.
- Profile Banner, with Change Banner and Reset Banner.
- Bio, Markdown up to 300 characters, with what's left counted under it
  near the limit.

The card shows the profile as the server will, the main profile's name,
pronouns, bio, avatar and banner standing in for each field left empty,
as Discord merges them: an empty text and a missing picture both go by
the main profile. Reset shows in a picture's menu only when the server
has a picture of its own, as it stands or newly chosen.

The nickname and pronouns are free. The avatar, banner and bio take
Discord's full Nitro: the client checks `canUsePremiumProfileCustomization`,
a feature of the Nitro SKU alone, so `premium_type` 2 and not Basic (3) or
Classic (1). Without it Discord still shows them, greyed, under an offer:
"Make unique profiles for each server", "Customize your profile for every
server, from avatar decorations to bios. Only with Nitro.", and "Unlock
with Nitro", or "Upgrade Nitro" with a lesser Nitro, which opens
`https://discord.com/nitro`. BACKCORD shows the offer under the name, and
a lock in place of the pencil on each of them.

Change Avatar and Change Banner use the file chooser attachments use, then
the cropper: what's framed is cut to a file in the temporary folder, removed
once read, or by the next cut an hour or more later if it never was; a
message's picture set as either from its menu is downloaded to such a file. A moving picture (a GIF, or an animated PNG or WebP where the
account may have a moving avatar) is cut into a GIF of all its frames, at
most 1024 pixels wide, or 1360 for a banner, and made smaller rather than
shorter when it's over 10 MB. Each frame keeps up to 256 colours of its own,
counting only what changed since the one before; one that plays faster than
the 50 frames a second a GIF shows loses some, to last as long. BACKCORD
reads the picture off the UI thread, as Discord's cropper sends it: the
middle square of an avatar, at most 1024 pixels, and the middle 17 by 6 of
a banner, at most 2400 by 848, from a PNG, JPG, GIF or WebP under 10 MB,
turned upright as its EXIF says.
It keeps only that file, a PNG where the picture has transparency and
otherwise a JPEG, and a preview at the size the card gets everyone's
pictures in, 128 pixels square and 600 by 212; an
animated GIF goes as it is, so it stays animated. The full decoded picture
is dropped at once, and closing the editor drops the rest. Previews any
larger stay held by the renderer after the editor closes.

Save Changes sends what changed, as the client does, in up to two
requests, each only with fields to send:

1. `PATCH /guilds/{id}/members/@me` with `nick` and `avatar`. Discord
   answers with the member and sends GUILD_MEMBER_UPDATE, which BACKCORD's
   names already take in, so the nickname and server avatar show in the
   member list and on messages.
2. `PATCH /guilds/{id}/profile/@me` with `banner`, `bio` and `pronouns`.
   No gateway event follows; the client reads its answer.

A picture goes as a data URI, `data:image/png;base64,...`, or `null` to go
back to the main profile's; a cleared text goes as `""`. Discord's docs
say the member endpoint also takes `bio`, `banner` and `pronouns`, but the
client never sends them there.

Discord's editor also has a profile theme, an avatar decoration, display
name styles, a nameplate, a profile effect and a frame, all Nitro and most
bought from its shop. BACKCORD leaves them out of the server profile's
editor; it [shows](#avatar-decorations-and-nameplates) what people equip.
Saving keeps it open and reads the profile back, as for the main profile.

A member's server profile shows wherever BACKCORD shows them in that server:
their server avatar in the member list and on their messages, from their
member object, and their server banner, bio and pronouns on their profile
card, from `GET /users/{id}/profile?guild_id=...`, whose
`guild_member_profile` wins over their own where it isn't empty. BACKCORD
keeps a fetched profile for five minutes, but fetches it again once
GUILD_MEMBER_UPDATE changes their nickname, server avatar or anything else
of how they show (see [profiles](#profiles)), and after this account saves
its own or wears a collectible.

`scripts/ui-session do 'pick avatar PATH'` chooses a picture in the editor,
as its file chooser would.

### Anti Nickname Change

With Anti Nickname Change on (an Extra Feature, off by default), a
GUILD_MEMBER_UPDATE that changes this account's nickname in a server, given
or taken away, sets it back to what it was before (`service/keep_nick.rs`,
from the session as the event comes), with `PATCH /guilds/{id}/members/@me`,
where the account may change its own nickname or manage nicknames there.
BACKCORD's own changes, from a member's menu or the server profile's editor,
note the nickname on its way first, so their update stays; one made on
another client looks like anyone's and is set back too. It sets it back at
most five times a minute, so a bot that keeps renaming the account doesn't
start a fight. The fake's `POST /_control/rename-alice` has Bob rename
Alice.

### Mark user

Mark user (`mark_users`, on by default) adds a ticked row to people's
menus, under Local nickname in Other, their voice menu's too. Marking
someone holds the name they show by then (their local nickname over
theirs, else their server name or display name) as theirs everywhere in
BACKCORD, whatever they rename to and whatever local nickname they're given
after, and draws their name bright red in voice: channels' lists and cards,
the call's tiles, a stage's audience and the overlay. Unticking
lets the name go back to what it would be. The marks and their names are
kept beside the cache in `marked-users.json` (`local_names.rs`); with the
switch off nobody shows as marked and the names aren't held, but the marks
stay for when it's back on. Discord isn't told.

## Rich Presence

Games and tools tell Discord what they're doing through its local RPC socket
(on Windows a named pipe), which the discord-rpc library and Discord's game
SDK use. BACKCORD serves it itself while Discord is linked, so no bridge such
as arRPC needs to run, whether or not the account shares its game ([game
detection](#game-detection)): links, invites and authorizations work either
way, and what games say shows only while it does. The macOS socket isn't
served yet.

On Windows it's the first free `\\.\pipe\discord-ipc-0` to
`discord-ipc-9`: a pipe another program made first, such as Discord's own
app, stays that program's, and a game that only tries `discord-ipc-0` talks
to it instead. Only this machine's programs may connect, and Windows lets only
this account's programs write to it. `BACKCORD_DISCORD_RPC=0` turns it off.

On Linux the socket is the first free `discord-ipc-0` to `discord-ipc-9` in
`XDG_RUNTIME_DIR`, or else in `TMPDIR`, `TMP`, `TEMP` or `/tmp`. A socket
another program serves, such as Discord's own app, stays that program's, and
a game that only tries `discord-ipc-0` talks to it instead. A socket left by
an ended program of the same user is taken over. The socket has mode `0600`
and takes only that user's programs. `BACKCORD_DISCORD_RPC=0` turns it off,
and `BACKCORD_DISCORD_RPC_DIR` puts it in another directory, for Wine or a
sandboxed game that can't see the runtime directory; BACKCORD doesn't change
sandbox permissions or set up Wine's bridge.

BACKCORD answers the handshake with READY, PING with PONG, and CLOSE and
SET_ACTIVITY, where `activity: null` clears the activity; the commands
under [Local RPC for sites and apps](#local-rpc-for-sites-and-apps) work too,
and others get an error (4002). As Discord's desktop client does when a game connects, it asks
`GET /oauth2/applications/{id}/rpc` for the application's name, and the
first time the game names an image, `GET /oauth2/applications/{id}/assets`
for its images' ids. Images given by https address go to
`POST /applications/{id}/external-assets` and show through the media proxy
as `mp:` assets; each client's last 32 addresses are kept. Timestamps in
seconds become the gateway's milliseconds, and buttons become labels with
their addresses in the activity's `metadata`. Playing, Listening, Watching
and Competing activities show. BACKCORD copies only the fields it knows, so a
game can't replace the custom status or claim another application.

While the account doesn't share its game, games still connect and set their
activity, which shows once sharing is on again. The game that set its
activity last shows. When it clears it or
disconnects, the one before shows again, and once none is left, the game
detection found. The activity lasts through reconnecting to the gateway and
is never saved. Presence updates keep to Discord's limit, as every other
presence change does.

### Local RPC for sites and apps

Beside the socket, BACKCORD serves RPC's WebSocket on 127.0.0.1, at the first
free port from 6463 to 6472 (`rpc/web.rs`), as Discord's client does, while
the socket runs. Settings → Advanced → Allow discord.com to open links in
BACKCORD (on unless turned off; `own_activity::allow_discord_pages`) lets
discord.com's pages in: turned off, a page of Discord's is taken as any other
page, so one without an application closes with 4000, and Open in app stays
in the browser. A site an application names, such as Streamkit, isn't
affected. Only this computer's programs reach it. A WebSocket opens
with `?v=1`, `encoding=json` if any, and an application's `client_id`;
another version closes with 4004, another encoding with 4005.

- **discord.com's pages.** A page of `discord.com`, `discordapp.com` or
  one of their subdomains, over https, with no application (or one that
  doesn't list it), may only open its links here: INVITE_BROWSER (looked up
  with `GET /invites/{code}`, answered with `invite` and `code`),
  GUILD_TEMPLATE_BROWSER (`GET /guilds/templates/{code}`, answered with
  `guildTemplate` and `code`) and DEEP_LINK of type `CHANNEL` (a server's
  channel, a DM, or a message in one). The window comes forward and opens
  the link as one handed to a later start does, so "Open in app" on an
  invite or template page lands in BACKCORD. Any other command from such a
  page gets 4006, another deep link an error.
- **Other pages and programs.** A connection without an application closes
  with 4000, one whose application Discord doesn't know too. A page must be
  one of the application's `rpc_origins` (from `GET
  /oauth2/applications/{id}/rpc`), or it closes with 4001; a program, which
  sends no origin, is taken as one on the socket. An application looked up
  is kept ten minutes, and one not found a minute for pages; pages make at
  most ten lookups a minute (`rpc::Lookups`), and WebSockets take at most 8 of
  the 16 places, so a page can't keep games out.

Any application can name any site in its `rpc_origins`, so a page that isn't
Discord's is a stranger until it authenticates (`session::stranger`): READY
names nobody (id `0`, username `user`, in the shape of a real one), and
SET_ACTIVITY and SUBSCRIBE to the ACTIVITY_ events get 4006. AUTHENTICATE
answers with the account, and all of it works from then on. Programs, on the
socket or the WebSocket, and Discord's own sites that an application names,
are told the account in READY and set their activity at once.

Every application, on the socket or the WebSocket, may also:

- **AUTHORIZE**: the person decides. Its `scopes`, `response_type`,
  `redirect_uri`, PKCE challenge, `state` and `nonce` become the query of
  an authorization link, whose dialog opens with the window brought forward
  ([Dialogs](../client/dialogs.md)); Authorize makes it with `POST
  /oauth2/authorize` and the application gets the `code` in the address
  Discord answers with. Closing the dialog, another authorization already
  open, or Discord giving no code answers 5000. One application waits for
  one authorization at a time, and asks at most five times a minute
  (`rpc_access::count_question`; 5000 past them), so one told no can't bring
  its dialog back for ever.
- **AUTHENTICATE** with the access token it traded the code for: BACKCORD
  asks `GET /oauth2/@me` with that token, takes it only when it's this
  application's and this account's (4009 otherwise; a refused token never
  counts against the account's own login), and answers with what
  Discord said plus the token. Its scopes then allow the voice commands:
  - GET_SELECTED_VOICE_CHANNEL and GET_CHANNEL (`rpc` or
    `rpc.voice.read`; GET_CHANNEL `rpc`): the channel as RPC describes it,
    with who is in it from the gateway's voice states.
  - SELECT_VOICE_CHANNEL (`rpc`): joins as the call button does, or leaves
    with `channel_id: null`. While in another call it needs `force` (5003);
    it answers once the gateway shows the account there, within `timeout`
    seconds (10, at most 60), or with 5001.
  - GET_VOICE_SETTINGS and SET_VOICE_SETTINGS (`rpc`, `rpc.voice.read` or
    `rpc.voice.write`): only `mute` and `deaf`, which mute and deafen as
    the call's buttons do; BACKCORD's devices, modes and processing stay
    its own.
  - SUBSCRIBE and UNSUBSCRIBE to VOICE_STATE_CREATE, _UPDATE and _DELETE and
    SPEAKING_START and _STOP of a channel, VOICE_SETTINGS_UPDATE and
    VOICE_CHANNEL_SELECT. Who speaks comes from the window's call, so only
    in the account's own call; the rest from the gateway. Each tells only
    what changed after subscribing.
- **Rich Presence invites**: SUBSCRIBE to ACTIVITY_JOIN, ACTIVITY_SPECTATE
  and ACTIVITY_JOIN_REQUEST. A message asking to join (`activity.type` 5)
  that names the application, from someone else, reaches it as
  ACTIVITY_JOIN_REQUEST with the user, channel and message, so the game can
  ask its player. SEND_ACTIVITY_JOIN_INVITE waits, the first time an
  application sends one, for the person to allow its invites in a question
  (`RpcAsk::Invites`): Allow is kept (`rpc_inviters`), Don't Allow lasts until
  BACKCORD starts again, and one that comes over an open dialog is refused
  (4006). A web page's is always refused, and an application sends at most five
  a minute (`rpc_access.rs`). It then opens the DM (`POST
  /users/@me/channels`) and sends, as Discord's client does, a message with
  `application_id` and `activity` of type 1 naming this gateway session
  and the game's party; it needs the game's activity to have a join secret
  (5006). CLOSE_ACTIVITY_JOIN_REQUEST is answered. SET_ACTIVITY marks the
  activity's `flags` as Discord's client does: INSTANCE for `instance`,
  JOIN and SPECTATE for those secrets. A game subscribed to ACTIVITY_JOIN
  gets `{"secret": ...}` when Join is pressed on an invite to it, below;
  the one of its application that subscribed last gets it.

### Rich Presence invites in chat

A message with an `activity` of type 1 (JOIN) or 5 (JOIN_REQUEST) and an
`application` is a Rich Presence invite: `message.rs` keeps its type, the
game's application (`application_id`, else `application.id`), its name and
its `activity.party_id`, and the timeline shows Discord's card for it
([timeline](../client/timeline.md)).

- **Join**, on an invite to play, as Discord's client joins: the sender's
  presence, as last seen (`sightings.rs`), names the session showing the
  game, `GET
  /users/{user}/sessions/{session}/activities/{application}/1?channel_id=...&message_id=...`
  (Get Activity Secret, action type JOIN) gives its join secret, and the
  secret goes over RPC as ACTIVITY_JOIN to the game of that application
  running here and subscribed to it (`RpcBridge::join`). Discord's client
  starts the game when it isn't running; BACKCORD doesn't launch games, so
  without one the notice says "{game} is not detected" and Discord isn't
  asked. A sender no longer playing it gives "Game has ended.", and the card
  says Joined once the game took the secret.
- **Ask to Join**, on someone else's game whose activity has the JOIN flag
  (`flags` 1 << 1, `Activity::joinable`): BACKCORD opens their DM (`POST
  /users/@me/channels`) and sends, as Discord's client does, a message with
  `application_id` and an `activity` of type 5 naming this gateway session
  and their party. Their game hears of it as ACTIVITY_JOIN_REQUEST and may
  answer with an invite. A request to this account's game reaches the game
  over RPC (above); its card has no button, and inviting back from the
  window isn't done: the game sends the invite (SEND_ACTIVITY_JOIN_INVITE).

The fake's Bob plays a joinable Factorio from `bob-session` in
`bob-party`; `POST /_control/game-invite` has him invite Alice in their
DM, the fake answers Get Activity Secret for it with `bob-join-secret`, and
it keeps the `activity` of messages Alice sends.

The fake's fixture game lists `https://fixture.example` and takes the token
`fake-rpc-token` at `GET /oauth2/@me`; tests set
`BACKCORD_DISCORD_RPC_PORT` to a port of their own, and without it a test
serves no WebSocket.

## Listening to Spotify

BACKCORD's own player, the Dynamic Island, reads what the followed player
plays, paused too (`NowPlaying`, in the snapshot's `now_playing`), and asks
it with the same token: `PUT /v1/me/player/play` and `/pause`, `POST
/v1/me/player/next` and `/previous`, `PUT` or `DELETE
/v1/me/tracks?ids={id}` to like a song or take it back, and `GET
/v1/me/tracks/contains?ids={id}` once for each new song. A refusal (an
account without Premium, a token Spotify doesn't let do it) changes nothing.

### How it's followed

Spotify's apps and libraries don't tell Discord what they play; Discord's
client follows the player itself, so it shows for any player on the account,
librespot clients among them. BACKCORD does the same, so no other Discord app
needs to run. `spotify.rs` holds it.

For each Spotify link in READY's `connected_accounts` with `show_activity` on,
the setting Discord calls "Display Spotify as your status", BACKCORD uses the
link's `access_token`, or else asks
`GET /users/@me/connections/spotify/{id}/access-token`. With no such link it
does nothing. It asks `GET https://api.spotify.com/v1/me/player`, then opens
`wss://dealer.spotify.com/?access_token=...`, pings it every 30 seconds, and
answers the first message, `hm://pusher/v1/connections/{id}`, with
`PUT /v1/me/notifications/player?connection_id={id}`. After that
`PLAYER_STATE_CHANGED` says what plays, and `DEVICE_STATE_CHANGED` asks the
player again, at most every 3 seconds. With more than one link, the first that
plays shows.

As Discord's client does, BACKCORD renews a token only when Spotify answers 401,
and reconnects with a wait that grows from half a second to a minute. It asks
for the player before each connection, which is what finds a token expired,
and replaces a socket that hears nothing for three pings. A link Discord
refuses a token for, code 40012 for one revoked, is left until
`USER_CONNECTIONS_UPDATE` changes the list, which comes from
`GET /users/@me/connections`. Tokens stay in memory. Neither they nor the
socket's address reach a log; a socket that fails logs why, such as a TLS
error. The socket trusts the certificates the system trusts, as HTTPS and
Discord's sockets do (`websocket.rs`). The tests' fake dealer speaks `ws://`,
so the ignored `reaches_spotifys_real_dealer` test opens the real one with no
token and expects its 401.

The activity is what Discord's client sends, type 2 and named "Spotify":

- `details`, the song; `state`, up to five artists joined with `; `. Each
  text is cut past 128 characters, the most Discord takes.
- `assets`, `spotify:{cover}` and the album's name; `timestamps`, its start
  and end; `party.id`, `spotify:{user id}`.
- `sync_id`, `flags` 48 (play and sync) and `metadata` with `album_id`,
  `artist_ids`, `type`, `button_urls` and the album as `context_uri`. A local
  file has none of these.

It clears when the player pauses or stops, on an advert, in a private
session, and 5 seconds past the song's end with no word. A status of
invisible sends none. It joins the presence after the custom status and the
game, whatever `show_current_game` says, as that setting covers games.

Where it differs from Discord's client: an idle account keeps sharing, since
BACKCORD only sees input in its own window; a link with `show_activity` off has
no socket, so no Listen Along either; a Spotify private session shares
nothing, where Discord's client doesn't look for one; and a playlist isn't
given as `context_uri`, since telling a public one from a private one takes a
request for each.

### Listen Along

Discord's Listen Along is the client's doing, with the same token as above:
no endpoint of Discord's plays anything (Get Activity Secret takes JOIN and
SPECTATE only).

- **Listen Along**, on someone else's Spotify activity (the button under it
  on their profile card, Discord's "Listen Along") or on an invite's card:
  the song is the activity's `sync_id` (`spotify:track:ID`, or `episode`
  by its `metadata.type`), as last seen in their presence (`sightings.rs`),
  and the place in it is now minus the activity's `timestamps.start`.
  `PUT /v1/me/player/play` with `{"uris": [...], "position_ms": ...}` goes
  to Spotify from the followed link (`Along` in `spotify.rs`; the first link
  that hears it answers). Spotify's 403 `PREMIUM_REQUIRED` gives Discord's
  "Sorry pal, looks like you aren't a Spotify Premium member!", 404
  `NO_ACTIVE_DEVICE` asks to open Spotify on a device first. Discord's
  "Listen along with someone else, not yourself." and "You're already along
  for this ride." come first, and someone no longer seen listening, or whose
  song is over, gives a notice. With no linked Spotify (or one with
  "Display Spotify as your status" off, which isn't followed) nothing
  answers and the notice says to connect one.
- **Invite to Listen Along**, in the composer's + menu while this account's
  Spotify plays, in a DM, group DM or server channel it may write in:
  `POST /channels/{channel}/messages` with an `activity` of type 3
  (LISTEN) naming this gateway session and the party `spotify:{user id}` its
  Spotify activity has, and no `application_id`. A message with an activity
  of type 3, whoever sent it, shows the card "Invite to Listen Along on
  Spotify" whose Listen Along does the above with the sender's song; the
  invite holds only while they still listen.

Where it differs from Discord's client: it plays the song the person
listens to when it's pressed and doesn't follow them to the songs after
it, there is no "Listening Along" panel with Stop or listener count, and
the account's own presence isn't marked as along for the ride (it shows
what its player plays, in its own party). The invite's lack of an
`application_id` is not checked against Discord's real server.

The fake has no Spotify, so only the invite is tested against it
(`POST /_control/listen-invite` has Bob send one); `Along` is tested
against a fake Spotify in `spotify.rs`.

## Game detection

Settings → Game activity → Share the game you play is the account's own
`show_current_game` setting, which Discord's apps change too. BACKCORD reads
it from READY and settings updates and writes it with
`PATCH /users/@me/settings-proto/1`, keeping the status and custom status
[as their changes do](messages.md); it's on unless the account turned it
off, and a newly linked account shares nothing until READY says. While it's
off, nothing scans processes or downloads the game list, and what games say
over the RPC socket, which stays served, doesn't show.

Every 15 seconds (half a second against the test server, for tests) a
blocking task lists this user's processes with
`sysinfo`, built with only its `system` feature: each one's executable, start
time and user, and the command line only for Wine processes and the few
rules that need arguments. It never reads CPU, memory, environments or
threads, and drops the process list after each scan. On Windows a process is
asked for its executable and user once, not at each scan: it keeps both while
it runs. One that doesn't tell them is asked at each scan of its first minute,
as one just started may not have its path yet, and once a minute after. A
process seen before and unchanged isn't matched again. Wine and Proton processes match by the Windows program
in their command line, and runtime helpers, crash reporters and anti-cheat
services don't count. The game started last shows and stays while it runs.
One that ended clears after two scans without it, up to 30 s. Only the
game's name, its application id and when it started go to Discord.

Status while playing, as Vencord's AutoDNDWhilePlaying does it
(`application/game_status.rs`): while a game plays (one detection found, or
one a program says over Rich Presence or the Activity open here, unless
ignored; a Custom Activity alone isn't one, though a game under it counts),
the status goes to the one chosen, Do Not Disturb unless another is, and
back to the one before once none plays, unless it was changed meanwhile.
One set for a time goes back until the same time, or to Online once that
has passed. The one before is kept in `layout.json` (`game_before`), with its
account's id: with BACKCORD closed during the game, it comes back at the next
start. A status already the one chosen, or Invisible, is left as it is.
The snapshot's `game_running` says whether a game plays.

Ignore Activities (`own_activity::Ignored`), as Equicord's IgnoreActivities
does it: a game or activity whose name (case aside) is listed never shows,
and the next source's shows instead; with only those turned on showing,
every one not listed is ignored. The Custom Activity always shows. The
names seen this run, at most 50, are kept for Settings' list
(`own_activity::seen`), whether ignored or not. All those running now
(`own_activity::running`), not the one that shows alone, ignored or not, are
what [Per-game settings](../client/window.md#the-window-and-the-desktop) follow.

Rich Presence comes first, then the custom games, Discord's list and Steam.
A custom game is an executable and the name to show after Playing: a file
name matches the executable in any folder, a full path only there, and
Windows and Wine paths ignore case. A full path is taken to the file it
reaches through junctions and symbolic links, as a running process's path
is, so one written through either still matches. Custom games are this device's, kept in
`layout.json`, and a change rescans at once.

Discord's list comes from
`https://cdn.discordapp.com/detectables/games-v1.json`, about 4 MB, as
Discord's desktop client fetches it. BACKCORD keeps this platform's executables
and the Steam ids in `discord-games.json` beside the account cache, which
accounts share, and the CDN's ETag in `discord-games.etag`. It asks again a day
later with the ETag, so an unchanged list costs a 304; a failed download keeps
the old list and tries again an hour later. Memory holds only a hash of each
executable's file name. A process whose name has one has the file read again
for that name's rules, once per scan for all such processes, and the rules are
kept for the next scans.

Discord's list names many games only by their Windows executable. Steam's
`libraryfolders.vdf` and `appmanifest_*.acf` fill in: a process under a
game's install folder is that game, under Discord's identity when the list
has its Steam id and else under the manifest's name. Proton, the Steam Linux
Runtime and any other install with a `toolmanifest.vdf` don't count, nor do
the Steamworks redistributables. The manifests are looked at at most once a
minute, only those whose size or date changed are read, and all of them every
ten minutes. They come from Steam's usual folders, its Flatpak's and the libraries they
name. The list is read again only when the games installed change; no game's
files are walked. A sandbox that hides the host's processes from BACKCORD
hides their games too.

These take effect at startup:

- `BACKCORD_DISCORD_GAME_DETECTION=0` turns off scanning and the list's
  download. Rich Presence stays, under `BACKCORD_DISCORD_RPC`.
- `BACKCORD_DISCORD_GAMES_CACHE=/path/games.json` keeps the list there.
- `BACKCORD_DISCORD_GAMES_FILE=/path/rules.json` uses that list instead of
  Discord's. Steam still matches; point `BACKCORD_STEAM_DIR` at an empty
  folder too to match only the list.
- `BACKCORD_STEAM_DIR=/path/to/Steam` reads Steam's manifests from there.

A list of your own takes Discord's shape. Use `win32` for a Wine game and
`darwin` on macOS, leave out `id` for a game Discord doesn't know, and give
`arguments` to tell apart games one runtime starts:

```json
[
  {
    "id": "123456789012345678",
    "name": "My Game",
    "executables": [{ "os": "linux", "name": "my-game", "is_launcher": false }]
  }
]
```

`shows_status_and_games` in `crates/backcord-discord/tests/fake_server/account.rs` gives
the socket, the list and its cache private paths, and plays a handshake,
activities, images, clearing, several clients, the share setting and a detected
process through to the fake gateway. Other runs against the fake leave Rich
Presence and detection off unless those paths are set, so they never take the
desktop's socket.

`backcord-game-detection-probe` measures the detector alone, without Discord,
and prints counts, times and heap, never process names or paths (what each part
costs beside how it was: [measurements](../measurements/README.md#what-looking-for-games-costs)):

```sh
nix develop path:./nix --command cargo build --profile measure -p backcord-discord --bin backcord-game-detection-probe
target/measure/backcord-game-detection-probe /path/to/discord-games.json 30
```

## Role icons

A role with an icon (`icon` on the role, from GUILD_CREATE and GUILD_ROLE_*)
shows it 20px beside its group's name in the member list, and the highest role
with an icon shows 16px before a member's tag in the list. The picture is
`/role-icons/{role}/{hash}.png?size=64`. Only a server with the `ROLE_ICONS`
feature, or at boost level 2 or 3, shows them: Discord keeps a role's icon when
a server loses its boosts, and its client stops drawing it, so BACKCORD does too.
GUILD_UPDATE brings the change. Unicode-emoji role icons and the icon beside a
message author aren't drawn.

## Bot accounts

Bot Accounts (Plugins → Tools, off by default) adds Add a Bot Account to
Switch Accounts: a bot's token, checked with `GET /users/@me`, becomes a
saved account beside the people's, marked BOT there and on the sign-in
screen. The code is `backcord_discord::botlogin`.

A bot's login is kept as `Bot <token>`, the value of its requests'
`Authorization`, and that start is how every layer tells it from a person's:

- **Requests** carry the bot's `User-Agent` alone: no `X-Super-Properties`,
  client hints, locale, time zone or cookies. Only the routes Discord
  documents for bots leave BACKCORD (`botlogin::verdict`): the rest, such as
  search, relationships, quests, billing and profiles, fail here with
  `BotOnly`, as Discord would answer them 401 or 403 and stop answering an
  address that collects many. Read acks, the account's settings and
  logging out are answered here as done, so what BACKCORD shows read stays
  read on this device only.
- **The gateway** identifies with `intents` and the properties `os`,
  `browser` and `device` all `BACKCORD`, without `capabilities`,
  `client_state` or Emulate Platforms. When Discord closes it with 4014,
  BACKCORD reads the application's flags (`GET /applications/@me`),
  identifies again with only the privileged intents it has, and names the
  missing ones in a notice and in the plugin's settings. Commands only a
  person's client sends (subscriptions, streams, deleted-entity requests)
  aren't sent, and members are asked one server a request.
- **READY** lists a bot's servers as unavailable and each arrives in a
  GUILD_CREATE, with its members, voice states and threads; it has no read
  states, relationships, settings or DMs. What a server holds as it arrives
  counts as read.

While BACKCORD runs as a bot, the rail's Add a server, Quests and Explore
and the DM list's Friends, Requests and Shop hide and don't open, and with
no DM open it lands on its first server.

Member lists come only to a person's subscribed session, so a bot's is laid
out here (`service/botlogin_members.rs`): the server's members, asked with
gateway op 8 (`query` empty, `limit` 0, with presences when the bot has the
Presence intent), or with `GET /guilds/{id}/members` when the gateway holds
member requests back or left one unanswered, become the
GUILD_MEMBER_LIST_UPDATE a person would get: those who can read the channel,
under their highest hoisted role, then online, then offline. Both take the
Server Members intent; without it the list is empty. Up to 2000 members of
the server on screen are kept, those around first; the list is as it was
asked, so who joins, leaves or comes online later shows when the server is
opened again. The fake's bots are
`backcord-test-bot-token` and `backcord-test-bot-limited`
(`tests/fake_server/botlogin.rs`).
