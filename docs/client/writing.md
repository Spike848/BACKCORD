# Writing

## Writing

The composer (`composer.rs`) shows, in a message
request's place, its Accept and Ignore; over the field, the reply's bar
with "@ On" or "@ Off" (whether the reply mentions its author) and its
cancel; in a channel this account may not write in, Discord's one bar
saying so; in a one-to-one Discord DM with someone this account blocked
(`AppState::recipient_blocked`), that bar says "You cannot send messages to
a user you have blocked." with Unblock, and nothing sends; under it, why it can't send (timed out: for how much longer,
in minutes rounded up, and until a time in the clock Settings chose, Discord disconnected) when it can't, and in a build
with Matrix whether the room is end-to-end encrypted (with a lock if it
is; an unencrypted Matrix room is read only). The field writes the core's
draft for the open room, which
also tells the room this account is typing, and which is kept across
restarts: Matrix's in the session store, Discord's in
`discord-drafts.json` beside the account, encrypted for the login as
its cached messages are, written a second after typing rests, at most five
after it began (or as BACKCORD closes, Windows signs out or the account
changes, for what was typed last), tried again every five seconds while
that fails, until the account changes, and
cleared once the message is sent (the quick switcher reads them all
the first time it opens, for its Drafts). Two BACKCORDs on one folder and
login each write only the drafts they changed, one at a time
(`cache::change_drafts`), and one takes in what the other changed or sent
as its window comes in front or the room opens, unless the draft was
changed here too. What a Discord room's composer holds beside its text
outlives a crash or a restart too (`application/unfinished.rs`,
`discord_text/unfinished.rs`): the message it replies to, the edit under
way and the files attached, in `discord-unfinished.json`, encrypted for the
login as the drafts are and written as often. They're back the first time
the room opens after a start, beside what was chosen there meanwhile (a reply
chosen since stays, files added since come after), and nothing goes by itself.
What's on disk is written over only once the composer has it, or the room was
cleared. The edit opens once its message is among those
loaded and no other edit is open, without taking the keys; one just opened,
or whose text the message already has, isn't kept. Leaving the room still
closes an edit, and what was kept of it. Of a file only its path, size and
time are kept, never a copy: one moved, changed or deleted meanwhile isn't
attached again, and the notice says so, as for a picture pasted before
BACKCORD closed, whose temporary copy goes as it closes (after a crash it's
still there). Files larger than the room takes by now aren't attached
either: the notice says so, and they stay kept until the reply or the files
there change or a message goes. A file Encrypted Archives is still packing isn't kept, as it
would come back in the clear, nor are a new forum post's. The 50 rooms
changed last are kept, for 30 days after they last changed, and edits up to
64 KB. Of several BACKCORDs on one folder and login, the one holding
`discord-unfinished-<login>.lock` keeps them, and another tries again every
five seconds while it has something to write. Switching accounts leaves them to
their account, and unlinking it deletes them. Matrix's aren't kept. The field's outline lightens while
it has the keys. Enter sends, Shift+Enter breaks the line, Up in an
empty composer edits the last message of one's own, Ctrl+E opens the
emoji picker, Ctrl+G the GIFs, Ctrl+Shift+V pastes the clipboard's text
alone (Paste as Plain Text). In a field that shows Markdown, Ctrl+B,
Ctrl+I and Ctrl+U put `**`, `*` and `__` round the selection, or at the
caret, and take them off again, as the formatting panel's first row does;
a one-letter mark counts in its run, so italic goes round bold
(`***hi***`) rather than taking one of its stars. In a field built on `field.rs` (the
composer, the edit, a thread's and a post's, the searches) a click with
Shift held extends the selection, text selected with the pointer becomes
the desktop's primary selection, and a middle click pastes it at the
pointer, taking no autoscroll; the field that took the keys last, by any
button, holds them alone. The message fields (the composer, the edit, a
thread's) show Discord's Markdown as it's written
(`backcord-iced-kit/src/field_markdown.rs`), as Discord's own field
does: the marks stay, greyed, and `**bold**` shows bold, `*italic*` and
`_italic_` italic, `***both***` both, inline code and fenced blocks in
the monospace face, a heading's line bold; underline, strikethrough and
spoilers grey their marks only. Only lines whose looks changed are shaped
again.

Beside every field Discord reads Markdown in (the composer, so a voice
channel's chat too, the edit, a thread's, a new thread's and a post's, and
the profile's bio while it's written), an "Aa" button opens the text
formatting panel (`format.rs`) over the window by it, which a click
elsewhere closes. Its first row puts Discord's Markdown around the
selection, or at the caret: bold, italic, underline, strikethrough,
spoiler, inline code, a code block; markdown already around the selection
comes off again. Blockquote and Bullet List mark each line the selection
touches, or take the marks off when they all have them. The rest write the
selection, or the whole text when nothing is selected, in other letters,
which are Unicode and show anywhere: superscript, small caps, fullwidth,
upside down, varied caps, leet speak, Extra Thicc, upper and lower case,
and first capitals; custom emoji stay as they are. Each is one undo step, and the field takes the keys
again with what it changed selected.

Files go with the next message (`uploads.rs`) from the system's file
dialog (the + where nothing else can start, or the + menu's "Upload a
File", whose Create Thread shows greyed until threads come; its Create
Poll opens Create a Poll, see [dialogs](dialogs.md); its Invite to Listen Along
shows while this account's Spotify plays, see [Listen
Along](../discord/people.md#listen-along)), from Ctrl+V (files
copied in a file manager, or a picture with no text beside it, which
the root crate's `paste.rs` reads and saves as `image.<extension>` in a
folder removed as BACKCORD closes; one a message still waits to be sent
with, or whose BACKCORD crashed, goes as one starts two days later (a file
in the folder stays locked while its BACKCORD runs: `desktop.rs`'s
`tidy_pasted`); text otherwise; files are looked for
even with ten waiting, so the core says why they can't go, and not where
files never go, the preview or a channel not to write in, which take the
text), or dropped on the
window (winit's drops on X11 and Windows, the root crate's `drop.rs` on
Wayland, whose data device winit doesn't take). The dialog's files wait in
the room it was opened in, though another shows by the time it closes: a
notice then says where. Those pasted do too, as a large picture takes a
moment to be read; one copied as pixels alone comes with its preview, made
from them (`Event::Previewed`); a text goes nowhere once another room shows. Files over the thread
beside below its head go to the thread instead (`uploads.rs`'s
`over_aside`): on Wayland the desktop says where the drag is; on X11 and
Windows, where winit says nothing of where, the root crate's
`drop::Pointer` asks the platform where the pointer is (`Desktop::pointer`,
made once as files come over the window) every 40 ms while they hover
and as they're let go. A drag
shows Discord's card, "Upload to #general", and a drop that can't go whole
says why until Got It. With Shift held as they're let go, and nothing written
or waiting there nor a command being filled in, they're sent at once as Enter would send them (the platform's
pointer says whether it's held, as another app's drag has the keys; on Wayland
only what the window last heard). With
Plugins' Compress Large Files or Split Large Files on, those larger than the
room takes are made smaller or cut in parts first, in the thread beside as in
the channel (`uploads::split_first`); a picture made smaller is a JPEG,
upright, its clear parts white, and a video is read from the disk as it's
encoded again, never whole. A file's parts that don't all fit beside the
files waiting stay out, all of them, and a notice says how many a message
carries. They wait over the text as
tiles: a picture's preview (made off the window's thread, two at a time, at 240 px and
let go with its file; one over 64 MB isn't read) or a file's icon, either under the SPOILER cover
once marked, the name and size, the pencil, the spoiler button where the
room has spoilers, and the X. They go in the order they show: one tile
dragged takes its place among the others, which slide aside as it passes
(`widgets::sorted`, `Action::PlaceStaged`), its description and spoiler with it;
held near an end of the tray, the tray scrolls that way, and Escape puts it
back. The tiles' arrows move them one place. The pencil opens Modify Attachment
(`modify_attachment.rs`) over the window: Filename, a picture's
Description (Alt Text) and Mark as spoiler, then Cancel and Save, which
hands them to the core (`Action::ModifyStagedIn`); Escape or a click outside
closes it. It keeps to its file by room and path, though another
conversation shows by then or the files before it went. A picture that isn't a GIF also has Crop and Rotate, which opens
Edit Image (`image_markup.rs`): a drag keeps a part, Rotate and Flip turn it
with what's marked on it, Undo and Reset take that back (the copy it shows is
drawn off the window's thread, the last one asked for), and Save writes a
PNG that takes the original's place among the files, with what was written in
Modify Attachment and not saved (closed instead, that dialog comes back with
it; a ZIP password typed and not used yet opens it again on the new picture); one that's replaced
or not used goes at once, and copies made to upload that are two days old
go as BACKCORD starts (`uploads::tidy_all`). With Image Markup, in
Plugins, it's Crop and Draw, with the mosaic, boxes and arrows too.
A still picture of the chat, whose message can be answered, then has Draw and
Reply in its menu and in the viewer: the same dialog opens on its own file,
fetched at that click without the account (24 MB at most) into the temporary
folder and deleted as the dialog closes. Reply writes the picture among the
files waiting in the message's room and makes the next message a reply to it;
nothing is sent until the composer's Enter.

A still picture (PNG, JPEG or WebP; not one that moves) also has its size, 100%,
75%, 50% or 25% of its sides with the pixels that makes, and its format: as it
is, PNG, JPEG or WebP. Save writes it again off the window's thread
(`clips::shrink::rewritten`, upright and in sRGB, clear parts white in a JPEG)
into the temporary folder and the core puts it in its file's place, with its
description and its cover; the message waits for it meanwhile
(`Action::ZipStaged`, as for an encrypted ZIP). One that can't be written, or
that comes out larger than the room takes, leaves the file as it was and says
why. Paste Size (Plugins, off) opens the dialog by itself as a picture alone is
pasted; a paste is otherwise as it always was.

### Tables and answers gathered

Paste Tables and Answer Tray, in Plugins, both off until turned on, have
their bars right over the composer, the channel's and the one beside
(`composer::gathered_bars`).

Paste Tables (`table_paste.rs`): a spreadsheet or a browser puts cells on the
clipboard as lines with tabs between them. They're pasted as ever, and when
they make a table (two rows and two columns at least; not code that only
starts with tabs, nor with Paste as Plain Text, in a code block left open or
in a command's option) the bar offers Code Block, lined up with numbers on
the right, and Markdown Table, where Settings' Markdown tables is on: others
see that one as a table only where their app draws it. Either takes the place
of what was pasted, as one step Ctrl+Z takes back; the X, any other change to
the text or another conversation ends the offer.

Answer Tray (`answer_tray.rs`): Add to Answer Tray in a message's menu puts
it in its conversation's tray, up to 20, with a line for its answer; Enter
goes to the next. They drag by their grip (`widgets::sorted`, `Sorted::grip`).
Send makes one message: each quote (80 letters, one line, its spoilers
hidden, its mentions as plain names so it notifies nobody), the answer under
it, then what the composer holds. It goes through the composer's own Enter, so
Secret Guard, Undo Send and the rest ask as they do for what's typed. The tray
counts the whole message, and Send waits while it's over the limit, even with
Split Long Messages on, or a slowmode holds this account. What the chat covers
(a blocked person's message, Content Warning, Stream Proof) can't be gathered.
Trays aren't kept across a restart or an account change.

### Voice messages

Where this account may send voice messages, the composer has a microphone
button before the emoji's (`voice_note.rs`). It records from the
microphone chosen for calls (`backcord_core::recorder`): 48 kHz mono on a
thread of its own, encoded to Opus at 48 kbps as it comes, each 20 ms's
peak kept for the waveform, up to 20 minutes, when it stops by itself. In
the field's place, a red dot, how long it has gone, the level of the last
four seconds, Stop and Cancel show, moving ten times a second. Stopped,
the recording is written to `voice-message.ogg` in a folder of its own in
the system's temporary folder, as an Ogg Opus file (RFC 7845, a page a
second), with its waveform of up to 256 points, the loudest at 255. Shorter
than half a second, it goes. It waits there to play first, on the voice
messages' player (`Action::PlayRecording`, the item
`chat::recorded_item`), with its waveform filling as it plays, to delete,
or to send (`Action::SendVoiceMessage`), one message at a time as the
composer sends: not while another is sending, whose answer it used to take.
One that can't go yet, as while Discord reconnects, stays there, and a
notice says why (`AppState::voice_message_refusal`); see
[messages](../discord/messages.md). One made from a sound file is read from the disk as it's decoded
(`recorder::from_file`), never whole. A microphone that won't open says so
there instead, and holds up no other conversation's. Alt+R, Discord's Record Voice Message keybind, wherever the
keys are in the window (not over Settings), starts a recording where the
button shows, and stops the one going in the open conversation; a field
types nothing for Alt with a letter alone, outside macOS. Opening another
conversation stops the one going (`voice_note::moved_room`), which waits
in its own to go: its bar shows only there. So do closing the window to the
tray and App Lock shutting (`voice_note::out_of_sight`). One waiting in a conversation
that's gone makes way for the next. It's the account's it was recorded for:
as another is switched to, a recording going stops, and it waits aside with
that account's id (`voice_note::follow_account`), neither shown to the next
one nor sent as it, until the first is back in the same run. A sign-out
asked to delete the account's data (`AppState::sign_out_deletes`) deletes
it, and so does forgetting the account in Switch Accounts; a login found
gone doesn't.

A message of one's own is edited in its row (`edit.rs`), tinted with
Discord's edit tint: the text becomes a field of its own there, with the
emoji button beside it and "escape to cancel • enter to save" under it,
both links. The room's draft and a reply being written stay as they
were. One past Discord's limit isn't sent: a notice says so, and the field
keeps its text and the keys. Starting an edit gives the field the keys and scrolls the row into
view; Enter saves (the core asks whether to delete a message emptied
with no file or sticker), Escape cancels.

In a Discord channel, the edit's + (Add Attachments, always there where
files may go and fewer than ten are kept) opens the file dialog: the files
chosen join the edit as chips after the message's own, each with its X
(none if another message is edited by then), and go with it when it's
saved (`Action::AddEditFiles`, `Editing::added`), checked against the room's upload limit as a message's
files are; the message keeps the files it had unless they're taken off.
See [messages](../discord/messages.md) for what Discord is sent.

