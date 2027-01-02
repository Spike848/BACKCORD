# Rail and sidebar

The rail (`rail.rs`: what it holds is worked out in `rail/items.rs`, drawn in
`rail/view.rs`, the DM home's picture in `rail/home_icon.rs`) holds, from the top: the DM home (the logo,
with no unread mark or count of its own; friend requests are counted on the
sidebar's Requests row), the DMs with unread messages, a line, then the Favorites'
star while they hold anything or are open (Discord's star on the raised
ground, lit in the accent; unread while any of them is, its badge their
mentions; a click opens them, a right click offers Create Category; see
[Favorites](../discord/servers.md#favorites)), the servers and
folders, then the "Add a server" tile after the last of them, which opens Create Your Server (a plus
cut from a disc on a raised ground, a step toward the rail's at rest; it has no menu and is
there while Discord is connected or in the preview). Nothing floats over
the rail for mentions scrolled out of view (the user's choice). Right under
the servers, Quests
(Discord's glyph, as Explore servers' tile is drawn) opens the
[Quests page](../discord/quests.md), lit while it's open. The open tile has
no ring round it (the user's choice); a server or closed folder with nothing
unread that isn't open is slightly dimmed (`rail::READ`), so an unread one shows by its
full brightness, as does any under the pointer. Each tile has its mentions
in a red badge, a speaker at its top right, and its name in a tooltip;
a server out of reach in a Discord outage shows faded, its tooltip "Name
(unavailable in a Discord outage)".
The speaker is green while this account is in a call there, and grey
while others are in a Discord server's voice channels. It follows
Discord's server list (GuildMediaStateStore): a screen when someone
shares theirs, else a camera when someone has theirs on, else a speaker;
in the call this account is in, a screen only for its own share. Those
counted are in voice channels this account may see, other than Stages,
the inactive (AFK) channel and muted channels (Discord leaves out only
a channel muted itself, not one in a muted category), and aren't
blocked or ignored. A muted server shows none unless this account is in
a call there.
A server's moving icon plays while pointed at, and is asked for only then.
Under the pointer, a server with people in voice has a card for its
tooltip, made then and only for it: its name, then the overlapping faces
of everyone in voice after a speaker, and of those sharing a screen after
a screen, the first six each, with how many more, as Discord's. Each face
stands on a ground of its own, so a see-through avatar isn't a hole. A
muted server still lists them, and so does the card list the people of
muted channels and Stages (only the inactive channel and hidden ones are
left out), though they don't count on the speaker; the faces it shows, and
no others, are fetched ahead for the first servers and for the one
pointed at (`rail::card_pictures`). Someone seen joining voice in one server leaves whatever
other server's channel they were listed in, which a large server that
isn't subscribed may never have said; a bot stays in each. A server
pointed at is subscribed to as one opened is (`Action::PeekServer`, op 37
once a session), so its calls' comings and goings arrive live rather than
as Discord's occasional sums (PASSIVE_UPDATE), and a server back from an
outage shows its calls as its GUILD_CREATE says, not as they were.
Ctrl and a click picks a server, ringed in the accent, or lets it go, and
a box dragged from the rail's margins (or anywhere with Ctrl) picks every
server it touches. A right click on one of several picked opens their
menu: how many, then Mark as read, Mute server and Unmute server for all
of them. A server left, or of an account switched from, is picked no more.
Whatever is picked (people, DMs, messages, servers) goes with a left
click let go anywhere that doesn't take it, without Ctrl, unless it ends a
drag; a box or a drag
stops when another press comes, the window loses its focus or the pointer
leaves it, so nothing stays held in mid-air.
A folder opens and closes on a click, its servers on a strip of its
colour; closed it shows its first four servers' icons, and the speaker
only for the call this account is in, as Discord's does. With Phoenix
animations on, its servers unfold from it one shortly after another, its
ground growing with them and the rows below making room, and fold back into
it as it closes; else, and with Reduce Motion, it's there at once.

The rail moves on springs (`widgets/rail_motion.rs` in the kit), each in
its own widget: a redraw a frame only while something moves, and no view
built for it. A tile (`Tile`) grows a touch under the pointer, gives under
a press and springs back. A row (`Drift`) springs to its place from
wherever it is; `Rail::take` compares the rows before and after a change,
so a new server pops in and one left shrinks away (more than four at once,
as on an account switch, are just there). A badge pops as its count comes
or changes (`bounce`).

A server's moving icon (its hash starts with `a_`) plays while the pointer
is on its tile, in an open folder too, and rests on its still after. It
plays whatever Messages' Animate choice is, which is of GIFs, emoji and
stickers, and whether or not the window has the focus, as in Discord; only
Reduce Motion keeps it still. The moving icons of the servers in view go to
the disk cache ahead (`rail::moving_ahead`), each once a session, and
decode only while pointed at; the still shows until the first frame.
A right click on a server, a folder or an unread DM opens its menu, the
one its row in the sidebar opens; a folder's marks its servers read while
they aren't, and always offers Folder colour (`folder_colour.rs`, its own
layer): a dialog with the folder's name, Discord's preset colours as
swatches, the kit's colour pad with the colour's code under it
(`form::colour_card`), a tile of how the folder will look, Reset (Discord's
default colour), Cancel and Save, greyed until something changed. The name
holds Discord's 32 characters. Enter in
either field saves; Escape or a click outside closes it. It also offers
Discord's Close All Folders, which closes every folder of the rail.

Two plugins place servers on the rail apart from Discord's order, kept
only in `layout.json` (`rail::Local`). Hide Servers (`hide_servers`,
`hidden_servers`) adds Hide Server to a server's menu: the server leaves
the rail and the quick switcher, its channels too, until its dialog in
Plugins (which lists them, each with Show) or the server's menu
(Show Server) shows it again; with `hidden_servers_folder` the hidden
servers show in a grey folder of their own, Hidden servers, at the rail's
end, quiet while closed and with no menu. Server Pinner (`server_pinner`,
`pinned_servers`) adds Pin to Top and Unpin from Top: pinned servers
come right after the Favorites, in the order pinned, out of their
folders (a folder left with none of its servers goes). What these place
(`Local::placed`) neither drags nor takes a drop, so Discord's order
never moves for them.

Two more leave servers out of the rail for a while (`place_tools.rs`,
`pages/place_tools_page.rs`, kept by key in `ms1_on` and `ms1_text`, both
off unless turned on). Workspaces (`workspaces`) puts three small buttons
under the DM home, Games, Work and Friends until renamed: a click shows only
that one's servers, a click on the one shown shows them all, a right click
opens its dialog, which names them and fills them; a server's menu does too
(Workspaces). One with none of this account's servers opens the dialog
instead. A button whose servers have mentions out of sight is in the accent,
their count in its tip; the one shown counts those in no workspace. A server
joined while one shows goes into it. Server Hours (`server_hours`) hides a
server from a time until another on the days ticked, from its menu (Hide at
Certain Hours); hours past midnight are the day's they start on. One timer
sleeps until the next change, an hour at most, and looks again as the
computer wakes (`place_tools::subscription`), none without hours. Neither leaves out the open server or the one with this account's
call, nor mutes anything; Quick Switcher finds them all, and Ctrl+Alt+Up and
Down pass over them. Only the rows change (`Out::leaves`): the core keeps
Discord's whole order and a drop names the server it goes before, so a drag
moves none of those left out.

Two more order the list beside the rail, kept in the same maps and off
unless turned on. My Channel Order (`channel_order`, `own_order.rs`) gives a
server's channels and categories an order of one's own, never sent to
Discord. Its row in the server's menu starts arranging (`own_order::Mode`):
the list shows the categories and channels alone, without people, threads,
pins or banner, under a line that says only you see it, with Done and Back to
the Server's Order, which Undo takes back. Any row drags, on the springs of
the DMs (`sidebar/own_order.rs`, `dm_motion.rs`): the others make room as it
goes, into the gap whose middle is nearest (`own_order::aim`), a category's
channels go into its heading while it's held, and Escape, or out of the list,
puts it back. Voice and text channels mix, and a channel may go under another
category: the line then says where it is on the server, its row there and its
menu (Put Back in Its Category) too. Its permissions, muting and real category
stay the server's: only the list is told otherwise (`Placed`), and Alt+Up and
Down follow the list. Nobody can be dragged into voice while arranging, and
no real move starts then. With an order kept, a drag that would move a channel
on Discord is refused with the reason, as where it lands is worked out from
the list. What's kept, under `order:` and the server's id, is ids alone: the
categories once one was moved, the channels of the categories touched, and
those put elsewhere. All else follows the server: a new channel goes after the
one before it there, one deleted is dropped, and one put in a category since
deleted goes back to its own. An order that lists what the server's does is
forgotten, so real moves work again.

Quiet Chats Folder (`quiet_chats`, `quiet_chats.rs`) ends the DMs with a
folder, Muted and quiet, folded until clicked, of those that are muted or had
no message for 30, 90 (at first) or 180 days; one nobody wrote in counts from
when it was made (`Application::dms_quiet_since`). Pinned DMs, those in a
folder and those with a call stay out, and the open one shows even while it's
folded. It's worked out as the list is made, and again on another day, with no
timer: nothing is written in the DM folders, closed or left. Its heading
counts them and their mentions, takes no drop, and a right click on it opens
its settings. A DM dragged out of it goes into a folder or the pins as any
other.

The sidebar's right edge and the member list's left are each a kit
`Splitter` laid over the panel's edge (`app/view.rs`, `members.rs`): a drag
sets `sidebar_width` or `members_width` in the layout, within the panel's
limits and what leaves the conversation 420 px, and letting go writes it;
a double click unsets it. In a small window the member list shows narrower
than it's kept, so the chat keeps 200 px (`members::fitted`); with no room
for both (`conversation::side_alone`) it waits for its button in the header,
then lies over the chat as a search's results do, until another conversation
opens. In a window of its own ([the window](window.md)) it fills that window,
with no edge to drag. Everything that
places itself by either panel reads `sidebar::width`, `members::fitted` or `conversation::navigation`,
never the panels' own widths.

The sidebar (`sidebar/`: its rows' model in `rows.rs`, the top, channels,
voice and DM rows each a file) shows, on the DM
home, the search field (which keeps the DMs whose names hold its text,
and empties as the rail goes elsewhere),
Friends, Requests and the Shop (rows 38 px tall, in the navigation greys;
the Shop's screen, `shop.rs`, has the Orbs, a search, Discord's filters and
order, and the products by category as cards previewed on the account's
own avatar or name, priced or Owned: [the Shop](../discord/shop.md)), with
All Events on (`tweaks`' `all_events`, off by default) that page's row
(`all_events.rs`: every server's scheduled events, those under way first,
then by day; a search, All, Interested and Happening now; only the rows in
view are drawn, and opening it asks nothing of Discord; a click opens the
event's server's Events dialog; Save as calendar file writes those shown as
one ICS file; the command palette opens it with the row off too), "Direct
Messages" and each DM with its person's
presence, the voice channel they're in (a click goes to it, in its
server) and what they're up to; a Discord DM's row, under the pointer or
while selected, has a close button (an x), which closes the DM as its menu's
Close DM does, or for a group asks to leave it as Leave Group does; in a
server its name, which opens the server's menu, then its pinned channels,
then each category's heading and channels; in the Favorites
(`sidebar/favorites.rs`), "Favorites", whose menu makes a category, then
the conversations in no category and each category's heading (drawn as a
DM folder's, without the folder, named in place, its menu renaming or
deleting it) with what it holds, set in under it; a conversation dragged
onto a heading goes into its category, onto another, before it. A category folds on a click,
keeping the open channel, unread ones, those that mention this account
though muted, busy voice channels, and the channel of a thread that stays
or of unread posts, as Discord's does; with Phoenix animations on and
Reduce motion off its chevron turns, and over 160 ms its channels are covered or uncovered as the
rows under them slide (`sidebar/unfold.rs` works each row's way out as the
rows change, `widgets::Rows` draws it), which a channel made, deleted or moved and
someone joining a voice channel play too; a fold turned back midway goes
on from where the rows are. Among the people under a voice channel, one who
joins fades in, one who leaves fades out where they were, taking no clicks,
and the others slide (`unfold::People`). Its menu's Collapse All Categories folds every
category of the server at once; under the pointer its heading offers a "+" that makes a
channel in it, where this account may. A channel's row shows its kind's
icon, its unread mark at the sidebar's edge, its mentions, and muted or
locked faint; a forum's row counts its unread posts in a bold number
where a text channel's mentions go, and its badge the mentions in its posts
(the row alone: the server's badge counts each post already); a channel's
row under the pointer or while selected offers Create invite, to that
channel, for those who may invite; a busy voice channel lists who is in it (the call this
account is in, in the call's order: this account first; this account in
the call from another client dimmed until pointed at, without its marks,
its tooltip "Connected on another client"); its status shows muted under
its name, and under the one this account is in, where it may set it,
"Set a channel status" with a pencil while it has none, which, as the
status there, opens the status dialog on a click
([voice](../discord/voice.md#a-voice-channels-status)); a stage channel with a live stage has
its card under its row (Live Now, its topic, who speaks and listens, Listen
In; `App::make_lists` sets `Room::stage` from `Application::live_stage`), and
one this account isn't on a row at the list's top (`SideRow::LiveStage`); under the pointer, a card beside its row names who is there
(how many, who is live or filming, the first eight and how many more), put
away by a click or its menu until the pointer leaves. A voice channel with a chat offers Open chat on its row under
the pointer or while selected, which opens the chat beside the call
(`call/stage`) without joining, as Discord's: a panel at the window's
right, 400 px (less where the call would keep under 320), with the
channel's name, a close button, its messages and its composer, the stage
narrower beside it. It slides in and back out over the call, as the member
list does. The header's chat button opens and closes it, lit while it shows. Who joins a voice channel pops in under it, who leaves
shrinks out as the others close up, and who goes to another flies there over
the list (`sidebar/unfold.rs`), with Phoenix animations. A right click on
a row opens its menu (`place_menus.rs`), built from the core's
`menu_choices`, at the pointer, each row with its icon, folded into
sections as [the kit](kit.md) says: a server's keeps Mark as read and
Invite to server on top and Leave server at its foot, with Notifications
(mute, notification settings, Show all and Hide muted channels), Server
(Server settings, Edit server profile, Create channel and category) and
More (Permissions Viewer, Cancella tutto, Jump to Date and Export Chat
for a channel or DM, View Icon and Banner, Copy link and ID) folded between. A server's
menu mutes it (for a time, in a submenu, or until it's turned back on
with a click on the row itself) or unmutes it, saying until when; its
Notification settings' submenu picks the level (@mentions + Unreads
among them) and ticks Suppress @everyone and @here, Suppress all role
@mentions, Suppress Highlights, Mute New Events and Mobile Push
Notifications, and a click on the row itself opens the Notification
Settings dialog ([dialogs](dialogs.md)); Hide muted channels
and Show all channels are boxes ticked in place. A channel's or category's
mutes it the same way and picks its level (or its category's or server's
default, named under it); the header's bell opens the open channel's
mute and levels under it, 6 px down from its left edge. Pin and Unpin, Add to and Remove from the channel list,
Unfollow category, Join and Leave thread, Invite, Create channel and
category, Duplicate and Delete, and Leave server go to the core, those
that ask first or need more opening their dialog (see
[dialogs](dialogs.md)). A menu
taller than the window scrolls, kept inside it. A
DM's menu mutes it for a time and, for its person, offers what their own
menu does, with Invite to server and Apps in submenus.

In a Discord server, channels and categories drag to move them
(`arrange.rs`): each category and
each channel showing outside a folded one has a place, as Discord's client
lists them (pinned channels and threads stay put). A row pressed and moved
4 px (`widgets::Drags`) starts a drag where the core lets this account
move it; a press let go sooner is a click. While it's dragged, a faint copy
follows the pointer, the rows it can't land among dim (all under a
category, voice and text channels under each other), the green line
(`drop_line_view`) marks where it would land, across the top of the row it's
over when dragged up and the foot when dragged down, and the list scrolls
500 px a second, by the screen's own frames, while the pointer is within 40 px of its ends. Let go over
a place it may land on, the core moves it there; a channel moved into a
category whose permissions it could take asks first, "Sync permissions?",
Sync Permissions or Keep Current Permissions, closing it leaving the
channel where it was. A channel this account could move but that can't
drag asks why, as Discord's client does (`ReorderAsk`): one pinned to
the top, "Trying to reorder a pinned channel?", whose Unpin Channel unpins
it (a pinned voice channel still joins on a click and takes someone dragged
onto it), and one listed while Show All Channels is off, "Trying to reorder
channels?", whose Take Me There turns Show All Channels on (Discord's
opens the server menu instead).

Someone listed under a voice channel drags the same way onto another
voice channel of the server, which moves them as their menu's Move to
does (`Application::move_to`: this account joins it, someone else is
moved there), where Move to offers one. While they're dragged the channels
it offers stay bright and the rest of the list dims, the one under the
pointer is outlined in the same green, they follow the pointer just below
it, and the list scrolls near its ends; let go anywhere else, beside the
list included, or Escape, and nothing moves. The drag stops once no
channel listed takes them, as when another list shows. One of several
picked takes them all along, wherever each is by the drop: those picked are
taken down as the drag starts, so nothing that ends the picking meanwhile
leaves anyone behind. The channels at least one of them may go to stay
bright; let go on one, those who may go do, those there already stay, and a
notice names the rest. Their rows all dim, and what follows the pointer
shows up to three of their faces and how many more go along ("+2"), in a
neutral pill, never the accent's or an unread count's red. With
Ctrl still held, a press on someone picked drags them too; anywhere else it
starts the selection box, and a click without a move still lets them go.
They move together, however many they are, as fast as Discord's own limits
allow (`discord_text/paced.rs`, `backcord_discord::limits`): four requests at
once until its first answers tell the limit, then as many as it says are
left, up to 16 on the one connection. When it refills, one goes, and nobody
else until its answer says how many may, however slow the answers are: the
limit is never passed. Waits don't count as failures: a 429 holds everyone
for as long as it asks, and a lost connection until it's back; a move not
answered in 15 s goes again. Just before each goes, who left voice is passed
over and who is there already is done, with no request; one Discord refuses
keeps its reason, and the rest still go. One person moved alone is such a job
too. People dropped while others are still moving join the same job, and
someone still waiting goes once, to where they were sent last. The menu of
several offers Move to and Disconnect for those of them in voice, wherever
each is now. A banner
says how far it is and, from the pace so far, about how long is left, with
Stop, only once it has gone on for a second, and all moved sooner is told by
no notice.
Moves have a turn, a banner and a Stop of their own, so they neither wait
for a long deletion nor stop it. Stop lets nothing more go, not even what
waits for Discord's limits or to be confirmed (`backcord_discord::unsent`);
what is on its way keeps its outcome. One notice names those who may not go
and why any other failed, and the next group's move puts it away.
Many people are picked quickly (`picks.rs`): the Ctrl box scrolls the list at
its ends and keeps what went out of view, a click with Shift held picks
everyone listed in voice between the last picked and that one, across
channels, and a voice channel's menu has Pick everyone here, for who may
mute, deafen or move members there, which adds everyone in it but this
account to those picked. Nothing limits how many: whether someone is picked,
and where a crowd may go, take one pass over them (`Picks` and `Ways` in the
core's `picks.rs`), and only the rows in view, and the one dragged, are
built.
Move People (`crowd.rs`, over the core's `application/crowd.rs`), in a voice
channel's menu and that of several in voice, for who may move members there,
moves each to a channel of their own. It's about that channel, every voice
channel of the server or those picked, and has four tabs. By role takes those who
hold any of the roles ticked, @everyone's being everyone; whose roles
BACKCORD hasn't learned are counted and stay, and Discord isn't asked. Teams
deals everyone by chance, one each in turn, so sizes differ by one at most,
in as many teams, or teams as large, as chosen, each to one of the channels
there are; Shuffle again deals anew. Saved places keeps who sits where under a
name, up to 20 for a server, and puts them back; a rename and a second click
on Delete change them. Plans puts saved places in an order under a name, up to
20 plans of 50 steps, one place as many times as wanted: Move loads the step
chosen and the dialog stays with the next one ready, and it opens again there
until the last (`UnderWay`, in memory alone). Places renamed or deleted are so
in the plans too. Under each tab is who would go where, each row a click to
leave them or not (the first 100 named, the rest counted), who the channel is
closed to, who isn't in voice, which channels are gone and which would pass
their limit. This account goes only with Move me too, and nobody goes before
Move, which sends them all as one job, as a drag does (`Action::MoveEach`).
Preview Group Moves (Plugins, off by default) has the same list ask before
every other move of several at once: a group dragged, Move to of those picked,
Move All to My Channel, and Bring back now (`crowd::asks`). Move sends them,
Cancel leaves everything as it was, and one person alone isn't asked about.
A time set to bring people back then doesn't move them by itself: its banner
stays and waits for a click.
Bring them back later, off until ticked, sets a time to bring those moved, or
everyone in the channels used by then, to one channel. A banner counts the
minutes, with Bring back now, +5 min and Cancel. It's one sleep until the
time, with a wake a minute before it, and one a minute only while the window
shows (`crowd::subscription`). Only those Discord moved come back, once the
job has ended: not whom it refused or Stop left where they were, nor a
channel's everyone where nobody went. When it comes, the permission and the
channel are looked at again, and a notice says why nobody goes; then, over a
minute late, or when the computer slept as it came, or offline, the banner
stays and asks instead, unless the channel is gone. It's kept in memory alone: signing out,
another account or BACKCORD's end ends it, and a window that closes to no tray
says so at the first press of its close button.
Nothing floats over the list for channels with something new out of view:
Alt+Shift+Up and Down open the next unread one, with Ctrl the next mention.
The list stays where it's scrolled as any drag starts and ends: what's
dragged is a layer over it, in a stack that's always there. On the rail a
server or a folder drags too: onto the middle of another server or a
folder, a server goes into a folder with it; elsewhere the others slide
aside and open a gap where it would go (`rail::aim_at`). The tile lifts and
follows the pointer on a soft shadow, its picture tilting with the
pointer's speed (initials and folders don't: the renderers turn only
pictures); held over one it would go into, it shrinks and that one swells
and wobbles, and again as it's let go there. Its row keeps to the pointer
by itself; the app hears only when the place it would go changes
(`rail::Event::Aim`). Near the rail's top or bottom it scrolls
(`marquee::edge_scroll`), and the wheel still does. Let go, it stays where
it was let go until the core's order has it there, at most a second and a
half; let go outside the rail, or with Escape, it springs home. Without
Phoenix animations, or with Reduce Motion, all of it is at once.

On the DM home (`sidebar/folders.rs`), DMs pinned from their menu (Pin,
Unpin) come first, then the DM folders, each a heading (a chevron, a folder,
its name or "New folder", how many DMs it lists, their mentions) over its
DMs, set in 12 px, then the rest. A click on a folder's heading folds it,
keeping the open DM (a search finds its others all the same); its menu renames it, in a field in its place (Enter,
or going to a conversation or another place, keeps the name; Escape leaves
the one it had), or deletes it, its DMs staying. A DM's menu offers New
folder after Pin while it's in none, and Remove from folder while it's in
one. A DM is in one place at a time: pinned, in one folder, or loose.
A box dragged with Ctrl held, from anywhere on the sidebar list
(`widgets::marquee`), picks every DM it touches, as it grows, adding to
those picked already; without Ctrl a press drags, as below. Ctrl and a click picks a DM, outlined in the accent, or lets it go; a click
without Ctrl, or a right click on one not picked, ends the picking. A
right click on one of several picked opens their menu: how many, then Mark
as read, Pin, Unpin, New folder and Remove from folder, as they fit. A DM
pressed and moved 4 px drags, the others picked with it if it's one of
them (`sidebar/dm_motion.rs`), on the rail's springs: its row lifts and
follows the pointer by itself on a soft shadow, with how many more come
along; what it would land on lights, swells and wobbles, and again as it's
let go there; the list scrolls near its ends. Let go over nothing, or with
Escape, it springs home. A folder made pops in and every row springs to its
place, as on any change of the list; a folder folded takes its DMs back one
after another. It doesn't tilt: the renderers turn only pictures. Let go on a folder's heading, they go in it; on a
DM in a folder, in that one; on a pinned DM, pinned; on another DM, in a
new folder with it, as servers dropped on each other; on the "Direct
Messages" heading, out of their folders and unpinned. A new folder opens
its name's field. Pins and folders are the core's (`dm_folders.rs`), kept
in `layout.json` as `pinned` and `dm_folders`.

A server's top: with a banner, the picture with a
shade over its top and the name and chevron in white on it (nothing lights
behind them, pointed at or open: the user's choice), the banner
asked for only while the server is open; Invite people beside the name for
those who may invite. The banner
stays behind the header and the list's top, and as the list scrolls its
foot folds up with the rows under it while it fades out, as Discord's
(`sidebar/lead.rs`). A moving one plays for as long as it shows, its
still until its first frame. Once it's gone the header has its line,
level with the line under the conversation's header: both headers are
`header::HEIGHT` tall over it.
The list's first rows (`lead_rows`), which scroll with the channels: room
for the banner, if it has one, and 13 px under it as Discord leaves; the Boost Goal bar while the server shows
it, a 24 px pill filled as far as its boosts are to the next level's need,
and a line; then, each as tall as a channel's, the "N Events" row on a
server with events or one where this account may create them, Server
Guide, Channels & Roles where the server has onboarding or Browse Channels
in a Community server without it, and "Members: 900", as many as Discord
counts (that page of the server's settings), for those who may open it;
and a line before
the channels. The bar opens the server's Server Boosts page. The
bar fills from nothing once as its server opens, and goes on from where it
is when the server is boosted; at once with Reduce motion or without
Phoenix animations. The preview's servers have none of these rows, and
Terminal's tree leaves out the bar, the lines and Members.
The events row opens the server's Events
dialog, its events as cards (see [scheduled
events](../discord/servers.md#scheduled-events)). A verified
server's name has Discord's green badge before it
(`Look::drawn`, an icon in its own colours), a Community server's the
Community badge, and another at Boost level 1 to 3 has the level, its
number in a scallop, before the name.

The account's card (`account.rs`) spans the foot of both, 8 px in from
their edges and 8 px below the list, as Discord Phoenix's: the sidebar's
ground goes on down behind it (`App::view`), so beside its right is the
sidebar's, as over it, and its right edge is where the channel rows'
end (both 8 px in); the dock's lines are whole pixels, so its top edge is
as crisp as its foot. One card on the raised ground in a faint
edge, 8 px round, the [Quest bar](../discord/quests.md#the-quest-bar) over
what follows while there's a quest for it (under the account's row where
the card is at the top), the suggestion of an audio device just plugged in at its
top while there's one ([calls](calls.md)), the call's dock while this
account is in a call (a line after each), then the account's 56 px row: the 32 px avatar with
its decoration and presence (a moving avatar and the decoration playing
under the pointer, as Discord's), in a green ring while the microphone carries
voice in a call (without a Discord presence, in the preview or a Matrix
build, a dot instead: the accent in the preview, green online, grey
offline), the name and status (its animated custom emoji playing whenever
moving pictures play; the username under the
pointer; in a call, a green speaker first), with the account's nameplate
covering the row out to the inside of the card's edge, cut from its
picture's middle (`members::account_plate_covering`, `PlateRow::account`:
.4 strong, .6 under the pointer, always playing, its palette from .1 to .4):
its foot's corners, and its top's out of a call, are the card's at every
Corner roundness, less the 1 px edge (`account::inside_edge`), and,
under the call's line, its top is square. The plate's width is the card's
(`account::row_width`, from the rail's and the sidebar's), so a sidebar
dragged wider takes a new cut. The row ends with
the mic, headphones and Settings. The avatar and the name open the
status's popover once Discord is linked. The mic and headphones mute and
deafen in a call, greyed while it leaves; out of
one they show and set whether the next call starts unmuted or deafened, as the
last one was left ([voice](../discord/voice.md)), and while one
connects how that one does (`Account::sets_join`): pressed then, a keybind
or the overlay's too, it counts once the call is through. Each is joined
to the caret that opens its input or output menu, each half lit on its own
under the pointer, and a muted or deafened one's halves sit on a red wash
with the glyphs red. With Themes' Flaming buttons on, the pairs and
Settings burn in pixel-art fire instead, a muted or deafened pair crimson
on a red ground ([themes](../themes.md#flaming-buttons)); with Neon
icons and text on, their icons glow softly in their colours
([themes](../themes.md#neon-icons-and-text)). Settings
open on the section they last showed (`Window::settings_section`), My
Account at first. While
BACKCORD is offline (not in the preview), Reconnect stands before Settings
and connects again at once (`Action::RetrySync`), greyed while a sync
runs. With Game Activity Toggle on and Discord linked, a gamepad after the
pairs shares the game played or stops, struck through and red while it
doesn't ([settings](settings.md)). The call's
dock is described with [calls](calls.md).

In a voice channel someone is in, each person's row shows them speaking
(a green ring and a brighter name, both read from their light as the row is
drawn, so a change builds no view), muted or deafened (grey where they did it themselves, red
where a server's moderator did, which wins when both did, each mark named
in its tooltip: Muted, Server Muted, Deafened, Server Deafened, as
Phoenix's; `sidebar::voice::person_marks`), and LIVE while they stream, which
watches the stream on a click, joining the call first. With Call Timer
on (Plugins, on unless turned off), each row shows how long they've been
in the channel, as `12:05` or `1:02:03`, each second: counted from when
BACKCORD first saw them there (`call::dock::Seen`, taken in only as the
room lists change; someone there already as BACKCORD starts counts from
then), and forgotten as they leave; the channel's own row shows how long
its call has gone on, as Discord says it started. A click on the
row opens their card at the pointer, and a right click their voice menu.
With Themes' Speaking lights in profile colours on, the speaking ring and
its glow take the person's profile colours, lit as neon, instead of green
(`call::lights`, see
[themes](../themes.md#speaking-lights-in-profile-colours)). The account card's own ring, while the microphone carries voice, takes them too.

Open folders, folded categories and Developer Mode (which shows Copy ID)
are kept in the data folder's `layout.json` (`layout.rs`, read and
written in `layout/disk.rs`), and so is what
the core counts of this device's use, handed back to it as the window
opens (`Layout::remember`, `Layout::keep_uses`): each server's channel
last open, which a click on the server opens again, how often each
reaction was added, and the stickers sent and kept. The last channels
are handed back again whenever a backend starts (`Client::started`), as
signing out forgets them. Each change
sets its one key in the file as
it's kept in memory, and a thread of its own writes it a second after the
changes stop (reading it, and the window ending, write what waits first;
a change made meanwhile never waits for the disk),
through a file beside it renamed over it (`backcord_core::layout_file`).
A key that doesn't read loses
only itself, one that had another name in an earlier version is read by that
and written at once under the one it has now
(`RENAMED`), and a file that isn't a layout is kept aside as
`layout.json.unread` rather than overwritten. One that's there and can't
be read, as while an antivirus holds it, is tried again a few times; the
changes then wait, and go into what it holds once it reads. Changes that
can't be written wait too, are tried again every ten seconds, and
[a banner says so](window.md).

An age-restricted channel of a server not yet agreed to shows Discord's
gate (`age_gate.rs`) in the place of its messages and the composer, under
its header: "Age-Restricted Channel", with Nope, which goes back, and
Continue, which `layout.json`'s `age_restricted_servers` keeps for every
channel of that server. It goes by the channel, so one opened from the
Favorites asks too. An account whose age Discord hasn't confirmed
gets Confirm Age in Continue's place, which opens Discord's age check. A
spoiler channel asks likewise, "Spoiler Channel", and Continue keeps that
channel alone (`spoiler_channels`); see [Channels and
categories](../discord/servers.md#channels-and-categories).

Server Boosts (`boosts_page.rs`), from the Boost Goal bar, takes the
conversation's place: the three levels, each with what it unlocks and a
line that fills as far as the server has come; the perks boosts buy one by
one, dimmed until unlocked, then with Configure under the pointer for who
may open that page of the server's settings; and beside them, or after
them in a narrow window, the boosts available, spent and in all, Boost
This Server (Settings' Server Boost), this account's boosts there with when
each renews or ends and from when it can move, the power-ups Discord gives
an end for, how boosts work, until it's put away (`boost_help_hidden`), and Recent Activity, whose names open profiles. Its
pictures are BACKCORD's own; see [the server's
list](../discord/servers.md).

Browse Channels (`browse_channels.rs`),
from the top of a Community server's list, takes the conversation's place:
a search of the channels' names, then each category's heading with its
Follow category switch and its channels, each with its icon, name, topic,
View, Open or Join, which does what a click on the channel in the list
does (Join joins a voice channel's call), and a box ticked while the
channel list follows it; a
click on the row ticks it or clears it, unless its category follows it.

## Keyboard shortcuts

Discord's keys, with its default bindings (`shortcuts.rs`), heard among the
keys no field took. The composer's fields leave these to the window
(`field::Passes`), but Ctrl+E, which opens their emoji picker, and Ctrl+I
and Ctrl+U while text is selected in them, which make it italic or
underlined. Under a dialog that takes the keys none fires.

- Alt+Up and Alt+Down: the channel above or below in the list (the DMs on
  the DM home), round from the last to the first, passing voice channels
  and locked ones by.
- Alt+Shift+Up and Down: the last or next unread channel that isn't muted;
  Ctrl+Shift+Alt+Up and Down, the last or next that mentions this account.
  They look through the list on screen from the open channel, then each
  place after it in the rail's order (the DMs, then every server), round to
  where they started, and open the one found where it is listed. In the
  other servers, a muted server's channels and those the channel list leaves
  out count only when they mention this account, as on the rail; where
  Muted Badges shows a muted server's unread dot, its channels count too.
- Ctrl+Alt+Up and Down: the server above or below on the rail, the DMs
  first, then those Server Pinner pins, passing over those Hide Servers
  hides; Ctrl+Alt+Right goes from a server to the DMs, and from the DMs back
  to the server left last.
- Escape, with nothing to close, marks the open channel read, as Shift+Page
  Down does, and goes to its newest messages; Shift+Escape marks the open server read. Shift+Page Up jumps to
  the oldest unread message.
- Ctrl+I opens or closes the inbox; Ctrl+Shift+E, with it open, marks its top
  item read: the Unreads' first channel, or the Mentions' newest message.
  Under the desktop's own title bar, which has no Inbox button, and in full
  screen, it opens at the window's top right. Ctrl+P opens or closes the pins, Ctrl+U the member
  list.
- Ctrl+E and Ctrl+S open or close the emoji and the sticker picker
  (Ctrl+G the GIFs, as before); Ctrl+Shift+U opens the file dialog to
  upload; Alt+R starts a voice message where one may be sent,
  and stops the one going;
  Ctrl+Shift+Alt+N starts a thread, as the + menu's Create Thread does;
  Ctrl+Shift+T opens New message for a group; Ctrl+Shift+N, Add a server.
- F9 turns Reading mode on and off (`reading.rs`): the conversation alone,
  without the server list, the channels, the account card, the member list
  and a DM's profile panel, and 1.3 times larger, as far as the window's room
  allows. It turns under the veil a theme turns under. The header's buttons
  still open the member list and the profile, only for as long as it lasts;
  a zoom step changes its own level. Nothing of it is written
  (`Layout::reading`), so BACKCORD always opens with it off, and it has no
  button.
- Shift+Tab in the composer steps into the messages (see
  [the timeline](timeline.md)).
- F6 goes to the next of the window's parts and Shift+F6 to the one before:
  the servers, the channels or DMs, the messages, the composer, the members,
  the window's own buttons, passing over those hidden (the servers and the
  channels in Reading mode and in a chat window). From a message stepped on, Tab goes among what's in it, its author's
  name first, whose card Enter opens. The people under a voice channel are
  rows of the channels' list too, and a voice channel's status, where this
  account may set it, is one. In a list Up and Down step, Home and End go to its ends, Enter does
  what a click does, and the Menu key or Shift+F10 opens what a right click
  does. Among the buttons (the header's, the account's, the call's, the title
  bar's) Tab, Shift+Tab and the arrows go round. Escape goes back to the
  composer, or, with something open over the window, closes only that and
  gives the keys back to what opened it. In Settings and the other screens
  with a list of pages, F6 and Shift+F6 go between the page open in the list
  and that page's first control in view.
- While their plug-ins are on: Ctrl+Shift+Delete deletes this account's
  newest message in the open channel (Quick Delete), and Alt+T turns the
  times written in the draft into timestamps (Send Timestamps); see
  [writing](writing.md#plugins-for-writing); Vim Keys' letters move in the
  chat (see [timeline](timeline.md)). Keyboard Combos lists
  them only then. Quick Reply's Ctrl+Up and Down (with Shift, to edit) and
  Quick Theme Switcher's Ctrl+Alt+T (with Shift, back) work while theirs
  are on too, unlisted there.
- Ctrl+Alt+D turns Dim Around the Chat on or off (`view_extras::turn_dim`; a
  switch in Themes too, off at first): while a chat is open, the lists, the
  title bar and the panel beside it are under a shade of the chat's colour
  (the kit's `widgets/aside.rs`), which lifts from the one under the pointer. A
  thread and a second chat beside stay lit; the friends, the shop and a voice
  channel's call shade nothing. Frames are asked for only while it fades.
- Ctrl+Z undoes and Ctrl+Shift+Z or Ctrl+Y redoes on the large whiteboard, or
  with the pen out over this account's stream (`call::board::key`).
- Ctrl+Enter answers a ringing call, with the microphone alone, from the
  composer too (`shortcuts::field_passes`); with Compose Mode on and
  something written, it sends that instead.
- Ctrl+Shift+M mutes or unmutes and Ctrl+Shift+D deafens or undeafens, in
  a call or for the next one; Ctrl+Shift+B opens or closes the soundboard
  in a call; Ctrl+' starts a call in the open DM; Ctrl+Shift+H opens Help; Ctrl+, opens
  Settings where they were left, but not under a dialog.
  They're heard wherever the keys are, once a press (`shortcuts::anywhere`),
  but not while a keybind is being recorded, and the first three not when
  a keybind of Settings does the same on the same letter, which would undo
  it.
- Ctrl+/ (Ctrl+Shift+/ where / takes Shift, as on an Italian keyboard)
  opens Keyboard Combos, Discord's list of the shortcuts (its title and
  line under it, then each shortcut BACKCORD has with its keys on caps,
  under its section's heading, in two columns); Ctrl+/ again, Escape, its X or a click outside closes it.

Settings' Keybinds lists them too, with a search, and leaves none out
(`shortcuts::every`): Keyboard Combos' rows, the keys the subscription hears
(`HEARD_ELSEWHERE`: the tabs', the zoom's and Ctrl+R; one added there needs
its line), and whatever else `of` and `anywhere` answer to, found by trying
every key with every modifier, so plug-ins' keys show while they're on. A
new `Shortcut` doesn't build until it's named for the list.

Ctrl+K, Ctrl+F, Ctrl+T, Ctrl+W, Ctrl+Tab, Alt+Left and Right (and Mouse 4
and 5), Ctrl+R, the zoom keys and Ctrl+Shift+Alt+V are heard wherever the keys are, as before;
but Ctrl+K and the tabs' keys do nothing under a dialog, and none of them, nor
F12 and Loquendo's Ctrl+Shift+L, while a keybind is recorded
(`App::hears_shortcuts`).

## Channel Peek and Mouse Gestures

Both are plug-ins, off by default (`ways_around.rs`,
`pages/ways_around_page.rs`, their switches by key in `mw1_on`). Off they
cost nothing: no timer, no request, no listener.

Channel Peek: with Alt alone held and the pointer resting a quarter of a
second on a channel or DM of the sidebar (`ways_around::follow`), its 15
newest messages show in a card over the chat, beside the lists. The core
(`Application::peek`) asks for one page of messages as the inbox's Unreads
does, and nothing else: the room isn't opened, no message is marked read, and
the chat under the card keeps its place, its draft and the keys. The same room
looked into again within 20 seconds shows what came then. Letting go of Alt,
another key, the pointer leaving the row or the window losing the focus closes
it. Not for the open room, a voice channel, a forum, a message request, one
this account can't read, nor one that asks something first (an age, a
password); what people blocked wrote is left out.

Mouse Gestures: the right button held, moved 40 px or more and let go
(`widgets::Strokes`, round the window's content). Left goes back and right
forward, as the title bar's arrows; up goes to the oldest unread message and
down to the newest. A slanting stroke, or one that comes back, does nothing.
While it's on, a right press reaches what's under it only as the button is let
go, where it was pressed, so no menu opens under a stroke; under Settings or a
dialog the button is as without it.

## Typing in the list

A channel's row, and a DM's or a group's, shows small moving dots while
someone else types in it, from the same `AppState::typing` the typing line
above the composer reads: the core keeps every conversation's typers, each
for 10 seconds unless they type again, and no longer forgets the others on
switching channels. Typing comes for DMs and for the servers opened this
session. Silent Typing's Hide others typing hides the dots too. Under the
pointer the dots say who types (`typing::row_typing`).

## Counts, peeks and voice in the lists

- A voice channel's row counts who is in it of how many it takes
  ("2/5", "1/∞" without a limit), red once full.
- Unread Count Badge (`unread_count_badge`, off by default) shows a
  channel's unread messages in a grey pill before its mentions: "3", "3+"
  when the channel was already unread before the first one counted, at
  most "50+" (`sidebar::count_label`). Discord doesn't send how many are
  unread, so the Discord side counts the written messages from others the
  gateway brings while it's on (`unread::Count`, in the channel's marks
  and `ChatRoom::unread_count`); reading, sending or an ack elsewhere
  clears it. Muted channels show no count; a muted server's channels only
  with `unread_count_muted`.
- Message Peek (`message_peek`, off by default) shows a DM's latest
  message under its name, "You: …" for this account's, and its time
  (today's clock, else the day) at the row's end, with its custom emoji as
  pictures, or "Sent a file" for files alone; the voice channel the
  person is in shrinks to its speaker. It comes from `ChatRoom::preview`,
  which the Discord side keeps for every DM while it's on
  (`backcord_discord::peek`): each message the gateway brings, and for the
  latest 15 DMs with none known, one message each asked for once.
- User Voice Show (`user_voice_show`, off by default) puts the speaker
  of `Ctx::voice_spot` by the name of each member in a voice channel this
  account sees: its tooltip names the channel and server, a click goes
  there. The DM list, the friends list and profiles show it already.
  `Roster::voices` is made with the lists, not on each view.
