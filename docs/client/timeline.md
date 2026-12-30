# Header and timeline

The header (`header.rs`) shows a DM's avatar and
presence or a channel's icon, a thread's channel (which leads back to it),
the name, a channel's topic on one line after a dot, what a DM's person is
up to; then the room's buttons in this order (in a Discord DM with
someone who isn't a friend, Add Friend, or Accept Friend Request in the
accent when they asked; calls, threads, notifications, pins, add people,
the member list, the profile) and the search box.

The header's popovers (`header_popovers.rs`) open under
their button, its right edge level with theirs (each header button's
place is noted as it's pressed, `App::header_spot`), and close on Escape, a
click outside or what they're for; a click on a channel's topic shows it
in full under its line, its left edge level with the line's, with its
own line breaks, mentions and links, as they are once it's changed, until
Escape, a click outside or another room; a button is lit while what it opens shows; the core says which is open, and the
window keeps only the rows it built while one shows. Pinned Messages lists
the conversation's pins as found cards (`found::Found`; a message with no
text of its own says its first embed's and its cards', `found::said`), a
click or Jump showing one, fifty at a time with Show more under them, or
says why it can't, with Try again; where the core says this account may
unpin (`Application::unpins`), an X beside Jump asks first in
`dialogs::ask_view` (Unpin Message), or with Shift unpins at once. Threads lists a channel's threads as
Discord's list does: the joined, other active and older ones under their
headings, only the rows near the view built (`Popovers::threads_offset`),
older ones loading as a scroll nears the end or by Show more under a list too
short to scroll (Try again once a page failed), Enter in its
search finding threads by name (No results found when none match), Create starting one, and a thread clicked
opening in its place (with Shift beside the channel). Select Friends
picks friends to add to a DM, saying how many more the group can take,
Create Group DM or Add to Group adding them; a group's ends with "Or,
send an invite link", Create and then the link with Copy. A thread open in its place
has the header's More, its menu as the sidebar's.

The search box (`search.rs`, `header_search`) is Discord's 244 by 32 px, in the
dark theme's measured inks; it names where it looks, widens
while it holds something and clears with its X; Enter searches the DM, or
the channel's server. In a narrow header the channel's name and the buttons
come first: the box is its magnifier alone until it's pressed, then takes
the buttons' room while it's used (`search::box_width`). What it found
shows beside the conversation in the member list's place (`search::view`),
420 px wide, or over the whole chat in a narrow window
(`conversation::side_alone`): how many, the newest
first as found cards, a server's under their channels' names, Show more
for the next page, a click jumping to the message in its room. Tabs over
them (All, Images, Videos, Links, Files, Pins: `search::TABS`) search the
same words for one kind, their filter written in the box in place of
another tab's, in the order chosen. Close,
Escape or clearing the box ends the search and lets go of the cards. A page
that failed, or one Discord was still indexing for, has Try again under why.
The results show before their pictures: the page comes again with them, and
only the cards that changed are laid out anew.

Media Wall, in Plugins (`media_wall.rs`, off at first), shows every picture,
video and file of a conversation from its menu, by month: the core asks the
same search for `has: file` (`has: image`, `has: video`) a page at a time as
the wall nears its end (`application/media_wall.rs`), one page on its way at
once. A page that showed nothing new brings no other until the wall is
scrolled or Load more pressed, and a search left behind by another tab,
another person or the wall closing is stopped (`StopMediaWall`). Only the rows near the view are built, and only their pictures, small
copies told apart by `WALL_PICTURE`, are downloaded and kept. A picture opens
in the icons' viewer (`icon_viewer.rs`), whose arrows step through the wall;
its Jump, a video or a file goes to the message. What Content Warning, Mass
Mention Shield, Trigger Warning or a spoiler covers in the chat is covered
here too, and not downloaded, until it's shown there; a click on it goes to
its message.

While it's on, a person's menu has Their files and links (`person_wall.rs`):
the same wall with what they sent in one place, the search asked for
`from:` their id in a DM or a whole server. More places to look in (the
server, their DM, and the servers shared with them once their profile is
open) are a submenu's rows, one looked in at a time. Links is a tab of its
own there (`has: link`): each link of a message's text and cards once, as a
row with its title or address, site, channel and day, which opens as from the
chat (one shown by its title asks first where it goes), or goes to the message if it's covered or a known scam; the button
beside it always does. What's in a channel that asks something first (an age,
a password, its spoilers) is left out and counted, and the wall closes as the
screen is shared.

What did I miss, in Plugins (`missed.rs`, off at first), adds a button to the
bar over unread messages when 20 or more are loaded, or more are unread than
were loaded. Its panel lists the mentions, the replies and the most reacted
messages from the first unread on, among those loaded; Look through more
loads the next page, as scrolling down does.

Over the timeline, and under the header of a voice channel's call
(`banners::view`), stacked from the top: the
preview's "Local preview: sample data" line, the note that the GPU
couldn't start, Matrix's verification while
the device isn't trusted, and the core's notice (`AppState::notice`) with
Dismiss. Their words wrap in a narrow window; `banners::height` lays them out
at the call's width, so its stage leaves them the room they take.

