# Server settings

Server settings, in a server's menu after Hide muted channels and in its
header's dropdown after Invite, open BACKCORD's version of Discord's Server
Settings (`application/server_settings/`): a screen over the window, as
BACKCORD's own settings are, with the server's name heading a sidebar of the
pages this account may change and the open page beside it. Discord's
client offers its settings to anyone with Manage Server, Manage Roles,
Administrator, Ban Members, Manage Nicknames, either expressions
permission, Manage Webhooks, View Audit Log or View Server Insights
(`canAccessGuildSettings`); BACKCORD offers them once at least one page it
has is open to this account. Each page shows only with its own
permission:

- Server Profile, with Manage Server: the server's name (2 to 100
  characters), icon, banner colour, up to 5 traits (24 characters each),
  description (up to 300) and whether only members see it all.
- [Server Tag](#server-tag), with Manage Server, on a server whose boosts
  unlock one (`GUILD_TAGS`): the tag its members may wear, its badge and
  colours.
- Engagement, with Manage Server: the channel system messages go to and
  which of them Discord sends, members' default notifications, the
  inactive channel and its timeout, and the [Server
  Widget](#server-widget).
- Boost Perks, with Manage Server: the server's banner and invite
  background, each locked until its boost level, the boost progress
  bar, and the [Custom Invite Link](#custom-invite-link).
- [Emoji](#emoji) and [Stickers](#stickers), under Expression, with
  Manage Expressions or Create Expressions: the server's custom emoji and
  stickers.
- [Soundboard](#soundboard), under Expression, with the same: the
  server's soundboard sounds.
- [Official Messages](#official-messages), under Expression, with Manage
  Server, on a verified or partnered server: their colour.
- [Members](#members), under People, with any of Manage Server, Kick, Ban
  or Time Out Members, Manage Roles and Manage Nicknames: the server's
  members, found by name or id.
- Roles, with Manage Roles, under People: the server's roles, their order,
  and each role's name, colour, icon, permissions and members.
- [Member Applications](#member-applications), with Kick Members, under
  People: the server's applications to join.
- [Invites](#invites), with Manage Server, under People: the server's
  invites, and pausing invites and DMs.
- [Access](#access), with Manage Server, under People: how people join,
  the rules new members agree to, and whether the server is
  age-restricted.
- [Safety Setup](#safety-setup), with Manage Server, under Moderation: the
  verification level, whether moderators need two-factor authentication,
  and the sensitive content filter.
- [AutoMod](#automod), with Manage Server, under Moderation: the server's
  AutoMod rules, making, changing, switching and deleting them.
- [Audit Log](#audit-log), with View Audit Log, under Moderation: who did
  what in the server.
- [Bans](#bans), with Ban Members or View Audit Log, under Moderation: the
  server's bans, and revoking one, which takes Ban Members.
- [Moderator Board](#moderator-board), under Moderation, BACKCORD's own,
  with View Audit Log or any permission over members: joins, departures,
  bans, kicks, timeouts and AutoMod on one page.
- [Webhooks](#webhooks), with Manage Webhooks, under Apps, where Discord's
  Integrations is: the server's webhooks, the [channels it
  follows](#channels-followed) and, with Manage Server too, its [apps and
  bots](#bots-and-apps).
- [Enable Community](#community), under Community, with Manage Server and
  Administrator, which turning Community on takes; once on, it's
  Community Overview, with Manage Server.
- [Onboarding](#onboarding) and [Welcome Screen](#welcome-screen), under
  Community, with Manage Server, on a Community server.
- [Server Template](#server-template), after a line, with Manage Server:
  the server's template, made, synced, renamed and deleted, and its link.
- [Server Backup](#server-backup), under it, BACKCORD's own, with Manage
  Server: the server saved to a file, and what changed since.
- [Server Insights](#server-insights), under Insights, with View Server
  Insights: how the server is doing.
- [Delete Server](#delete-server-and-transfer-ownership), last, in red,
  for the owner: deleting the server.

A heading with no page under it doesn't show, so someone who may only
manage roles sees People, and Apps with App Directory, which leaves the
settings for BACKCORD's App Directory.

Discord's other pages, such as Discovery, are left out on
purpose; the plan is kept outside the repository. Server Insights is a page
here, where Discord's client has a link to its web dashboard.

Only the open page's settings are held, from when it opens to when it
closes: opening a page asks Discord for it, and leaving it drops it. Each
page but Members, Invites, Safety Setup, AutoMod, Audit Log and Bans, which
act at once as Discord's do, edits a draft against what Discord sent. Once the draft differs,
Discord's bar shows over the bottom of the page, "Careful — you have
unsaved changes!", with Reset and Save Changes; until one is chosen,
choosing another page, Escape and the close button shake the bar red
instead, as Discord's does; the third try in a row leaves without the
changes, and a change to the draft starts that count again. A notification
clicked shakes the bar too, but is no try at leaving. A page without
the bar holds back what's written on it too, once, saying there are unsaved
changes: an open webhook, AutoMod's, a sticker's or a sound's form, and
Server Template's title and description, which Sync would replace. The next
try goes on without them. Save Changes sends only what changed, and
Discord's answer replaces the page, so the bar goes. A refusal keeps the
draft, with Discord's words: a field it refused reads "Name: Must be
between 2 and 100 in length.", from the `errors` of its 50035. Where a save
takes more than one call (the widget, the Custom Invite Link, Community)
and Discord takes only the first, what it took is no longer unsaved, and
the page names what wasn't saved. Where Discord took a save (a role's,
Access, two-factor for moderators) but its page didn't come after, the
error says just that, not that the save was refused.

A page, or a list on one, that Discord doesn't send says why, with Try
Again, and is never shown as empty. A new
snapshot closes the settings once this account may change none of their
pages, or isn't in the server (not while Discord reconnects), and a change elsewhere, which GUILD_UPDATE
brings, shows unless the draft changed the same field.

### Pages changed elsewhere

Integrations' webhooks, Invites, AutoMod (and its count on Safety Setup),
Onboarding and the Welcome Screen are told of a change made elsewhere
without what they now are: WEBHOOKS_UPDATE for webhooks, GUILD_UPDATE for
Onboarding and the Welcome Screen, and the audit log's new entries
(GUILD_AUDIT_LOG_ENTRY_CREATE, which takes View Audit Log) for invites
(`action_type` 40 to 42) and AutoMod's rules (140 to 142), whose own events
go to bots alone. While the page is open, it's fetched again three seconds
on, once for all the changes made meanwhile, and once more if another came
since; with no such page open nothing is asked. What was written on the
page stays, and the rest follows; a webhook deleted elsewhere closes. A
refusal leaves the page as it was. The entries of kicks, bans, timeouts
and AutoMod pass on whole (`Live::ServerModerated`), for an open
[Moderator Board](#moderator-board).

Several pages show a part of the same `GET /guilds/{id}`: Boost Perks,
Engagement, Community, Official Messages, Server Tag, Emoji and Stickers.
The answer one of them got serves the next for up to five minutes, while
connected (`backcord-discord/src/service/kept_settings.rs`). It goes as
soon as GUILD_UPDATE says the server changed, as this account changes it,
and in a new session, and an answer asked for before any of these isn't
kept. The other pages, a page asked for again because it changed and what's
read after a save ask Discord each time.

Invites, Integrations, AutoMod, the Welcome Screen and Onboarding, once
seen, show at once when they're opened again while the settings stay open,
with nothing open on them, and are asked for as they always were. Until the
answer takes the kept page's place nothing on it can be changed or sent; a
refusal takes the page away and says why, with Try Again. What's kept goes
with the settings, and as App Lock shuts.

Server Profile reads `GET /guilds/{id}/profile` and saves with `PATCH
/guilds/{id}/profile`, as Discord's page does, with `name`,
`description`, `icon`, a data URI or `null` to remove it,
`brand_color_primary`, `#rrggbb` or `null` for the icon's (with
`custom_banner: null`, as a colour takes a picture's place), `traits`,
each `{label, position, emoji_id, emoji_name, emoji_animated}`, a Unicode
emoji by its shortcode's name, and `visibility`, 1 for anyone and 2 for
members (3, anyone with recruiting on, is read as 1); a server in Server
Discovery stays public. Discord
answers with the profile and sends GUILD_UPDATE. A trait's emoji is
picked in its field, a Unicode one without its skin tone; the games the
server plays aren't shown. Change Server Icon reads
the picture off the UI thread as the [profile
editor](people.md#editing-ones-server-profile) reads an avatar: the middle square,
at most 1024 pixels, with a 128-pixel preview. An animated icon takes boost
level 1 (`ANIMATED_ICON`).

Engagement and Boost Perks read `GET /guilds/{id}` and save with `PATCH
/guilds/{id}`, as Discord's pages do. Engagement sends
`system_channel_id`, `system_channel_flags`,
`default_message_notifications`, `afk_channel_id` and `afk_timeout`. Its
four switches each turn a bit of `system_channel_flags` off, as Discord's
page has them: welcome messages (1), the sticker reply to them (8), boosts
(2) and setup tips (4); bits BACKCORD doesn't show stay as Discord has
them. The switches wait for a system channel and the timeout for an
inactive channel, offering Discord's 1, 5, 15 and 30 minutes and 1 hour.
The channel lists are the server's text channels, without forums and
announcement channels, and its voice channels, each in the sidebar's
order. Boost Perks sends `banner`, `splash` and
`premium_progress_bar_enabled`: the banner opens at level 2 (`BANNER`), an
animated one at level 3 (`ANIMATED_BANNER`), and the invite background at
level 1 (`INVITE_SPLASH`), and below its level each reads "Level N" with
Unlock with Boosting, as Discord's do. Both pictures are read as the icon is, cut to
16:9, at most 1920 by 1080, with a 480 by 270 preview. GUILD_UPDATE, which
follows each save, reaches the open page, so a level reached elsewhere
unlocks its pictures; it keeps the snapshot's banner and owner current too.

### Custom Invite Link

Boost Perks ends with Invite URL, as Discord's page does: `discord.gg/` and
the code in a field, how many joined by it ("12 uses"), and Remove Custom
Invite Link, which empties the field. A server without `VANITY_URL`, which
Discord gives at boost level 3 or to a partnered or verified server, has
"Level 3" and Unlock with Boosting there. A space typed becomes a dash,
and the code stops at 25 characters. With it, the page reads `GET
/guilds/{id}/vanity-url` (`code` and `uses`), with the guild when the
gateway gave its `vanity_url_code`, else after it, and the
bar's Save Changes sends a changed code after the rest with `PATCH
/guilds/{id}/vanity-url`, `{"code": "..."}` or `{"code": null}` to take
it off, confirming with two-factor authentication when Discord asks. A
code with more than letters, numbers and dashes holds the save back with
Discord's "Custom Invite Links can only contain letters, numbers, or
dashes."; Discord refuses a code that's taken (50020) or not 2 to 25
long. GUILD_UPDATE brings `vanity_url_code` but not the uses, which the
page keeps from its last answer.

### Server Tag

Server Tag, after Server Profile as in Discord's sidebar, shows only on a
server whose boosts unlock it, `GUILD_TAGS` among the features READY and
GUILD_UPDATE give. It reads `tag`, `badge`, `badge_color_primary`,
`badge_color_secondary` and `badge_hash` from `GET /guilds/{id}/profile`,
and the guild's features for its badge packs. Discord's words head it,
then Enable Server Tag, the rest faint until it's on; beside them the tag
as members will wear it (the badge Discord drew shows until another badge
or colours are chosen); and
Choose Name (2 to 4 letters or numbers: "You may use max 4 characters,
alphabet and numbers."), Choose Badge, a grid of Discord's badges, 0 to 9
always and each pack's five (21 to 40) locked without its
`GUILD_TAGS_BADGE_PACK_PETS`, `_FLEX`, `_PLANT` or `_CREEPY_CRAWLIES`,
and Choose Color: Discord's 13 pairs of colours, named in their tips, the
badge's own, and any two. A profile whose `visibility` is 2 is private,
which the page warns of.
Save Changes sends `PATCH /guilds/{id}/profile` with all four fields, as
Discord's page does, or `{"tag": null}` once the switch is off; the
answer gives the new `badge_hash`. The badge's own colours go as `null`
for both. Adopt Tag puts the saved tag on this account as the profile
editor's Server Tag does, then reads the profile again.

The fake's "Server" is the one to test these pages on; its comments say
what each route takes and refuses. `scripts/ui-session do 'pick ...'`
chooses a server icon, banner, invite background, role icon, emoji or
sticker as the file chooser would; `scripts/ui-session --help` lists them.

## Roles

Roles lists the server's roles highest first, @everyone apart above them
as Default Permissions, with each one's members, a search box and Create
Role. Discord's client lets this account change only roles below its
highest, unless it owns the server; the rest show a lock, whose tooltip
gives Discord's reason, "Role is locked because it is your highest ranked
role…" or "…a higher rank than your highest role.", and open to be viewed.
A role an integration manages, a bot's or the boosters', can't be copied,
deleted or given by hand. A drag ends, moving nothing, when a role made,
deleted or moved elsewhere changes its place. Dragging a row by its handle, or its menu's
Move Up and Move Down, reorders the roles below the locked ones.

A role opens beside the list of them all, @everyone last, where another is
picked or created, on four tabs, as Discord's editor has them:

- Display: the name, up to 100 characters; Role Style, Discord's Solid,
  Gradient and Holographic tiles, the last two only where the server has
  `ENHANCED_ROLE_COLORS` (else "Unlock new role styles with Boosting.");
  a colour from Discord's 20 swatches, any other from the last swatch's pad
  or written as `#rrggbb`, or none (Discord's grey, saved as 0).
  A gradient has a Primary Color and a Secondary Color, picked in turn
  (`colors.secondary_color`); Holographic is Discord's one three-colour
  set (11127295, 16759788, 16761760), which picks no colours, and a colour
  picked for it makes the role solid again. The icon, from boost level 2 (`ROLE_ICONS`),
  an image up to 256 KB and not animated, read at most 128 pixels square,
  or a Unicode emoji from the emoji picker, which leaves out the servers'
  own, each taking the other's place. Discord's preview under them: Wumpus,
  in the role's colours and with its icon, saying "rocks are really old" on
  the grounds of Discord's four themes; then "Display role members
  separately", "Allow anyone to @mention this role" and View Server As
  Role.
- Permissions: Discord's 49 permissions in its eight groups, with its
  titles and descriptions (51 on a Community server, with Stage's), a
  search box, and Clear permissions. Once the role holds any permission
  Discord counts as elevated (those its moderation 2FA covers: Kick, Ban,
  Administrator, Manage Channels, Server, Messages, Roles, Webhooks,
  Threads and Expressions, Timeout), Discord's warning heads the list:
  "This role has potentially dangerous permissions: …", naming them, and
  "Elevated permissions grant higher levels of access to server settings,
  and should only be granted to highly trusted mods." They're switches, as Discord's are,
  in a list view that makes only the rows in sight. A
  switch is locked when this account holds that permission through none
  of its roles, or when turning it off on one of its own roles would take
  it from the account; the lock's tooltip gives Discord's reason. Clear
  permissions is locked the same way.
- Links (not for @everyone or a managed role): the role's Linked Roles
  requirements, from `GET /guilds/{id}/roles/{role}/connections/configuration`
  (Manage Roles), read when the tab opens: groups of requirements, a
  member meeting any one group in full, so several groups say "Must
  connect at least one" and a group of several "Must connect all". Each
  shows the connection's service (or an app's id) and its test as Discord
  sends it, a metadata field, an operator as a symbol (≤, ≥, =, ≠) and a
  value. Clear all sends `PUT` of the same address with `[]`; a refusal
  keeps the list and says why. Discord's "Linking a connection or app…"
  heads it, and its warning that requirements can be added only to a role
  without members shows while it has any. Adding requirements isn't
  offered: Discord picks them from the connections' and apps' metadata,
  which BACKCORD doesn't read.
- Manage Members: the role's members, with a search box, Remove for each,
  after "Remove member" (at once with Shift held), and Add Members, which searches the server's
  members and adds up to 30 at once, and says while it searches and why a
  search failed. The search box looks through the members listed; for a
  role with more holders than the 100 listed, 2 characters or more search
  all of them, and a refusal says why with Try Again.

The draft is the order and the open role. Save Changes sends the order
first, then the role whole, as Discord's client does; opening another role
or leaving Roles with changes shakes the bar. Create Role, Duplicate Role,
Delete (after "Delete Role"), Add Members and Remove go at once. A copy is
named "{name} copy", as Discord names it, takes the role as its draft
stands, and goes just below it. Created and copied roles open. Discord
refuses a copy the permissions this account lacks: the copy then stays
without its settings, and the page says so; one it won't move stays where
it was made.
GUILD_ROLE_CREATE, GUILD_ROLE_UPDATE and GUILD_ROLE_DELETE reach the open
page: a role changed elsewhere shows unless the draft changed the same
field, and one deleted elsewhere closes if it was open, with Add Members
or "Remove member" over it.

Roles reads `GET /guilds/{id}` for the roles, boost level and features,
and `GET /guilds/{id}/roles/member-counts`, and holds them only while it's
open; members come by id, with names from those BACKCORD already knows or
asks the gateway for. It saves with:

- `PATCH /guilds/{id}/roles`, `[{id, position}]`, only the roles that
  move, on the positions the span moved held, so gaps that deleted roles
  left stay and roles above aren't sent; @everyone stays at 0.
- `PATCH /guilds/{id}/roles/{role}`: `name`, `permissions` as a decimal
  string, `color`, `colors` (`primary_color`, `secondary_color`,
  `tertiary_color`), `hoist`, `mentionable`, `unicode_emoji`, and `icon`,
  a data URI or `null`, only when it changed.
- `POST /guilds/{id}/roles`, `{name: "new role", color: 0, colors,
  permissions: "0"}`; a copy then saves its fields with the PATCH above,
  and moves. A new role opens as soon as Discord made it; the roles are then
  listed again as before, which Save Changes and making, copying or deleting
  another wait for, and what was written or heard since stays over that list.
- `DELETE /guilds/{id}/roles/{role}`.
- `GET /guilds/{id}/roles/{role}/member-ids`, up to 100, then the members
  by id over the gateway.
- `POST /guilds/{id}/members-search` with the role in
  `and_query.role_ids`, for a search among more than those, up to 100
  found, 300 ms after typing stops.
- `PATCH /guilds/{id}/roles/{role}/members`, `{member_ids}`, to add.
- `PATCH /guilds/{id}/members/{user}`, `{roles}`, with the role left out,
  to remove, as Discord's client does; BACKCORD first asks the gateway for
  the member's roles, and refuses, "BACKCORD doesn't know that member's
  roles yet. Try again.", if it still doesn't know them.

### Who loses what

BACKCORD's own: before a role's permissions are saved (over the Permissions
tab, once the draft differs), before Delete Role and Remove member, and in
Members' Edit Roles, "Who loses what" says what the change does. For each
permission: who loses it, who gains it, and who keeps it through another role,
named. Then the channels that stop or start showing to someone with only that
role, or to any of the members picked. It never holds a save back and sends
no change. It uses the same `Server::explain` as Permissions Viewer
(`backcord_discord::role_check`), off the window's thread.

Discord is asked only on the click: `member-ids` above, which lists at most
100, then the gateway for the roles of those not known yet. Past 100 the panel
says how many of how many it checked; @everyone's holders aren't listed, so
only the role itself is looked at. A role changed by someone else meanwhile
offers to check again.

### Members from a List

BACKCORD's own: Manage Members' "Give or take it from a list of people"
(`many_members.rs`) takes up to 200 pasted ids or usernames, as Members' Select
Members by List does, and asks the gateway who they are. It shows who would
get the role, or lose it, who has it already or doesn't, and what matched
nobody; nothing changes before its button. Then a paced job (`paced.rs`)
sends one request a member, 300 to 450 ms apart, waiting out each 429 as long
as Discord asks; Stop ends it. After it, each member Discord refused is named
with why, and those Stop left out; Try Again sends only those left. It's
offered only for a role this account may give.

### Roles with a lot of power, and roles nobody uses

Two lists over Roles (`role_report.rs`) that read what Roles and the server's
snapshot hold already: no request goes, and nothing can be changed from them
but by opening a role.

- With a lot of power: Administrator; what changes the server (Manage
  Server, Manage Roles, Manage Channels, Manage Webhooks); what acts on other
  people (ban, kick, time out, Manage Messages, Manage Threads, @everyone),
  each in words. Powers only a channel's permissions give are told with the
  channels.
- Nobody uses: held by nobody, with no channel naming them or with some; and
  held, but with no colour, icon, place of their own, mention, channel or
  permission @everyone lacks. Roles an app or Discord gives are only counted.
  It says that a bot giving a role, AutoMod, onboarding, an emoji, a command
  and its last use can't be known. "Channels nobody uses" opens Channel Health
  ([Dialogs](../client/dialogs.md)).

### Compare Roles

Compare Roles, beside Roles' title, puts two roles side by side
(`RoleInput::Compare`, `role_compare.rs` in the core and
`roles/compare.rs` in the window), @everyone among them. First the
permissions only one of them gives, then each channel and category whose
overrides aren't the same for both, allowed, denied or not set; under
them, in a line each, what both give, what neither gives and the channels
with the same overrides. It's worked out from the roles the page has and
the channels READY sent: Discord is asked nothing. Channels whose names
Discord hides from this account are left out, and a role someone changes
meanwhile shows as it is now. Administrator is said apart, as it gives
everything whatever else is set.

### View Server As Role

A role's More menu has View Server As Role (`RoleInput::ViewAs`), for
someone with Manage Roles and nothing unsaved. The settings close and the
server shows as someone holding only that role would see it (only
@everyone's permissions, for @everyone): its channels, what may be sent,
dragged and managed, worked out as ever but with this account holding
that role alone and not owning the server (`Application::viewed_as`,
`core/application/view_as.rs`). A bar over the conversation says "You are
viewing this server as 1 role." (or "as @everyone."), and Back to Roles
Settings stops it and opens Roles again. As in Discord's client nothing is
sent: it's this computer's alone, and snapshots that come meanwhile are
viewed the same way. Unlike Discord's, the bar has no Select Roles to view
as several roles at once, and this account's own overwrites on a channel
still apply.

## Emoji

Emoji lists the server's custom emoji from `GET /guilds/{id}/emojis`, in
two tables, Emoji and Animated Emoji, newest first, each headed with the
slots it has left, "49 slots available", as Discord's page has them, in a
frame: the picture, which moves if the emoji does, the name between colons,
and who uploaded it with their username. An
empty table says None once the other has any, and an emoji past the slots a
server lost is dimmed, with "Requires higher Server Boost Level". Once a
kind is full, below level 3, Get Boosted shows over them, whose Boost Server
closes the settings and opens User Settings' Server Boost. Each kind has 50 slots, or 200
with `MORE_EMOJI`, or 50 more than `premium_features.
additional_emoji_slots` gives, whichever is most; without
`premium_features`, boost levels 1 to 3 give 100, 150 and 250. Manage
Expressions changes any emoji, Create Expressions only those its account
uploaded, as Discord's does. A name changes in place, sent with `PATCH
{name}` on Enter or once the field loses the keys, and the trash takes the
emoji off the list without asking; both show before Discord
answers, and the list Discord then gives is taken once no other answer is
still to come. Changes go one after another, in the order they were made.
The `DELETE` goes 6 seconds later, or as another emoji is
deleted, another page is chosen, the settings close or another account is
switched to; till then a bar over
the page's foot has Undo, which Discord's client hasn't, and the emoji keeps
its slot. Quitting BACKCORD or losing the connection before that leaves the
emoji on the server. A refusal stays on the page until the next change, and
puts the list back as Discord last sent it if it sends no new one, unless a
change went through since and its list didn't come: the list is then asked for
again, once, and nothing goes back. Stickers do the same. One
that comes once the page was left is a notice. A name keeps only letters, digits and `_`, at most 32, and
at least 2, padded with `_`, as Discord's client makes it; one emptied
isn't sent, and the emoji keeps the name it has.

Upload Emoji chooses a file (PNG, JPEG, GIF or WebP, up to the profile
pictures' limit) and opens Emoji Studio's dialog on it
(`core/src/emoji_studio.rs`): the picture in a square that is dragged to
move it, with Zoom out, a zoom slider and Zoom in (down to the whole of a
long picture, with see-through margins, and up to 4 times), Rotate (a
quarter turn clockwise), Flip and Reset all edits, and beside it the emoji
as a reaction (20 px) and as chat shows it large (48 px). The dialog works on a copy of at
most 1024 px and a `Framing` (zoom, middle as fractions of the picture,
turns, flip), so the square shown is the one sent. Upload cuts a still
picture to 128 by 128 and sends it as a PNG; a moving one (GIF, animated PNG
or animated WebP, told by its file) shows its first frame in the dialog and
is cut frame by frame as Finish sends it, on a thread of its own, into a GIF with
its delays, dropping every other frame, whose time goes to the one
before, up to three times to get under
256 KB; over that it's refused with "That emoji was too big! Emoji must be
under 256 KB." and a file that can't be cut says "Failed to crop the animated
image. Please try again." The dialog has the file's name made valid, where
spaces turn to `_` as they're typed; Upload sends `POST {name, image}`.
There's no Discard Changes question on closing it, and the picker has no
upload of its own. Unlike Discord's page, a file can't be dropped on it,
several can't go at once, an uploaded emoji's picture can't be edited, and
the dialog has no other server to upload to. With no
slot of its kind left it says "This server does not have any open emoji
slots!", as it does for Discord's 30008 and 30018. GUILD_EMOJIS_UPDATE
changes the snapshot's emoji, and the open page then asks Discord again,
as Discord's does, unless its own request will bring the list anyway.

## Stickers

Stickers lists the server's stickers from `GET /guilds/{id}/stickers` on
Discord's four cards: Free Slots, with 5, and Levels 1 to 3, with 10, 15
and 30 more, or 90 at level 3 with `MORE_STICKERS`, which makes 120. The
stickers fill the cards in the list's order. An open card says "3 of 5
slots available", one the server's level hasn't reached the boosts it
takes, "2 Boosts", with a lock, and Buy Level while it's empty, which opens
Server Boost. Upload Sticker shows on the card where
the next goes, with Create Expressions, while a slot is left, and the slots
left in its row show dashed and open the form too. A server with neither a
level nor a sticker has Discord's card on boosting on top, and a full one
below level 3 its banner. A tile has
the sticker's picture, a Lottie one's too, its name and uploader; its pencil
and X show on hover
for those this account may change, by the same rule as Emoji's. The X
deletes the sticker with `DELETE`, with Undo as Emoji has it.

Upload Sticker and the pencil open Discord's form: the file, chosen with
Browse, PNG, APNG, JPEG or GIF, which an edit can't change, shown on a dark
and a light ground; Related Emoji, from the emoji picker, a custom one sent
as its id in `tags`; the Sticker
Name, 2 to 30 characters; and the Description, empty or 2 to 100. A GIF,
an APNG, or a PNG of 512 KB or less goes as it is; another picture is made
a PNG within 320 pixels, a photo turned upright as its EXIF says; over
512 KB is "That sticker was too big!
Stickers must be under 512 KB", and an unreadable file "Invalid sticker
file". Upload sends `POST` as multipart form data with `name`, `tags`,
`description` and `file`, and Update `PATCH {name, tags, description}`;
Discord's refusal shows in the form, in its words. GUILD_STICKERS_UPDATE
keeps the open page current, keeping who uploaded each sticker, which it
doesn't say.

## Soundboard

Soundboard is Discord's page of that name: its words, Upload Sound for
those with either expressions permission, and the server's sounds, oldest
first, from `GET /guilds/{id}/soundboard-sounds` (`{items}`), each with its
emoji, name and who added it, under the slots left, "Level 1 - 22 Slots of 24
available" beside the level's gem: 8, 24, 36 and 48 by boost level, taken as 200 (`MORE_SOUNDBOARD`)
for a server with more sounds than 48. Upload Sound waits for a free one. Edit and Delete show on any sound with Manage
Expressions, and on this account's own with Create Expressions, as with
emoji. A click on a sound's name plays it here, from Discord's CDN with
nothing of the account, and one on who added it opens their profile. With
two slots left or fewer, below level 3, Get Boosted shows over the list.
Upload Sound opens Upload a Sound: Preview, which plays the file at the
volume chosen (without Discord's waveform or its trimmer), File with Browse
(MP3 or Ogg),
Sound Name (2 to 32 characters, a new one named after its file), Related
Emoji (from the emoji picker, or none) and Sound Volume, 0 to 100%; Edit opens
Edit Sound, the same without the file. The file goes as `sound`, a data
URI of at most 512 KB read when Upload is pressed, in `POST
/guilds/{id}/soundboard-sounds` with `name`, `volume` (0 to 1),
`emoji_name` and `emoji_id`; Save sends the same but the file with
`PATCH .../soundboard-sounds/{sound}`. Delete asks "Are you sure you want
to delete {name}? This action cannot be undone." and sends `DELETE`. Each
may wait for [two-factor authentication](#two-factor-authentication),
then the list is asked for again; a refusal shows in the form or the
question. A custom emoji goes as `emoji_id` and shows as its picture.
While the page is open, GUILD_SOUNDBOARD_SOUND_CREATE, _UPDATE and _DELETE,
and GUILD_SOUNDBOARD_SOUNDS_UPDATE with them all, reach it: a form with something written in it keeps it, and one about a
sound deleted elsewhere closes, as Delete's question does.

## Members

Members is Discord's Server Members page for a server that isn't a
Community one; Discord's client sends a Community server's to a page in
its channel list, and BACKCORD keeps the settings page. Its heading reads
"Recent Members", or "Search Results" once a search or an order is chosen.
Each row has the member's avatar and name, in their highest coloured
role's colour, with the username under it when it differs; Member Since
and Joined Discord, as Discord words them, "3 days ago" (Discord's months
are 30 days and its years 360); Join Method, with Manage Server: the
invite's code, "Server Discovery", "Bot Invite", "Manual Verification
(code)" and so on, or "Unknown"; their highest role and "+2" for the rest;
and Discord's signals, each with its tooltip: timed out, with the time
left, unusual DMs in the last two days, suspected spam, and a name AutoMod
quarantined. A row opens the member's profile, and a right click or More
Options their menu, which acts in the settings' server; once a nickname,
timeout, kick or ban from it is done, the search runs again.

`POST /guilds/{id}/members-search` finds them as Discord's client does:
`{"or_query": {}, "and_query": {}, "limit": 250}` for the newest, and the
search box, 300 ms after typing stops, splits its text at commas into ids,
17 to 19 digits, for `and_query.user_id` and names for
`and_query.usernames`; one character searches nothing. Sort chooses
Discord's four orders, by when members joined the server or Discord,
newest or oldest first. Discord sends chunks of 250, or 500 with 100 to a
page; the page sorts what came (with all that match there, come within the
last minute, another order is only sorted, and nothing is asked) and shows 12, 25, 50 or 100 a page, with
"Showing … members of N", and a page past those fetched asks for the next
chunk, `after` the last member's join time and id. While Discord indexes
the server it answers 202; BACKCORD says "Before searching, we need to
index this server. Give us a bit.", waits the `retry_after` it gives and
asks again, three times at most. With no match the page says "No members
match these search results."; a refused search says why, with Try Again.

Filters in the columns' headings narrow the search, as Discord's do, each change
searching again from the start: Member Since and Joined Discord, one of
All, Past 1 hr, 24 hrs, 7 days, 2 weeks, 4 weeks or 3 months, sent as
`and_query.guild_joined_at` and an `and_query.user_id` range from the id
Discord made then; Join Method, with Manage Server, any of Discord's
methods as `join_source_type`; Roles, all of those ticked, as
`role_ids.and_query`; and Signals, any of them, in
`or_query.safety_signals` (a timeout or unusual DMs still running, spam,
a quarantined name). Clear takes them all away.

Each row has a box, and the headings' box selects the page, up to 200
members at once (Discord's bulk ban's limit); "Select 200 or fewer
members" says when more are asked for. Select by List opens "Select
Members by List": up to 200 ids or usernames, split at commas, spaces and
new lines; Find Members looks ids up ten at a time with `user_id` and
each name with `usernames`, keeping only an exact username, display name
or nickname, whatever its capitals (a display name counts under a nickname
too), and says "Found 3 members. Not matched: bob (no member
found)", "(not a member of this server)" or "(matches more than one
member)"; Select adds those found. While members are selected, a bar
says how many, with Edit Roles (Manage Roles), Timeout and Remove Timeout
(Time Out Members), Kick and Ban Members, and the X letting them go. Each
opens Discord's dialog: "Kick 3 members?" with its note and a reason;
"Timeout 3 members" with a length and a reason; "Remove timeout from 3
members?"; "Ban 3 members?" with Discord's preset reasons (Suspicious or
spam account, Compromised or hacked account, Breaking server rules, or
Other, written), which it needs ("Ban reason must be provided"), and the
message history to delete; "Edit roles for 3 members", with the roles to
add and those to remove, each with how many of them hold it, up to 10.
Only those this account may act on, as each one's own menu decides, are
sent; with none, "There are no actionable members". A member's own Ban,
from their menu, offers the same three presets over its reason, each
filling it.

A ban goes as one `POST /guilds/{id}/bulk-ban`, `{user_ids,
delete_message_seconds}` with the reason in the audit log header, which
answers with `banned_users` and `failed_users`; the rest go one member at
a time as their menus send them, roles added with `PATCH
/guilds/{id}/roles/{role}/members` thirty at a time and removed with
`DELETE .../members/{user}/roles/{role}`, each confirmed with
[two-factor authentication](#two-factor-authentication) where Discord
asks. The page then says what came of it in Discord's words, "Kicked 3
members, 1 failed" or "Kick failed", with why, lets go of those it was
done to and searches again; those refused stay selected, to be tried again.
When it was done to none the dialog stays open with the reason.

The page holds the members fetched and those selected, and only the page
shown has rows and asks for avatars.

Prune, with Kick Members and Manage Server, opens Discord's Prune Members:
Last Seen, 1, 7 or 30 days (7 at first), and "Also include members with
these roles", the roles this account may give. Each change asks `GET
/guilds/{id}/prune?days=&include_roles=` how many would go, shown as "4
members will be kicked." once the answer is for what the dialog still
shows (a change within 300 ms of another waits that long for more, so
several roles ticked in a row ask twice, not once each); Prune, while
some would, sends `POST /guilds/{id}/prune` with
`{days, compute_prune_count: true, include_roles}` and the page says
"Pruned 4 members" and searches again. A ticked role this account may no
longer give leaves the list and its tick with it, and Prune waits for a new
count. A server that restricts pruning
to administrators (`PRUNE_REQUIRES_ADMIN`) refuses otherwise, in
Discord's words.

Left out, as with the rest of the plan's: the count
of members who joined since the page opened, a custom date range and the
invite-code search in Join Method, and Show Members In Channel List.

## Mod View

Open in Mod View, in a server member's menu and their profile's More,
opens Discord's Mod View on them for those who moderate the server: who
hold Manage Server, Kick, Ban or Time Out Members, Manage Roles or
Manage Nicknames, as Members asks; never on oneself. It asks, as Discord's
client does, `POST /guilds/{id}/members-search` for them alone
(`and_query.user_id` their id, `limit` 1, waiting while Discord indexes
as Members does) and `GET /guilds/{id}/messages/search` with their
`author_id`, the newest first, both at once.

It shows, in Discord's words: Account, with Discord Join Date (from their
id) and Server Join Date, each a date and how long ago, and Join Method as
Members words it, "Hidden" without Manage Server, or "User is no longer
a member of this server." when the search doesn't find them; Signals,
those Discord gives (timed out with the time left, Unusual DM Activity,
suspected spam, a quarantined name); their roles, "No Roles" for none, a
gradient or holographic one's dot in its colours, as in Members, each with an X taking it away and Add Role opening a menu of those to
give, where this account may (the same calls as their menu's Roles);
Mod Permissions, the elevated permissions their roles give them in the
server (those Discord's two-factor rule covers), "No Mod Permissions"
for none, and All with how many they hold, which opens
[Permissions Viewer](servers.md#permissions-viewer) on them; and Server
Activity, how many messages the search found and the ten newest, each
with its channel and time, which jump to it. While a channel of the
server is open, its Messages and Links buttons put `from:` their id (and
`has:link`) in the search box and search. Along its foot are what their
menu offers there: Message, Change Nickname with Reset Nickname (which
sends an empty `nick`), Timeout or Remove Timeout, Kick and Ban, each
asking first as the menu does, and Copy ID. Their roles, permissions and
timeout are read as it's drawn, so a change shows at once; what the
searches found is asked for once, as it opens, and Remove Timeout forgets
the timeout it found (Members' list too). In a server whose new members agree to its rules
(`MEMBER_VERIFICATION_GATE_ENABLED`) Account ends with Agreed to Rules:
Yes, "Not yet" (`pending`) or "Let in by a moderator" (the member flag
`BYPASSES_VERIFICATION`). With View Audit Log, the Moderator Action Log
follows: `GET /guilds/{id}/audit-logs` with `target_id` their id, asked
for with the rest, its ten newest entries in [Audit Log](#audit-log)'s
words with their reasons and changes; Show All in Audit Log opens that page
with the same `target_id` on every request, until Show Everyone there. When
something didn't come, Try Again asks for it all anew. Passed Verification Level isn't
shown, as Discord tells nobody but the member whether their email or phone
is verified, nor is the media count.

### Undoing moderation

"Undo Moderation Actions" (Plugins, off by default;
`application/mod_undo.rs`, `mod_undo.rs` in the window) is BACKCORD's own.
Once Discord took a change this account made in BACKCORD, a bar at the
window's foot names it for ten seconds with Undo, and the server's menu has
Undo for the last one there. The changes of one action, as those to everyone
picked, are undone together, but for those Discord refused.

| Done | Undo sends |
| --- | --- |
| A nickname changed | the one before, if BACKCORD knew the member |
| A role given or taken | the opposite; nothing if they already had it so |
| A timeout given | the end of the one before if still ahead, else none |
| A timeout ended | that timeout's end again |
| Server mute or deafen | the opposite, while they're in voice |
| Moved in voice | back to the channel they were in |
| Banned | the ban lifted: they join again themselves, and neither their roles nor the messages deleted come back |
| A channel's permissions changed or copied | all its overwrites as they were |

A kick, a prune and a disconnect can't be undone, so they don't show. Before
it sends anything it looks at each member and channel again: one that's
neither as the change left it nor as it was before has been changed since, and
stays; so does one this account may no longer change. The notice says why. A
channel is looked at once more as its turn comes. A ban is noted only for a
member BACKCORD knows and forgotten once anyone lifts it; before lifting it
`GET /guilds/{id}/bans/{user}` must give the same reason and, with View Audit
Log, the audit log's last ban of theirs (`action_type=22`) this account.
Without View Audit Log only the reason tells. Roles given to someone whose
roles BACKCORD doesn't know aren't kept.
What goes back goes as a paced job, at the pace of bulk actions; what a
stopped or refused undo didn't put back stays in the menu. What other
moderators do, what's done in other apps and what the voice plug-ins do by
themselves isn't kept. The last 20 are kept in memory only, each for the
account that did it.

## Member Applications

Member Applications is Discord's Review Applications, which its client
shows as a tab beside Members; BACKCORD gives it its own page under People,
for those with Kick Members. Its tabs are Pending (with how many wait),
Rejected and Approved, each `GET
/guilds/{id}/requests?status=SUBMITTED&limit=100` (`APPROVED`,
`REJECTED`), giving `guild_join_requests` and `total`. Each application
shows who applied, with their avatar and username, and when, or on the
other tabs when it was reviewed (`actioned_at`, a snowflake), the newest
first until the heading is pressed (of the newest 100, which is all it
asks for: with more, it says "The newest 100 of 340"); a click opens
their answers, each question with its answer, a multiple choice by the choice's words (an agreement to
the rules isn't shown), since when they're on Discord, and who reviewed it
(`actioned_by_user`), with a rejected one's reason. On Pending, Approve and
Reject send `PATCH /guilds/{id}/requests/id/{request}` with `action`
`APPROVED` or `REJECTED`, which may wait for
[two-factor authentication](#two-factor-authentication), then Pending is
asked for again. Discord's words show for an empty tab. A rejection's
reason can't be written, and the interview channel, Ban User and turning
applications on or off (Member Verification) aren't offered. While open,
the page follows GUILD_JOIN_REQUEST_CREATE, _UPDATE and _DELETE: one made
or reviewed anywhere joins its tab and leaves the other, with Pending's
count (`ApplicationsPage::changed`); this account's own, which Discord
sends it too, are left out.

## Invites

Invites lists the server's invites from `GET /guilds/{id}/invites`, by
their inviter's username, as Discord's page does: the inviter's avatar
and username with the channel under it, the code, the uses, "3" or "3/10",
when it expires, counting down each second as "DD:HH:MM:SS", or "∞" for
never, and the first role it gives with "+2" for more. One that lets
people in without an application says "Bypass Join Applications" under its
code. A row's X revokes
the invite at once with `DELETE /invites/{code}`, without asking, as
Discord's does. Create Invite Link opens BACKCORD's invite dialog for the
server, and the list asks Discord again once it makes the invite.

Pause Invites, or Enable Invites while they're paused, opens Security
Actions: a duration of 1 to 24 hours, 2 at first (Forever, with Pause
Invites Forever on, while they're paused with no end), and the Pause Invites
and Pause DMs switches as the server has them; Save waits for a change,
then sends `PUT /guilds/{id}/incident-actions` with
`invites_disabled_until` and `dms_disabled_until`, the same time that many
hours on, or `null`, and `lockdown_duration_hours`. What was paused
already keeps its own end unless a duration is chosen, so pausing DMs
doesn't move when the invites come back. Chips over the list say "Invites
paused" and "DMs paused" with the time left. Invites are paused
while the server's `incidents_data` says so, or it has `INVITES_DISABLED`;
their rows dim. Discord's answer ends or starts a pause on the page, the
endless one too, and GUILD_UPDATE keeps it current. The questions Discord's
client asks after resuming go only to its analytics, and are left out.

## Access

Access, under People with Manage Server
(`application/server_settings/access.rs`,
`crates/backcord-iced/src/server_settings/access.rs`), says how people join
the server, from its features: Discoverable (`DISCOVERABLE`), Apply to Join
(`MEMBER_VERIFICATION_MANUAL_APPROVAL`), or else Invite Only. That is only
shown: no documented call changes it, and the page says it takes Discord's
own app.

Server Rules are the `TERMS` field of `GET /guilds/{id}/member-verification`
(error 10068 is a server without a form), on while the server has
`MEMBER_VERIFICATION_GATE_ENABLED`. Up to 16 rules of up to 300 characters
are written, dragged into order and removed, or added from BACKCORD's own
examples; empty ones aren't sent. Saving reads the form again and sends
`PATCH /guilds/{id}/member-verification` with `enabled` and `form_fields`,
an application's questions as Discord sent them. Turned off, the rules stay
in a form without questions; one with questions loses the rules and stays
on if it was.

Age-Restricted Server is `owner_configured_content_level` 3, or 0 when off,
with `PATCH /guilds/{id}`; it is sent before the rules, so if the rules are
then refused it is already changed.

## Safety Setup

Safety Setup is Discord's page of that name for a server that isn't a
Community one, without what BACKCORD leaves out: member prune, the mod
queue and Member Verification. Each choice goes to Discord
as it's made, without the bar, and shows while Discord takes it; a refusal
puts back what Discord has, with its words.

- **Verification Level**: None, Low, Medium, High and Highest, each with
  Discord's colour and what it asks of members, from a verified email to a
  verified phone. A Community server can't have None, which says "This
  option is not available for Community Servers." Saved with `PATCH
  /guilds/{id}`, `{verification_level}`.
- **Require 2FA for moderator actions**: only the owner, with two-factor
  authentication on, may move it, as Discord's client decides. For anyone
  else its lock's tooltip says why: "This setting can only be changed by a
  server owner with 2FA enabled on their account.", or for an owner
  without 2FA, "To change this setting, first enable 2FA on your
  account.", with Discord's note under it; a Discoverable server keeps it
  on. Saved with `POST /guilds/{id}/mfa`, `{level}`, 1 or 0, which Discord
  holds back until the owner [confirms](#two-factor-authentication).
  Whether this account has 2FA on comes from READY's `mfa_enabled`, kept
  current by USER_UPDATE.
- **Sensitive content filters**: everyone's images, those of members
  without roles, or no one's; a Community server filters everyone's. Saved
  with `PATCH /guilds/{id}`, `{explicit_content_filter}`.
- **Activity Alerts**: a switch with Discord's description, and under it
  the Safety Notifications Channel, any text channel. They are on while
  a Community server doesn't have the `RAID_ALERTS_DISABLED` feature,
  and while another has `NON_COMMUNITY_RAID_ALERTS`; without a channel of
  their own (`safety_alerts_channel_id`) they go to the community updates
  channel. Without a channel the switch is
  locked, saying "Select a channel to turn on Activity Alerts."; choosing
  one sends `PATCH /guilds/{id}`, `{safety_alerts_channel_id}`, and the
  switch sends `{features}`, the server's own with that feature taken off
  or put on. Discord's Report Raid isn't
  offered: no endpoint for it could be confirmed.

On a Community server Discord's client spreads these over its own Safety
Setup pages, and so does BACKCORD, with Discord's Community wording. Their
checklist counts AutoMod's rules that are on, of those there are and one for
each kind without any, so AutoMod's rules are fetched once, after the
server's settings. Under Permissions the risky permissions @everyone has are
named, with Edit Roles, which opens Roles for an account that may see it.

Discord's DM and Spam Protection switches (Hide DMs from suspicious users,
Filter DMs from unknown users, Warn members before they visit outbound
links, Hide all messages from and delete suspected spammers) and its two
CAPTCHA switches (CAPTCHA suspicious accounts before they are able to
join, CAPTCHA all accounts before they can join during a suspected raid)
show on and locked on a Community server, "This feature is on by default",
as in Discord's client; no server field holds them. **Restrict member
prune to admins** is the `PRUNE_REQUIRES_ADMIN` feature, the owner's to
change. DMs can still be paused during a raid with Security Actions
(see [Invites](#invites)), and mention raids are caught by AutoMod's
Block Mention Spam rule.

## AutoMod

AutoMod, with Manage Server, under Moderation after Safety Setup, lists
the server's AutoMod rules from `GET /guilds/{id}/auto-moderation/rules`
(`application/server_settings/automod.rs`, read in
`discord_text/automod.rs`) by kind, as Discord's page does: under Members
"Block Words in Member Profile Names", and under Content "Block Mention
Spam", "Block Suspected Spam Content", "Block Commonly Flagged Words" and
"Block Custom Words". A kind the server has no rule of is a card saying
what it does, with Set Up (Create for custom words); a rule is a card with
its name, how many words and patterns it has, what it does, its switch and
More, with Edit Rule and Delete Rule. The switch
shows at once and sends `PATCH .../rules/{rule}` with
`{"enabled"}`, one rule at a time; a refusal puts it back and shows
Discord's words over the list. Delete Rule asks Discord's "Remove Rule"
question and sends `DELETE .../rules/{rule}`; a Community server's Mention
Spam rule can't be deleted, only turned off, as Discord says there. A rule
of a kind BACKCORD doesn't set up, such as a server policy's, is listed
last as "Other rule", with its switch and Delete Rule but no Edit Rule.

Discord allows 6 custom word rules, whose cards are followed by one to
create another while there's room, and 1 of each other kind. A rule's form
opens in its card's place:

- **Name**, up to 100 characters, which starts as the kind's words, with a
  number after them when another rule has them.
- **Keywords** and **Regex patterns** (keyword and member profile rules):
  keywords separated by commas or lines, up to 1000 of up to 60
  characters; patterns one a line, up to 10 of up to 260. One of either
  is needed. Repeats and blank entries are left out. A keyword or allowed
  word a bot gave the rule with a comma in it stays one as the rule is
  edited; a new one can't be typed.
- **Lists** (commonly flagged words): Severe Profanity, Insults & Slurs
  and Sexual Content, none ticked at first, at least one needed.
- **Allowed words**: up to 100 (keyword and member profile rules) or 1000
  (commonly flagged words), separated as keywords are.
- **Mention limit**, 1 to 50, 20 at first, and **Mention raid
  protection** (mention spam).
- **Actions**: Block message, with an optional message for its author up
  to 150 characters (not for a member's profile); Send alert, to a
  channel picked from the server's text channels; Timeout member, for
  60 seconds, 5 or 10 minutes, an hour, a day or a week (keyword and
  mention spam rules only, as Discord allows; a length set elsewhere, from 1
  second to 4 weeks, shows too and stays until another is chosen); Block member interactions
  (a member's profile, always on). At least one is needed.
- **Allow certain roles or channels (optional)**: the rule's exemptions,
  as Discord's form has them, a list of the server's roles and one of its
  text and voice channels, each ticked while exempt, with the names picked
  under them; up to 20 roles and 50 channels, as Discord allows. A member
  profile rule has roles alone ("Allow certain roles (optional)").

Under the form, the first thing keeping it from being saved shows in red,
and Save Rule waits for none. A new rule is sent on, with `POST
/guilds/{id}/auto-moderation/rules`, `event_type` 2 for a member's
profile and 1 otherwise; an edit sends `PATCH .../rules/{rule}` with the
same fields but `trigger_type`, which Discord doesn't change. Each sends
only the trigger metadata its kind has, and leaves out
`exempt_channels` for a member's profile. Both go through
[two-factor authentication](#two-factor-authentication) when Discord asks
for it. Discord's answer replaces the rule in the list and closes the
form; a refusal stays on the form, with Discord's field errors in words
("Regex patterns: Invalid regex"), to try again. Escape closes Delete's
question, then a More menu, then the form.

The exemptions go as `exempt_roles` and `exempt_channels`, by id; an
exempt role or channel the lists don't show, such as a category, stays
as the rule has it. Actions BACKCORD doesn't know are kept as Discord sent
them.
AUTO_MODERATION_RULE_CREATE, _UPDATE and _DELETE go to bots alone, so
rules changed elsewhere are heard of from the audit log's new entries (see
[Pages changed elsewhere](#pages-changed-elsewhere)), which takes View
Audit Log. A form nothing was written in then shows its rule anew, or
closes with it; a written one keeps the fields written and takes the
others from the rule, as saving sends them all, and once its rule is deleted says
"This rule was deleted. Saving makes it again." The page holds the rules
only while it's open.

## Audit Log

Audit Log is Discord's page of that name: who did what in the server,
newest first, each row with the moderator's avatar, Discord's sentence for
it, such as "**alice** kicked **mallory**", and when, as Discord's client
words it: "Today at 16:20", "Yesterday at …", "Last Monday at …", then the
day. `GET /guilds/{id}/audit-logs?limit=50` fetches the newest 50, and
older ones follow with `before`, the last row's id, when the list is
scrolled to its end or Load More is pressed, while the last page was full.
Filter by User and Filter by Action ask again from the newest, with
`user_id` and `action_type`; the actions are Discord's 68, in its order.
Discord's client waits on a filter while a page is coming, and so does
BACKCORD. With no entries the page says "No Logs Yet", or with a filter that
nothing matches it; a refused first page says "This is Awkward" with why
and Try Again, and a refused older one "Discord didn't send the older
entries." at the list's end, with Try Again.

Each page Discord sends is put into words once, as it arrives
(`application/server_settings/audit_log.rs`), and only the words are kept.
They are Discord's, from its web client's templates:

- **Rows.** Entries by the same moderator, of the same action, to the same
  thing and with the same options, within 30 minutes of the first, show as
  one row, of at most 51, with when the first and last were, "Today at
  16:20—Today at 16:41"; invites, messages, members moved or disconnected,
  channel and role moves, bots added, prunes and command permissions never
  group. An entry whose target is gone and has no name is dropped, but for
  the actions that have none.
- **Sentences** for every action Discord's client words, from "made changes
  to" a server to AutoMod's and Server Guide's, with each channel's kind
  for a new channel or thread, and Discord's four forms for members moved
  or disconnected from voice. An action Discord's client has no sentence
  for reads "{user} made changes", and one that only says a harmful link was
  blocked (180) has BACKCORD's words, "A message with a harmful link was
  blocked".
- **Names.** A channel is `#name` where it holds messages; a role, emoji or
  channel by the server's names, a user, webhook, integration, thread,
  event, AutoMod rule or app command by the names Discord sends with the
  page, and something deleted by the name its deletion recorded, also on
  earlier rows; failing those, the name its own changes give, then its id.
- **Lines.** A row's arrow opens its lines, one row at a time, numbered
  "01—" and on in the green, yellow or red of making, changing or
  removing. The reason comes first, "With reason **spam**", then each
  change in Discord's words for the kind of thing changed: the server, a
  channel and its permission overrides, a member, a role, an invite, a
  webhook, an emoji, a sticker, an integration, a stage, an event and its
  recurrences, a thread, an AutoMod rule, a sound, a voice channel's status,
  onboarding and its questions, the Server Guide, member applications and
  the server profile. A role's permissions granted or denied, and a channel
  override's granted, denied or reset, list each permission by Discord's
  name under their line ("Manage Channel" and "View Channel" for a
  channel's); a member's roles added or removed list each role; a timeout
  gives its end as the times above, and so does an occurrence of a
  recurring event. Names stay as they are; the log's own words, in bold
  too ("3 members", "Granted", "never"), are kept apart from them
  (`AuditSpan::Own`), so the window writes them, and the permissions
  listed, in its language. A deletion shows only its reason, but
  for a kick, prune or ban, and keys Discord's client hides, such as a
  channel's overwrites or a sticker's asset, stay hidden.

BACKCORD differs where Discord's client needs what it doesn't hold: Filter
by User lists the moderators the fetched entries name, where Discord's
lists the loaded members with moderation permissions; the icon before the
avatar is what the row was done to, in the colour of what was done, in
BACKCORD's own icons; a channel's type reads as its kind, where
Discord's client shows its number; and an app's, an emoji's or a forum
tag's picture is left out of its line, as are the answers under a changed
onboarding question and the Server Guide's changed items. Load More shows
while there may be more, where Discord's waits for three pages loaded by
scrolling.

A row holds its sentence as one string, with its bold and times marked
in it, its oldest entry's id as a number, and its moderator as a place in
the user filter's list, whose avatar its rows share; only the open row's
lines are made for the screen.

## Moderator Board

Moderator Board (`application/server_settings/mod_board.rs`,
`server_settings/mod_board.rs` in the window) is BACKCORD's own. It puts
in one list, newest first, or one kind at a time:

- bans, kicks, timeouts and what AutoMod did, from the audit log
  (`GET /guilds/{id}/audit-logs` with `action_type` 22, 20, 24 and 143 to
  145), with View Audit Log. Of 24, Update Member, only the entries that
  change `communication_disabled_until` show;
- joins, from the member search Members makes, by newest, 50 at a time,
  with any permission over members;
- departures, which Discord lists nowhere: those GUILD_MEMBER_REMOVE told
  of while BACKCORD ran, up to 200 comings and goings for each server this
  account moderates, in memory alone (`application/server_watch.rs`).

It asks for one thing at a time, the next only once the last answered, and
stops at a refusal until Try Again. Load More asks only for the kind known
least far back, and rows older than that wait for it, so a gap never looks
like a quiet day. While the page is open, GUILD_MEMBER_ADD,
GUILD_MEMBER_REMOVE and GUILD_AUDIT_LOG_ENTRY_CREATE put what happens on
top without another request. Nothing is done to anyone from here; a row of
someone who joined or left opens their profile.

### Join Rush Warning

Join Rush Warning (Plugins, off by default) says in one line of the
window, without a sound or a system notification, that many people joined
a server this account moderates within a minute: 10 unless another count
from 3 to 100 is written. It counts as each join comes, with no timer, and
says nothing more of that server for ten minutes. It takes no action.

## Bans

Bans is Discord's Server Ban List: the server's bans in Discord's order, 100
to a page with Previous and Next, each with its avatar, name, and username
under a display name. `GET /guilds/{id}/bans?limit=1000` fetches them, and
while the last batch was full, a page past those fetched asks for the next
batch after its last user's id, as Discord's client does. Search, or Enter
in its box, asks `GET /guilds/{id}/bans/search` with the first name typed
as `query` and every user id, 17 to 19 digits, as `user_ids`, split at
commas, and shows those fetched that match, or that none does; emptying the
box shows them all again. A list Discord refuses says why, with Try Again.
Copy List copies the bans fetched, and is called Copy Loaded Bans while
Discord has more.

A ban opens a dialog with the username, its reason or "No reason
provided", and, with Ban Members, Revoke Ban and Done. Revoke Ban sends
`DELETE /guilds/{id}/bans/{user}`, which Discord may hold back for
[two-factor authentication](#two-factor-authentication); the ban goes from
the list once Discord lifts it, and a refusal shows in the dialog. The
dialog may be closed, or another ban's opened, before Discord answers: the
refusal then shows as a notice, as it does once Bans was left. Opened
again meanwhile, the ban still says "Revoking...", so it isn't revoked
twice. While
Bans is open, GUILD_BAN_ADD adds a ban made elsewhere, without a reason as
in Discord's client, and GUILD_BAN_REMOVE takes one off. The page holds the
bans fetched, and only the page shown has rows and asks for avatars.

## Webhooks

Webhooks is the webhooks part of Discord's Integrations, which BACKCORD's
sidebar calls Integrations under Apps. `GET /guilds/{id}/webhooks` lists
them, shown by id, the oldest first, each with its name and "Created on
{date} by {user}". New Webhook sends `POST /channels/{id}/webhooks` to the
first text channel, named as Discord's client names them, Captain Hook
then Spidey Bot. A webhook opens to its name (up to 80 characters) and
channel, any text or voice channel; Save Changes sends `PATCH /webhooks/{id}` with
those of `name`, `channel_id` and `avatar`, a data URI or `null`, that
changed (a picture that isn't animated, read at most 256 pixels square),
and Copy Webhook URL copies its URL, or
`https://discord.com/api/webhooks/{id}/{token}` made from its token. Whoever
has it may post there, so it's copied as a secret: kept out of the
desktop's clipboard history where it can be, and cleared from the clipboard
after a minute. Delete
Webhook asks Discord's question, then sends `DELETE /webhooks/{id}`. Each
may wait for [two-factor authentication](#two-factor-authentication), and
after each the list is asked for again; a refusal shows on the page, which
tells a change Discord refused ("Couldn't change the webhooks") from a list
it didn't send after one that went through ("Discord didn't send the
webhooks"), so nothing is made twice.
Integrations opens on Discord's first page: a row
for Webhooks, which leaves out the followed channels' webhooks (type 2),
and one for Channels Followed, each with how many it has and opening its
own page, headed "Integrations › Webhooks", whose first part goes back;
with no webhooks the row has Create Webhook instead. Bots and Apps follow
once Discord has listed them.

## Channels Followed

Channels Followed lists the webhooks of type 2 among the server's, those
Discord made when an announcement channel was
[followed](servers.md#following-channels) into one of its channels: each
with its name over its `source_channel`'s and "from {server}", its
`source_guild`'s, or "You're not following any channels". One opens to its
Announcement Name and Post To, the channel it posts in, saved as a
webhook's are, and Unfollow, which asks Discord's question ("Unfollow {name}"), then sends `DELETE
/webhooks/{id}` as Delete Webhook does, and the list is asked for again.

## Bots and Apps

With Manage Server as well, which Discord's Bots and Apps takes, the
loaded page asks `GET /guilds/{id}/integrations` beside `GET
/guilds/{id}` for the roles; the integrations of type `discord` are the
apps (Twitch and YouTube aren't), oldest first. Each shows its
application's icon and name and "Added on {date} by {user}", the date
from the integration's id and the user who added it, and whether it has a
bot and commands; over four are searched by name. One opens on its own page
to "Granted permissions", those of the role Discord made for its bot (the
role whose `tags.bot_id` is the bot's) by the Roles editor's names, and
"Denied permissions", the rest, or
Discord's "This application does not have a bot in this server.", the
OAuth2 scopes it was added with, and Remove App. Remove App asks Discord's
question, then sends `DELETE /guilds/{id}/integrations/{id}`, which
removes the app, kicks its bot and deletes its webhooks; it may wait for
[two-factor authentication](#two-factor-authentication), and the apps and
webhooks are listed again. An app's own webhooks aren't told apart. With Manage Roles as
well (or Administrator), an opened app also shows its
[Command Permissions](#command-permissions).

## Command Permissions

Command Permissions, on an opened app of Bots and Apps, restricts who may
use its commands in the server. Opening the app asks `GET
/applications/{app}/guilds/{guild}/commands/permissions` for every entry
with overrides, beside the server's command index (`GET
/guilds/{id}/application-command-index`, the one slash commands use) for the
app's commands and `GET /guilds/{id}` for the roles. The app's own entry,
under its application's id, holds the overrides of all its commands;
each command may hold its own, which win over it. "Has Overrides" marks an
entry with any. An app without commands says "This application has no
commands." and the commands are searched by name. When Discord doesn't send
them the page says why, with Try Again.

An entry opens to Modify Command Permissions: Required Permissions, for a
command with `default_member_permissions`, in Discord's words, by the
Roles page's names; Role & Member Overrides and Channel Overrides, each
override with Allow, Deny and Remove, and Add Roles or Members (@everyone,
the server's roles, and members found by the server's own member search, as
Roles' Add Members does) or Add Channels (All Channels, which is the
server's id less one, and the text and voice channels); a ticked row is added allowed.
Save sends `PUT /applications/{app}/guilds/{guild}/commands/{command}/
permissions` with `{"permissions": [{id, type, permission}]}` (type 1 role,
2 user, 3 channel) for the whole entry, up to 100 overrides, which Discord
takes only with Manage Server and Manage Roles and which replaces what
was there; the app's own entry goes to its application's id. The entries
are asked for again and the entry closes. Discord's index update then
refreshes the commands for the slash menu. A click beside the dialog closes
it only while nothing in it has changed.

What the account may change follows Discord's client. An entry is locked, in
Discord's words, when this account couldn't use the app's commands (the
app's overrides refuse it) or the command (its overrides or Required
Permissions refuse it) itself; owners and administrators are never locked.
Deny can't be pressed on this account's own override or on a role at or
above its highest ("Cannot modify permission to deny yourself access!", "...
a role higher or equal to your highest role!"); a save that would still
take its own access away, by removing its own or a role's override or
denying a role, is refused with Discord's three messages, naming the role
or @everyone, and nothing is sent. The test is the command picker's own
(`backcord_discord::commands::member_may_use`): the member's own override,
then any allowed role, then any denied, then @everyone's, then the app's
refusals, then Required Permissions. Channels don't count toward it.
Deny of a member with a higher role than this account ("...a user with a
higher role than you!") isn't checked: a member's roles aren't known.
Phoenix's separate Required Permissions dialog is shown in the editor
instead.

## Official Messages

Phoenix lets a verified server mark announcements as official. What is
verified (docs.discord.food and the Phoenix client): a message with flag
`IS_GUILD_OFFICIAL` (1 << 19); the permission `MANAGE_OFFICIAL_MESSAGES`
(1 << 53); the guild field `official_message_color` (an integer, 0xrrggbb,
the client's default 0x3498db), set with `PATCH /guilds/{id}`; the list
`GET /guilds/{id}/messages/official?before=`; and the local setting
`official_message_style` (Default, No text color, No background color, No
styling). The call that marks or unmarks a message is not documented
anywhere checkable, so BACKCORD does not send it.

BACKCORD shows "Official Messages" under Expression, to those with Manage
Server on a server whose features hold `VERIFIED` or `PARTNERED`: the
default's swatch, the role palette's and six hex digits, over a message in
the colour on each of Discord's four themes, saved
by the bar with `PATCH /guilds/{id}` and `official_message_color` (null
for the default). The colour comes with READY's guild and GUILD_UPDATE.
Not done: marking from a message's menu, the list of official messages,
and the permission's own toggle.

## Server Widget

Engagement reads `GET /guilds/{id}/widget` beside the guild, and its
Server Widget block shows Discord's "Enable Server Widget" switch and the
invite channel, any text or voice channel or No Invite, which waits for
the switch. Save Changes sends `PATCH /guilds/{id}/widget` with `enabled`
and `channel_id`, after the guild's own PATCH when that changed too; a
guild change alone sends no widget, and leaves the block as it was. While it's on, the server's id, the
address of its JSON (`https://discord.com/api/guilds/{id}/widget.json`) and
the HTML that embeds it (`https://discord.com/widget?id={id}`) can be
copied; BACKCORD asks neither for anything.

## Server Template

Server Template reads `GET /guilds/{id}/templates`, of which a server has
one. Without one it shows Discord's lists of what a template copies and
doesn't, Template Title (1 to 100 characters) and Template Description
(up to 120), and Generate Template, `POST /guilds/{id}/templates` with
`name` and `description`. With one it shows its link,
`https://discord.new/{code}`, with Copy, which then says Copied!, when it was last synced and how
many used it, and its title and description, which Save Changes sends
with `PATCH /guilds/{id}/templates/{code}`. Sync Template, while
`is_dirty` says the server changed since, sends `PUT
/guilds/{id}/templates/{code}`; Delete Template asks Discord's question,
then sends `DELETE /guilds/{id}/templates/{code}`. Each acts at once, may
wait for [two-factor authentication](#two-factor-authentication), and
reads the list again. Discord's client does this in a dialog; BACKCORD
gives it a page. Preview Template isn't offered.

## Server Backup

Server Backup (`backcord-discord/src/server_backup.rs`,
`discord_text/server_backup.rs`) is BACKCORD's own, and only reads. Save a
Backup asks `GET /guilds/{id}` and `GET /guilds/{id}/channels`, both at
once, and writes to the file chosen, as JSON: the server's settings,
its roles with their permissions, and its categories and channels with
their order, settings and overrides. Messages, members, invites and
pictures aren't in it (a picture is only its hash), and a channel this
account can't see is only its id. The file is written beside its place and
then renamed, so an older backup stays whole if it can't be.

Compare with a Backup reads such a file, refuses one of another server
before anything is asked, asks the same two requests, and lists what was
added, removed, moved or changed since, each setting with what it was and
is. In an order only the fewest things that had to move are called moved.
A channel that was or is hidden from this account is never called gone or
new. There's no restore: nothing is ever sent to Discord.

## Community

Enable Community reads the guild as Engagement does. Off, it shows
Discord's intro and its three cards with Enable Community, which opens
Discord's three steps over the settings: "Keep your community safe", the
verification level at least Low ("Verified email required") and the
content filter scanning everyone's media, each ticked by the server
already or ticked here; "Set up the basics", the rules channel and the
Community Updates channel, each a text channel or "Create one for me";
and "One last step", members' default notifications to Mentions Only,
disabling risky permissions for @everyone, and "I agree and understand",
which Finish Setup waits for. Finish Setup first takes Administrator,
Manage Server, Manage Channels, Manage Roles, Kick and Ban Members, Manage
Messages and Mention Everyone off @everyone with `PATCH
/guilds/{id}/roles/{id}`, when ticked, then sends `PATCH /guilds/{id}`
with `features` plus COMMUNITY, `verification_level`,
`explicit_content_filter`, `rules_channel_id` and
`public_updates_channel_id` (`"1"` for a channel Discord makes), and
`default_message_notifications`. On, the page is Community Overview,
titled Community Settings: the rules channel and the updates channel, each
or None, the channel of Discord's safety notifications
(`safety_alerts_channel_id`), the server's primary language
(`preferred_locale`, Discord's 32) and its `description`, up to 300
characters, a draft saved with `PATCH /guilds/{id}`; and Disable Community, for
administrators alone as turning it on is, which asks "Are you sure?" and
sends `features` without COMMUNITY.

## Onboarding

Onboarding reads `GET /guilds/{id}/onboarding` and saves the whole of it
with `PUT /guilds/{id}/onboarding`: `enabled`, `mode`,
`default_channel_ids` and `prompts`, each with its `id`, `type` (0, or
1 for a dropdown), `title`, `single_select`, `required`,
`in_onboarding` and `options`, each with `id`, `title`, `description`,
`channel_ids`, `role_ids` and its emoji as `emoji_id`, `emoji_name` and
`emoji_animated`. A new question or answer takes a snowflake of now, as
Discord's client makes them. The page has the switch over two parts: the
default channels, a list to tick, and the questions as cards, those asked
before joining (`in_onboarding`, at most 4, whether added or moved there) and those after, each
opening to its title, boxes (multiple answers, Required, asked before
joining, dropdown) and answers (emoji, title, description, the channels
and roles it gives, Remove), dragged into another order or deleted, with
Add a Question (up to 15) and Add an answer (up to 50). It counts the
channels @everyone may see that the default channels and the answers give. Save waits for a default
channel while it's on, and a title and an answer for each question.
Turning it on also takes 7 channels: the default ones, and with `mode` 1
those the answers give too. Under the parts a checklist says what Discord
wants before it's on: those 7, seen by @everyone; 5 where @everyone may send
messages; and a title and answers for every question. What @everyone may
see and send is only shown there, and left to Discord to enforce.

## Welcome Screen

Welcome Screen reads `GET /guilds/{id}/welcome-screen`, and whether it's on
from the guild's `WELCOME_SCREEN_ENABLED` (Discord refuses one never set up
with code 10069, which reads as off and empty); Save Changes sends `PATCH
/guilds/{id}/welcome-screen` with `enabled`, `description` (up to 140)
and `welcome_channels`, up to five, each a channel with its `description`
(1 to 50) and its emoji, a Unicode one's `emoji_name` or a custom one's
`emoji_id` and `emoji_name`, dragged into another order or removed. Discord
may refuse changes to it now that Onboarding is its newer version, which
the page says.
Members don't see the Welcome Screen in BACKCORD.

## Server Insights

Those whose roles give View Server Insights see Server Insights at the
end of the settings' list, under INSIGHTS, also with no other right to
the settings (`server_settings/insights.rs` in each crate, the lists in
`backcord-discord/src/insights.rs`). It only shows: nothing on it changes
the server. Its tabs, Overview, Growth, Engagement and Audience, each
read Discord's lists under `GET /guilds/{id}/analytics/` for the last 28
days, a day at a time (`start`, `end`, `interval=1`), all at once, as
the tab first opens; a tab read is kept while the page is open.

- Overview: new members and those of them who talked
  (`growth-activation/overview`), visitors and members who talked a day,
  messages and minutes in voice (`engagement/overview`).
- Growth: the members there are now (`membership`), joins, the share of
  new members who stayed (`retention`), how people joined
  (`joins-by-source`), joins by invite and leavers by days in the server.
- Engagement: the share of visitors who talked and messages per member
  who talked (`engagement/base`), text channels by messages with the most
  who talked in a day, voice channels by the most who joined and talked
  in a day, and those who muted the server by days in it.
- Audience: the members as they are now by platform, by country and by
  time in the server, and new members by time on Discord.

A chart shows its figure (in all, now, or a day on average), how its last
two weeks compare with the two before when it has both, and a bar a day
whose tooltip says that day's figure, its first and last day under it; a table its rows, the largest
first where the order isn't Discord's own buckets, at most 20. A list
Discord doesn't answer leaves its chart saying it has no figures; if none
of a tab's lists comes, the tab says why with Reload. The tabs' names, the
titles and a channel's name wrap inside their cards in a narrow window
(`server_insights_stay_inside_a_narrow_window`). The fake server's
Insights and their test are `reads_server_insights_tab_by_tab`.

## Delete Server and Transfer Ownership

Both are the owner's, as in Discord's client: an owner who may give the
server up, with two-factor authentication on if the server's moderators
need it (`isOwnerWithRequiredMfaLevel`). Whether the server needs it comes
from its `mfa_level`, kept current by GUILD_UPDATE.

Delete Server, the sidebar's last row, opens "Delete 'Server'": "Are you
sure you want to delete **Server**? This action cannot be undone." Without
two-factor authentication on, it asks for the server's name too, compared
in any case and untrimmed, as Discord's is, and a wrong one says "You
didn't enter the server name correctly". Delete Server sends `POST
/guilds/{id}/delete` with no body, which Discord holds back for
[two-factor authentication](#two-factor-authentication) when it's on;
GUILD_DELETE then takes the server away.

Transfer Ownership is in a member's menu on [Members](#members), in its
own red group before Copy User ID, as Discord's client has it there and
only there; it isn't offered for this account or a bot. Its dialog says
"This will transfer ownership of **Server** to **bob**. This cannot be
undone!" with both owners' avatars, and Transfer Ownership waits for the
box "I acknowledge that by transferring ownership of this server to
**bob**, it officially belongs to them." A Verified or Partnered server's
box stays off, under Discord's notice that the Community team handles
those. With two-factor authentication on, or without an email address,
it sends `PATCH /guilds/{id}` with `{"owner_id", "code": null}`, which
two-factor authentication confirms; otherwise `PUT /guilds/{id}/pincode`
has Discord email a code, the dialog asks for it, with "Didn't receive a
code or it expired? Resend it.", and the `PATCH` sends it as `code`.
Discord's 50164 reads "Server ownership transfer failed. It looks like the
new owner is ineligible for Server Monetization." Whether the account has
an email address comes from READY's `user.email`, kept current by
USER_UPDATE.

BACKCORD differs from Discord's client in waiting: Discord's closes each
dialog as it sends, and drops any refusal but 50164 unseen, where
BACKCORD's dialogs wait for Discord's answer and show a refusal in them.
Once Discord deletes or gives the server away, the settings close. Left
out: the server's icon beside its name, a nickname's "AKA" in the
transfer's text, and the Server Monetization notice.

To test either against the fake, `POST /_control/guild` makes "Server"
Alice's; its comment says how.

## Channel settings

Edit channel, in a channel's or category's menu, opens its settings over
the window, as Discord's client does (`application/channel_settings/`,
`crates/backcord-iced/src/channel_settings.rs`), with the server settings'
frame and
unsaved changes bar. The menu offers it with Manage Channels or Manage
Permissions (Discord's Manage Roles) there, and each page shows only with
its own: Overview with Manage Channels, Permissions with Manage
Permissions. Delete Channel (or Delete Category), the sidebar's last row,
for whoever the menu offers it to, closes the settings and asks as the
menu's Delete channel does. Leaving a page or the settings with unsaved
changes shakes the bar, and the third try in a row to close the settings
leaves without them, as in a server's; a changed webhook on Integrations is
held back once. A page Discord didn't send says why, with Try Again. The
settings close once this account may
change neither, or the channel is gone.

Overview is the name, and for a text channel, in Discord's order, its
topic, several lines high; slowmode, a list of Discord's from off to 6
hours; Content Visibility, one of Default, Spoiler Channel
(`flags` bit 21, sent with the channel's other flags as they were) and
Age-Restricted Channel (`nsfw`); and Hide After Inactivity
(`default_auto_archive_duration`, 1 Hour, 24 Hours, 3 Days or 1 Week, in
minutes; shown as 3 Days, Discord's default, while the channel has none,
and sent only once chosen), which new threads take and
Duplicate Channel copies too. In a Community server
a text or announcement channel also has Discord's Announcement Channel
switch before the last, which saves its `type`, 0 or 5; a forum has none.
A spoiler channel asks before it shows its messages
([servers](servers.md)). A
voice channel (not a stage) has Discord's Bitrate (from 8 kbps to the
server's limit: 96 kbps, 128 at boost
level 1, 256 at level 2, 384 at level 3 or with `VIP_REGIONS`), Video
Quality (Auto or 720p, `video_quality_mode` 1 or 2), User Limit (a slider
from No Limit to 99) and Region Override
(Automatic, `rtc_region` null, or one of `GET /guilds/{id}/regions`,
deprecated ones left out). A forum's or media channel's topic is its Post
Guidelines, its slowmode is between posts, and after Content Visibility it
has what its posts start with: the slowmode in new posts
(`default_thread_rate_limit_per_user`), the default reaction
(`default_reaction_emoji`, an `emoji_id` or an `emoji_name`, or null), from
the emoji picker; whether posts need a tag (`flags` bit 4, sent with the
others as they were), beside Edit Tags, the forum's
[tags](servers.md) saved on their own; the default sort order (`default_sort_order`, 0 for
Recent Activity or 1 for Creation Date) and, but for a media channel, the
default layout (`default_forum_layout`, 1 a list or 2 a gallery). A
category or a stage has only its name. A
text or voice channel's are read with `GET /channels/{id}` as Overview
opens (asked for again with Try Again, or on coming back to the page, when
Discord didn't send them), and saved with `PATCH /channels/{id}` carrying only the fields
that changed, as Discord's client sends them.
Names are 1 to 100 characters, a text channel's lower case with dashes
for spaces, and topics up to 1024 (a forum's or media channel's guidelines
4096, as Discord documents), checked before asking.

With Manage Channels, a channel (not a category) also has Invites: its
active invites, `GET /channels/{id}/invites`, with the server's Invites
rows, each revoked with `DELETE /invites/{code}` (asking for two-factor
when the server wants it) and gone from the list at once, and the list read
again. With Manage Webhooks,
a text channel has Integrations: the server's Webhooks page for the
channel's own, `GET /channels/{id}/webhooks`, New Webhook making one in
it, each changed (but for its avatar) or deleted as the server's are.

Permissions is Discord's Channel Permissions page:

- **Sync notice.** A channel in a category whose permissions this account
  may also change says whether its overwrites match the category's,
  "Permissions synced with category: Talk", and if not offers Sync Now,
  which asks "Sync permissions?" first. An overwrite that allows and
  denies nothing doesn't count.
- **Private Channel.** The switch denies @everyone View Channel, and for a
  voice channel Connect as well, or no longer either way. Without every
  permission, turning it on gives this account an overwrite of its own
  that keeps them, as Discord's client does.
- **Advanced permissions.** On the left are the overwrites: @everyone
  first, then roles highest first, then members by name, with "+" to add
  a role or member. On the right are the shown overwrite's permissions,
  with Remove for any but @everyone. Each permission is Discord's three
  buttons: deny, neither (left to the roles), and allow. They come in
  Discord's groups for the channel's kind (`generateChannelPermissionSpec`),
  with its words for a channel or a category, as the list view's rows.
- **Locks.** As Discord's client decides, this account may change only a
  permission it holds across the server, and never Manage Permissions,
  unless it has every permission or the channel's own overwrites give it
  Manage Permissions. A locked permission shows a lock whose tooltip says
  "You cannot modify this permission because none of your roles have
  it."
- **Denying yourself.** A change after which this account couldn't do
  that in the channel is refused with Discord's "Pretty sure you don't
  want to do this".
- **Copy to Other Channels** (BACKCORD's own;
  `channel_settings/copy.rs`). It lists the server's channels this account
  sees, by category, each ticked alone or with its whole category, and
  copies the channel's overwrites to them: Add to Theirs changes only the
  roles and members ticked, Exactly the Same replaces all they had. Each
  channel says first what would change: how many roles or members, whether
  it becomes private or opens to everyone (as someone without any role
  would see it, before and after), and whether it no longer follows its
  category. A channel can't be ticked where this account may not change
  permissions, where the copy would change a permission it doesn't hold, or
  where it would shut this account out, by its real permissions even with
  Better God Mode on. It waits for the draft to be saved
  first. The channels change as a paced job, one `PATCH /channels/{id}` with
  `permission_overwrites` each, 500 to 750 ms apart; one that is the same
  already gets no request. Each is worked out from the overwrites Discord
  last told of as its turn comes. The page and the banner say how far it
  is, with Stop; the notice after says which reasons held any back.

Saving sends each changed overwrite with `PUT
/channels/{id}/permissions/{overwrite}`, `{id, type, allow, deny}`, type
0 for a role and 1 for a member, and the bits as decimal strings, one
after another as Discord's client does; the first refusal stops the
rest. Discord checks each against what the ones before it left, and a
denied View Channel takes Manage Permissions with it, so those that only
give go first, then this account's own, and @everyone's last: Private
Channel's deny before the account's own allow would lock it out of the
channel halfway. A role or member added from the picker is put at once with nothing
set and shown; a member search Discord refuses says why there. Remove, after "Delete Permission Settings", sends `DELETE
/channels/{id}/permissions/{overwrite}`. Sync Now sends `PATCH
/channels/{id}` with the category's `permission_overwrites`, and an empty
one for @everyone if the category has none. Discord sends CHANNEL_UPDATE
after each. The page takes what Discord took at once, and a snapshot from
before that CHANNEL_UPDATE doesn't undo it. Overwrites changed elsewhere
show, permission by permission, but for those the draft changed; one deleted
elsewhere comes back with only what the draft set, and not at all if it set
nothing. The page holds the
overwrites and the names of the members they're for, which BACKCORD asks
the gateway for, only while it's open.

## Two-factor authentication

Discord holds some requests back until this account confirms with
two-factor authentication: moderation in a server that requires 2FA for
it, and an owner's own actions. It answers 401 with code 60003 and a
ticket, `{"mfa": {"ticket": ..., "methods": [{"type": "totp"}, ...]}}`.
Discord's client then shows "Multi-Factor Authentication", turns the
confirmation into a token with `POST /mfa/finish` (`{ticket, mfa_type,
data}`, answered with `{token}`), and sends the request again with the
token in `X-Discord-MFA-Authorization`. It keeps no token: each request
held back asks again.

BACKCORD does the same for member moderation (nicknames, roles, timeouts,
kicks, bans, and voice), channel changes and server settings' saves:
`Discord::stepping_up` in `backcord-discord` runs the request, and on
60003 sends `Live::MfaRequired` and waits for the prompt's answer, then
runs it again inside the token's scope, so whatever asked keeps waiting
for its usual answer. The prompt (`application/mfa.rs`,
`crates/backcord-iced/src/mfa.rs`)
starts at Discord's first method and lists the rest under "Verify with
something else", as Discord's does: a code from an authenticator app or a
text, six digits; the password; or a backup code, eight to eleven
characters, sent without its dashes, after Discord's warning, "Slow down!
Are you sure?", whose button waits ten seconds each time it shows. A text goes out as its method opens,
with `POST /auth/mfa/sms/send`, and "Resend Code" sends another. A
passkey needs a browser, so BACKCORD asks to confirm in Discord's app
instead. A confirmation Discord refuses (60008) leaves the prompt open to
try again; Cancel fails the request, "Two-factor authentication was
cancelled.", and ends what's being done to several members there, those
not reached counted as failed. Requests held back at once each get a
prompt, one after another.

`POST /_control/mfa` has the fake hold these requests back; its comment
gives the codes it takes.
