# People and sign-in

## People

A person's row is built from `people.rs`: their face (avatar, decoration,
presence), their name in its style (`NameInk`), and a line under it. The
member list, the DMs, and the lists still to come build on it.

- The member list (`members.rs`) shows role groups with
  their counts, the offline section, each member's decoration, nameplate,
  name style, name in their role's colour (a gradient or holographic
  role's colours run through its letters, as in the chat), server tag, role icon, boosting gem, timeout clock and
  activity line; the nameplate, the decoration, a moving avatar and a
  status's animated emoji play while in sight, and under the pointer a
  gradient or holographic role's colours run through the name and back,
  a new shade in each of the screen's frames (`Elide::flowing`). Over the list, a server's Activity panel
  shows the first three cards of Discord's activity feed (what each person
  plays, listens to or watches, and since when); its eye hides the cards,
  kept in `layout.json`, and its arrow opens the whole feed. Under it,
  pinned while the rows scroll, a line counts the list: "Members — N ·
  Online — M" (`AppState::member_counts`): a server channel's as Discord
  counts its readers, a DM's or a group's those listed, online being those
  whose presence isn't offline; without a presence it says only "Members —
  N". The rows' offsets (a card opening beside one, a right click's menu)
  start below it. Under that a note says the list is loading, why it failed, or that no one else has
  joined. Its toggle is one for every server and group DM and is kept
  (`members_hidden`); Ctrl+U where nothing lists members does nothing.
  With a search, a thread, the New Thread form or a conversation beside in
  its place, the toggle closes those and shows the list (a form with
  something written asks first).
  Hidden (its toggle off, a thread or search in its place), the
  list keeps no lines, cards or pictures and builds none as the roster
  changes; shown again, it's built as the roster is then.
- A DM's row (`sidebar/dms.rs`) shows the person's face, styled name and server
  tag (OFFICIAL on Discord's own), the voice channel they're in (a click
  goes to it, in its server) or what they're up to, a group's members, and its
  nameplate, always and playing, filling the row to its edges and 6 px
  corners; a new DM offers Wave, which sends 👋.
- A right click on a member, a DM or a message's author opens the person's
  menu (`person_menu.rs`), built from the core's `person_choices`:
  Profile, Mention, Message, Call, Add Note,
  the friend and block choices, Mute, Open in Mod View, Timeout, Kick
  and Ban by name, Pin, for a Discord user Copy Profile Link, Copy Avatar
  Image Link and (once their profile has come with a banner) Copy Banner
  Image Link (`person_menu::copy_links`), Notify When They Write, Silence
  Pings and Notify in Do Not Disturb, each while its notification plug-in
  is on, boxes ticked while it lists them (see [settings](settings.md)),
  and Copy ID, each row with its icon (`place_menus::icon`, one for a
  choice in every menu that offers it). With Media Wall on it has Their files
  and links too ([timeline](timeline.md)). Roles, Invite to server, Mute and Apps open submenus built
  as the menu opens: the server's roles this account may give or take
  (ticked where held, each tick sent at once with the menu kept open), the
  servers to invite them to, how long to mute their DM, and the open
  room's user commands with their apps' names, which the menu's opening
  asks the core to fetch. A choice that asks first (remove friend, block, kick, ban,
  timeout and its length, a nickname, a note) opens the person dialog,
  with its options, field and "Don't ask again", and sends the
  answer to the core.
- Ctrl and a click on members, or on people in a voice channel's list,
  picks several of one server (`picks.rs`; the core's
  `application/picks.rs` holds them in `AppState.picked`): their rows
  stay lit, a second Ctrl click lets one go (a box dragged with Ctrl held,
  from anywhere on the sidebar list, picks everyone in voice it touches,
  adding to those picked; without Ctrl a press on someone drags them, and
  with it on someone picked already, all of them going together, see
  [navigation](navigation.md)), and
  a plain click, or a right
  click on someone not picked, ends the picking. A right click on one of
  two or more picked opens their menu: "N people picked", then what every
  one's own menu offers that acts on each alike (Mention, the friend,
  ignore and block choices, Mute, Mute Soundboard, Server mute and deafen,
  ticked when on for all, Move to the channels all may go to, Disconnect,
  Timeout, Remove timeout, Kick and Ban), without what's about one person
  (profile, message, call, note, nickname, roles, ID). Timeout, Kick, Ban,
  Remove friend and Block open one dialog naming them, for everyone
  picked whom this account may; its answer sends one change each, and the
  dialog closes once all have answered, or shows why one failed.