The timeline (`timeline/`: its rows' looks, the view, scrolling and clocks each a file; one message's content in `message/`: its embeds, attachments, reaction chips and hover bar each a file) groups
messages as Discord does: the same person (a bot's or webhook's messages, also under the same
name) within seven minutes, unless
one replies, answers a command or is a notice. Each message's time is
worked out as its row is made, and again at midnight (a timer set for it
while a timeline shows), so today's become yesterday's. The pointer on a
message's time, beside its author, in the gutter, after a notice or on a
reply's quote, shows the day and time in full over it (`F`'s form below),
and on "(edited)" when it was last edited (`Piece::dated`). A new day's date and the
"New" divider above the first unread message sit on a line across; a
message that mentions this account (or replies to its message, while new)
is tinted marigold with an edge. The first row holds the history's edge:
"Earlier messages" (loading, or failed with a retry), the conversation's
start, or Discord's welcome at a server channel's start. Until a
conversation's first messages come, rows the shape of messages hold its
place, a soft light passing over them
(`timeline::view::messages_skeleton`), as they do in the
thread beside the channel. A conversation kept on the disk takes only a
frame or two: until then, and for 120 ms at most, the messages before stay
as they were drawn, as the member list does (`widgets::hold`), so neither
shows empty between two conversations (`tests/switching.rs` draws those
frames). A message that comes live before the first page waits for it
(`OpenChannel::holds_back`); when they're refused, the retry shows there and
asks for the conversation anew. A short history
is held down over the composer. Earlier messages being read stay where they
are as others come, go or change height, in the channel and in the thread
beside it (`keep_reading`; once the one read is deleted, the next that stays,
`scroll::staying`), and at the foot of a window of older messages
as its next page comes (`scroll::place_read`); a message just jumped to is what stays, while
it's in view (`Timeline::anchor_row`). A conversation left while reading
earlier messages opens there again for half an hour, if that message is
among those loaded and nothing new came; else at its newest, or its "New"
divider (`timeline::scroll::Places`, 50 kept, forgotten as BACKCORD
closes). When the message under the "New" divider is deleted, the divider
goes above the next one that isn't this account's
(`Application::keep_divider`). While the "New" divider is
out of view a bar jumps to it, saying how many messages are new; a window
of older messages has the bar back to the present, as has a view far above
the newest of messages all loaded (`Timeline::far_up`, three views and
2000 px); Escape with nothing to close goes there too, and so does sending
anything, a GIF, sticker, voice message or poll included
(`scroll::sent_here`). In a narrow conversation the bar is its buttons
alone. The window's last row ends
with "Newer messages" (loading, or failed with a retry); a reply's line
jumps to the message it quotes and tints it for two seconds, the tint
fading at their end (`timeline/flash.rs`; whole with Reduce motion on),
and the pill at the
foot then leads Back to reply (`Timeline::came_from`: a reply among those
quoted leads on, and each goes back a step) until the reply is in view
again, the newest messages are reached, another jump goes elsewhere or the
conversation is left. While the view
scrolls away from the end, and 1.5 s after it stops, the date of the
message at its top floats in a pill over the middle of the timeline's top
(`timeline::scroll::date_pill`, one timer at a time). Scrolling near the
top asks for earlier history, and near the end of a window of older
messages for newer, until it reaches the present; after a failure, each
waits for its retry.

What a forward carries is set in behind a bar under "Forwarded", with its
original's place, author and time, as far as known, at its foot; a click on
them goes to the original where this account knows its channel
(`ForwardedFrom::link`).

A message shows the line above it (the reply it quotes, or who used the
command it answers), the author line, its text, `(edited)` (small, after
the text's last word, or on a line of its own under a code block, a table or
a quote: `Ctx::marked_view`; copies leave it out; beside Show more while a long
message is folded), its pictures,
a file's card (its name, cut with "…" where it's too long, and size; one
marked as a spoiler is under a cover as big until clicked; a sound file sent on Discord, by its
extension, plays in place, with a button, a bar to move through it (a
knob in the text's colour at the time played, as the video's) and its
time, on the voice messages' player, and their mute and volume at its
end; a text or code file up to 512 KiB, by
its extension, has Expand, which downloads it once from Discord's CDN
(`Command::PreviewFile`), keeps it while shown and shows
up to 100 lines (32 KiB) under the card, coloured by `highlight` as a code
block in its language, scrolling past 15; View whole file opens all of it
in a dialog (`file_view.rs`: its lines numbered, only those in view built,
Wrap lines, which follow the window's size, the language it's coloured in,
Find, Copy and Save; Find, or Ctrl+F, lights what's typed in the file
whatever its case and counts it, Enter and Shift+Enter or the arrows going
from one to the next, and Escape closes it before the file; a line over 1000
columns goes on under itself, so a minified file scrolls too); Collapse
lets it go), link previews and bots' cards (a bar of
their colour, site, author, title, description, fields, pictures,
thumbnail and footer; the site, author and title that lead somewhere are
underlined under the pointer, `Piece::leads`), stickers (its name, when the picture can't be
had), a poll, a voice message, an app's
components, and reactions. The author line has the name (in its role
colour, or a gradient or holographic role's colours letter by letter,
else the brightest white), the server tag (no star for a new member: a
mark by so many names said little), and, in a forum post, an "OP" tag for the
post's author unless the APP tag is there; a reply's line quotes the
author's tag a little smaller. Plugins' Show Me Your Name, Show
Roles in Chat and Staff Tags (each off unless turned on) add, after the
name, the author's other names in brackets (their username, display name
or both, as its format says, leaving out a name shown already), the
crown, ADMIN or MOD of the server's owner, an administrator or someone
who may manage messages, kick, ban or time out (each of the three
switched in its dialog), and their highest role on a faint chip of its
colour (`name_tags.rs`). They're worked out with the rows, once for each
author (`RowLook::author`), from the core's names and the server's roles
and permissions (`Application::author_facts`, `Application::staff`), and
not read at all while the three are off; a message the core makes anew,
as names and roles change, gets them again. Staff Tags marks
administrators and moderators in the member list too (its owner keeps the
crown, whatever it says), by a name in a voice channel's list and on a
profile in the server open. A notice shows its icon in place of the avatar
and its words in Discord's wording: a green arrow for someone added or a
channel followed, a red one for someone removed or leaving, a red phone for a
missed call, a pink gem for a boost, a pink star for a subscription or an
upgrade, a pencil for a new name or icon, a shield for AutoMod and security
actions, the Stage, microphone and hand for a Stage's notices, a shop for a
purchase, a shield for a moderators' report, a person for a join request, and
a cross, tick or warning for Server Discovery's. A closed poll's has a card
under it with the winning answer and View Poll (`polls::closed_view`). The person a
notice names besides its author opens their card, as the author does. An app's answer still to come says
"{app} is thinking…", and "The application did not respond" once it's 15
minutes old.

