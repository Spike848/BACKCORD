# Servers

## Permissions and roles

What the account may do in a server is its @everyone role's permissions
and those of its roles, everything for the owner and administrators
(`Server::server_permissions`); in a channel, the channel's overwrites for
@everyone, the roles and the member then apply
(`Server::channel_permissions`). Acting on another member, to kick, ban,
time out, rename or change their roles, also needs to outrank them: nobody
outranks the owner, the owner outranks everyone else, and otherwise the
highest role must be higher (`Server::outranks`). A role can be given or
taken by those who may manage roles and whose highest role is above it,
or by the owner, but never @everyone or one an integration manages
(`Server::may_grant`). The core asks through `Application::may`,
`outranks` and `may_grant`, and `server_roles` lists a server's roles,
highest first, with their colours, from the server the latest snapshot
shares. A category keeps its overwrites too, so `may` answers for one by
its room id, and the channel list leaves out an empty category its
permissions hide. Members' roles are learned with their names; member list rows and
`ChatMember::roles` share each member's list with them rather than copying
it.

### Permissions Viewer

Permissions Viewer, an Extra Feature on by default, shows what someone
may do and why, as Vencord's plugin of that name does. Permissions in a
member's menu shows theirs where the menu opens: in the open channel,
with its overwrites, or in the server from Members in its settings. My
Permissions in a server's, a channel's or a category's menu shows this
account's own there, and Permissions on a role's card what the role gives
on its own, in the server as a whole. Nothing is asked of Discord: the
window (`AppState::permissions`, `application/permissions_viewer.rs`) is
worked out as it opens from the server the latest snapshot shares, the
member's roles as their menu reads them, and their timeout.

`Server::explain` answers for each permission, with the bits
`server_permissions` and `overwritten` give (a test holds them to it) and
what decides it: owning the server or Administrator, which give
everything, in every channel; else the highest of their roles that gives
it, @everyone last; then, in a channel or category, @everyone's overwrite,
the roles' together (an allow beating a deny), and the member's own, each
over the last; then a timeout, which leaves only viewing and reading. The
window lists Discord's groups and titles, a role's Permissions tab's in a
server (its Community ones only in a Community server) and the channel's
Permissions page's in a channel or category, each with a green tick or a
red cross and what gave or took it: "Given by Mods", "Denied by the
channel override for @everyone", "Taken away by their timeout", "No role
gives it".

## A server member's menu