- Profiles (`profile/`): `look.rs` works out what a profile shows once
  each time the core's view of it changes (its theme's inks, the status's
  bubble, activities, the bio laid out, the mutual line, the tabs). The
  card (`body.rs`) shows the banner (moving
  ones play round and round, as a moving avatar does, in the popout, the
  DM's profile panel and the account's popover alike, each asked for as an
  animated WebP by `chat::moving_banner`; with a theme and no banner picture, the theme's first colour,
  whatever banner colour was kept; with no banner, accent or theme, the
  avatar's dominant colour, as the core's `dominant_colour` works it out),
  the avatar on its ring with its decoration (playing while the card, the
  full profile or the DM's panel is open) and presence, offline's too (`look::around`:
  as the DM list, the friends and the members say it now, whatever the card was opened from), the
  status's bubble, Add Friend or Friends and More over it, the
  name drawn once in its style, with room for letters a tall font takes past
  its line (`NamePicture::above` and `below`; on the card, a click on it opens the full
  profile, as the avatar does), the username, pronouns and server tag,
  the plain name and the username line selectable, to copy
  (`widgets::Selectable`; Ctrl+C sends `Event::Copy`, which the clipboard
  takes, a right click on what's selected offers Copy, and a press on them
  clears the timeline's selection),
  badges ten to a row, twelve on the full profile (beside the username, up to six on the floating
  card and any number in the DM's panel; more on the floating card go
  under the name, 2 px below it; on the full profile a row of their own
  above Message, the friend button and More, or one's own Edit Profile;
  their tooltips after half a second's
  rest; a
  badge that levels up has Discord's card, its level's picture over the
  kind, the level and the progress; a click on one opens Discord's badge
  directory at it, `badge_directory.rs`, a dialog 700 px wide: their
  badges as 48 px tiles four to a row, the chosen one ringed in the
  accent, and View Your Badges at the foot; the chosen badge's picture
  112 px high, its name in 24 px black capitals, its dates in 12 px, and a
  box with how it's unlocked, Get Nitro, and its tiers four to a row with a
  lock on those not reached;
  [people](../discord/people.md#the-badge-directory)), a stream's card for someone live, else for someone in a voice channel or
  call Phoenix's card of it (`body::voice_card`, also on the full profile's
  side): "In voice", "In a call" or "In a stage", where it is with the first
  three there, and Join Voice, Join Call or Join Stage, or inside it Open
  Voice, Open Call or Open Stage, which goes there; under Join Voice (not
  in a DM's call or a channel whose chat this account can't read), Discord's
  "Preview voice channel without joining", which opens the channel's chat
  without joining (who is in it shows in the channel list); the activities with their times (on the
  floating card each with Discord's more menu: View All Activity opens the
  full profile on Activity, and one's own game's Manage Privacy opens Game
  Activity's settings; someone else's game whose presence lets others join
  it has Ask to Join under it, which sends them a request in their DM, see
  [Rich Presence invites](../discord/people.md#rich-presence-invites-in-chat));
  someone else's Spotify song has Listen Along under it, see [Listen
  Along](../discord/people.md#listen-along)), the mutual line
  (which opens the full profile on its tab; in the docked card with no
  mutual friend it leads with the first three mutual servers' icons, 16 px
  and overlapping, then the servers' count), the bio cut to three lines
  (whole ones, whatever their sizes: `Fold::lines`), here and beside a DM,
  with View full bio, its text 14 px on 18 px lines wherever it shows,
  the editor included, so it breaks and indents alike, under a "Bio" heading
  on the full profile and in the editor (12 px, semibold, as Member Since and
  Connections there), the roles (two and a "+N", which uncovers the rest
  as the card grows; a gradient or holographic one's dot in all
  its colours), and a box that messages them. Where this
  account has Manage Roles in the open channel's server and Discord's profile
  says they're a member, a role it may take away shows an X in its dot under
  the pointer (Remove Role), and a "+" after the roles (Add Role) opens a menu
  of those it may give (`mod_view::add_role_menu`, as Mod View's Add Role);
  the core shows the change on the profile at once (`show_role_change`). The bio
  selects as a message's text does, its links, emoji and formatting kept,
  on the card, the full profile, the DM's panel and one's own card from
  the account panel: its pieces are in the timeline's selection, each
  profile's in a row of its own (`body::bio_row`) and named by its
  person, so one thing is selected at a time. A press on the profile's
  blank space clears it, Ctrl+C copies it (custom emoji by name, as a
  message's do), and a right click on the bio offers Copy for what's
  selected, Copy Text for all of it, and Copy Link and Open Link on a
  link. The selection goes with the profile it's in. The full
  profile (`full.rs`) has the card down its left, with Message, Friends and
  More under the name (Add Friend, Accept or the request sent first, in words, for anyone else), Member Since, Friends Since, the roles, connections
  and, under all that so what comes late leaves it the keys, the note (saved on Enter, and as the profile closes, grows or goes
  to another person; Escape puts back what was kept; until Discord told the
  note there is (`ProfileView::note_load`) the field takes no text and says it's
  loading, or that it didn't come, when a click asks again, so none is written
  over unseen; with Birthdays on (`people_plus`' `birthdays`, off by
  default) the birthday this account wrote of them shows by the local note,
  which their menu's Birthday writes and the plug-in's settings list
  (`birthdays.rs`; kept in `discord-birthdays.json`, read with the bookmarks' shelf, and not
  written before it was); its reminder is a timer to
  the next one's nine o'clock, shown once a day (`Shelf::birthdays_due`), and
  App Lock, Do Not Disturb, Focus Mode, Stream Proof, Quiet Hours and a shared
  screen put it off; what scrolls ends 12 px
  over the card's edge, as on the floating card, so nothing runs into its
  round corners), and its tabs on the
  right: Board, Activity (with recent activity), Wishlist (`profile/wishlist.rs`:
  tiles previewed as the Shop's cards, each opening its item there), Mutual Friends and
  Mutual Servers (a server clicked shows its card over the profile:
  its banner and icon, name, members and
  channels, their nickname there, and Go to server), the tab settled as
  the profile opens or goes to another person, so a Board that comes with
  Discord's answer doesn't take over, rows the shape of
  what's coming while Discord hasn't said, and Discord's words while a tab is empty. A one-to-one DM has the
  card docked beside it, with what the DM list knows of them now, and
  View Full Profile at its foot, a 40 px button; the docked card of a
  private profile (not this account's own) has a "Private Profile" bar, 32
  px, over its banner in the profile's colour, mostly dark, and a note under
  the mutual line that the profile is private and a friend would see more;
  its Member Since has no Discord logo and its mutual line is the faded
  ink. Member Since's dates wrap whole wherever it shows: where the card is
  too narrow for both, the server's goes under the account's; the header's profile button shows or
  hides it, kept in `layout.json`, and opens the full profile where the conversation is too narrow
  for it (`conversation::side_alone`). Activities' times and a song's bar
  move each second as they're drawn. A profile's effect (`cosmetic.rs`)
  lies over the card, the docked one and the full
  profile's left: it plays from a quarter of a second after the card opens
  with one of its layers there, while moving pictures play, its layers each
  from its start for its duration, again after its delay when it loops.
  One with no layer that loops starts over once played out, for as long as
  the card is open. Its still shows while its layers come, and in their
  place while moving pictures don't play. Its clock asks for a tick only when a layer
  shows or goes, and its layers are only asked for while moving pictures
  play. A profile's
  frame (`widgets::Framed`) lies
  round the card, 12 px past its sides, and the full profile's, 16 px past
  them with its top staple 8 px lower and none at the foot, the modal
  shortened to leave room above it for the frame's top; the docked card
  wears it 12 px past its sides too, inside the panel: the card narrows
  and drops so the frame's top and foot fit. Settings' cosmetics switches
  turn each off. The full profile is 70% of the window's width and 75% of its
  height, from 720 by 520 to 960 by 760 px and within the window, its card 340 px wide (half the profile in a tiny window), so a wide window doesn't
  stretch the banner, the frame or the type. A card's parts keep their
  widgets by what they are (`body::Parts`), so one that comes later, or a
  frame or an effect, doesn't take the keys from its message box.
- A server tag on a message or a profile card (`tag_card.rs`) opens a
  card about its server beside it, 300 px
  wide: the server's icon, name and tag at once where this account is in
  it, then what `GET /guilds/{id}/profile` says (online and members,
  "Est." and the month, the description), Discord's words for a private
  or unknown server with a retry, and Go to Server, which goes there.
  Escape or a click outside closes it. See
  [server tags](../discord/people.md#profiles).
- The profile editor (`profile/editor/`: the card, its menus, the colours
  and the styles column each a file)
  opens from one's own card and full profile (Edit
  Profile), from Settings, which close under it, and from a server's Edit
  server profile and one's own member menu. Its card is a profile view of what's written over what Discord
  has, drawn with the card's own
  parts (a moving banner plays; with no banner, accent or theme, the
  avatar's colour lies behind it) and made again only when the core's
  editor changes; a picture
  just chosen shows from the core's preview of it, playing if it moves
  (`profile::profile_moving`), on the card and in every preview over it
  (`Shown::face`), and goes on showing once it's saved (`editor::Pick`), so
  the card doesn't wait for Discord's copy. Before that it's framed in the cropper
  (`crop_step.rs`): the whole picture under a circle, or the banner's
  shape, dragged (past the frame's edges too, until the button lifts) or
  moved with the arrows, zoomed with the wheel or the slider, moving while
  it's framed, and smaller in a window without room for it; Apply or Enter
  cuts it, a moving one into a GIF with every frame
  (`backcord_core::moving_crop`), Use Original sends it whole. Its smaller
  copies and the dark round the frame are made where it's read, off the
  window's thread (`crop_step::Ready`). Closed while
  it cuts, the file goes with it (`crop_step::Made`). Each text is edited in
  place: the name and pronouns turn into fields when clicked, the bio into
  a text box of its own as Discord's (Enter breaks a line): the card's
  width, as far from its right as from its left, its Markdown shown as
  it's written, the emoji picker's and the formatting panel's buttons
  inside it at its top right, and what's left of Discord's 300 characters
  under it from 20 left; a click on the card that nothing on it
  takes ends the editing; the avatar and banner offer Change and Remove
  (Reset in a server) once there's one to remove, else open the file
  dialog, but the main avatar's menu always opens, with the last ones under
  it (three to a row, each worn by a click, its X taking it off the list), and without Nitro the main banner opens its colour, with
  swatches and "Not a colour". The main profile has the server tag's
  picker under the name and pronouns, Message, the shop and More (Copy User ID), the
  custom status's thought (which opens its dialog), Connections and the
  note; down its left what it wears, headed by the profiles' switch (the
  card's three columns and how they give way: [editing one's main
  profile](../discord/people.md#editing-ones-main-profile)), which Hide Styles
  folds away, with the account's nameplate on its tile (playing, the avatar
  and name over it), the avatar and banner tiles, the theme's two colours
  (Nitro) as handles that open their pickers (`widgets::ColourPad`:
  saturation across and brightness down a
  square of the hue, the hues under it, and the code, each following the
  others), the effect worn as its still
  over a little card, the frame worn round a small blank card; the
  nameplate, decoration, effect and frame tiles open the choice of that
  kind (`profile/editor/wardrobe.rs`): None, Shop and what the account owns,
  as soon as that comes, then the shop's 48 at a time (Show More), with a search by name
  (`Editor::wardrobe_query`) over more than nine and each one's name in its
  tip and, once chosen, along the foot; one clicked is chosen and
  ringed, and the preview beside the list and the editor's card wear it;
  the moving pictures of the tile pointed at (`Editor::pointed`) and of the
  one chosen alone are asked for, and they play every frame;
  the preview's effect has a clock of its own (`EffectClock::editor`);
  Apply, for one owned, asks before Discord saves it, Go to Shop opens
  one of the shop's in BACKCORD's own Shop, the editor closing first unless
  it holds changes; the Badges tile opens their window
  (`profile/editor/badges.rs`): the badges owned, each picked to see it,
  hidden or shown, and with Nitro dragged to a new place, those
  to unlock, the row others see, and Save, which asks first; with Nitro the
  Display Name Style tile opens its window (`profile/name_style.rs`):
  the fonts' tiles (each one's name
  over it under the pointer), the effects' (each name drawn in the
  effect), and the colours: the effect's presets (gummy's as stripes),
  one's own colour on the eyedropper's pad, or for a gradient and a prism
  a bar with a handle for each colour, each opening the pad (the same
  `form::colour_card` as a theme colour's) over the row; beside them how
  it looks on the card, a message (its name plain, in the style's font)
  and a member row, those two in Discord's light mode or dark, and the
  note. Surprise Me picks at random; Apply, once something changed, hands
  the style to the core with the other edits, and a click on the dim
  closes it. Escape closes the pad, then the window. The main profile
  stands as a card of its own, 24 px from the styles and the tabs, wearing
  its frame (see docs/discord/people.md), and shows its Board and Activity
  tabs where the card is 880 px or wider, the games' covers on the
  board, which drag into another order, an icon without a tile behind it where a game has none, in the editor's words ("Your Widgets", "N Items", "Current
  activity" and the board's
  note while the profile loads or after it failed to). The Board tab's lists are
  edited there (`profile/editor/board.rs`): an X on each game, a tile that
  opens the window adding games (search, Enter takes the first, Escape
  closes it), the favorite's comment, and Edit Tags, which opens the tags of
  the game then clicked. A server's has what it edits over its banner and Nitro's offer
  over what takes it. Once something changed the form kit's
  `Unsaved` bar offers Reset and Save Changes, which waits while a text
  changed is too long or a picture is read; one left as Discord has it,
  such as a bio longer than the limit Discord kept, doesn't count. Escape ends the editing, closes what's
  open, then the editor. Leaving (Escape, the X, a click outside or another
  profile) with changes not saved is refused once: the bar shakes red and says
  that another try leaves without them.
- The friends list (`friends/`, the Requests screen in `friends/requests.rs`), from Friends on the DM home: the
  header's Online, All and Pending tabs (Pending, with how many wait, goes to Requests, whose
  header has the same tabs; a narrow conversation's leaves the screen's name out), Add Friend, which
  takes the list's place with Discord's Add Friend page (below), and at its end a button for a
  new group DM, which opens the same chooser as a new message; with Friends in Voice on
  (Plugins, off unless turned on), In Voice (N) after Add Friend, whose menu lists the friends
  in a server's voice channel with their avatar and "{channel} — {server}", a click on one
  joining that channel (greyed where this account may not join or is in that call;
  `friends::in_voice`); under it,
  once some account is blocked or ignored, a note that they are in the
  settings ("Go to Settings"; closed by its x for the session), a search box with a magnifier and
  Phoenix's Customize Friends List beside it, then the list in sections (`friends/sections.rs`), each
  under a heading of its name, an em dash and its count that folds it away (a chevron; its tooltip
  "Collapse …" or "Expand …"). Customize Friends List is a menu: Organize by Active Now (friends with
  live activity, a game, a stream, music or a voice channel, at the top), Alphabetical (the default)
  or Game (a section for each game played now, by its name); Group Friends in Voice, a box to tick
  (a section for each voice channel friends are in, "{channel} — {server}", saying how many others
  are in voice); and Create Friend Group. Friend groups come first, in the order made, and a friend
  in one shows only there; one with nobody shown hides while searching, and a search shows whom it finds in folded sections too. Its heading has Edit Group,
  which opens the group's dialog (`friends/groups.rs`: Group Name, the friends ticked from the whole
  list, Delete Group, Cancel, Create or Save). Everyone else goes by name under the tab's heading
  ("Online" or "All Friends"). The order, Group Friends in Voice, the sections folded and the groups
  (id, name and friends' ids, as Phoenix's `FriendGroup`) are kept on this device only, in
  `layout.json`'s `friends_list`, as Phoenix keeps its own on the device
  (`libdiscord.friend_groups`), not with the account. Each friend shows
  with their presence, voice channel (a click goes to it) and status,
  their avatar decoration and their status's emoji (both playing), ruled apart from 6 px in to
  20 px short of the right, with a message button and a kebab that opens
  their menu; a click opens their DM, a right click their menu. Only
  the rows in view are built, from lines kept from one view to the next (`friends/lines.rs`): they're
  sorted into sections again only as the friends, the rooms and servers, the search, the tab, the
  language or the list's own choices change. With the conversation at least 1000 px wide,
  Active Now (`active_now.rs`) stands beside it: friends together in a
  voice channel, in one game party, or each doing something Discord can
  name, a card each, made as Discord's `NowPlayingViewStore` makes them,
  only while the list shows and has that room (narrower, none are made,
  timed or fetched for; the Add Friend page has none); a card's head
  opens its person's menu, a voice channel's row the channel. Its column
  is a shade darker than the conversation, each card 16 px round with a
  lighter head, the person's status dot on their avatar, no rules between
  rows, rows at least 83 px tall and a game's icon 24 px.
- Requests: friend requests and message requests, a person's on one row
  with Accept and Ignore (or Cancel for those sent) and their latest
  message, which opens the conversation, with its time today on the clock
  Settings choose, else its day; then those sent, and spam folded
  away. The Requests row counts a person's two requests once.
- Add Friend's page, on the friends list, and its dialog, anywhere else
  one is asked for, send a request by username and say how it went (Send
  Friend Request, in the same box as the field on the page, "Sent {name} a
  friend request." or Discord's words).
- Menus opened by a button rather than a right click open where it was
  pressed: the window notes each press's point (`RightPress::spot`).
- Escape closes a dialog whose field has the keys (Add Friend, a person's
  question, Forward), as the field alone would only let go of them.

## Sign-in

Without a saved account the window opens on the sign-in screen
(`signin.rs`), where Tab and Shift+Tab go from field to field. So does one whose saved login Discord refuses (gateway
close 4004: signed out from Devices, a new password, a security check),
once `GET /users/@me` answers 401 twice, two seconds apart: a 4004 the
account still answers to connects again, and the login stays. The other
final closes (4010 to 4014: shard, API version, intents) are about how
BACKCORD connected, never the login: the session stops, saying so, and the
account stays signed in. A credential store that fails for a moment (as
the system starts) is asked again for about two seconds, and the start
tries three more times, seconds apart, before saying why it can't connect:
a login that couldn't be read never opens the sign-in as if there were
none. Nor does anything else while a login is kept: the backend
(`backend.rs`, `keep_running`) starts its chat actor again, restoring the
saved login, when the actor panics (its message logged) or Discord
couldn't start with the login (`Ended::Failed`), 2 s after the first
failure, twice as long after each in a row, at most a minute, the count
starting over once a run lasted two minutes. The window says why and
when it tries again (`Event::Restarting`) in place of "La connessione è
stata interrotta…", which asked to sign in again for nothing; signed in,
the account stays, and what waited on the actor that stopped ends as when
it stops (`Application::stop_waiting`: Channels & Roles, the Server Guide, an
event's dialog and a stage's topic say so, and link cards are looked up again). Only no login at all (or none any more after such a restart,
which signs out saying so) and a login Discord refused open the sign-in.
The voice worker failing to start no longer ends the backend: chat goes
on, a call asked for tries to start it again, and says why when it can't
(`chat::VOICE_DOWN`). When Discord refreshes the login (READY's `auth_token`), the saved
accounts that kept the old one (to switch back to, a window of its own's)
take the new one too, the save tried again if it fails. For a refused login the core forgets the dead login and the sign-in says
why ("Discord ended this device's login..."; `Application::sign_in_again`).
Unlinked, a build without Matrix starts over there, as signing out does; with
Matrix the workspace stays, and what was written in Discord's rooms and its
pages go (`Application::forget_discord`), so the next account finds none of it.
The account stays there, as Discord's sign-in keeps it: its picture and
name under the saved accounts, "Signed out · type your password"
(`token::ended`, a saved entry with no login; `token::signed_out`).
Clicking it types its email address or phone number, as READY last gave
it (`token::note_sign_in_name`, kept in the credential store beside its
login), and puts the keys in the password; the × beside it forgets it.
Signing in to it again makes it a saved account like any other. It's kept
before the login is unlinked, which forgets what the account signs in with
(the email was gone by the time it was kept). The sign-in reads these lists
once each, not asking a failing credential store again, which froze the
window up to a minute with ten accounts. Logging out leaves the key the
cache's files are sealed with: the windows of their own for other accounts
seal theirs with it too, and lost them. It used
to be forgotten with its login, and the sign-in came up empty. Before, "can't connect" stayed
under the profile and in every conversation until the person signed out
and in themselves. A build without Matrix lays it out as Discord's: one card
centred on the theme's ground (darkened towards its accent at the far
corner), BACKCORD's logo and name in the top left corner, the local
preview, the note that BACKCORD isn't Discord's and the version under the
card. The card's left side has "Welcome back!", the email or phone number
and the password (both marked as needed, the password with its eye),
"Forgot your password?" (its own screens, see the Discord item below),
"I have a link from Discord's email", Register (the register form below),
Log In and, under an "or" line, "Log in with token". Its right side, in a
window at least 830 px wide (`QR_FROM`; narrower, the card is 480 px and
the side goes, as Discord's does), is "Log in with QR Code": its square
holds "Show the code" until asked, then the code. The card's fields are
the theme's field colour in its field outline, so they show on a theme
whose card is as dark as they are; the card and its text fit a phone-wide
window and any zoom, and the room above the card is what its likely height
leaves in the window, so a taller card scrolls rather than being cut. A
build with Matrix shows on the left the network's sign-in, on the right
"Just looking?" with the preview.
It starts on a saved account when the core can restore one (a Discord
login without Matrix, Matrix's `active.json` with it), so no notice shows
for one it can't. While that account is restored the window shows only
the core's notice ("Connecting to Discord...") with one of Discord's loading
tips under it (`loading_tips.rs`, chosen at random at each start, Italian
through `i18n::tr`; tips about what BACKCORD lacks are left out), not the card: the card
would show for a moment at each start, and its
text, at sizes the workspace doesn't use, would stay in the renderer's
glyph cache. The card shows if the restore fails.

### The first steps

After the first sign-in on a new BACKCORD, four small steps show once over
the window (`first_steps.rs`, `Layer::FirstSteps`): the look (six themes,
the ring and tick of the chosen one in the text's colour), what others see
(Silent Typing, tracking taken out of links, Image Metadata), how one
speaks in calls (Voice activity or Push to talk), and where every function
is found, whose button opens Settings with the search ready. Each changes
what Settings changes, in the same way. Skip, the X, Escape or a click
outside puts them away for good at any step. `first_guide` in
`layout.json` is `due` from a start with no `layout.json` at all
(`Layout::open`, `is_new`: no copy of a lost one, no change noted, not a
chat's or another account's window) and `seen` once skipped or done; who
had BACKCORD before has neither and never sees them, nor does the preview.
Signed out half way, they come back at the next sign-in.

### Registering

Register puts Discord's register form on the card (`signin/register.rs`,
`application/registration.rs`): an email, a display name (optional), a
username, a password with its eye, a date of birth as day, month and year
(digits only; a date that isn't on the calendar says so and can't go),
and agreeing to Discord's Terms of Service and Privacy Policy, with a link
to read them. As the username is typed, Discord is asked whether it's free
(`POST /unique-username/username-attempt-unauthed`, 400 ms after the
last key, each new name replacing the check before) and the answer shows
under it. Continue, once every needed field is filled in and the terms
ticked, sends the form (`POST /auth/register`, with the fingerprint from
`/experiments` and the date as `YYYY-MM-DD`) once; the check takes the
card over. Discord's captcha opens in BACKCORD's web view, or the browser
without one, and the form goes again with its solution; the new account's
login then links it as a pasted token does. What Discord finds wrong comes
back field by field (code 50035's `errors`) and shows under each field in
red, Discord's own words (translated where BACKCORD knows them); a mistake
about a field the form doesn't have shows over Continue. The form keeps
what was typed, so only the field refused is fixed. "Register on Discord's
page in the browser instead" opens `discord.com/register`, and "Already
have an account?" goes back to signing in, the password typed let go.
Every word wraps inside the card, from a phone's window to a wide one,
with long names that have no spaces and long Italian words under every
field (`the_register_form_keeps_its_words_inside_the_card`); the fake
server's routes and `registers_an_account_with_its_captcha` test the
requests, `a_register_form_goes_complete_shows_discords_mistakes_and_links_the_account`
the core.

An account whose login ran out keeps its place in the account menu's list,
in red with "Log in again", which opens the sign-in card for it
(`status::Event::LogInAgain`). At 20 accounts, the most BACKCORD keeps, Add an
Account says to forget one first. Switching back to an account shows the
channel it was left on at once, with the messages it had
(`application/account_places.rs`), brought up to date once it connects; no
session of the account left stays open. The log says how long it took,
from the click to the channel and to its messages.

Every Discord account that connects keeps its login to switch back to
(`DiscordCommand::Remember`, as it connects and when its name or avatar
change), not only one left by Switch Accounts. With no account linked, the
sign-in card lists those accounts over its form, each with its picture and
name, read from the credential store once each time the screen comes
(`Action::LoadAccounts`); a click signs in with its kept login, which
Discord checks as a pasted token (`Action::UseSavedAccount`), so Add an
Account and a switch whose account can't connect lead back to the others.

- Discord's other sign-in screens (`signin/recover.rs`), phases of
  `DiscordLink` that take the card over, with Back, and that the person
  answers with `Action::DiscordStep` (the core works out which step the open
  phase takes): a login from a new location asks for the link of Discord's
  email, pasted (or for a phone number the texted code, with "Resend Code"),
  then signs in again; "Forgot your password?" asks for the email or phone
  number, then for the link or code Discord sent and a new password, or for
  the login link that needs no password; "I have a link from Discord's
  email" takes any such link and works out from its path whether it logs in,
  sets a password, takes an account back after its email changed (with
  Discord's Account Recovery wording), confirms a login location or asks a
  report's second look; a suspended account's sign-in shows its violations
  with Request a review, as Account Status does. The pasted links, codes
  and new passwords are overwritten as they go. See "Sign-in and account
  recovery" in [Discord](../discord/README.md#sign-in-and-account-recovery).
- Discord, in a build without Matrix: Log In sends the email or phone
  number and password (`Action::LinkDiscordPassword`); the check, Discord's
  captcha (its notice with "Open it again" and "Copy its address", for a PC
  where no window or browser opened) and the two-factor code take
  the card over, with Back. A login from a new location also offers "Opened
  the link on your phone or in a browser? Log In again", which signs in again
  with what the form holds; a link Discord no longer takes, or a location it
  asks for again, says why and points to the newest email or the QR code. A
  sign-in Discord holds back says for how long, in minutes, and offers the QR
  code; a login Discord just gave links even when its check can't reach
  Discord, and even when the credential store won't keep it (then only
  while BACKCORD runs). "Show the code" asks the core to link
  (`Action::LinkDiscord`); the client runs `discord_link` on the runtime and
  hands each step to the core, and the QR side shows the code (drawn once
  per code, whole pixels per module), then who scanned it. When Discord asks
  for a captcha after the phone's confirmation, it spent that code's ticket:
  once it's solved a new code shows, to scan and confirm again, and its
  ticket goes with the solution. An error shows under Log In, and "Show the code" tries again. "Log in with token" opens
  the token's field, its warning and its own "Log in with token", which
  checks it with Discord (`Action::LinkDiscordToken`). A refused token stays
  to fix; once the account is linked it's let go, its field closed. A
  linked account starts the workspace. The screen's secrets (token,
  password, recovery key) are overwritten as they go and never show in a
  log line of the screen or what's typed.
- Matrix, with `matrix`: the homeserver, Matrix ID and password go to the
  core's `Login`; the password is let go once it's sent. The Matrix ID
  takes the keys as the window opens and each time the screen comes back
  with no account (the core's `reset_version` moved: signed out, the
  preview left). "Retry saved
  session" shows when there's one to retry. Until this device is verified,
  a banner over the timeline takes a recovery key ("Recover") or checks
  again after verifying from another device.
- Discord's two-factor prompt (`mfa.rs`):
  for a request Discord holds back, with an authenticator's code, a text,
  the password or a backup code, the warning before a backup code and its
  ten seconds (one timer, only while the warning shows), and "Verify with
  something else".

Pages the core asks to open (the captcha) open in the browser
(`browser.rs`), never from tests or the private test display.