The author's avatar and name open their card, and a right click on either
opens their menu, not the message's; the name is underlined under the
pointer, drawn by the widget with no message sent. On the line over an
app's answer, the person who used the command opens their card, and a
slash command, where one may write, is written in the composer
(`Action::SlashQuery`) with the keys there; with something written
already, Discord's "Clear message?" asks first (`MessageAsk::UseCommand`):
"Looks like you've already written something. Do you want to clear it and
use a command?", Cancel keeping the text and Clear writing the command.

Under an announcement of one's own just written, the newest in its
channel and not yet published, Discord's "Share with your followers!"
shows with Publish, which asks as the menu's Publish does, and Don't show
again, which hides it from then on (`layout.json`'s
`publish_bump_hidden`).

- Pictures (`media.rs`): one shows at its own size, several in Discord's
  mosaic (`media::mosaic`), 550 px wide and scaled down to the room there
  is: two side by side, three as one large on the left and two on its
  right, four two by two, and more in rows of three under a row of one
  (full width) or two for what's left over, as 5 (2 + 3), 7 (1 + 3 + 3)
  or 10 (1 + 3 + 3 + 3); each cut to its box about its middle. A link
  preview's pictures lie the same way. A picture's corners are 4 px round. A moving picture the star
  could favourite wears a "GIF" badge in its top left while it isn't
  playing (Messages' Animate holding it still, or the window not in front) and isn't
  pointed at, covered or loading, as Discord's does, the star taking its place
  under the pointer. A message's own picture with a description (alt text)
  wears Discord's "ALT" mark in its bottom left, unless covered, Image
  Filename's name coming after it, and the
  pointer on it shows the description under "Image Description (Alt
  Text)". A spoiler's
  picture is blurred under a cover until clicked, and so is one Discord marked
  as sensitive where the account's filters blur it; where they block it, the
  cover says so and stays (`message/attachments.rs`'s `cover`). Hide Again
in the menu of a picture uncovered covers it again. In a list
(search results, pins, a message link's card) it's covered with no click to
uncover it, by the filters of the conversation it's from
(`cover_in_list`, `AppState::redaction_in`). Small ones
  show a struck eye in place of the word, and the viewer's arrows pass over
  covered ones. While a picture comes, its
  placeholder shows in its place (`Shot::placeholder`), at the size the picture
  will take, and stays until a tile's copy is made. Copies at a tile's size
  are made off the window's thread (`pictures::Fitter`) and dropped once
  no view shows them (one still waiting to be made is skipped); while
  the copy at a new size is made (the window
  zoomed or resized), the one drawn before stands in, stretched, as the frame a
  moving picture was at does as it stops playing. On the message under the pointer each picture and
  video has Save in its top right corner, and a GIF under the pointer a
  star in its top left (iced's `hover`, so pointing at it costs no
  message) that adds it to the favourite GIFs or takes it out, asking for
  them as the pointer comes onto it. A link preview's pictures have
  neither; a video's poster there that doesn't play here shows a play mark
  and opens the video's page. A YouTube, TikTok or Instagram video's
  plays in its place instead, as in Discord's app, while Settings' Play
  videos in messages is on and the desktop has a web view (Windows'
  WebView2; elsewhere its page opens in the browser): `web_video.rs` puts
  a black spot of the poster's size in its place and the desktop's web
  view over it (`Desktop::open_web_video`), showing a page of BACKCORD's
  own that frames the site's embedded player
  (`backcord_core::web_video`: `youtube.com/embed/ID?autoplay=1&start=S`,
  `tiktok.com/player/v1/ID?autoplay=1`, `instagram.com/p|reel/ID/embed/`),
  with the site's own controls and sound, from the time the card's link,
  or a link to the same video in the message, gives (`t=`, `start=`).
  A link the player follows opens in the browser, web pages only.
  With a proxy or tunnel on it loads through that, and a player that can't
  open doesn't hand the video to the browser ([Security](settings.md)).
  TikTok's player starts muted whatever its address says (its `player/v1`
  takes only `force_muted`), so the page sends it TikTok's `unMute`
  message as it's ready and as it first plays; Instagram's embed waits for
  a click on its video, as on the site.
  The player's address is built from the video's checked id only; a
  short link (`vm.tiktok.com`, `tiktok.com/t/`) names no video and opens
  in the browser. One plays at a time, a message's own video too. The
  root view (`web_video::host`) finds the spot as each event and frame
  comes, through the overlay pass, the only one told where a widget is
  in the window under the lists' scrolling, and moves the web view with
  it, cut to the part of it the list shows, less what BACKCORD draws over
  it there, which shows and takes the pointer through the web view's
  window region: iced's overlays (laid out in the same pass to see where:
  tooltips, the composer's and the edit's suggestions) and what
  `web_video::cover` marks (the hover bar, the jump bar and Jump to
  present, the typing line, the expression picker, the zoom note, the
  island, the call's corner and incoming call, a call full screen or in
  the theatre and a file dragged over the window, these last as large as
  the window, which hides it). It hides the web view while the spot is
  out of view, wholly under such a part, or a layer that floats opens over
  the window (a menu, a dialog, Settings), and lets it go when the room changes,
  the message goes, the setting is turned off, the window is minimized
  or closed. On Windows the web view is in a borderless window BACKCORD's
  owns (`src/web_video.rs`), not a child: the window's GPU surface is
  drawn over its children. It moves with BACKCORD's window (a hook on its
  moves) and never takes the focus as it comes. A click in the player
  gives it the keys, for the site's own (YouTube's Space, K, J, L, F, M
  and the arrows), while BACKCORD's window still looks active and iced is
  never told it lost the focus (the same hook keeps that back, so the
  window's keybinds, read marks and title bar stay as they were; global
  keybinds go on through their hooks); a click anywhere in BACKCORD's
  window, or Escape in the player (out of the page's full screen, which
  Escape leaves first), gives the keys back, and leaving the player for
  another app tells BACKCORD's window it lost the focus. The pointer on
  the player keeps its message pointed at, its hover bar showing, as in
  Discord's app. It keeps its data in the data folder's
  `cache/webview`, apart from the browser's, opens only BACKCORD's page
  and sends any other page the player opens to the browser; the page's
  full screen fills BACKCORD's window. A thumbnail beside a card's
  text is pressed as a gallery's picture is (`attachments::pressed`). A
  picture's see-through parts show what is behind it, as Discord's do: its
  box's ground shows only in its place while it comes. A larger picture is
  shrunk premultiplied as it's decoded, so its clear pixels' colour leaves
  no dark rim. A
  picture clicked shows large (`image_viewer.rs`):
  the core's full picture (a still at the display's pixels) once it
  comes, the preview until then at the size it opened at, fitted beside
  its bars; its name and place among the message's pictures, Zoom Out,
  Zoom In, Save and Close above, round buttons and the arrow keys
  stepping through them, the next one the way last stepped fetched once the
