# Forums and threads

## Forums

A Discord forum shows in place of a channel's messages and composer
(`forum.rs`): a search of its posts'
titles in the header's search box (`search::search_field`, its Clear
showing the posts again) and New Post; under them Sort & View, a
`Popover` menu of Sort by (Recent Activity, Creation Date), View as
(List, Gallery) and, where the forum has tags, Tag matching (any chosen
or all), the forum's tags as pills that show only the posts with
those lit (`filter_row`), Clear, and Edit Tags where the core says this
account may (`Application::may_edit_forum_tags`); then its posts as cards (tags, title with NEW, who
wrote the first message and how it starts, its custom emoji as pictures,
the top reaction or the
forum's own, replies, how long ago, the first picture), or in a gallery
as 260 px tiles in rows that wrap (`post_tile`), the active ones
first and older ones a page at a time as the list nears its end, or by
Show more where it is too short to scroll or first messages failed to
come. Only the cards near the view are built (`card_rows`); a gallery, whose
rows depend on its width, shows as many tiles as asked for their first
messages (`ForumView::shown`) and more as it nears its end. A search that
failed has Try again. The core sorts and filters them (`ForumView`'s `sort`, `gallery`, `tags` and
`match_all`), so the cards only follow `ForumPosts`. Edit Tags
(`tags_editor_view`) shows in the list's place, as New Post does: a row
for each tag with its emoji, which opens the emoji picker
(`Target::ForumTag`), a field for its emoji (only an emoji pasted
takes, and taking a character away clears it), its name, the
Moderated box and Delete; Add Tag, and Save. Channel settings' Overview of
a forum has the same fields (`tags_fields`) under its Edit Tags; the core
keeps the one open there apart (`AppState::forum_tags_editor`). The custom emoji pictures
of the forum's tags are kept with the cards' (`forum_pictures`). A click
opens a post beside the forum, Shift and a click in its place. New Post
shows the form in the list's place (`new_post_view`): the title, tags from
a menu of up to five (a long one scrolls), the forum's post guidelines folding away, and the
first message with files in a `thread::SideComposer`; Post makes it and
opens it beside, and closing with something written asks first. The cards
are built again only when what they show changed, and go as the forum
closes. The posts are gathered and sorted only when something they're made
from changed (`Application::forum_seen`: the forum on screen, its server,
the people's names there, the content filters), or a minute went by. Only
the pictures of the cards within a window's height of the view are asked
for, those further on as the list scrolls (`Scrolled::Forum`); a gallery's,
for its tiles built.

A post opened in place has its bar under the header (`post_bar_view`):
React to post, opening the picker under itself for the post's first
message once that has loaded, then at the right Follow or Following,
which joins or leaves it where the core says it may
(`Application::thread_followed`), and a button that copies its link.
What the bar shows is kept as the window syncs (`Post::bar`): a room
that isn't a post costs one look, and a post changes it in place. A lock,
or an age or spoiler gate, shows without it.

## Threads

A thread opens beside its channel (`thread.rs`), 420 px wide until its
edge is dragged (`widgets::Splitter`)
to between 320 and 800 px, never more than leaves the chat 420 px; the
width is kept in `layout.json` as it's let go, and a double click on the
edge puts it back. Where the conversation is under 520 px wide (a small
window or a large zoom), it covers the whole chat instead, as search's
results do (`conversation::side_alone`). It opens: from a
message's thread chip (its name, how many messages, a chevron), View
Thread in its menu, or a listed thread opened with Shift. Its head is the
thread's icon and name, More (the thread's own menu: Leave thread, Mute
thread and Notification settings, Copy link and the rest, as the
sidebar's), Open in full view and Close. A thread's notification levels
have no default row: `place_menus::Notify` checks the one that applies. Closing and locking it are
in that menu too where the core offers them, and over a locked thread's
composer, beside or in place, Discord's notice says so
(`composer::thread_notice`), with Open or Unlock for a moderator; where
this account may not write, the locked bar says it instead. Its
messages are the channel's timeline's rows numbered from
`timeline::ASIDE`, so a message's look, menu, hover bar (two quick
reactions here), spoilers and selection work the same on either side;
selecting stays on one side. It loads earlier messages as its top comes
into view, tells the core which of its messages show, and its composer
(`thread::SideComposer`) has its own draft, reply bar (rising in as the
channel's does), files, apps' commands (`/`, writing.md) and Send.
A quote clicked there shows its message there, at the view's top and tinted
(`thread::jump_quoted`, `Aside::lit`, apart from the channel's tint and its
way back to a reply); one not loaded opens the thread in full view
around it, or is said to be gone once the whole thread is loaded. A
`backcord:jump/` link to a message loaded only there does the same
(`jump_beside`). The message read there stays in place, or the next one once
it's deleted, and whatever is sent there brings its end back into view.
Closing it, or the core letting go of it, drops its rows.
[Side by Side](../split-chat.md) keeps a whole channel or DM in the same
place, with the same rows and composer.

Keys nothing took (`composer::type_anywhere`) go on the end of the
composer written in last, the
thread's from when it opens or the channel's, which then has the keys:
text, Space, Backspace and Delete, without Ctrl; Tab only gives it the
keys, and Enter doesn't send. Not under a card, a popup, the picker or a
full view, nor while the talk key is held in a call; while stepping
through the messages only a letter or digit leaves them. Escape that
nothing took cancels, in Discord's order, the search, an edit, the
channel's reply, then the thread's reply or the New Thread form.

Create Thread, in a message's menu or the composer's + menu, opens the
New Thread form beside the channel: the message it starts from as a
found card
(`found::Found`), the thread's name (the message's text by default), the
Private Thread switch where the server allows one, and the first
message's composer, Create Thread sending both. Leaving it with something
written asks first (`thread::leave_question`). While Discord makes the
thread the form stays, out of sight, if another room shows
(`Application::thread_started`): the first message then waits as the new
thread's draft, or, refused, as the channel's again, rather than being lost
with the form as it used to be.

A reply that continues a long chain of replies (four or more with it,
followed back through the messages loaded:
`Application::thread_suggestion`) shows Discord's "Want to make it easier
to follow this chain of N replies?" over the reply bar, where a thread
could start from the message replied to; its Create Thread drops the reply
and opens the New Thread form from that message. Discord keeps its own
count out of its strings, so the four is BACKCORD's.