### Plugins for writing

Each a card in Settings → Plugins, Quick Reply and Message Click Actions on
until turned off and the rest off until turned on (`settings/pages/composing.rs`; the window's side is `composing.rs`):

- Quick Reply: Ctrl+Up and Ctrl+Down, wherever the window's keys go,
  pick the message to reply to, Up from the newest, lit as the reply's
  message always is and scrolled into view; Down past the newest lets go,
  as Escape does. With Shift they pick one of this account's to edit in
  its row.
- Message Click Actions: a double click on a message (not in the thread
  beside) replies to it, or edits it when it's this account's
  (`widgets::DoublePress`, which lets a link or a button have the click).
  While Backspace or Delete is held (heard only while the option is on), a
  click on one of this account's messages deletes it without asking
  (`Action::DeleteNow`). Both are switches in its dialog, on. Backspace
  held in a focused field still deletes text there.
- Reply Ping Control: whether a reply starts with its mention on: as
  usual (the reply bar's last choice), always or never, and two lists of
  Discord user IDs to always or never mention (never wins). It sets the
  reply bar's @ as a reply starts (`extras::reply_ping_for`), which
  still switches it for that reply.
- Silent Message Toggle: a bell beside the composer's emoji in a Discord
  channel; struck through and lit, the next message goes with
  SUPPRESS_NOTIFICATIONS (4096), as `@silent` sends it
  (`AppState::silent_send`). It rings again after a message unless its
  dialog's "Stay on after sending" is on.
- Text Replace: rules, a text or a regular expression (`$1` for its
  groups in the replacement) and what goes in its place, applied in order
  to a message and an edit before they go (`backcord_core::text_replace`,
  compiled once as they change). Its dialog lists, edits and removes them,
  up to 100, adds one (a pattern that doesn't compile says why), and
  tries them all on a text written there as it's typed.
- Blanks in Saved Replies: a switch in Custom Commands' gear
  (`settings/pages/saved_replies_page.rs`), which lists the saved texts, each
  opening to its name and its text over several lines. On, a word in braces
  in one, `Hi {who}, your order {number} is on its way`, is a blank to fill
  (`backcord_core::saved_replies`). Enter on `/name`, its Chat Button
  or its row under Saved Replies, last in the `/` list, puts the text in the
  composer with the first blank selected (`saved_replies.rs`): typing takes
  its place, Tab and Shift+Tab go round those left, and Enter with one left
  selects it and sends nothing. What follows the command fills them in order,
  `/ship Ann | 42`, which is how a notification's reply does it; one missing
  is said there. `{date}` and `{time}` (Discord's timestamps there),
  `{server}`, `{channel}`, `{me}` and `{name}` (whoever is replied to, or a
  DM's other person) fill themselves, and are blanks where nothing is known.
  Code has none, and braces a person writes themselves are text. A text with
  no blank goes at once from Enter or its button, and picked in the list
  waits for Enter; one with `{text}` alone takes what follows the command, as
  ever. A draft half filled still has its blanks after a restart, known by the
  saved text's words in it, and Schedule Message holds one back as Enter does.
  In `custom_commands` the list puts U+001B before a semicolon of the text
  and the `n` of a `\n` that isn't a new line, so what was written by hand
  before it reads as it did. The texts are kept as they are written, not encrypted, and go in a settings backup.
- Scheduled Messages: a calendar beside the composer in a Discord channel
  opens Schedule Message with the draft (which it then clears): the text,
  a delay (5 or 30 minutes, 1 or 3 hours, a day) or a day and a time,
  and Send silently. A delay, or the time of one edited, stays exact until
  it's typed over; a time typed that comes twice as summer time ends is the
  first still to come, and one skipped as it starts is an hour on. They're kept, encrypted for the login, in
  `discord-scheduled-messages.json` (`application/scheduled.rs`), off the
  window's thread (`cache::keep_scheduled_soon`; one scheduled before the
  queue could be read joins it by its id, `cache::change_scheduled_soon`),
  read off it too as Discord connects (`DiscordCommand::KeptScheduled`), and
  sent one by one as their time comes, checked every ten seconds, every
  second once one is near, only while the plug-in is on, in the room on
  screen or not (straight to Discord, as a notification's reply goes). One
  sent stays listed until Discord itself took it (`Event::SendEnded`, or
  the edit's answer when Message Burst joined it to the last message), on
  screen or not; one refused, or whose answer
  never came as the backend stopped, waits with those missed. One Discord
  may have all the same (no answer came, a part of it went, or BACKCORD
  closed while it was on its way) says there that it may have been sent
  already (`ScheduledMessage::maybe_sent`, kept as it goes); one Discord
  refused, as a message or as Message Burst's edit, doesn't. Those whose
  time passed while BACKCORD was closed aren't sent: on connecting it asks,
  each to Send or Discard, or Send All, Discard All or Later. Editing one
  that went meanwhile says it was already sent rather than queue it
  again. Cancel on one handed over takes it back while it waits for a
  connection or a slowmode, and says so when it's too late. Its dialog
  in Settings, and the Schedule dialog under its form, list those waiting
  with Edit and Cancel. Whom it mentions is settled as it's scheduled
  (`ScheduledMessage::wired`), as another room may show when it goes; one
  edited from another room keeps its mentions only if its text stays. Text
  only: no reply or files go with them. Of several BACKCORDs on one folder
  and account, the one holding `discord-scheduled-<account>.lock` has the
  queue (`cache::hold_scheduled`); another says so when asked to schedule or
  edit one, and takes the queue once that one closed. A queue that can't be
  read now isn't taken for empty: it's read again, 5 seconds later at the
  soonest. One that can't be written, as on a full disk, is said so and
  written again by a thread of its own, 5 seconds later and then ever less
  often, and as BACKCORD ends; it goes to its own login's files even after a
  switch to another account. A chat window never
  does.
- Message Preview: the draft over the composer as it'll show once sent
  (`Application::preview_text`): it goes through what sending changes
  (`Application::outgoing_body`, which a message, an edit, a post's first
  message and a forward's note all go out through) and back through what
  shows a message, so its mentions, times and emoji are a message's. An app
  command's option, and a `/` word while commands are listed for it, have none.

Three more, from `settings/pages/quick_tools.rs` (the window's side is
`quick_tools.rs`, the core's `backcord_core::quick_tools`):

- Quick Delete: Ctrl+Shift+Delete, wherever the window's keys go (a field
  hands it on), deletes this account's newest message in the open channel
  that may be deleted, at once and without asking (`Action::DeleteNow`);
  one still sending or failed is passed by. Keyboard Combos lists it while
  it's on. It's a key of the window, not one of [Keybinds](../keybinds.md),
  which are heard in every app.
- Send Timestamps: a calendar with a clock beside the composer in a Discord
  channel opens Insert a Timestamp: a date and a time on this computer's
  clock (now at first, and with Now), and Discord's seven styles, each
  shown as it will read, the long date and time chosen first. Insert puts
  `<t:SECONDS:STYLE>` at the caret; a date or a time that doesn't read
  says so and leaves Insert greyed. It shares Schedule Message's layer, as
  the two never open together. Times written in a message stay as written:
  only with its dialog's "Turn written times into timestamps with Alt+T"
  on does Alt+T turn the times in the draft (15:30, 3pm, 3:30 PM, 9 a.m.)
  into `<t:SECONDS:t>` for today, leaving what's in backticks, longer
  numbers and other timestamps alone (`quick_tools::times_to_timestamps`).

An address pasted over selected words links them, as `[words]` followed by
`(address)`
(`composer::linked_words`): not as plain text, in code, over an address or
over several lines.

In a window too short for all its rows, the list of suggestions shows those
round the lit one (`suggest::rows_shown`). Over the field typed in last
(`suggest.rs`), an `@` or `#` word suggests
the people, roles and channels the core finds, and a `:name` word of two
letters or more the emoji whose names hold it, a server's own first
(`backcord_core::emoji`, which looks through the servers' emoji where they are,
`Application::usable_emoji`, and copies the ones it offers alone; a custom one's
name typed whole in code stays as typed), and in the composer, once Chat's "Show stickers
in autocomplete results" is on (Discord's
`include_stickers_in_autocomplete`, off unless set, kept in the account's
settings), up to four stickers under "Stickers matching" the word, those
whose names start with it first (`Application::sticker_suggestions`): the
open server's, another server's with Nitro where external stickers are
allowed, and Discord's packs, Lottie ones left out. Taking a sticker sends
it at once and takes the word out of the draft
(`Action::SendSuggestedSticker`). A `<t:` word Discord's timestamp formats
("Time formats", or "Time formats for" the seconds typed after it): Short
and Long Time, Short and Long Date, Short and Long Date/Time and Relative
Time, each shown as it will read, for the seconds typed or now. Taking one
writes `<t:SECONDS:STYLE>`. Up and Down
light one, Tab, Enter or a click takes it, Escape closes them until the
word is left.

Apps' commands (`commands.rs`):
`/` in a Discord channel opens the list of the commands that fit it over
the composer (or says they're coming over bones of rows, or that none
match), each with its app's icon (or its letter, a slash for Discord's own) and name, and the lit one with what it
takes, eight rows in view and the rest a wheel away (only the rows near the
view are built; Up, Down, Page Up and Page Down scroll it to keep the lit
one in view, and the pointer lights the row it moves to). With nothing typed
it's in sections, the one read named over the list until the next one's name
pushes it up (`Places::pushing`; a jump brings even a short last one to the
top), and a rail of their icons
at its left follows it, each named in a tooltip, and goes to one at a click.
The list rises as it comes and goes as a menu does, its height eases
to its rows (`unroll::eases`), the lit row's ground and the rail's mark glide
to the next (`motion::thumb`), a scroll to a row or a section is smooth
(`glide_to`), and a new pill rises in. It's worked out once between two syncs
(`Listed`), however many commands there are. One taken, or its whole
name and a space typed, stands on the composer's own line (`command_line`,
laid out by the kit's `field::Inline`): the app's icon, its name, and a pill for each option, its name in a
darker part and its value, the field itself in the lighter pill of the one written, then "+N more" for the
optional ones; the line wraps when it's long, and is as tall as without a command while it fits. The focused
one's name and what it's for show over the composer, with the option's
values, or that none match where the app suggests them and has none. A command's name is cut to the line, a long value is cut short in its pill, and a
file's pill has an X that takes the file off. Tab and Shift+Tab move between the
pills, as do Left and Right past a value's ends (`field::Event::Past`), a click takes one (a file's opens the file dialog), Enter runs the
command (or asks for a file option's file), Escape closes the list (the
options to add too, with what was typed to find one: Enter then runs the
command) and then the command (at once where no list shows), the room's
draft showing again,
and Backspace in an empty option goes back to the one before, taking an
optional one off, and from the first puts the command's name back. Use Apps
in the +'s menu opens the App Launcher, as the Apps button does. What they show and do is the core's
(`application/slash.rs`): `AppState::draft` gives the query or the option's
text, which the command keeps itself, never among the rooms' drafts, and `Action::Send` runs the command.
The composer beside (a thread's, or Side by Side's) does all of it too, for its own room: the same
code is told which composer it serves (`Writing`), its actions go in
`Action::CommandBeside` and `Action::SendAside` runs its command, past Secret
Guard and Undo Send, which are for messages. Each composer keeps its own command
(`commands::Kept` the list and pills), files given to one's file option go to
that one's, and the list shows over the composer with the keys
(`suggest::turn_to`): going back to the other shows the one left open there. In
the narrow panel an app's name takes a quarter of a row at most, and the pills
wrap.

The expression picker (`picker/`): in a Discord
room the composer's GIF and sticker button (one for both: the GIFs, or
the stickers where there are no GIFs; lit and closing it while either
shows) and its emoji button open one panel of three tabs over them, on
the menus' frosted glass (`widgets::frost`) as the text formatting panel
is (498 by 486, less tall in a window too short for it; its left edge drags it wider, up to 8 px
right of the server rail or the window's edge, its grids following, the
width kept in `layout.json` as `picker_width`, and a double click puts it
back); elsewhere, and for the edit or a reaction,
the emoji alone at the reaction popup's size (408 by 432). The emoji tab
lists the Discord account's Favorites, its Frequently Used (for a
reaction, the emoji it reacts with most), each server's custom emoji
(those this account may not use here greyed with a lock), then Unicode's
categories; the rail jumps between them, a search lists the matches, the
foot names the emoji pointed at (or the rail's section, by its mark and
name), and each emoji's star keeps it among the
favourites as Discord's settings do, lit in a search's matches too; until
those settings come, a star says they're still loading and asks for them
again. A favourite kept in a skin tone or by another of its names is the
same one: its star takes out every such name (`emoji::same_favorite`), and
it shows once. Unicode's categories are headed in the window's language.
Discord's skin tone button beside the
search (a hand, "Select emoji skin tone") opens the six tones, the chosen
first; one chosen tones every Unicode emoji that has tones, in the grid
and as placed (`emoji::toned`), kept on this device in `layout.json`
as `skin_tone`. The GIFs tab is Discord's over Klipy:
a home of Favorites, Trending GIFs and the trending terms, a search a
quarter second after typing pauses, suggested terms under a search that
found few, the GIFs in a masonry of columns about 200 px wide; a click
sends one, Shift and a click puts it in the composer, its star ("Add to
Favorites", "Remove from Favorites") keeps it, Back goes home,
Escape goes home and then closes, and Ctrl+G closes. The files of a search's
and Trending's tiles stay in memory, never on the disk, up to 16 MiB, the one
used longest ago out first (core's `gif_files.rs`), so scrolling back or
opening it again downloads none twice; they go with the account, as App Lock
shuts and after an hour unused. With GIF Collections
on (`picker/gif_tags.rs`; `gif_collections` in `layout.json`, each a name
and its GIFs' addresses, compared without an attachment's signature, up to
100), chips over Favorites show one collection, or with Ctrl or Shift the
GIFs in several at once, or those in none (Untagged), and make, rename (the
search field takes the name: Enter keeps it, Escape leaves it) and delete
one; two rows of chips show and more scroll. The search finds a
collection's name too. A right click on a GIF, or its tag button, lists the
collections with a tick each, and New Tag; a message's GIF has the same
list, Tags, in its menu. A GIF put in one is starred, which the list
says; a name taken, empty or past the limit is refused with a line under the
chips; one no longer starred
keeps its collections and doesn't show. The one-line search
passes Ctrl+G on, and the window's keys hand it to `picker::gifs_key`
first. In Trending the search stays under the title, out of sight, so
typing still searches, and a search, which changes the header, asks for
the keys to stay in its field. The stickers tab lists Favorites,
Frequently Used, every server's own (the open server's first, the others in
the rail's order) and Discord's packs in 96 px tiles; the foot names the sticker pointed at, or
the collection on the rail. A click anywhere in the picker leaves the keys
with its search (a press nothing in it takes comes to the frame as
`Event::Pressed`), so typing goes on searching. The search leaves Up and
Down to the grid (`picker::step_key`): Down goes to its first tile, the
arrows from tile to tile (in the GIFs, down their own column), which is
ringed, scrolls into sight and is named at the foot, Enter picks it as a
click does, and Up from the top row, or typing, goes back to the search,
which has Left and Right while no tile is chosen. Tab goes among the
picker's controls, each ringed and told by its name: the tabs, the search,
the skin tones (open, Up and Down go through them), Super Reactions, the
rail, which is one stop with Up and Down among its sections (Enter jumps
there and keeps the keys), and, for the tile the arrows chose alone, its
star and its section's heading, which folds. A tile stays chosen when the
grid is laid out anew. Typing with a control held, or pressing its star,
goes back to the search (`picker::control_key`), and Escape does there what
it does in the search. An emoji search lists
the closest names first (the whole name, its start, a word's start, the
rest), those locked here last. The tabs share
`picker::kit`; each holds
its layout while it shows and lets go of it, and of the pictures it made,
when another shows or the picker closes, and the GIFs' and stickers'
pictures are asked of the core only for the tiles in sight and near it:
the GIFs' up to 600 px above and two screens below, those in sight first,
and those still on their way before what a scroll adds. The custom
emoji's pictures are the core's: as the emoji grid scrolls into other
rows (`emoji_reach`), those within three screens are asked for with
`Action::LoadPicturesFirst`, those in sight first, and the rest let go of
with `Action::KeepEmojiPictures`, which the root sends with every
picture the rest of the window shows (`Request::KeepEmoji`,
`App::pictures_shown`), so a status's or a profile's emoji stays, and
the one just picked for a status being written or a poll's answer;
those already asked for aren't asked for again. An animated custom emoji
plays in its grid cell, greyed or not, from the tab's own players, which
go with the cells that scroll out of the built rows and with the tab; the
rail and the foot show its still. Leaving
the tab lets go of them all the same way (the window going, with
`Action::UnloadEmojiPictures`, as no settle follows), and opening it starts
`Action::CacheEmojiPictures`.

Who else is typing shows just above the composer (`typing.rs`): three
dots under the avatars that rise in turn, drawn in their own widget at
each of the screen's frames while they show (`video::next_frame`, on the
clock all such loops share, `video::loop_time`), and "Sam is typing..." where the
messages' text starts, breathing between half and full
brightness under a veil of the chat's ground, drawn the same way. While
moving pictures don't play (`pictures::plays`) the dots stand level, the
words hold still, and neither asks for frames. Someone typing alone with a
custom typing indicator has their three emojis in the dots' place (`Emojis`),
16 px each, an animated one playing in the same part (`Animated::frames`), rising in a wave, swelling in a pulse or rocking for a ring, each a
little after the one before, and their word in the line ("Sam is yapping...",
`AppState::typing_styles`). Under a message of one's own that didn't go:
Discord's "Processing (2/5)..." while Discord gives its files their
places, then "Uploading 3 Files" with a bar and how many percent went
(`ChatMessage::upload`, told four times a second while it changes; the bar
runs from one to the next, `message/upload_bar.rs`), its pictures shown
from the person's own files at the size they'll have, as they still are once
Discord has them (core's `discord_text/own_pictures.rs`: its copy is
downloaded only once they left the view, or where it has another size), with
Cancel, which stops the upload (another channel opened doesn't); "Sending..." before either is known; "Not sent yet" while
the connection is down, "Goes after the message before it" behind one whose
files are going, "Not sent" with Send again and Delete (Retry and Cancel for
an app's command), as a message the last start left shows too; and Edit on a text that waits or
failed, which cancels it and puts it back in the composer
(`Action::TakeBack`); under an answer only this
account sees, "Only you can see this · Dismiss message".

Rows are built only near the view at heights worked out ahead; once built,
`Rows` measures them and the rows keep their real heights. While earlier
messages are read, the message at the view's top stays where it is as
rows change height, new messages come, or the oldest go; sending goes
back to the newest message.

### Spellcheck

The composer's fields (the channel's, the thread's beside it, a new
thread's or post's, and an edit's) check what's written, as Discord's text
areas do (`spelling.rs`, the core's `spelling`). A word a dictionary of the
languages chosen doesn't know gets a red wavy line under it, but the one the
caret is at the end of while the field has the keys, as it's still being
typed. Code, links, mentions, channels, custom emoji, timestamps,
`:emoji:`, words with digits and words written in capitals are never
checked; after an apostrophe (`dell'anno`, `c'è`) the word is checked
alone. The field finds the misspelled words again only as its text or the
speller changes (`field::Spelling`'s generation and the text's version,
`field::Reading`, which keeps its Markdown's runs too), and the speller asks
the dictionaries about a word once in 30 seconds, so a key has them asked about
the word it wrote and not the whole draft; a word added to Windows' dictionary
in another app counts from the next one. The answers are kept by a digest of
the word. Only the lines in view have their wavy lines worked out.

A right click puts the caret where it was (unless it's in the selection),
and the field's menu starts, for a misspelled word under the caret, with up
to five suggestions, each language's in turn, which replace it, and Add to Dictionary; a word added
offers Remove from Dictionary. Then come Cut, Copy, Paste, Paste as Plain
Text and Select All, and at the end Discord's Spellcheck checkbox and its
Languages submenu (English, Italian), which Settings › Messages also has.
Spellcheck is on unless turned off; unchosen, the languages are English,
and Italian too where the window is in Italian. They're kept in
`layout.json` as `spellcheck`, `spellcheck_languages` (`en-US`,
`it-IT`) and `learned_words`, the words added on this device, as Discord
keeps its own; nothing goes to Discord.

On Windows the system's spell checker answers (the Spell Checking API,
`ISpellChecker`, as Chromium and Discord's desktop app use there), for a
language Windows has one for. Elsewhere, or for a language Windows lacks,
Hunspell's dictionaries are read with `spellbook`: `en_US` and `it_IT`
`.aff` and `.dic` in the data folder's `dictionaries` folder, or the
system's (`/usr/share/hunspell`, `myspell`, under `XDG_DATA_DIRS`). A
language with neither marks nothing, and the submenu says "No dictionary on
this device". The speller is made a moment after the window opens, so the
first frame doesn't wait for it, or as the choice changes, and let go of when spellcheck is off.

### What a channel turns off

In a Discord server's channel, what its permissions turn off for this
account (`Application::disabled_in`: Attach Files, Embed Links, Use
External Stickers, and Attach Files with Send Voice Messages) is said in
Discord's words. Without Attach Files, the + says "Attachments are
disabled in this channel." (as the subtitle of the + menu's greyed Upload
a File, where the + opens a menu) and files chosen, pasted or dropped
don't wait, the notice saying the same. Without voice messages, the
microphone shows greyed, its tooltip "Voice messages are disabled in this
channel." Without Embed Links, a link written makes the line under the
composer say "Embeds are disabled in this channel." Another server's
sticker, locked in the picker where the channel turns them off, says
"External stickers are disabled in this channel." at the picker's foot
under the pointer. A DM turns nothing off.

### Dice

`/roll-dice` (`backcord_core::dice`), as Discord's new client offers it
among its built-in commands, rolls how many dice it's given (1 unless
given, up to 100) of how many sides (6 unless given, 2 to 1,000), as two
numbers or as `2d6`, and Enter sends an ordinary message saying what came
up, in the window's language: "I rolled 2 D6 and got **9**!", "I rolled a
D20 and got **4**!". An app's command of the same name, once its index
came, is that app's instead. The `/` list doesn't offer it.

### Built-in commands

Discord's built-in commands (`backcord_core::built_in`) are listed in the
`/` list after the apps', labelled "Built-In" with Discord's descriptions,
translated: `/shrug`, `/tableflip` and `/unflip` add their faces after
the message, `/me` sends it in italics, `/spoiler` hides it, `/tts`
sends it read aloud, and `/nick` changes this account's nickname in the
server, its result in the notice at the top. A click or Enter on one writes
its name and a space, and Enter then sends; an app's command of the same
name typed is the app's. What each sends, and when each is offered:
docs/discord/messages.md, "Built-in commands". The start-up screen's tips
include Discord's two about them.

### Translate before sending

With a translation service chosen in Settings' Language and Translate
before sending on, Enter shows the draft translated in a bar over the
composer first, and Enter again sends the translation; see [Translating
messages](timeline.md#translating-messages).

### Long messages

Discord takes 2,000 characters in a message, 4,000 with Nitro (not Nitro
Basic). With Plugins' Split Long Messages, on by default, a longer
message is sent as several (`backcord-core/src/split.rs`): each part cut at
a blank line, a line's end or a space in the second half of what fits, and
inside a word only when nothing else does; a mention, emoji or channel
(`<...>`) and a link are never cut, and a code block cut in two is closed
and opened again with its language. The reply goes with the first part, the
files with the last, and the composer clears once the last is sent. The
reply leaves the composer as the message goes, as Discord's does, so the
next message is a reply only if one is chosen again; it comes back if the
message couldn't be sent. A
channel's sends go to Discord one after another, in order.

Past the limit, the composer's counter opens where the message is cut
(`split_cuts.rs`): the text line by line, and over each message it goes as a
bar with its number and its characters. A bar is dragged from line to line,
goes a word at a time with its arrows, or is taken away; a click on a line
starts a message there; the rows glide to their places. No cut leaves a message
with nothing to say. Save hands them to the core (`Action::SplitAt`), which
keeps the last ones chosen, for that room and that very text alone: written on
since, the message is cut as above. As it's sent they're marks in the text
(`split::marked`), so they stay in their place while mentions and emoji are
put in Discord's form; a message still too long is cut again.

In a Discord channel or thread whose slowmode this account waits out
(`ChatRoom::slowmode`, the channel's `rate_limit_per_user` unless it holds
Bypass Slowmode, Manage Messages or Manage Channels, as Discord decides),
the composer's foot shows a clock and "Slowmode is enabled.", its tooltip
Discord's "Members can send one message every …". A message sent there
starts the countdown in its place (`m:ss`, which counts by itself each
second, `widgets::part_text`, as Send Queue's do at the foot and under each
message held, `composer::counting`; the window hears only once it's over), and Enter sends nothing until it ends, as Discord's
composer holds it; app commands aren't held. The countdown is the window's
(`Composer::slow_until`) and starts only for the channel's own composer. A
message that didn't go starts none: once Discord refuses it the countdown
ends, and once one Send Queue held is cancelled, with no other waiting
there, it ends when that one would have gone.

The composer's foot counts what's written at its right, as `12/2000`, its
place kept while nothing is, or an app's command is written, which counts
nothing, so the box doesn't move. From 200 characters
before the limit it's Discord's counter: the characters left, and past the limit how many too
many, in red when the feature is off (its tooltip says "Message is too
long"). Past the limit the + menu offers "Upload your message as a file".
With the feature off, Enter opens Discord's "Your message is too long."
with its length and the limit, Back and Upload as File (Enter), and a text
pasted past the limit goes as a file at once, as Discord's composer makes
it (Ctrl+Shift+V keeps it text, as a command's option does). As a file, the text is written to
`message.txt` in a folder of its own under the system's temporary folder
(`backcord-text-files`, where the next one written deletes those over a
day old, and BACKCORD as it starts those over two) and waits with the message's files; the
composer empties once it's staged.

### Secret Guard, Undo Send and Confirm Mass Mentions

Three plug-ins in Plugins › Writing and sending, each off until its card
turns it on, their settings behind its gear
(`settings/pages/sendguard_settings.rs`; the window's side is
`sendguard.rs`). What Enter sends from the channel's composer passes them
in this order, after the text is made (Fun Commands, the dice, Translate
before sending) and the limit is checked.

- Secret Guard looks in the text for what seems a secret
  (`backcord-core/src/sendguard_secrets.rs`): a Discord token (a user's or
  a bot's, whose first part must be an account's id in base64, and
  `mfa.` ones), a Discord webhook's address, the keys of AWS, GitHub,
  GitLab, Slack, Stripe, Google and `sk-` ones, a JSON Web Token, a
  private key's PEM header, a card number (13 to 19 digits, alone or in
  groups, with a start and a length a card network issues and Luhn's check
  digit, which keeps Discord's ids out) and a "password: ..." pair (also
  pwd, pass, secret, token, api key, with `:` or `=`) whose value has a
  digit, a symbol or mixed capitals. Its gear turns each kind off, adds
  regular expressions of one's own (parted by `;;`; one that can't be read
  is skipped) and chooses blocking over asking. Found, a question shows
  over the window (`Layer::Sendguard`) listing each with its middle hidden
  ("Discord token: MTIz•••89AB"), with Edit, which leaves the text in the
  composer, and Send Anyway; Enter doesn't answer it and Escape is Edit.
  Send Anyway sends only in the room it asked about: with another showing
  by then, nothing goes.
  Set to block, it only goes back. The thread's composer and an edit
  saved (unless its text didn't change) are asked the same way, and so
  are the message added in Forward To, as it's sent, and Schedule
  Message's text, as it's scheduled (the question shows over their
  dialogs, which stay open under Edit).
- Confirm Mass Mentions asks before a message with @everyone or @here
  outside code goes, in a Discord server's channel or a group DM
  (`Application::sendguard_mentions`): which it mentions, and how many
  people that would notify where known, the channel's members for
  @everyone and those online for @here. Where this account's roles don't
  give Mention Everyone in the channel it doesn't ask, unless "Ask
  everywhere" is on. "Ask for roles too" asks for a role the channel's
  suggestions offer, and says how many of the members BACKCORD already
  has for the room hold it (`MassRole`: the member list's and those found
  by name, by their role ids), "at least" that many while the list has
  fewer members than the room counts; Discord isn't asked. With a number
  written under it, only roles with more loaded members than that ask.
  Enter says yes. An edit isn't asked, as it notifies nobody.
- Undo Send holds the message (`application/sendguard_hold.rs`,
  `Action::Sendguard`): the core makes it as `Action::Send` would, so
  commands, Word Guard, the signature, the split into parts and the
  encryption have done their part, keeps the `Command::Send`s back and
  takes the text, the reply and the files out of the composer. A bar over
  the composer counts down ("Sending in 5…", a line a message) with Undo,
  which puts all three back (before anything written since; with more than
  ten files then, all stay and sending says the limit), and Send
  Now. The time is 3, 5 (as it starts) or 10 seconds, or one written, up
  to 120. The window wakes as the bar counts a second less and as the
  time ends (`sendguard::subscription`), and lets it go then, one message
  at a time; in a slowed channel it waits the slowmode out, or with Send
  Queue goes into the queue. Timed Messages' clock, lit when it was held,
  arms as it goes, however it goes (`Sendguard::went`).
  While it's held, its text is saved with the room's draft, before what's
  written since (`Application::sendguard_keep`), so BACKCORD ending without
  closing loses neither; its reply and its files are kept beside the draft
  (`Application::sendguard_beside`).
  What's held goes at once before another room shows
  (`Application::select_showing`) and as BACKCORD quits, which then waits
  until it has gone (`sendguard::leave`), at least a second and a half and
  at most 30 seconds; what's still on its way then, or refused, is saved as
  its room's draft, without its files, unless it's kept to show on the next
  start. Quit waits for any other message on its way too. Quitting again meanwhile changes
  nothing. One the backend refuses, or can't take
  as it stopped (`Application::backend_failed`), comes back to its room's
  composer under why. Switching accounts or signing out puts what's held
  back as its room's draft, saved (`sendguard_put_back`); its reply and
  files leave the window with the account, and are back with it when it's
  signed in again. The thread's composer holds the same
  way (`SendguardAct::HoldAside`), its bar in the thread's pane, and what
  it holds goes as the thread closes (`close_aside`) or another takes its
  place (`show_aside`). App commands, Plus
  Reacts, Sed Edit, Message Burst's edit, edits and Scheduled Messages
  aren't held.
- An edit on its way (`AppState::saving`) holds back only another save of the
  same message: messages go meanwhile. Written on before Discord answers, its
  field stays open with what was added. What Message Burst or Sed Edit made an
  edit of goes back in the composer if Discord refuses it.

### More plug-ins

Fourteen small plug-ins (`chat_extras.rs`, their switches and gears in
`settings/pages/chat_extras_page.rs`), each off until turned on in Plugins and
kept in `layout.json` as `mp1_on` and `mp1_text`, by key.

- **Double Send Guard** and **Wrong Channel Guard** ask over the window,
  with Secret Guard's Edit and Send Anyway (`sendguard::What::ChatExtras`), after
  its questions and before Undo Send holds: the first before the text last
  sent in the same chat goes again within its time (30 seconds unless
  written), the second before a message sent within its time (3 seconds)
  of another chat opening, naming the chat. Enter over either isn't yes. A
  message that goes ends the second's watch until the chat changes again.
- **Auto-Spoiler Uploads** marks files as they're attached, in the
  channel's composer or the thread's: pictures and videos, or every file;
  everywhere, in servers only, or in age-restricted channels only. The
  window watches the files of the next message grow as it takes in what
  changed (`chat_extras::on_sync`); a mark taken off stays off.
- **Sticker Preview**: a sticker picked for the composer waits in a bar
  over it, with Send and an X, and goes on Enter before any text written.
  It's let go of as another chat opens.
- **User Embeds**: `/embed title | description | colour | link` in a
  Discord chat sends the link of a web embed generator (its address is in
  the gear) after the empty spoilers past which Discord's client shows no
  text. Discord fetches the link; BACKCORD asks the generator nothing.
- **Animated Messages**: `/typewriter text`, `/eyes [text]` and
  `/animate one | two | three` send their first frame and then edit the
  message a frame a step (`Action::EditBody`, which opens no edit field),
  every second unless written, 30 frames at most, until the last frame,
  another chat or three minutes.
- **Collapse Repeated Messages** draws a message as one faded line when it
  has only text, the same (but for case) as the message before it from the
  same person within its time (120 seconds); a click shows it.
- **Hide Embed Links** leaves out of a message's text each link written as
  its own address that one of its embeds shows, with "Link hidden: click to
  show" under it, which lists them. **Zalgo Filter** keeps at most two
  combining marks (or the number written, 0 to 10) after each letter. Both
  change the text as it's laid out (`chat_extras::lay`), never the message.
- **Sticker Size** shows stickers in chat at 64, 96, 128 or 240 pixels
  instead of Discord's 160.
- **Hide Unusable Expressions** leaves the emoji and stickers this account
  can't send out of the pickers, and **Hidden Emoji** those in its list
  (emoji, their names, a server's emoji by name).
- **Reply from Search** adds Reply beside Jump on a search result: the
  result's chat opens on the message, and the reply starts once it's there.
- **Save Tenor GIFs as GIFs**: Save on a GIF from Tenor asks where to put
  its `.gif` (Tenor's `AAAAC` form of the same id) and downloads that from
  Tenor, with no Discord token, instead of the video.

## Apps' forms and commands

An app's form (`bot_modal.rs`) shows over
the dimmed window: its title, then its parts in order (Markdown to read,
its mentions, times and emoji shown as a message's, a line or a paragraph to write, a select menu with its dropdown, radio
buttons, checkboxes, a checkbox of its own, files to upload with Choose
files and each file's Remove, or a note for a part BACKCORD can't fill),
why it failed, and Cancel and Submit ("Submitting…" while Discord
answers). Escape, Cancel or a click outside closes it. What it holds is
the core's; the window keeps only the paragraphs' editors and the text to
read laid out, and lets go of them as it closes.

A message's menu has Apps after Pin message where the room's apps have
message commands: a submenu of them by name with their app's under it,
the chosen one run on the message. The menu asks for the room's command
index as it opens, and is built again with its Apps once the index comes.