picture shown came (`image_viewer::fetch_ahead`, never a covered one), a note while the full one loads or why it
  can't; beside the one shown the two a step away stay, and others while
  they take no more than 48 MiB (`Viewer::keep`); Escape, Close or a click outside closes it, and the core lets go
  of it. An edit that takes an attachment away leaves it on its picture, or
  closes it with the one it shows (`gone.rs`'s `follow_viewed`). It zooms as Discord's does: + and - (and the buttons) by a
  quarter about the middle, the wheel at the pointer, a click on the
  fitted picture to twice at that point and a click on a zoomed one back
  to fitting, 0 back to fitting, up to eight times; zoomed, it takes the
  room between the bars, a drag moves it, held against its edges, and the
  picture already loaded is drawn larger by the renderer
  (`widgets::Zoomed`), with no copy made at each size, a moving picture
  playing on (`Players::zoomed`), whose frame on screen is the one Image
  Lens enlarges and Image Colour Picker reads (`animated::Showing`). A video zooms so only full screen and in
  Picture in Picture: in its message the wheel over it scrolls the chat.
  Zoomed back out, the fitted picture shows at
  once: the picture itself stands in until its copy at the fitted size is
  made again, and a moving one goes on from the frame it was at. Stepping to another picture fits it again. A right click on a
  picture or video, there or in the timeline, offers Copy Image, Save
  Image or Video, Copy Link and Open Link, after the message's own rows
  (alone when the message has none). Of several files saved together, why
  one couldn't be stays said, whichever come after it.
  Saving, from there or a file's card, asks where with the system's
  dialog, offering only the file's own name.
- A video (`playback.rs`) shows its poster with a play mark; clicked, it
  plays in its cell, its frames coming through the stream worker's shared
  mapping as a watched stream's do (`video::Sources::clip`). The pointer
  reaching its poster readies it (`Action::WarmVideo`): a stream worker
  starts and waits for it (`Worker::warm`, gone after a minute unused, or
  taken by a stream watched meanwhile)
  and, once the pointer has stayed 60 ms, the file's first 256 KB download,
  with an MP4's index at its end when that's 1 MB or less, so a click plays
  it at once; one is readied at a time, and one played lately needs none; the speakers open while the file does, the first picture showing
  before them. While the
  pointer is on it, or it's paused, a bar along its foot plays or pauses
  it, goes back or ahead 10 seconds (Discord's SkipBackward and
  SkipForward icons), shows its time, moves through it (a white knob on
  the track where it's played to, as Discord's, running at the screen's
  frames from one time told to the next with no view built,
  `playback::Track`, as a voice message's waveform and a sound file's bar
  do), changes its speed
  (the "1x" button, "Playback speed", through 1.25x, 1.5x, 2x, 0.5x and
  0.75x) and mutes it, what doesn't fit a narrow cell left out (the speed
  first, then rewind and skip, then the time); a volume slider rises
  over the mute button under the pointer, the wheel over either turning it
  5 % a step (a touchpad by the part of a step it moved, a turn sideways
  not at all; `layout.json` keeps how loud videos play for the next start,
  `video_volume` and `video_muted`), and the last button shows it full screen in the viewer
  (`viewer::Viewer`), its name, Save and Exit full screen above it and the
  same bar below, its frames made at the viewer's size. Full screen it
  takes the keys, and in its cell those no field took while the pointer
  is on it (`playback::clip_key`): Space or K plays or pauses, Left and
  Right move five seconds, Up and Down turn the volume 5 %, M mutes or
  unmutes, F goes full screen or back, and Escape brings it back; skips
  pressed before the last one's frame shows add up (`Playback::clip_at`);
  the video gone, full screen goes too (`playback::clip_sync`). A right
  click on it opens the video's rows of the menu alone. The window minimized (asked
  after it moves or resizes, `playback::placed`) or closed to the tray
  pauses it, and "Video paused because the window is not visible" shows
  over it until it plays again. A video that can't play shows why in a
  box over its poster (`playback::problem`, also full screen): Discord's
  title, and under it the reason when known; in its cell, Download (the
  Save dialog) and Open in Browser under it, unless the video is gone;
  Picture in Picture says why too, and the file downloads no further. A
  deleted message's video or voice message stops, unless Message Logger
  keeps the message. A
  video with no poster to come (Discord gave the file no size, or a link's
  embed no picture) shows black at its size and plays as one with a
  poster.