Right-clicking someone in a server channel's member list, or a message's
author there, opens their menu in the order of Discord's: Profile, Mention,
Message, Call for anyone but oneself, an app or someone blocked, which asks
first, as Discord's does, until "Don't ask again" is ticked, Add note and the
friend nickname; Change nickname, [Invite to
server](#invite-to-server), friendship, Ignore and Block; Roles; in red,
Time out, Kick and Ban, each naming them; then Copy ID, last as in
Discord's `GuildChannelUserContextMenu`. In a voice channel it has more; see
[Someone's menu in a voice channel](#someones-menu-in-a-voice-channel).
What shows depends on this account's permissions and on its
highest role against theirs, checked when the menu opens
(`application/members.rs`). The member's roles and timeout come from the
service's names, which each snapshot shares as `SharedNames` rather than
copying them.

- Mention puts `@Name ` in the composer, which sending turns into `<@id>`,
  when the channel can be written in.
- Message opens the DM with them, or starts one with any member through `POST
  /users/@me/channels`. Call opens the DM and starts its call; with a friend
  BACKCORD has no DM with, it starts the DM first and calls once it opens.
- Add note works for any member, and the friend nickname for friends, without
  a DM.
- Change nickname: another's needs Manage Nicknames and outranking them,
  and is `PATCH /guilds/{id}/members/{user}` with `{"nick": ...}`; empty
  resets it. One's own entry offers Edit server profile in its place, as
  Discord's menu does, which opens the [per-server profile
  editor](people.md#editing-ones-server-profile).
- Roles needs Manage Roles in the server, whatever the channel's overwrites
  say. Its submenu lists the roles this account can give or take, highest
  first, ticked where they hold it. A role at or above this account's highest,
  or one an integration manages, shows only while they hold it, greyed, as in
  Discord's. Ticking one is `PUT` or `DELETE
  /guilds/{id}/members/{user}/roles/{role}`; the box changes at once and the
  menu stays open.
- Time out needs Moderate Members and outranking them, and isn't offered for
  administrators, whom Discord doesn't let anyone time out. Its dialog offers
  Discord's lengths, 60 seconds to a week, or a length of one's own written
  in a field below them (`timeout_length`: `90s`, `45m`, `2h 30m`, `3d` or
  `3g`, `1w`, English or Italian units, a bare number in minutes, up to
  Discord's 28 days; writing chooses it, and one that doesn't read says so),
  and a reason, then `PATCH
  /guilds/{id}/members/{user}` with `communication_disabled_until`. Someone
  timed out is offered Remove timeout instead, which sends null, and the
  member list marks them with a red clock beside their name.
- Kick needs Kick Members and outranking them: a confirmation with a reason,
  then `DELETE /guilds/{id}/members/{user}`.
- Ban needs Ban Members and outranking them: how far back their messages go
  (none, the last hour, 6, 12 or 24 hours, 3 or 7 days) and a reason, then
  `PUT /guilds/{id}/bans/{user}` with `delete_message_seconds`.
- Reasons go to the server's audit log in the `X-Audit-Log-Reason` header,
  URL-encoded and cut to the 512 characters Discord keeps.
- One's own entry has Profile, Change nickname, Roles and Copy ID. Nobody
  outranks the owner, so nobody kicks, bans or times out the owner.

## Someone's menu in a voice channel

Right-clicking someone in a server's call, or under a voice channel in the
channel list, opens their volumes above their menu as a member
of the server, with what Discord's client adds there, in its order:

- After Add note: Mute, a box that mutes them for this account alone and
  keeps their volume for when it's unticked, and Mute Soundboard, a box
  that silences the soundboard sounds they play, for this account alone;
  BACKCORD remembers both, as Discord's client keeps them locally. One's own
  entry, in the call BACKCORD is in there, has Mute and Deafen boxes for this
  account's own instead, and no volume.
- After Roles: Move to, a submenu of the server's other voice channels.
  Someone else's lists those this account may move them to: it needs Move
  Members in their channel and in the other, which it or they may join. Its
  own lists those it may join, and choosing one joins it there, as Discord's
  client does. Choosing one for someone else is `PATCH
  /guilds/{id}/members/{user}` with `{"channel_id": ...}`.
- In red, before Time out: Server mute and Server deafen, boxes ticked from
  their voice state's `mute` and `deaf`, which need Mute Members and Deafen
  Members, and send `{"mute": ...}` or `{"deaf": ...}`; then Disconnect,
  which needs Move Members and sends `{"channel_id": null}`, without asking,
  as Discord's doesn't. Neither needs outranking them, as on Discord.

The tracker keeps a voice state's own `self_mute` and `self_deaf` apart from
the server's `mute` and `deaf`, so the channel list and the call show a
server mute or deafen in red, as Discord's client does. One this account
asks for shows before Discord says it back (`application/server_voice.rs`):
the box and the red mark at once, and once undone the box at once and the
mark as the voice state comes, which alone tells whether they muted
themselves too. It's kept beside what Discord says, so a refusal, which says
why as before, only drops it. Discord's Disable
Video and Apps aren't offered yet. In a DM's call or a
Matrix room's, the right click still sets only the volume.

Discord answers each change with GUILD_MEMBER_UPDATE, or for a kick with
GUILD_MEMBER_REMOVE, and for a ban with GUILD_BAN_ADD as well, and sends the
member list's subscribers its operations. BACKCORD learns the member's
nickname, roles, `communication_disabled_until` and `premium_since`, shows
the open member list again when it lists them, and renders the open channel
again, so names, colours and the list follow. As in Discord's client, the
member list marks someone who boosts the server with a pink gem after their
name, whose tooltip says since when ("Server boosting since 3 March 2024");
Show boost gems in Settings > Messages turns the gem off (`boost_gems` in
`layout.json`, on by default). BACKCORD keeps the date only for those boosting,
while it runs. A nickname,
timeout, kick or ban that fails says why in its dialog; a role says so in a
notice.

The member list on screen counts its channel's readers and those of them
online, which the window shows over its rows: GUILD_MEMBER_LIST_UPDATE's
`member_count` and `online_count`, taken from every update that carries
them, or without an `online_count` the sizes of its `groups` other than
`offline` added up (`MemberList::online`). They reach the core as
`Snapshot::listed`, a `Listed` with the channel, and the room as
`ChatRoom::members` and `ChatRoom::online`; a change in either publishes the
rooms again. Discord names a list by who can read its channel, so when a
CHANNEL_UPDATE or GUILD_ROLE_UPDATE changes that for the channel on screen,
BACKCORD asks for its new list (`MemberLists::readers_changed`).

The list asks for its first 300 rows. Scrolled further, the window says
which row is first in view (`Action::ScrollMembers`) and, as Discord's
client does, op 37 goes again with the first hundred rows and the two
hundreds about those in view (`member_list::window`, `ranges`), only when
they change and never past the end its groups' sizes tell. The rows reached
stay, up to 2000 (`MOST_ROWS`), and those past the first 300 go once it's
back at the top, or another list shows. A row not asked for lately may be
out of date: whoever a sync lists elsewhere leaves their old row
(`MemberList::forget_elsewhere`), so nobody shows twice. A group's size and
the counts over the list mark their thousands ("Online — 1,204").

Who joins and leaves shows at once, as in Discord's client. Each server is
subscribed to (op 37) with `member_updates` beside `typing`, `activities`
and `threads`, so Discord sends GUILD_MEMBER_ADD, GUILD_MEMBER_UPDATE and
GUILD_MEMBER_REMOVE for everyone in it, not only for this account and the
people it shares a DM with. GUILD_MEMBER_ADD teaches Names the member and
counts them into the server's `member_count`, and passes on as
`Live::ServerMemberJoined` for Moderator Board and Join Rush Warning
([server settings](server-settings.md#moderator-board)); GUILD_MEMBER_REMOVE forgets
them, counts them out, takes them out of its voice channels and passes on
as `Live::ServerMemberLeft`, which takes them off an open Members in the
server's settings and off the people found by name for mentions. Every
member list of the server, on screen or kept, leaves them out at once
(`MemberList::left`), with one fewer in their group and in the counts,
rather than wait for an operation on their row, which a list Discord no
longer sends never gets; their row stays until Discord's DELETE, so the
indexes of its operations still match, and a row Discord sends for them
again shows them. The list everyone reads (id `everyone`) gives the
server's `member_count` too, as Discord's client counts it. Presences go to
the kept lists as well as the one on screen. A session that resumes
subscribes again to the servers on screen or pointed at, and to the list on
screen, as a new one does, so they don't go quiet after a dropped
connection: the latest 20 of them (`MOST_VIEWED`), the one on screen and
every one with a [chat window](../client/chatwin.md) open, ten to a command
(`Gateway::subscribe_all`). One of them back from an outage, or left and
joined again, is subscribed to again as its GUILD_CREATE comes
(`MemberLists::server_back`). Every server pointed at on the rail used to
count, each in a command of its own; after hours that was 50 and more at
once as the session came back from an outage, and Discord closed each new
session with 4000 within a second, three times before it took.

Discord's menu also has Invite to listen (Spotify), Apps and Open in
moderator view, which BACKCORD leaves out for now.

### Dragging someone to another voice channel

As in Discord's client, someone under a voice channel in the channel list
can be dragged onto another voice channel of the server, wherever their menu
offers Move to, which `Application::move_targets` decides for both. The drag
starts once the pointer has moved a few pixels with the button down, as a
channel's does, so a click still opens their profile and a right click their
menu. While someone is dragged, the channels Move to lists stay bright and
every other channel dims, the one they're in included, as other channels do
while one is dragged; the one under the pointer is outlined, and the list
scrolls near its top and bottom. Dropping them there does what choosing it
in Move to does (`Application::move_to`): someone else is moved with the
same `PATCH /guilds/{id}/members/{user}` and `{"channel_id": ...}`, and this
account joins it, also when it's in the call on another client. Dropping
anywhere else, beside the list included, or Escape, lets go without moving
anyone. Dragging needs a pointer; Move to in their menu does the same.

## Invites

Invite to server, in a server's menu or its header, and Invite to channel,
in a channel's, make an invite with `POST /channels/{id}/invites` and a
body of `max_age`, in seconds or 0 for good, `max_uses`, 0 for any number,
and `temporary`, true when Grant temporary membership is on (off at
first), which has Discord kick those who join with it when they
disconnect unless they were given a role; the answer's `code` makes `https://discord.gg/{code}`.
A voice channel's dialog also has Invite a Guest, which sends `"flags": 1`
(`GUEST`): those who join with it are kicked when they leave the voice
channel and see no other channel. Discord refuses it elsewhere.
The dialog asks for one at once with the defaults of Discord's dialog,
7 days and any number of uses, and makes another when asked with its
other choices. Discord answers 204, with no invite, when a server paused
invites, which the dialog says; the link made before stays then, with its
own choices. Invite beside a person sends them an invite of one use made for
them, or, with temporary membership or a guest chosen, the dialog's own
link, as the other would let them in for good. A channel's invite lands people in it. A
server's lands them in the open channel when that's in the server (an open
thread's channel, as an invite can't be to a thread), else
in the first of its channels in Discord's order; each only where the
account may see the channel and create invites (`CREATE_INSTANT_INVITE`),
and the choice shows only then. docs.discord.food doesn't say which
channel Discord's client picks for a server, so BACKCORD takes the one it
would open.

## Invite to server

Someone's menu has an Invite to server submenu, as Discord's has, in a
server member's menu after Change nickname, and in a DM's, a group DM
member's and a friend's before friendship, Ignore and Block. It lists, in
the rail's order, the Discord servers where this account may create invites
(`CREATE_INSTANT_INVITE` on the server) and has a channel to invite to,
leaving out only the server they're shown as a member of. A server where it may not is listed too when it has a Custom Invite Link
(`vanity_url_code`, `ready::Server::vanity`). Discord's client
lists the rest whether they're in them or not, as it doesn't ask which
servers it shares with them, and BACKCORD does the same. Nobody is offered it
for themselves, a bot, or someone blocked or ignored. BACKCORD knows bots from
the `bot` field of user objects, kept with the service's names. The list is
built when the menu opens, from the servers the snapshot shares.

Choosing a server picks its channel as Discord's client does: of the text
and announcement channels this account may see and invite to, the first by
`position`, not the channel list's order, which goes by category first;
failing those, such a voice channel. Then three requests:

- `POST /channels/{id}/invites` with `{"max_uses": 1, "unique": true}`, so
  it works once and lasts Discord's default day, and an
  `X-Context-Properties` location of "User Invite Context Menu".
- `POST /users/@me/channels` with their id, which finds the DM or starts it.
- `POST /channels/{dm}/messages` with the link, `https://discord.gg/{code}`,
  as its content, and a location of "context_menu".

Discord's client shows nothing more: the DM's CHANNEL_CREATE and the
message's MESSAGE_CREATE list the DM and show the link in it. Where
Discord's says nothing on a failure, BACKCORD says why in a notice. As in
Discord's client, a server listed for its Custom Invite Link alone sends
that link (`SendInviteLink`), with no invite made.

## Making a server

The "+" at the foot of the server rail opens Create Your Server, as
Discord's Add a Server does (`application/new_server.rs`,
`server_dialogs/new_server.rs`, `backcord-discord/src/guild_template.rs`):

- Create My Own, then "For me and my friends" or "For a club or
  community" (which only steers Discord's own setup tips, so both go the
  same way here), then Customize Your Server: an icon and a name, which
  starts as "{name}'s server". The icon shows as the rail will draw it (the
  picture cut square, or the name's letters), Remove takes it off. Create sends `POST /guilds` as Discord's
  client sends it for a user account: `name`, `icon` (a data URI of the
  picture cropped square, at most 1024 px, or null), `channels` empty and
  `system_channel_id` null, so the default template's channels come, and
  `guild_template_code` "2TffvPucqHkN", that template's code.
- Start from a template lists Discord's own verified templates, from the
  list of official ones docs.discord.food links to: Friends & Family,
  Study Group, Campus Clubs & Organizations, Local Communities, Creators
  & Hobbies and Global Communities. Below them, a `discord.new/{code}` or
  `discord.com/template/{code}` link or a bare code is looked up the same
  way. A clicked `discord.new` link opens the dialog on it too.
- A template is looked up with `GET /guilds/templates/{code}` and
  previewed: its name, description, how often it was used, its
  channels under their categories, and its roles. Use This Template goes
  to Customize Your Server, whose Create sends `POST
  /guilds/templates/{code}` with `name` and `icon`.
- Discord answers with the guild and sends GUILD_CREATE; the dialog stays
  on "Making the server..." until the server lists, then opens it.
  Discord's refusals show in the dialog.
- "Have an invite already?" Join a Server opens the dialog below.

## Joining by invite

Join a Server, from Create Your Server, takes an
invite link or a bare code, a server's vanity code too, as Discord's dialog
does: `discord.gg/{code}`, or `/invite/{code}` on discord.com, discordapp.com,
canary and ptb, with any query left off; otherwise the last part after a `/`
(`invite.rs`). Clicking an invite link in a message opens the same dialog
without the field, even when the link's text says something else, instead
of the browser. Either looks the invite up first and shows its server,
icon, and how many members it has and how many are online, or the channel
when it has fewer than five members and none online, as Discord's invite
card does, with when it was made (by its id), its invite background or else
its banner (`splash`, `banner`), what it says of itself and, for a verified
server, Discord's badge; nothing joins until the Join Server click. Discord's docs warn
that accounts joining many servers in a short time get flagged, so BACKCORD
never joins by itself.

- `GET /invites/{code}?with_counts=true&with_expiration=true&with_permissions=true`,
  as Discord's client resolves an invite, with `&inputValue=` and what was
  typed into the dialog when it was. An invite that isn't to a server's
  channel, such as a friend invite, is refused.
- `POST /invites/{code}` with `{"session_id": ...}`, this gateway session's
  id from READY, and an `X-Context-Properties` of the location, "Join Guild"
  from the dialog or "Desktop Invite Modal" from a link, with
  `location_guild_id`, `location_channel_id` and `location_channel_type`
  naming the invite's server and channel, as Discord's client sends them.

Discord often asks for a captcha before joining. BACKCORD shows it as linking
does (`application/join.rs`), and the dialog says so and can open it again. The
server's GUILD_CREATE lists it, and BACKCORD opens the invite's channel once
it's listed. An invite to a server the account is in opens the server
instead of joining, at once for a link; the dialog says so and its button
opens it. Discord's refusals come back in the dialog's words: an invalid or
expired invite (10006, 50020), a ban (40007), too many servers (30001), a
full server (30019) and paused invites (40069).

Once joined, BACKCORD asks what the server asks of its new members and, when
it asks anything, shows it over the channel; see "Joining a server's rules
and questions" below. A voice
channel's invite joins the server and opens the channel without joining the
call. Discord's client also sends `invite_instance_id` from a message's
invite card, which BACKCORD leaves out.

### Invite cards

Under a message, a card shows for each invite its text links to, as
Discord's "You've been invited to join a server" does: each once, at most
three, and none for a link in code (`discord::invite_codes`). The core
looks each code up with the `GET /invites/{code}` above, once whatever
shows it later, and only as a message linking to it comes on screen
(`request_link_cards` in `application/link_cards.rs`, going through the
messages the timeline reports showing, as the pictures on screen do, and
the thread beside; [message link cards](messages.md#message-link-cards)
come from the same pass). `AppState::invite_cards` keeps what came of it by code: still
loading (a grey placeholder card), the server (its icon, which joins the
pictures on screen, name, "N Online" and "N Members" and a Join button),
or invalid, for an invite Discord doesn't know or refused (a grey "Invalid
Invite" card), which is also what one found earlier turns to once its `expires_at`
passes, unless the account is in the server, and once Discord refuses to
join by it as unknown (`invite::GONE`). Refused as the server is full
(`invite::FULL`), the card keeps the server's name and says "This server is
full." in place of its counts, with Try Again (`InviteCard::Full`). A verified server's name has
Discord's badge before it. One Discord couldn't answer for now (no connection, a 5xx, a
429; its error starts with `chat::PASSING`) isn't kept as invalid: it's
asked again as it shows again. Past 300 cards of either kind, those not
loading go, and those on screen are asked again, so a long session doesn't
keep every linked message and its pictures. Join joins as Join a Server does, the dialog opening on the
invite to show how it goes and any captcha; for a server the account is
in, the button reads Joined and opens the invite's channel. The link in
the text still opens Join a Server as before.

## Joining a server's rules and questions

A server can ask new members to fill in a form before they may talk, such
as agreeing to its rules (member verification), and can ask onboarding
questions whose answers give roles and channels
(`backcord-discord/src/membership.rs`, `application/membership.rs`,
`server_dialogs/membership.rs`).

- `GET /users/@me/guilds/{guild}/member` says whether this account is
  still `pending`; joining's `show_verification_form` says so too. The
  service also keeps it from this account's member in READY's
  `merged_members`, GUILD_CREATE and GUILD_MEMBER_UPDATE
  (`ready::Server::my_pending`), which holds its polls' votes back; see
  [polls you can't vote in](messages.md#polls-you-cant-vote-in).
- `GET /guilds/{guild}/member-verification?with_guild=false` has the form:
  its `form_fields` (`TERMS` with the rules in `values`, `TEXT_INPUT`,
  `PARAGRAPH`, `MULTIPLE_CHOICE` with `choices`, and the older
  `VERIFICATION`, a verified email, which has nothing to answer) and
  `version`.
- `PUT /guilds/{guild}/requests/@me` sends it: the fields as Discord sent
  them, each with its `response` (`true` for the rules, the text, or the
  choice's index; none for `VERIFICATION`), and the `version`. A form of rules alone is approved at
  once; otherwise `application_status` is `SUBMITTED` and the dialog says
  the moderators will decide, with Withdraw: after Discord's question,
  `DELETE /guilds/{guild}/requests/@me` takes the application back.
- `GET /guilds/{guild}/onboarding` has the questions (`prompts`, each with
  `options`, `single_select`, `required`, `in_onboarding`, and `type`, 1
  for a dropdown list), each option's `channel_ids` and `role_ids`,
  whether it's `enabled`, and this account's earlier `responses`.
- `POST /guilds/{guild}/onboarding-responses` sends the choices
  (`onboarding_responses`) with every question and choice as seen now
  (`onboarding_prompts_seen`, `onboarding_responses_seen`, Unix ms).

The dialog shows the form first, then the questions one at a time, those
asked on joining first; a required one waits for a choice, and a
single-choice one keeps one. A `VERIFICATION` field reads "Email Verified"
when the account's email is verified, and otherwise keeps the form from
being sent until it is. A question of buttons shows each choice as a row
with its emoji and description; a dropdown question's choices are a list,
ticked when several may be picked ("Choose all that apply."). Under a
question, Discord's words say what the choices picked give: "You will be
added to #a and #b." and "You will (also) receive the X role.", two named
and the rest counted. Channels & Roles in a Community server's
header menu, or its row over the channels, opens it again to change the
answers; a right click on the server in the list leaves it out. BACKCORD doesn't yet
ask for the connections some servers want.

A server just joined then lists only its default channels
(`default_channel_ids`) and those the choices picked add, as Discord's
client leaves it, the rest in Browse Channels: the answers sent, `PATCH
/users/@me/guilds/{guild}/settings` turns Show All Channels off and
follows them (`follow_given`); one with default channels and no questions
does so at once. In Channels & Roles, choices newly picked follow their
channels the same way in a server that lists only the channels followed;
one that shows every channel stays so, and a choice taken back leaves its
channels followed.

### Server Guide

A server with `GUILD_SERVER_GUIDE` has Server Guide over Channels & Roles
at the top of its channel list. It opens a dialog
(`server_dialogs/guide.rs`) from `GET /guilds/{guild}/new-member-welcome`
(none, a 204, when it's off) and this account's progress, `GET
/guilds/{guild}/new-member-actions`'s `channel_actions`: "Welcome to
{server}!", the owner's welcome with `[@username]` filled in, New Member
To Do's ticked once done, and Resource Pages; each opens its channel in
place of the guide. A task or page shows its picture (its `icon`, from
the CDN's `new-member-actions` or `resource-channels`, else its emoji). A
task that asks to visit a channel (`action_type` 0) is marked done as it
opens from the guide, and one that asks to talk there (1) once a message
sent there follows, with `POST
/guilds/{guild}/new-member-action/{channel}` (`AppState::guide_task`); one
Discord refuses shows as to do again. Those who sign the welcome (`author_ids`)
show under it, face and name: at once if BACKCORD knows them, else as soon
as Discord names them.

## Exploring Italian servers

The globe under Add a server and Quests on the rail opens Explore servers
(`backcord-discord/src/explore.rs`, `application/explore.rs`,
`server_dialogs/explore.rs`). It reads DISBOARD's pages as a browser does,
with a client of its own that never carries Discord's login: the Italian
servers with the most members (`/it/servers?fl=it&sort=-member_count`),
the latest bumped (`/it/servers?fl=it`), then those tagged italia,
italiano, ita, italian and italy, two at first and one more for each Show more. Each card
gives the server's Discord id, name, icon, tags, description and how many
are online. A page read is kept in `disboard-servers.json` in the data
folder and used for 30 minutes, and while DISBOARD asks to slow down (429,
or Cloudflare's "error code: 1015") the list shows the pages kept from
before and says so. DISBOARD's cards don't say how many members a server
has, only its own page does; reading one page a server made DISBOARD ask
to slow down, so the list sorts by how many are online (highest first; the
same button again turns it around) or by name. A long description shows
its start, with an arrow to show it all. The search finds a server by its
name, tags or description as it's typed.

DISBOARD hands out a server's invite only after a Cloudflare Turnstile
check, which BACKCORD leaves to a person in the browser. Join asks Discord
for the server's widget instead (`GET /guilds/{guild}/widget.json`, without
login), whose `instant_invite` is a public invite when the server turned
its widget on. With one, Join a Server's steps run unseen: the invite is
looked up and joined at once, a captcha goes to the browser as there, and
the server opens and Explore servers closes; the server's rules and
questions follow. Closing Explore servers while a join waits for its
captcha lets go of it. Without one, the button becomes Verify on DISBOARD,
which opens DISBOARD's join page, whose invite Add a server takes. A server
this account is in shows Open.

## Event links

Clicking a link to a server's scheduled event, `/events/{server}/{event}`,
opens a dialog with the event's name, when it starts and ends, where it
happens, who made it, how many are interested and what it says, with
Discord's Interested button, which becomes Remove interest once pressed. A
link to one occurrence of a recurring event, with a third id, shows the
whole series, and interest in it is for the series (`link.rs`,
`application/scheduled_event.rs`). Links to a server the account isn't in,
the guildless `/events/{event}`, and any while Discord is offline open in
the browser.

Under a message, a card shows for each event its text links to, at most
three and none for a link in code (`discord::event_links`), found in the
same pass as the [invite cards](#invite-cards)
(`AppState::event_cards`, `message/event.rs`): when it is, "Happening
now" or that it ended, its name, its server and place, how many are
interested, and Interested, which marks it without opening the event
(`Action::ToggleEventCard`). A click elsewhere on the card opens the
dialog. An event gone, or in a server the account isn't in, says so; a
failure that may pass is asked again as it shows again.

- `GET /guilds/{id}/scheduled-events/{event}?with_user_count=true` for the
  event and its count, and `GET /users/@me/scheduled-events?guild_ids={id}`
  for whether this account is interested in the series: a subscription with
  `response` 1 and no `guild_scheduled_event_exception_id`, as one for a
  single occurrence has.
- `PUT /guilds/{id}/scheduled-events/{event}/users/@me` with
  `{"response": 1}`, as Discord's client sends it, or `DELETE` on the same
  path, from the click only. An ended or canceled event offers no button.

The link's dialog shows the event as it was when it opened; the server's
Events dialog, below, follows the gateway. A message's link to an event
shows no card under it yet, as Discord's client draws one: only invites
and messages have link cards.

## Channels and categories

Where the account may manage channels (`MANAGE_CHANNELS`, on the server for one
made there, on the category for one made in it, on the channel for the rest),
Create channel and Create category make one with `POST /guilds/{id}/channels`
and a body of its `name`, `type` (0 text, 2 voice, 4 category, 15 forum, and in a
Community server 5 announcement and 13 stage), `parent_id` for a category,
`permission_overwrites`, and for text its `topic`, `rate_limit_per_user` and `nsfw`. Edit
channel opens the channel's or category's [settings](server-settings.md#channel-settings).
A private one's overwrites deny @everyone View Channel, and Connect for voice
and stage, and allow the same to each role and member picked and to this
account, unless it has every permission; otherwise there are none. In a
private category (one that denies @everyone View Channel) the dialog says who
will see the channel, and a private one starts with the category's roles
picked.
Duplicate channel reads the channel and makes another with its type, category,
permission overwrites, topic, age restriction, slowmode, voice settings and a
forum's tags (without their ids), default reaction, sort order and layout
under the name given, as Discord's client does. Each one's dialog stays open
until Discord answers its save. Delete channel uses `DELETE
/channels/{id}`; deleting a category leaves its channels outside any, each with
a CHANNEL_UPDATE before the CHANNEL_DELETE. BACKCORD changes its list only from
CHANNEL_CREATE, UPDATE and DELETE, which the service already applies to the one
server they name, so the sidebar rebuilds that server's rows and keeps the
others. Names are 1 to 100 characters and topics up to 1024 (a forum's or
media channel's 4096), checked before asking.

Each channel's icon in the sidebar and its header says what it is, as in
Discord's client (`Icons::channel`): a hash for text, a megaphone for an
announcement channel (type 5), a forum's and a media channel's own (15 and
16), a speaker for voice and a broadcast mast for a stage (13). The rules
channel, the guild's `rules_channel_id`, has a book with a check instead,
whatever its kind. A warning sign at the icon's top right marks an
age-restricted channel (`nsfw`), and else a lock marks one @everyone is
kept out of: the channel's own overwrite for @everyone denies View
Channel, or for a voice or stage channel, @everyone may not connect
(`Server::private`). Other roles may still be let in, so the lock doesn't
mean the account can't read it; a channel it can't read shows a plain lock,
greyed, as before.

Opening an age-restricted channel shows Discord's gate in place of its
messages and the composer (`age_gate.rs` in the window): "Age-Restricted
Channel", "This channel contains adult content marked as age-restricted.
Do you wish to proceed?", with Nope and Continue. Continue opens it, and
from then on every age-restricted channel of that server, as Discord's
client keeps the servers agreed to on the device (its
`nsfw_agreed_guilds`): BACKCORD keeps them in `layout.json`'s
`age_restricted_servers`. Nope goes back to the place before, or to the
DM home. The gate asks Discord nothing; the channel opens behind it as
any other.

An account Discord doesn't let see age-restricted content (READY's and
USER_UPDATE's `nsfw_allowed` false: its age unconfirmed, or a teen's)
gets the gate whatever was agreed, saying Discord shows the channel once
the age is confirmed, with Nope and Confirm Age in Continue's place.
Confirm Age starts Discord's age check as Settings' does (`POST
/age-verification/verify`, its page in the browser; see [the
account](README.md)); the window coming back to the front reads the age
group again, and Discord's `USER_UPDATE` with `nsfw_allowed` true lifts
the gate. Until READY tells of the account, nothing is gated this way.

A channel marked as a spoiler (`flags` bit 21, `Channel::spoiler`) has a
gate of its own there, after that one: "Spoiler Channel", "This channel is
marked as a spoiler. Do you wish to see it?", with the same Nope and
Continue. Continue opens that channel alone from then on, kept by its room
id in `layout.json`'s `spoiler_channels`. Channel Preview shows nothing of
a channel either gate still asks for (`age_gate::asks`).

A thread or a forum's post asks as its channel does, and Continue there
answers for the channel; while a channel's gate shows, a thread of it
beside the chat doesn't. Forward To's age rules read a thread's channel
too (`Application::channel_nsfw`).

## The server header, events and private channels

In Discord mode the sidebar header shows the server's banner (`guild.banner`,
from GUILD_CREATE) behind its name when it has one: the header grows by 81px,
the name and chevron turn white over a gradient at the top, and the line
under the header goes away. A verified server (`features` has `VERIFIED`)
shows a green badge with a check after its name instead of the community
icon; other community servers keep the community icon. Any other server at
boost level 1 to 3 (`premium_tier`) shows the level as its number in a
scallop before the name, as Discord's client does in place of those badges.
Discord also shows the scallop at level 0 once a server has a boost ("No
Level"); BACKCORD doesn't.

When the owner shows the boost progress bar (`premium_progress_bar_enabled`),
a 24px pill at the list's top reads "Boost Goal" and "7/14 Boosts", with a
fill for the share of the goal reached. The first number is
`premium_subscription_count` from GUILD_CREATE and GUILD_UPDATE, the second
the least of the levels' needs over it (`LEVEL_BOOSTS`: 2, 7 and 14). With
the last reached it reads "31 Boosts", full. Discord's client can show a
goal over 14 that the owner chose; no documented field carries it, so
BACKCORD doesn't.

The pill opens the server's Server Boosts page
(`backcord-discord/src/boosts.rs`, `application/boosts.rs`), read as it opens
and again when the count or level changes, or on
`GUILD_POWERUP_ENTITLEMENTS_CREATE` and `_DELETE` for that server, of which
only the `guild_id` is read. `GET
/guilds/{id}/premium/subscriptions?include_ended=true` gives who gave each
boost, when (its snowflake) and when it ended or will (`ends_at`), for
Recent Activity's latest 100 lines, named and coloured as the server's
members. `GET /guilds/{id}/powerups` gives what boosts are spent on, whose
`sku.powerup_metadata.boost_price` add up to Spent; when one doesn't say, the
levels' (2, 5, 7), the Server Tag's and Enhanced Role Styles' (3 each) known
prices count instead, and with a perk whose price varies Spent and Available
show a dash. A power-up whose entitlement has an `ends_at` shows until when
it's valid. This account's own boosts there show their dates (see [Server
Boosts and gifts](README.md#server-boosts-and-gifts)); of other people's
Discord says only since when, and an end once it's set. `GET /guilds/{id}`'s `features` say what's unlocked: `GUILD_TAGS`,
`GUILD_TAGS_BADGE_PACK_…`, `ENHANCED_ROLE_COLORS`, `GAME_SERVERS`. Unlocking a
perk stays on Discord: no documentation lists the SKUs it takes. Discord's
explainer video and its cards' art aren't shown; BACKCORD draws its own.

Under the header, in a server with events, or one where this account may
create them (Create Events, or Administrator; Manage Events alone isn't
enough in Discord's client, and a plain member sees no row), a row reads
"Events" or "N Events" with a calendar icon, where N
counts the scheduled events that haven't ended (status 1 scheduled or 2
active). They come from `guild_scheduled_events` in GUILD_CREATE and are kept
current by GUILD_SCHEDULED_EVENT_CREATE, UPDATE and DELETE. Clicking the row
opens the server's Events dialog; see [Scheduled events](#scheduled-events).

### Scheduled events

The Events dialog (`application/server_events.rs`,
`server_dialogs/events.rs`) lists the events that haven't ended, soonest
first, each as a card as in Discord's client: its cover, when it is
("Happening now" for an active one, else its start and end, 12 or 24 hours
as the clock is set), its name, what it says, where it is (the voice or
stage channel, or the location of one somewhere else), who made it, and
Interested, "N interested" and Share. "No upcoming events" shows for a
server with none.

- Opening it asks `GET /guilds/{id}/scheduled-events?with_user_count=true`
  and `GET /users/@me/scheduled-events?guild_ids={id}`, and the service
  keeps what they say in the server's snapshot in place of what
  GUILD_CREATE gave (`Discord::load_events`): the counts, which
  GUILD_CREATE leaves out, and whether this account is interested.
- The tracker keeps the events current with GUILD_SCHEDULED_EVENT_CREATE,
  UPDATE and DELETE, keeping the count, this account's interest and the
  creator's name when an update leaves them out, and with
  GUILD_SCHEDULED_EVENT_USER_ADD and _REMOVE, which move the count and,
  for this account, its interest; one occurrence's of a recurring event,
  with an exception id, isn't counted, but this account's own answer for
  the occurrence the event shows is kept (`ScheduledEvent::occurrence`:
  interested in it alone, or not interested in it though in the series),
  from those events and from the subscriptions' `response` and
  `guild_scheduled_event_exception_id`. An occurrence's id is the
  snowflake of its start; an update that moves the start drops the answer.
- Interested is the event link's `PUT` or `DELETE
  /guilds/{id}/scheduled-events/{event}/users/@me`; the button changes
  once USER_ADD or _REMOVE comes back. On a recurring event, it and Mark
  as Not Interested (shown on an event this account is interested in)
  open Discord's RSVP picker, "I am interested in..." or "I am not
  interested in...", with Only this event and All events in this series.
  The series is the call above; this event alone is `PUT` (with
  `response` 1 or 0) or `DELETE
  /guilds/{id}/scheduled-events/{event}/{occurrence}/users/@me`, the
  `DELETE` where this event's answer comes back to the series'. All events
  also drops this event's own answer. On a single event, Mark as Not
  Interested takes the interest back.
- "N interested" opens Who's interested: `GET
  /guilds/{id}/scheduled-events/{event}/users?limit=100&with_member=true`,
  each person by their server nickname, display name or username, with
  their avatar. Only the first hundred show.
- Share copies `https://discord.com/events/{server}/{event}`.

Create Event shows for those with Create Events (or Administrator), as the
row does, and waits while a change to an event is on its way. Leaving a form
with something written in it, by its X, Escape, a press beside it or Back
from its first step, is held back once, with "What you wrote isn't sent yet.
Try again to drop it."; a change to the form holds it back again. One on its
way to Discord isn't held, but it's kept (`AppState::event_sent`, the last
eight): refused, or
the connection lost, it comes back with why, at once over the list or its
series, else once the form showing is left or the next time that server's
Events opens; taken, it goes. Each change sent has a number its answer gives
back, so another's refusal is never taken for its own. Edit, Start Event or End Event, Cancel Event and Delete show on
an event for those with Manage Events, and on their own events for those
with Create Events, as Discord allows. On a recurring event Edit is Edit
this Event and Edit all Events in this Series, and Cancel Event is Cancel
this Event and Cancel all Events in this Series.

- Every card also has Add to Calendar, whose Add to Google Calendar and
  Add to Yahoo open Discord's links (`calendar.google.com/calendar/render`
  with `action=TEMPLATE`, `text`, `dates`, `details`, `location` and,
  for a series, `recur` with its RRULE; `calendar.yahoo.com` with `v=60`,
  `title`, `st`, `et`, `desc` and `in_loc`) and Download ICS file saves
  Discord's VCALENDAR (`application/event_calendar.rs`). The details are
  what it says and its link; the place is its location, or "Discord:
  {server} server, {channel}"; an event without an end is given an hour.
  In the ICS file a series' skipped dates are `EXDATE`s and its moved ones
  entries of their own with a `RECURRENCE-ID`. The All Events page writes
  several events in one file (`events_ics`). These are local only.
- Invite, for those who may invite to its channel (else the server's, as
  the server's menu picks), opens the invite dialog as "Invite friends to
  event" with "Or, send an event invite link to a friend": its link and
  the one each Invite sends are `https://discord.gg/{code}?event={id}`.
- An event in a private channel (@everyone can't see it) says "Only
  members who can view this channel can see this event."
- In developer mode, Copy Event ID, and on a recurring event Copy
  Recurrence ID, the shown occurrence's id.
- A recurring event has Events in series: its next five occurrences,
  worked out from its rule on Discord's calendar (UTC), each with its own
  times where an exception moved it and "Canceled" where one skipped it,
  and for those who may, Edit this Event, Cancel this Event or, for one
  an exception changed, Restore Event, and Copy Recurrence ID in developer
  mode, on a line of their own under its date. Edit this Event changes only that occurrence's start and end;
  Cancel this Event asks first. Both send `POST
  /guilds/{id}/scheduled-events/{event}/exceptions` with
  `original_scheduled_start_time` (the start the series gives it),
  `is_canceled`, `scheduled_start_time` and `scheduled_end_time`, which
  replaces what was said of it; Restore sends `DELETE
  .../exceptions/{occurrence}`, or for one moved as well as canceled the
  `POST` with its times and `is_canceled` false. The events keep
  `guild_scheduled_event_exceptions` from GUILD_CREATE, the list and
  the UPDATEs that carry them, and GUILD_SCHEDULED_EVENT_EXCEPTION_CREATE,
  _UPDATE and _DELETE.
- Cancel Event asks "Cancel Event?", "Are you sure you want to cancel
  this event?", with "Canceling this event will also cancel all events in
  this series." and Cancel all Events for a series. End Event on an event
  somewhere else asks "Are you sure you want to end the event?" (Yes, end
  the event); one in a channel ends at once.
- Making or editing an event goes in Discord's three steps, Location,
  Event Info and Review, Next checking each. Location: "So no one gets
  lost on where to go.", the kind with Discord's hint for it, the channel
  or location, and for a private channel "Events in private channels will
  only be visible to people who can access that channel."; once an event
  has started its kind can't change ("You cannot edit the location type
  of an event after it starts."). Review shows the card as it will be,
  "When it's time, visit {channel} to start the event!" or "This event
  will auto start when it's time.", and for a voice channel Discord's
  "Try using a Stage channel!" tip. Saving a recurring event's series
  asks "Are you sure you want to edit this event?" ("Editing this event
  will also update all events in this series.").
- The form has where it is (Stage Channel, Voice Channel, Somewhere
  Else), the channel among the server's voice channels or a location of
  at most 100 characters, a topic of at most 100, a start and an end date
  and time on this computer's clock (`YYYY-MM-DD` and `HH:MM`; a new
  event starts at the next full hour), Event Frequency, a description of
  at most 1000, and a cover picture. Event Frequency offers Discord's
  choices, worded by the start's day: Does not repeat, Weekly on
  Thursday, Every other Thursday, Monthly on the first Thursday, Annually
  on May 1, Every day, Every weekday (Monday to Friday) and Every weekend
  (Saturday and Sunday). Somewhere else needs a location and an end, a new
  event a start in the future, and an end comes after the start; the form
  says so in its own words.
- It sends `POST /guilds/{id}/scheduled-events`, or `PATCH` on the
  event, with `name`, `privacy_level` 2 (the server only),
  `scheduled_start_time`, `scheduled_end_time`, `description`,
  `entity_type` (1 stage, 2 voice, 3 elsewhere), `channel_id` (null
  elsewhere) and `entity_metadata` with `location` (null in a channel).
  A cover goes as `image`, a data URI of the picture cropped to 2.5 by 1,
  at most 800 by 320; an edit without a new cover leaves it out, which
  keeps the one it has. `recurrence_rule` is how it repeats, or null:
  `start`, `frequency` (0 yearly, 1 monthly, 2 weekly, 3 daily) and
  `interval` (2 for every other week), with `by_weekday` (0 Monday to 6
  Sunday) for weekly and for weekdays or weekends, `by_n_weekday` (`n`,
  the week of the month, and `day`) for monthly, and `by_month` and
  `by_month_day` for yearly. These are of the start's day in UTC, as the
  start itself is: near midnight it is the day before or after the one
  on this computer's calendar, and weekdays go as 6, 0, 1, 2, 3 or 1 to 5
  (weekends as 4, 5 or 6, 0), the shifted sets Discord takes. Those read
  back as weekdays and weekends, and Events in series and Add to Calendar
  follow them. An event's own rule reads back as the choice it is, one
  Discord's client doesn't offer as Does not repeat. An edit that changes
  neither the frequency nor the start leaves `recurrence_rule` out, which
  keeps the event's own; so does one that leaves Does not repeat with
  another start.
- Start Event, End Event and Cancel Event (all events) send `PATCH` with
  `status` 2, 3 or 4, Discord's manual steps; Delete asks first, then `DELETE`. An
  ended or canceled event leaves the list with its UPDATE.

An event in a stage channel starts and ends its stage: see
[Stages](voice.md#stages).

Covers are asked for only while the dialog shows them, at 512 px.

The host of an event in a voice or stage channel (one who may manage it,
as above) sees Discord's prompt in the server's channel list, under the
events row, from 15 minutes before it starts until it does: "Upcoming
Event: \"{name}\"" before its time, "Start Event: \"{name}\"" once it has
come, "Scheduled for" its start, and Start Event, the `PATCH` with
`status` 2, sent once until Discord refuses, whose words show as a notice.
Its cross puts it away until BACKCORD restarts. While the
open server has such an event, the list looks again every 30 seconds
(`sidebar::awaits_prompt`). An event somewhere else starts by itself.

Leaving the voice or stage channel of an event under way that this
account may manage asks "Do you want to also end the event?" ("If no one
is in the channel, the event will automatically end once it feels
lonely."): Yes, end the event sends `status` 3 and leaves, No, just
disconnect leaves, Escape stays (`AppState::end_event`). A call that leaves by
itself, with Call Sleep Timer, Leave when alone or Auto Disconnect, asks
nothing and leaves the event running (`Action::LeaveCallByItself`).

When an event this account is interested in (or in the occurrence it
shows) starts, a desktop notification says so as Discord's: "Your event
is starting in {server}", with "\"{topic}\" with {host}. Join in!" for one
in a channel and "\"{topic}\". Join in!" otherwise. It shows while
BACKCORD is in front too, and not in Do Not Disturb; a click opens the
event's channel. BACKCORD sees the start in GUILD_SCHEDULED_EVENT_UPDATE,
so it tells of events in the servers it has, as it runs.

## A chat's first message

At the start of a channel's history Discord writes a welcome block, which
BACKCORD now draws as well. In a server's first channel: "Welcome to" over the server's name
in 32px semibold, then "This is the beginning of this server." in 14px, all
centred, measured against Discord to 12px between the text and the date
divider. In any other channel: a 68px circle with a hash, "Welcome to
#{name}!" in 32px bold and "This is the start of the #{name} channel." under
it. A one-to-one Discord DM opens with the other person instead, left aligned:
their 80px avatar, their name in 32px bold, their handle in 24px, "This is the
beginning of your direct message history with **name**." in 16px, and a 32px
row with the first mutual server's icon, the mutual servers' count, a dot and
the buttons Discord's client shows by how the account stands with them: Add
Friend and Block for a stranger (Block alone for a bot), Accept Request,
Ignore Request and Block for one who asked, a disabled Friend Request Sent and
Block for one asked, Remove Friend and Block for a friend, and only Unblock
for one blocked. Remove Friend and Block ask first. The
handle and the mutual servers come from the profile beside the DM, so they
show once it has loaded and while it is open. Group DMs and rooms outside
Discord keep the one-line text.

## A channel's menu

Right-clicking a server's channel offers, in order, as Discord's menu
does: Mark as read when it has unread messages, Add to Favorites or
Remove from Favorites ([Favorites](#favorites)), Join voice for a voice
channel and, where a join sound would play there (see
[voice.md](voice.md#soundboard-volume-and-entrance-sounds)), Join Without
Entrance Sound, then Invite to channel, Pin channel to top or Unpin channel, the
channel list's choice while it [lists only the channels
followed](#following-channels), and Copy link, then Mute channel and
Notification settings for a text channel, then Edit channel, Duplicate
channel, Create channel and Delete channel where the account may manage
channels, and Copy ID. A thread's menu has none of inviting, pinning,
following or managing.

### Pinning a channel

Pin channel to top, as Discord's client has it, moves a text or voice
channel out of its category into a section at the top of the server's
channel list, headed "Pinned channels", above every category and the
channels outside any. The channel shows only there, with its threads under
it. Pinned channels list by their own `position`, voice channels after
text ones, not in the order they were pinned. The section has no menu and
doesn't fold, and a line ends it. Once a channel is pinned its menu says
Unpin channel. Discord's client sets no limit on how many, and offers it
for every channel but threads and categories.

The pin belongs to the account, so it follows it to every client: it's
the `FAVORITED` flag, `1 << 11`, of the channel's override in the user
guild settings, the same `channel_overrides` that hold its mute and level
(see [Notification settings](messages.md#notification-settings)). Discord's client
pins with `PATCH /users/@me/guilds/settings` and a body of
`{"guilds": {"<guild>": {"channel_overrides": {"<channel>": {"flags":
6144}}}}}`: the override's flags with `FAVORITED` set, and with
`OPT_IN_ENABLED`, `1 << 12`, too if it wasn't. Unpinning sends the flags
with `FAVORITED` cleared and the rest as they were. Discord answers with
each server's settings, and USER_GUILD_SETTINGS_UPDATE tells every session.
`backcord_discord::notifications` reads the flags with each override and
writes the body (`Override::pin_flags`, `flags_body`); BACKCORD changes the
list when the update comes, as it does for a mute.

BACKCORD works out the pinned channels when it lists a server's rooms, which
happens only when the server's snapshot changes, and keeps them in the
server's `ChatServer::pinned`; the sidebar rebuilds only when the servers
it hashes change. Discord's "Move to…", which reorders the server's
channels for everyone, and its [Favorites](#favorites), kept in the
settings protobuf, are different features; Discord's client only hides
"Move to…" and dragging for a pinned channel, which BACKCORD has neither
of.

### Favorites

Discord's Favorites server, as its client lists it: channels, threads and
DMs from any server in one list of their own, in categories of the
account's. A Discord channel's, thread's or DM's menu offers Add to
Favorites after Mark as read, or Remove from Favorites once it's in them;
a message request's doesn't. While the Favorites hold anything, the rail
shows a star first of the servers, unread while any of them is, its badge
all their mentions; a click opens them in the sidebar under the header
"Favorites", whose menu, like the star's, offers Create Category. The
conversations in no category come first, then each category's heading
and what it holds, in their order, each row with its unread mark and
mentions as anywhere else. A conversation opens there without leaving the
Favorites, and so does one of them opened from elsewhere (a link, a
notification) while they're open. A category folds on a click, keeping
the open conversation, and its menu has Create Category, Rename Category
and Delete Category, which asks first. A category is named in place; one made and left
unnamed isn't kept, and one deleted leaves what it held in no category.
Dragged onto a category's heading, a conversation goes into it, last;
onto another conversation, before it, in that one's category or in none.
Taken out while it's open there, another of them shows. With none, the
list says "Right-click any channel or DM and add to your Favorites for
quick access."

They're the account's, so they follow it everywhere: the settings
protobuf's `PreloadedUserSettings.favorites` (field 15), whose
`favorite_channels` maps each channel's or category's id (`fixed64`) to a
`FavoriteChannel`: `nickname`, `type` (1 a channel or DM, 2 a
category), `position`, `parent_id` (its category), `channel_type` and
`collapsed`. `backcord_discord::favorites` reads them from READY's
`user_settings_proto` and each USER_SETTINGS_PROTO_UPDATE that carries
them, and writes them whole with `PATCH /users/@me/settings-proto/1`: each
item with its place in the list as its `position`, and the rest of
`Favorites` (`muted`, `guild_visible`, the auto-added threads' settings)
as it came, since a PATCH puts each top-level field in place of the old. A
category made here takes an id made as Discord makes its ids, from the
time. A change shows at once, the tracker taking it before Discord's
update agrees, and changes close together go as one, the last, 800 ms
after, as the server list's moves do. A conversation's nickname shows in place
of its name, in the Favorites alone; Change nickname, in its menu there,
sets it or, left empty, takes it off (`favorite_dialog.rs`).

Not there yet: adding the threads this account joins and removing read
ones, hiding the Favorites (`guild_visible`: BACKCORD shows the star
whatever it says), and the limit Discord sets for accounts without Nitro,
which BACKCORD doesn't count; Discord refuses a write past it, and
BACKCORD logs it.

### Following channels

A Community server's members may list only the channels they follow, as
Discord's client has them do from the server's menu by unticking Show
All Channels, from a channel's menu, and from [Browse
Channels](#browse-channels). Discord keeps it with the account, so its list
matches Discord's on every client. Its server menu, and the dropdown of its
header, tick Show All Channels above Hide muted channels; a server that
isn't a Community server (`COMMUNITY` among its `features`) has neither the
choice nor the filter, as in Discord's client.

With Show All Channels off, the server's own `flags` in the user guild
settings hold `OPT_IN_CHANNELS_ON`, `1 << 14`, and the list shows a text
channel only if its override, or its category's, holds `OPT_IN_ENABLED`,
`1 << 12`; its threads go with it. One left out still shows while it, or a
thread of it, is open or mentions the account, and a pinned channel shows
in the pinned section all the same. A channel left out marks the server on
the rail only with its mentions, not its unread messages. Voice channels
all show. As in Discord's
client, a channel left out that's open or mentions the account shows under
"SUGGESTED" at the top, after the pinned ones, rather than in its category.
Discord's client also suggests new channels there, and lists the voice
channels not followed in a section of their own after the categories;
BACKCORD keeps those in their categories.

A channel's menu then offers Remove from channel list or Add to channel
list, after pinning, by its own flag, or Unfollow channel category when its
category is followed, which removes the category; a category's menu offers
Add to channel list or Remove from channel list after Mark as read.
Discord's client writes them as it pins (`PATCH
/users/@me/guilds/settings` with the override's `flags`): adding sets
`OPT_IN_ENABLED`, and removing clears it and `FAVORITED`, unpinning the
channel. Show All Channels is `PATCH /users/@me/guilds/{guild}/settings`
with the server's `flags`, `OPT_IN_CHANNELS_ON` cleared or set and the rest
as they were. Turned off with no channel or category followed, the same
body follows every text and voice channel the account sees, in
`channel_overrides`, so the list doesn't empty; Discord's client does that
too unless the account finished the server's onboarding, and adds the
onboarding's default channels, which BACKCORD doesn't fetch there.

`ChatRoom::unlisted` marks a channel left out, and each thread of it, worked
out with the pinned channels when the server's snapshot changes, rather than a
list of their ids on the server. The channel list drops them as it drops muted
channels in a server that hides them (`AppState::scoped_rooms`).

### Announcement channels

An announcement channel (type 5) is a text channel whose messages can
reach other servers, as in Discord's client. Its Overview in [channel
settings](server-settings.md#channel-settings) turns a text channel into
one, and back, in a Community server.

**Publish.** A message there that isn't published yet (neither
`CROSSPOSTED`, `1 << 0`, nor `IS_CROSSPOST`, `1 << 1`, among its
`flags`) offers Publish in its menu: anyone's with Manage Messages, this
account's own with Send Messages (`OpenChannel::publish` works out whose,
`Publishes`). Publish asks first, "This message will be sent to all
servers following this channel…", and then sends `POST
/channels/{id}/messages/{message}/crosspost`; Discord answers with the
message flagged `CROSSPOSTED` and sends MESSAGE_UPDATE, which takes
Publish off it. A refusal (Discord allows 10 an hour) shows "Sorry,
something went wrong." in the dialog. Under this account's own message
just written there, the channel's newest and not yet published, Discord's
"Share with your followers!" offers the same Publish, with Don't show
again.

**Follow.** Where this account can't write in an announcement channel,
the composer's place says "Follow to get this channel's updates in your
own server." with Follow, as Discord's does. Its dialog, "Add this
channel's updates to your server!", picks a server (Send to) and a text
channel in it, each among those where this account has View Channel and
Manage Webhooks (`Application::follow_servers`, `follow_channels`), and
Follow sends `POST /channels/{id}/followers` with
`{"webhook_channel_id"}`; Discord makes a webhook there, which that
server's [Channels Followed](server-settings.md#channels-followed) lists
with Unfollow, where the dialog's words send the person. Without such a
channel anywhere it says so with Discord's words; Discord's code 30007
says the channel has too many webhooks. Once followed, the dialog shows
Discord's cheer until closed. Discord's client also offers Follow from the
channel's header, which BACKCORD doesn't.

### Browse Channels

A Community server without onboarding (`GUILD_ONBOARDING`) has Browse
channels at its channel list's top; one with it has Channels & Roles there,
whose dialog has a Browse channels button. It opens Browse Channels in place of the
conversation: every text and voice channel the account sees, but threads,
under its category's heading in the channel list's order, with a search of
their names. Each channel shows its icon, name and topic, a button that
opens it (View, or Join for a voice channel, Open for a forum) and a box
ticked while the list follows it; clicking the row ticks or clears it. A
category's heading has a Follow category switch, and the channels of a
followed category show ticked and can't change by themselves, as Discord's
tooltip says: "You must unfollow this category to add or remove specific
channels."

Ticking or clearing writes what a channel's menu writes, but it also
turns Show All Channels off, as Discord's client does, in one `PATCH
/users/@me/guilds/{guild}/settings` with the server's `flags` and the
channel's. With Show All Channels on and nothing followed every box shows
ticked, and clearing one follows every other channel the account sees.
Discord's client lets a page of changes wait and sends them when it
closes; BACKCORD sends each at once and ticks the box when Discord confirms
it. Its "Channels & Roles" tab of onboarding questions, the Create button
and the channel's subtitle of active threads and when it was last active
are left out, and View opens the channel rather than showing it beside the
list.

`Application::open_browse` keeps the rows in `AppState::browse` only while
it shows, and works them out again from each snapshot.

## Threads

A text channel's threads (types 10, 11 and 12) are channels of their own,
with a `parent_id` and `thread_metadata`. A user account's READY and
GUILD_CREATE carry only the active threads it's in, each with its own
`member`; THREAD_CREATE, UPDATE, DELETE and LIST_SYNC change them, and
THREAD_MEMBER_UPDATE and THREAD_MEMBERS_UPDATE say when the account joins or
leaves one. The service keeps them in the server's snapshot, newest first,
with the thread's owner, privacy, archiving, locking, message count (which
leaves out the message a thread was started from) and the account's
membership: when it joined, its mute and its notification level (flags 2,
4 and 8 for all messages, mentions only and nothing). A thread takes its
permission overwrites from its parent: it shows with View Channel, a
private one only to its members or with Manage Threads, and writing in it
takes Send Messages in Threads, which a locked thread also asks Manage
Threads for.

The sidebar lists each active thread the account is in under its channel,
joined to it by a line, with its own unread state and mentions, read at
join time until Discord's read state says otherwise. A thread notifies
as its own level says, else as its channel does; one the account isn't in
notifies only of mentions, unless its channel is set to nothing, and a muted
thread not at all.

A thread the account is in has its own notification settings in its menu
and the header's More menu, after Leave thread, and a forum post's in its
header's bell, as Discord's client offers them: Mute thread, for one of the times a channel's mute
offers or until it's turned back on, or Unmute thread saying till when;
and Notification settings, All messages, Only @mentions or Nothing, the
one that applies checked: its own, else its channel's. A thread has no
"use default" to choose. They go to Discord's thread member, not the
server's settings: `PATCH /channels/{id}/thread-members/@me/settings`
with `flags` (2, 4 or 8) for a level, or `muted` and `mute_config`
(`selected_time_window` in seconds, -1 for good, and `end_time`), as a
channel's mute sends them. Discord answers with THREAD_MEMBER_UPDATE,
which the snapshot takes (`Thread::join`), and the unread and notification
logic above reads from there; a timed mute ends by itself at its
`end_time`. Opening one shows
it in place of the channel, its header reading "general › Plans" with the
channel's name a link back, and the channel's member list beside it.

As in Discord's client (`ActiveJoinedThreadsStore`), a thread goes quiet
its `auto_archive_duration` after its newest message, its start or its
`archive_timestamp`, whichever came last, though Discord may archive it
much later. A quiet thread lists only while it's unread and not muted,
mentions the account, or is on screen. The service wakes when the next
thread goes quiet and publishes a snapshot, so the row goes with nothing
else happening (`Tracker::next_quiet`).

A message that started a thread carries it as `thread`, and shows a chip with
its name and count under it; the THREAD_CREATED notice (type 18) links to the
thread through its `message_reference`, and a thread's first message,
THREAD_STARTER_MESSAGE (type 21), shows the message it was started from.
Clicking a chip opens the thread beside the channel, as Discord does, in place
of the member list: its messages, its history and a composer of its own, which
replies, edits and reacts as the timeline does, and takes files from its + and
pastes as the channel's does. Its composer suggests people and roles for `@`,
channels for `#` and emoji for `:name` as the channel's does, from the
channel's members, in the same list just above it; the composer typed in last
has them, and it highlights what it mentions. Its
pictures and link previews shrink to fit its width, worked out again once it's
resized, and its videos play in place as the timeline's do. Files dragged
over it go with its message, and
the card saying where moves over it; the rest of the window takes them for the
channel. Wayland's data device says where the pointer is; winit doesn't on X11
and Windows, so BACKCORD asks the X server, or Windows, while files hover. Its
button shows it in place of the channel, and closing it, or opening another
channel, brings the member list back. A thread the account isn't in is read
with `GET /channels/{id}` and listed while it shows, so it reads and marks read
like any other; writing in it joins it, as Discord does.

A thread's menu offers Join thread, or Leave thread for one the account is in,
after Mark as read, as Discord's client does (its `thread-context` menu). So
does the More button (…) in a thread's header, after its member list, and in
the header of a thread beside its channel: the same menu less Mark as read, as
Discord's "Toolbar Overflow" and "Sidebar Overflow" menus start with joining or
leaving, and its notification settings (above), then closing and locking it
(below). For joining and leaving, Discord's client checks nothing else: not
archiving, locking or permissions. It sends `POST /channels/{id}/thread-members/@me` to join,
though docs.discord.food says PUT, and `DELETE` to leave, each with the menu's
`location` ("Context Menu", "Toolbar Overflow" or "Sidebar Overflow") and no
body; Discord answers with THREAD_MEMBERS_UPDATE. Discord refuses both on a
closed thread (50083, "Thread is archived"), so joining one, or Follow on a
closed post, opens it first (`"archived": false`) where it isn't locked or
this account has Manage Threads (`Discord::join_closed_thread`). Leaving one,
or Following on a closed post, asks Discord nothing and says why it can't:
opening it first would bring it back in everyone's list for nothing. A thread left stays on
screen, as in Discord's client, and stops listing in the sidebar once it's off
it.

### Closing and locking a thread

A thread's menu, and its header's More, offer Close Thread or Open Thread,
then Lock Thread or Unlock Thread, before Copy link; a forum post's say Close
Post, Open Post, Lock Post and Unlock post, as Discord's do
(`Application::thread_state_choices`). Someone with Manage Threads there has
all of them; a thread's owner (its `owner_id`) closes it and opens it again
while it isn't locked. Each sends `PATCH /channels/{id}` with `archived`
(Close true, Open false) or `locked`; Discord changes a closed thread only
while it opens it, so locking or unlocking a closed one sends `"archived":
false` too. Nothing changes on screen until Discord's THREAD_UPDATE comes; a
refusal shows as "Could not lock the thread: ...". A thread closed without
being locked opens again when someone writes in it, as Discord does
itself.

Over a locked thread's composer, Discord's notice says "This thread has been
locked. Only moderators can send messages.", or for a closed one "This
thread has been closed and locked. Only moderators can reopen it." ("post"
in a forum). A moderator writes under it, and its button unlocks the thread
(Unlock) or opens a closed one (Open); for anyone else it's the locked bar in
place of the composer.

### A channel's list of threads

The Threads button comes first in a text or announcement channel's header,
and in a thread's for its channel, as in Discord's client, which no
permission hides. It opens the channel's threads under it, as Discord's
popout does (`application/threads.rs`, the client's `header_popovers.rs`): "N joined
threads", the active ones the account is in, then "N other active
threads", then "Older threads", the archived ones, each section with the
newest message first. An active thread's row shows its newest message, its
author's avatar and name in their role colour, and how long ago ("5m ago",
">30d ago"), or "No recent messages"; an archived one's shows "Started by"
its owner and when it was last active. On the right are a few of its
members' avatars and how many are in it. Clicking a row opens the thread in
place of the channel, and Shift-click beside it, as Discord's does; a
thread the account isn't in opens as any other does, without joining it.
Sized as in Discord's client (its CSS and list in the web bundle): each
thread is a card 72px tall with 8px under it, the first section's heading
32px tall and later ones 64px, and the popout 35% of the window wide, from
480px to 600px, and as tall as its rows, from 400px to 80% of the window.

What fills it, as Discord's web client does it: the active threads come
from the gateway, never a request. Subscribing to a server with `threads`
(op 37), which BACKCORD does for the server on screen, brings THREAD_LIST_SYNC
with its active threads the account may see and each one's newest message
(`most_recent_messages`). One that lists `channel_ids` gives all the active
threads of those channels, so the others BACKCORD had there go; one without covers the whole
server. The service keeps each thread's newest message
(its text cut to 200 bytes), its member count and preview ids in the
server's snapshot, and follows them with MESSAGE_CREATE and
THREAD_MEMBERS_UPDATE; the list reads them from the snapshot as it shows,
without copying the server. Archived threads come only with Read Message
History, when the list opens and then a page of 25 at a time, from `GET /channels/{id}/threads/search` with
`archived=true&sort_by=last_message_time&sort_order=desc&limit=25`
and an `offset`, as Discord's client asks; it never calls the
`/threads/archived/` endpoints. The next page loads only as a scroll by
hand ends within 200px of the list's end, as Discord's client does it, so
a list too short to scroll loads no more. A thread of the loaded pages that
opened again no longer counts for `offset`, so the next page starts one
earlier (`ThreadList::reopened`). Archived threads the snapshot
knows are merged in where the pages reach, and none show before the first
page answers. Search, which also needs Read Message
History, runs on Enter with `name=` and no `archived`, so it finds active
and archived threads, and its results replace the sections until it's
cleared; past its first 25, the next pages come with `limit=25` and an
`offset` as the list scrolls near its end or from Show more, a forum's search
too. The first search of a channel can answer 202 while Discord indexes
it, and BACKCORD asks again. A private thread shows only to its members and
those with Manage Threads. The pages, the search's results and the channel
objects the list found, from which a thread opens without another `GET
/channels/{id}`, are dropped when the list closes or another room opens.
THREAD_DELETE takes a thread out of them, a forum's posts too, and the next
page then starts one earlier. THREAD_UPDATE renames one, or changes its tags
or state, in the list and among a search's results alike.

### Starting a thread

A thread starts as in Discord's client, from three places: Create Thread in
a message's menu, the list of threads' Create button (and its empty
list's Create Thread), and Create Thread in the composer's + menu, which
then also holds Upload a File. Each opens Discord's "New Thread" form beside
the channel, in place of its member list (`application/threads.rs`,
`new_thread_view` in `crates/backcord-iced/src/thread.rs`): Thread Name, up
to 100 characters;
Private Thread, "Only people you invite and moderators can see"; and the
first message, "Enter a message to start the conversation!", which takes
the channel composer's draft. From a message the form shows that message,
the name is optional and the thread public; an empty name becomes
Discord's default: the message's embed title, else its first line without
leading `#`, `-` or spaces, grown word by word up to 40 characters and
then "...", else "Thread". Without a message a name is required ("Thread
Name is required"), and a first message always is ("Starter Message is
required"). Closing a form with something written asks "Are you sure you
want to go?" first.

Discord's client offers a public thread with Create Public Threads and
Read Message History, and a message's Create Thread only on a delivered
message without a thread, whose menu offers View Thread instead; a
private one takes Create Private Threads, in a text channel only, and
where only that is allowed, the form starts one. Creating sends `POST
/channels/{id}/messages/{message}/threads` or `POST
/channels/{id}/threads` with the `name`, the `type` (11, 12 for a
private one, 10 in an announcement channel), the channel's
`default_auto_archive_duration`, else 4320 minutes, and the `location`
Discord's client gives ("Message", "Thread Browser Toolbar", "Thread
Browser Empty State", "Plus Button"). Discord then sends THREAD_CREATE
with `newly_created` and THREAD_MEMBERS_UPDATE with the account in it,
updates the message, which now carries the thread, and posts a
THREAD_CREATED notice in the channel for a public thread started without a
message or from an older one. As Discord's client does, BACKCORD opens the
thread beside the channel and then sends the form's first message as an
ordinary message in it, unless it may be an app's command, which waits in
the thread's composer.

## Forums

A forum (type 15) lists among the text channels, by its position, with its
own icon, and shows its posts in place of messages, as Discord's client
does (`application/forum.rs`, the client's `forum.rs`). A media channel (type 16) has
a forum's fields and is one here, with its own icon and a forum's list of
cards, where Discord's client shows a gallery. Its posts are public threads
whose parent is the forum, so everything above holds for them: the forum's row
counts its unread posts, and a post's messages tag the post's author "OP";
posts the
account is in list under the forum in the sidebar, the active ones come
with THREAD_LIST_SYNC once the server is subscribed (with `threads`, but
no channel, since a forum has no member list), and archived ones come a
page of 25 at a time from `GET /channels/{id}/threads/search`, as a
channel's list of threads asks. The service keeps the forum's tags
(`available_tags`), whether a post must take one (flag 16), its default
sort order and its default reaction, and each post's `applied_tags` and
whether it's pinned (flag 2). A post's first message has the post's own id
and isn't counted in its `message_count`.

The forum shows its active posts, the pinned one first, then by latest
message, or by when they were made if the forum sorts by creation, then
"Older posts", the archived ones by latest message, then what a search of
their titles finds while one shows. Each card shows, as Discord's list
layout does: a pin for a pinned post and its first three tags, "+N" for
more; its title, bright when the account opened it and has messages to
read there, and "NEW" for a post made since the forum was last read that
the account never opened (it has no read state of its own); the first
message's author in their role colour and its text, or "Original message
was deleted"; the reaction most given, with super reactions, or the
forum's default reaction without a count; the replies; how long ago it was
last active, or made; and its first picture, a 72px thumbnail from a file
or an embed. Clicking a card opens the post beside the forum, as Discord's
does, and Shift-click in its place. The list, scrolled down, stays on the
cards looked at as posts come above them (a gallery doesn't), and another
forum's starts at its first.

First messages, as Discord's client gets them: an archived page or a
search brings its posts' `first_messages`; the active posts' come from
`POST /channels/{id}/post-data` with `{"thread_ids": [...]}`, at most ten at
a time, which answers with each post's `first_message`, `most_recent_message`
and `owner`. BACKCORD asks for the first 25 cards' when the forum opens and
for 25 more each time the list scrolls near its end, the up to three requests
of those 25 together (without Read Message History one alone, which Discord
may refuse). Of the forum closed last, and of it alone, the active posts'
first messages and the first 25 older posts are kept: opened again it shows
them at once and asks for all of it as ever, each answer taking the place of
what was kept. Another forum, signing out, another account and App Lock let
go of them. Opening the forum marks it
read, which acknowledges its newest message, as Discord's client does; a
forum's newest message is its newest post, so a post made since makes it
unread (THREAD_CREATE with `newly_created`).

Under the search, as Discord's forum header has it, Sort & View sorts the
posts by Recent Activity (their latest message) or Creation Date, and
shows them as a List of cards or a Gallery of 260px tiles, each its first
picture over its tags, title and replies. They start as the forum's
`default_sort_order` and `default_forum_layout` say (2 is the gallery,
which a media channel always starts with), and a choice holds while the
forum shows; Discord's client keeps it per forum in its settings, which
BACKCORD doesn't write. Beside it are the forum's tags: a click shows only
the posts with any tag chosen, and Clear
shows them all. A chosen tag that is deleted from the forum filters no more. Where the forum has tags, Sort & View also says whether
posts show with any tag chosen or need all of them, starting as the
forum's `default_tag_setting` says (`match_some`, or `match_all`). A
forum the tags leave empty offers Clear Tags, and one without posts says
how to make the first. Sorting and filtering work on the posts loaded, the
active ones and the archived pages, which keep loading by latest message
as the list scrolls.

With Manage Channels on the forum, Edit Tags shows its tags in place of
the posts, or in the forum's channel settings, each with its emoji (picked, custom ones too, from the emoji
picker its button opens, or a Unicode one pasted), its name of at most 50 characters, whether it's
moderated (given only by those with Manage Threads) and Delete; Add Tag
adds one, up to 20. Save sends them whole, as Discord's client does,
`PATCH /channels/{id}` with `available_tags`: an existing tag by its
`id`, a new one without, one left out deleted, and at most one of
`emoji_id` and `emoji_name`. Discord's CHANNEL_UPDATE brings the forum
back with them, and Edit Tags closes; a refusal says why. Closing it with
something changed says so once, and closes the next time. A new post leaves
out a tag deleted since it was chosen.

Above an open post's messages, but not over its age or spoiler gate, a 45px bar has "React to post", which opens the
emoji picker for the post's first message (once it's loaded, with Add Reactions), and on the right
"Follow" or "Following", which joins or leaves the thread as its menu does, and
a button that copies the post's link.

New Post, beside the search, opens the form for a post in place of the
list, as Discord's client opens it at the top of a forum
(`application/new_post.rs`, `new_post_view` in the client's `forum.rs`). Discord's client offers it
with Send Messages on the forum, which is all posting takes. The form has
a title of at most 100 characters; up to five of the forum's tags, its
moderated ones only with Manage Threads; the forum's topic as its "Post
Guidelines"; and a first message, whose files are the forum's staged ones,
so files dropped on a forum open the form. Posting asks for a title, then
a message or a file, then a tag if the forum requires one (flag 16), with
Discord's client's words. The post goes as Discord's client sends it: the
files are uploaded to the forum, then `POST
/channels/{id}/threads?use_nested_fields=true` takes the `name`, the
forum's `default_auto_archive_duration` (three days without one),
`applied_tags`, and the first message nested as `message`, with its
`content` and `attachments`. Discord sends THREAD_CREATE, then the first
message, whose id is the post's; the post opens beside the forum. What was
written stays while other rooms show, each forum's form apart; closing the
form after writing asks first.

## Leaving a server

Leave server, in a server's menu or at the end of its header's dropdown, asks
first, with Discord's words, then sends `DELETE /users/@me/guilds/{id}` with
`{"lurking": false}`; Discord answers 204 and sends GUILD_DELETE, without
`unavailable`, and GUILD_MEMBER_REMOVE. The tracker already drops a server on
such a GUILD_DELETE, and BACKCORD goes to the DMs if it was open. The owner
isn't offered it: Discord has them transfer or delete the server instead.

A server's privacy settings, which Discord's menu also has, are left for
later: they live in the settings protobuf's guild entries, which BACKCORD
would have to read and write back whole, beyond a menu's reach.