- Stickers show at 160 px, playing if they move (Lottie ones as the core
  renders them).
- Custom emoji are pictures in the text's line, larger when the message is
  only emoji; a copy gives back their `:name:`. An animated one plays
  while pictures play (`Ctx::playing_emoji`): in a message's text or reply
  quote in the timeline or the thread beside it, which hands it to the piece as a
  moving picture over its span (`Piece::moving`), in its reaction chip,
  on an app's button and in its menus,
  and in the hover bar's and the menu's quick reactions when this
  account may use it there (`Application::known_emoji`: where the emoji is in
  the servers' lists is kept until they change, whether it may be used is
  asked at each draw). Text in no timeline row (a bio, a topic, a
  found card, the composer's reply bar) plays its own too.
- A poll (`polls.rs`) lists its answers to pick, one or several, then
  Vote; once voted or ended it shows each answer's share with a bar, and
  Show results looks without voting. Its time left counts down. With the
  shares showing, a click on an answer opens the Reactions window on who
  voted for it (`reactions.rs`, "Votes", the answers down its left), and
  one on the votes so far opens it on the first answer. In a found card
  (`polls::found_view`) the poll is the same card that nothing is done
  in: its shares show once this account voted or it closed, and its foot
  says "View original message to interact", or the votes and "Poll
  closed"; a click on it goes to the card. In a server where this account
  is a pending member (`Application::poll_unverified`) the card takes no
  picks and has no vote button, and says "You must complete the
  verification steps required by this server."
- A voice message (`playback.rs`) plays and pauses from its button; its
  waveform fills as it plays, and a press or a drag on it moves there
  (pausing while held); its time counts down. While the pointer is on it,
  or always with animations off, its speed and mute show; on the mute,
  the volume opens over it, an upright slider 120 px tall that the wheel
  turns 5 % a step, staying while the pointer is on either (a
  `widgets::Corner` made `free` to be wider than the button). Pressing
  the slider takes the keys from the fields, once a press; while it's open, keys no
  field took turn it (`playback::voice_key`: Up and Down 5 %, Page Up and
  Page Down 20 %) or close it (Escape). The core plays it, as it downloads;
  the pointer reaching the pill, or a sound file's button or bar, readies it
  as a video's poster does. The speaker
  shows how loud it plays: struck through when muted, one wave below half
  way, two from there (`playback::speaker`). A sound file's card has the
  same mute and volume at its end, always shown (the message's hover bar
  waits while either's volume is open, as it would cover the slider); the
  two share one volume,
  which the core's player applies to the samples as it changes (squared,
  so half way sounds about half as loud) and `layout.json` keeps for the
  next start (`audio_volume`, fully when unset, and `audio_muted`). Other
  speakers chosen take along at once what plays, video or sound
  (`Command::PlayOn`); paused half a second, a sound's stream rests, as a
  video's does once paused, so neither keeps the computer awake
  (`LastingOutput::rest`).
- An app's components (`components.rs`): text beside a thumbnail or a button,
  galleries and files, gaps and dividers, rows of buttons and menus, in a
  frame with the colour's bar when they're in a container. A container
  marked as a spoiler hides whole under one cover, and one click shows its
  text, buttons and pictures. A row of buttons
  goes on to more lines when it doesn't fit, each button as wide as its
  label (iced's wrapping row); a button's emoji, and those of a menu's
  picks, show as pictures (`components::emoji_face`). A link button
  opens its page; one that asks its app does, and the message's other
  controls wait until the app answers; why one failed shows under them.
  A menu opens its dropdown under it (`bot_select.rs`, over it without
  room): its options with their emoji and descriptions, a search for
  members, roles and channels, a tick by those picked; a menu of one
  option sends the one clicked, one of several what changed when it
  closes, by a press outside or Escape. A reply to someone's activity
  carries its content inventory entry, which shows as the Activity panel
  words it ("Ann played", the game in bold, a week's hours or tracks) with
  its picture beside; a Checkpoint card lists the year's messages, voice
  minutes and emoji and the top server, game and emoji, a label and its
  value to a line. Both wrap long names inside the card. Only a kind newer
  than BACKCORD shows "BACKCORD can't show this part of the message yet."
- With `collapse_long` in `layout.json`, a long message folds to its first
  lines with Show more, a table after a whole row. Show less, at its foot,
  brings its start back into view when it was above it.
- With `fold_blocks` in `layout.json` (Messages' "Fold long code and
  quotes", off by default), each code block and each quote of a message's
  own text more than three lines past twelve is cut to twelve, with Show
  more under it, by itself: the rest of the message shows, and code inside
  a quote folds with it. It opens and folds over a moment
  (`widgets::Fold::smooth`), what's under it going along. While one folds
  its message is held by its foot, so Show less stays under the pointer and
  the block's start comes down to it. Opening one opens its message too,
  where that folds by `collapse_long`.
- A selection that runs over a message shown as a line in its place (a
  blocked person's, or one Stream Proof, Content Warning or Mass Mention
  Shield covers) copies nothing of it until it's shown.
- Several messages picked with Ctrl and a click have Save as Picture and Save
  as PDF in their menu (`message_page.rs`): each with its author's picture and
  name, its time, its text in every script and with its emoji, the pictures
  already loaded and the other files' names, without the chat's buttons; a
  covered picture is named, not drawn, and a blocked person's messages stay
  out. The system's dialog asks where, in Downloads at first; the pages are
  drawn off the window's thread and nothing is asked of Discord. The picture
  is a PNG on the dark ground, and past 8000 pixels another starts beside it
  ("name (2).png"); the PDF has white A4 pages (`backcord-core`'s
  `page_pdf.rs`), whose text is drawn, not to select.
- What changed, word by word (`message_changes.rs`, the words by
  `word_diff.rs`): Show Changes, in the menu of a message Message Logger kept
  earlier versions of, lists its edits, the newest first, what went struck
  through and what came underlined on the accent, with the text before each to
  copy. Discord sends only the text as it is now, so an edit Message Logger
  didn't see has no row. Changed Words, in Plugins (off at first), marks the
  versions in the chat and the Message Log's Before and After the same way.
  Two messages picked with Ctrl and a click have Compare in their menu;
  Message Compare, in Plugins (off at first), adds Pick to Compare and then
  Compare with Picked Message to every message's, for two of different
  conversations. The older is first; the text only is compared, as it was when
  picked, and the pick is kept in memory until BACKCORD closes, the account
  changes or the plug-in is off. Of two sent in one second the lower id is the
  older. An emoji is one word with all that makes it, and so is each Chinese or
  Japanese character. Spoilers and messages the chat covers stay
  covered.
- Under the pointer a message shows its hover bar: the three reactions
  this device uses most (custom emoji this account can't react with here
  left out), Add reaction, Edit (one's own) or Reply, Forward,
  and More, which opens the message's menu. Holding Shift swaps the
  reactions for Pin, Create Thread (where one may start and the message
  has none; not in the thread beside) and (one's own) Reply, and More for
  a Delete that doesn't ask, as Discord's client does, unless its menu or
  picker is open. The bar reaches over the row above; the pointer on it
  stays on its message. It stays while what it opened is open, its menu,
  its picker or the question whether to delete it, wherever the pointer
  goes (`hover_bar::kept`).
- A message's reaction chips (`message/reaction_chips.rs`) are 30 px
  tall and wrap onto as
  many lines as its width asks; after the last one, Discord's add
  button (34 by 30 px, a smiling face with a plus, its edge lit under the
  pointer) opens the reaction picker where a new reaction may be added.
  A super reaction (Nitro) is a chip beside its emoji's plain one, glowing
  in Discord's burst colours; see "Super reactions" in
  [Discord messages](../discord/messages.md). A click on one adds this account's
  reaction or takes it back. Its glow is
  drawn without moving pictures (`message/glow.rs`). What the channel allows comes from the core
  (`reacts_in`): where it allows none, as while timed out, a chip takes
  no click; where it allows only reactions already there, as without Add
  Reactions, the hover bar, the menu and the `+` key offer no new one.
- A message's menu, on a right click or More: the
  four reactions used most, Add reaction, View Reactions, Edit, Reply,
  Forward, Copy text, Translate or Revert Translation (with a service
  chosen, see [Translating messages](#translating-messages)), Copy
  selection (Copy text gives channels, times and sounds as they read,
  `ChatMessage::as_text`), End Poll Now (asked about in the poll's card), Pin or
  Unpin, Mark Unread, Copy Message Link, for a moderator Remove
  Reactions (a submenu of its reactions) and Remove All Reactions, Delete
  and Copy Message ID. Removing reactions, and the X by the top right corner of
  an embed under the pointer (its author's or a moderator's, which
  removes the message's embeds), ask first over the dimmed window in
  Discord's words (`dialogs::ask_view`), Yes and No or Cancel and Remove
  All Embeds; Escape says no, Enter yes, and Shift on the X skips it.
  A right click on a link in its text adds Copy Link and Open Link, with
  the web address the link goes to, which a masked link's words don't say;
  a mention or one of BACKCORD's own links adds none.
  View Reactions opens who reacted (`reactions.rs`): the reactions down
  the left, the most first, a super reaction on a row of its own with a star,
  and the people with the one chosen, a page at
  a time as the list nears its end; one's own reaction, or as a moderator
  anyone's, comes off from its row (of super reactions, only one's own).
  With nobody there, as for a poll's answer without votes, it says so.
  Forward opens Discord's dialog (`forward.rs`): up to five conversations
  the core finds, and friends with no DM yet that the search finds; a
  place that can't take the message greyed with Discord's reason; an
  optional message, the slowmode warning, Send.
- Reply Chain, in Plugins (off at first; `reply_chain.rs`, the core's
  `application/reply_chain.rs`): Show Reply Chain, in the menu of a message
  that answers one or is answered, puts the chain in order beside the chat,
  in the member list's place: what it answers back to the first, then it and
  the loaded answers to it. One not loaded is asked of Discord as a message
  link's card is, each once the last came, 50 at most; Load More goes on.
  The first line says when the one before was deleted or didn't come (Try
  Again). A click on one goes to it in the chat. It goes by its X, Escape,
  with its conversation, and as a search or a thread opens.
- Vim Keys, in Plugins (off at first; `timeline/vim.rs`), steps with
  letters while the messages show and no field has the keys: J and K, G and
  Shift+G, N and Shift+N (search results, or else unread conversations), R, E
  and I. The arrows go on working.
- The keyboard steps through messages (`timeline/keys.rs`): Shift+Tab from the
  composer lands on the newest, lit with its hover bar and a 3 px
  marigold edge down its left (`Lanes::keyed`); the arrows, Page
  Up and Down, Home and End step; Enter (or the Menu key, or Shift+F10)
  opens its menu, + reacts, R replies, E edits, Delete deletes, C copies,
  F forwards, Alt+Enter marks it unread, and Escape goes back to the
  composer. Tab and Shift+Tab go round what's in the one stepped on (its
  author, links, pictures, reactions, a poll's answers, the hover bar's
  buttons), the left and right arrows too once one has the keys; Enter or
  Space presses it, Escape lets go of it alone, and the up and down arrows
  step on from there. In a thread beside the channel messages aren't stepped
  through: what's in them is among the window's buttons F6 goes to. Each one stepped on is told to a screen reader (`read_out`):
  who wrote it and when, its text, files, poll and reactions, and only that
  it's covered while a spoiler, a block or Stream Proof covers it. With
  "Read new messages to a screen reader" (`read_new_messages`, off) those that
  come into the open conversation are told so too (`keys::tell_new`), after
  what the reader is saying: the last three, after how many came when there
  are more; not this account's own nor a blocked person's, nor any in a muted
  conversation or server, behind Password Protect's lock or the age or spoiler
  gate, of what was there as the channel opened (until Discord's newest page
  came, `AppState::follows_newest`), under Settings, in a page of older messages, in the thread
  beside, or while the window is behind or locked. A press anywhere but on the list takes the keys from the
  messages too (`follow_press`, before each update, against the list's
  place as it last said it; while stepping, the window's press spot sends
  a message with each press, so one that sends nothing else is heard).
- A message from someone this account blocked shows as "Blocked user"
  and "Blocked message." with Show it, as Discord's does, until asked; with
  blocked messages hidden in Settings, the core leaves them out.
- A masked link (words that aren't where they go) asks first: Go back,
  or Visit site, with Discord's "Trust {domain} links from now on"; ticked,
  Visit site keeps the site's host in `layout.json` (`trusted_domains`),
  as Discord keeps trusted domains on its device, and that site's masked
  links open at once from then on. So do the links an app or a site words
  (`links::labelled`): an app's link button, a Rich Presence button, a page
  preview's title, and an embed's site, author and title unless the message
  itself shows the address (`links::written`); Discord's own pages open
  without asking. A site whose name has letters outside ASCII, some of
  which look just like others, asks even when nothing masks it: the
  question names it as browsers look it up (`xn--…`), with a warning in
  red, and it's trusted by that name. So does a web address with a login
  before its site (`https://discord.com@evil.example`), and an app's or a
  site's link to another program (`steam:`, `mailto:`), which names its
  scheme and has nothing to trust: Block unsafe links refuses logins and
  other programs' links, with no question, while it's on.
- A file saved goes under a name made safe for every system
  (`backcord_core::saved_files::safe_name`: no control or hidden
  characters, nothing a path can't hold, no name Windows keeps for a
  device, at most 200 bytes) and, on Windows, marked as from the internet
  (`saved_files::mark`, its `Zone.Identifier`), so Windows warns before
  running it and Office opens it protected. Every save of a file somebody
  else sent goes through both. A file's name shows its hidden characters as
  `[U+XXXX]` wherever it's drawn, with Suspicious Files off too.
- The text, and its embeds', is laid out once per message (`markdown.rs`):
the core's blocks (headings, subtext, quotes, fenced code) apart, and in
each the inline styles as runs (`__underlined__` text with its line, inline
code on a faint ground of the text's ink, quotes behind Discord's grey bar,
faint in the text's ink too, so they show on an embed's ground as on a
message's, and what they quote in the text's own ink), with mentions of
people, roles, channels and
everyone on pills of their colour (a notice's coloured text
in its colour alone), links, and spoilers covered until clicked. A code block is coloured by the
language its fence names (`highlight.rs`, a scanner of its own for about
thirty languages, keywords, strings, comments, numbers and the like, in
colours for a dark or a light theme; one over 32 KiB or in a language it
doesn't know shows plain, and Messages' Code block colours, on unless
turned off, shows them all plain), and the pointer on it shows Copy at its
top right, which copies its code. With Messages' Markdown tables on (as
it is unless turned off), a GitHub table, a line of cells between `|` with a row
of dashes under it of as many cells and the lines with a `|` after them,
is a block of its own (the core's `blocks::split_with`): its head bold on
the code's ground, every other row on a fainter one, each column aligned
as its dashes say (`:-:` centred, `--:` right) and sharing the width by
its widest cell, the whole as wide as its cells ask, up to the message's.
Its cells have their inline styles, mentions, links, spoilers and emoji; a
row with too few cells shows empty ones, one with too many loses the rest,
and a table that isn't one (no row of dashes, or not as many cells as the
head), or whose rows are mostly cells nobody typed (over a hundred more than
twice those written), shows as typed. Its text isn't selected; copying the message copies
it as typed. A web address opens the browser; a
mention or a notice's name opens the person's card, and a role's mention
the role's card beside it (`info_cards.rs`):
the role in its colour, a gradient or holographic one's dot and name in
all of them, then who BACKCORD has seen with it, each opening
their card over it, or "Loading..." until Discord answers; Escape or a
click outside closes their card first, then the role's. An emoji in a
message's text is a link too (a shortcode sent unexpanded, such as
`:sob:` or Discord's own `:slight_frown:`, shows as its emoji, in an
embed's text and fields too, and in its author and footer as plain
emoji: `markdown::shortcodes`; an embed's title is laid out as its text
is, bold, so its custom emoji show as pictures and its styles as styled), and a click on it, or on a message's
sticker, opens its card 4 px under it, or above it without room (worked
out by the core's `emoji::card`): the emoji or sticker at 48 px,
its name and what it is, and for one of a server's this account can reach
the server it's from, whose card asks Discord how many are online there
and what Discover says of it; a click on the server goes there. An
animated emoji plays there, and a star adds the emoji to the account's
favourites or takes it out. An emoji
of a server out of reach says "Invite-Only Server" and no more, with no star. A Discord link this
account can follow stays in the app, as the core's `discord_route` reads
it: an invite opens its Join dialog (and shows a card under its message,
`message/invite.rs`; see [invite cards](../discord/servers.md#invite-cards)),
a Rich Presence invite shows Discord's card under its message
(`message/game_invite.rs`): "Game Invitation", the game's icon and name,
and Join, which says Joined once the game took it, disabled on one's own;
one asking to be invited says "Ask to Join" and has no button (see [Rich
Presence invites](../discord/people.md#rich-presence-invites-in-chat)); an
invite to listen along says "Invite to Listen Along on Spotify" with
Listen Along in Join's place (see [Listen
Along](../discord/people.md#listen-along)),
the soundboard sounds it carries show as buttons under it
(`message/sounds.rs`; see [Sounds in
messages](../discord/messages.md#sounds-in-messages)),
a message link shows the linked message's card under its message
(`message/linked.rs`, laid out once in `Timeline::linked`; see [message
link cards](../discord/messages.md#message-link-cards)),
a gift link shows a card with Open under its message (`message/gift.rs`, at
most three), which asks Discord nothing until it's pressed,
an app's authorization, a gift and
an event their dialogs (see [dialogs](dialogs.md)), a server, channel or
message goes
there, and a person's opens their card.

## Translating messages

Settings' Language chooses a translation service under Translate
Messages (`settings/pages/language.rs`): None, the default,
LibreTranslate (a server's address, `http://` or `https://`, and its API
key when it asks for one), DeepL (the person's own API key: one ending in
`:fx` goes to DeepL API Free's `api-free.deepl.com`, any other to
`api.deepl.com`) or Google Translate (a Google Cloud API key with the
Cloud Translation API on). Only these official APIs are used, each with
what the person gives; with None, or without the address or key a service
needs, nothing is offered and nothing is sent anywhere. The page says that
the text goes to the service chosen. The keys are kept in `layout.json`
(`libretranslate_url`, `libretranslate_key`, `deepl_key`,
`google_translate_key`, beside `translator`), sealed there
([Settings](settings.md)), shown masked, and never written to the log: a request (`backcord_discord::translate`) carries the
key in a header (DeepL's `Authorization: DeepL-Auth-Key`, Google's
`X-goog-api-key`) or in LibreTranslate's body, never in its address, and a
service's error message has the key taken out before it shows. Requests go
through Security's proxy and encrypted DNS, except to a LibreTranslate on
this computer (`localhost`, a loopback address), whose redirects are followed
on this computer alone.

With a service, a message's menu offers Translate (Discord's word) on a
message with text. Its text goes to the service, the language it's in left
for the service to find, into Translate Into's language (the interface's
unless chosen; `translate::LANGUAGES` lists sixteen). "Translating..."
shows under the text until the answer comes, then the translation, as plain
text, with "Translated from" the language found and Revert Translation,
which the menu offers too and which takes it away; Translate then has it back
without asking, for the same text, service, key and language, until the
account is switched or App Lock shuts. A failure is asked for again. An answer that comes late, for a
service, key or language the message is no longer asked with, is dropped. Translations are the
window's own (`Timeline::translations`, by message) while BACKCORD runs,
each of the text it was asked for: once the message is edited the old one
goes, the menu offers Translate again, and Auto Translate asks once for the
new text. While Auto Translate runs, once 500 more are kept than there are
messages loaded, those of messages no longer loaded go. A failure says why under the message, with Dismiss: a key refused (DeepL's
403, Google's "API key not valid"), a quota used up (DeepL's 456), too many
requests (429), no answer, or what the service said.

With Translate before sending on, Enter in the channel's composer (not a
command or a dice roll) first sends the draft to the service, into its own
language (English unless chosen), and a bar over the composer shows
"Translating...", then the translation with Send translation and Send
original, or why it failed with Send original; the X cancels it. Enter
again, or Send translation, sends the translation in place of the draft;
Send original sends what was written. A draft changed meanwhile is
translated again on the next Enter.
