# Server and channel settings

## Server settings

A Discord server's settings (`server_settings/`) open from the server's
menu (Server settings): on
the settings frame (`sheet.rs`), a card over the window dimmed by 70%,
48 px in from its edges, the pages this account may change down its left
on the sidebar's ground, headed by the server's name and grouped under
Expression, People and Moderation as Discord's are, with Delete Server
after a line for its owner; the open page on the right, at most 660 px
wide, with the round close button and ESC at its top right. What each page
holds, what this account may do there and what saving sends are the
core's (`ServerSettings`); the screen keeps only its own (an open
dropdown, the description's field, the bar's shake) and lets go of it,
and of the pages' pictures, when they close. Once a page's draft differs
from what Discord has, the form kit's `Unsaved` bar floats over its foot
with Reset and Save Changes; leaving the page or the settings then shakes
it red instead, as Discord's does. Escape closes an open dropdown, then a
dialog over the page, then the settings.

- Server Profile (`profile.rs`): the name, the icon with Change and
  Remove (the file dialog, then the core reads it), and the description
  with what's left of its 300 characters.
- Server Tag (`server_tag.rs`), on a server whose boosts unlock one:
  Discord's words, Enable Server Tag, and while it's on the tag's chip
  as members will wear it, Choose Name's field, Choose Badge's dropdown,
  and Choose Color's 13 two-colour swatches, the chosen one ticked and
  each named in its tip.
- Engagement: the system messages' channel and its four switches, which
  wait for a channel; the default notifications; the inactive channel and
  its timeout, which waits for one; Server Widget's switch and invite
  channel.
- Boost Perks: the server's level, the progress bar's switch, the
  banner and invite background at 16 by 9, each with the level that
  unlocks it, and Invite URL: `discord.gg/` beside the code's field, its
  uses, and Remove Custom Invite Link, or "Unlocks at Level 3".
- Roles (`roles/`: the list, the editor and its members' tab each a
  file): @everyone's card,
  the search with Create Role, and the roles in their order with how many
  hold each, Edit (View for a locked one) and More (Move Up, Move Down,
  Duplicate Role, Delete). A role at or above this account's highest is
  locked, with Discord's words why under its lock; the others move by
  dragging their handle or from More. Edit opens the editor: Back, the
  role's name, a notice for a locked or managed role, and the Display
  (name, Role Style's Solid, Gradient and Holographic tiles with a
  gradient's Primary and Secondary Color, colour swatches and a custom
  hex, the "Wumpus" preview, the icon, hoist and mention switches),
  Permissions (searchable, a permission this account lacks or would lose
  locked with why, Discord's dangerous-permissions warning over it), Links
  (the Linked Roles requirements in their groups, Clear all) and Manage Members (search, Add Members,
  remove) tabs. Delete Role's and Remove member's question, and Add
  members (search, up to 30 ticked), open over the settings; Escape closes
  the More menu, then them. What may change is the core's `RoleRules`.
- Members (`people.rs`): the search,
  sent once the typing has stopped for 300 ms (a timer task numbered by
  the typing, so only the last one's ending searches; Enter at once), the
  order, and the columns' headings sharing the row as Discord's grow, Join
  Method only with Manage Server. The members on the page are rows of
  56 px, only those in view built and their pictures asked for: the
  avatar, the name in its highest coloured role's colour, the username,
  Member Since and Joined Discord as Discord words them, the join method,
  the first role as a chip with "+N", and Discord's signals (unusual DMs,
  timed out with what's left, spam, quarantined) as icons with tips. A
  click opens the member's profile over the settings, More Options and a
  right click their menu; Escape closes either before the settings, and
  the composer under them doesn't take the keys back. Over the headings,
  the filters as dropdowns (`selection.rs`): Member Since and Joined
  Discord one time each, Join Method, Roles and Signals ticking several
  and staying open while ticked, and Clear; a box begins each row and the
  headings, and with members selected a bar over the headings holds how
  many and Discord's actions, each opening its dialog over the settings,
  as Select by List's and Prune's do; Escape closes them first. What the last
  action came to shows over the list. The footer: the page size, how many
  in all, and the pager.
- Invites: Pause or Enable Invites (Security Actions: how long, invites,
  DMs, Save once changed), Create Invite Link (the invite dialog), and
  the invites with their inviter, code, uses, a countdown read each
  second as it's drawn, and roles; dimmed while paused, the X under
  the pointer revokes.
- Safety Setup (`moderation.rs`): the verification levels and content
  filters as the kit's radio `options`, in Discord's colours, and those a
  Community server can't choose in Discord's words why; the switch
  requiring 2FA for moderators, locked with why unless its owner has 2FA,
  with Discord's note; Activity Alerts' switch, locked until they have a
  channel, over the channel's dropdown. Each choice goes to Discord as
  it's made.
- Audit Log: filters by user and action, the rows in bordered cards (who
  did what in bold, when on the chosen clock, an arrow for a row with
  lines), an open row's numbered lines in its kind's colour; Load More,
  and older entries loading at the list's end; empty and failed states.
- Bans: the search, the bans a page at a time with the pager, No Bans, and
  a ban's dialog with its reason and Revoke Ban.
- Emoji (`expressions.rs`): Discord's
  words with the slots, Upload Emoji while one is free (the file dialog,
  then the core reads it), and the two tables, newest first, under their
  headings with the slots left, or No Emoji. The list is rows of 52 px,
  only those in view built and their pictures asked for: the emoji, its
  name (a field this account may change, its ground showing under the
  pointer or while it has the keys, the name going to Discord on Enter, a
  click beside it, once another row's is written, or as another page,
  Upload, Delete or closing the settings is chosen), who uploaded it, and
  Delete under the pointer. Upload Emoji's dialog is Emoji Studio: the picture in a 192 px
  square that a drag moves (`widgets::Pan`), Zoom out, a slider and Zoom in,
  Rotate and Flip, then the emoji at chat's large and reaction sizes over
  the name, its field taking the keys. What it holds is the core's
  `EmojiUpload` (the `Framing` and the picture's source, see
  [Discord server settings](../discord/server-settings.md#emoji)).
- Stickers: Discord's four cards (Free Slots, then Levels 1 to 3, a lock
  and the boosts it takes on one the server hasn't reached) with their
  tiles wrapping 140 px apiece, Edit and Delete in a tile's corner under
  the pointer, and Upload Sticker where the next one goes. The sticker
  form: the preview, Browse for a new one's file, the related emoji, name
  and description, Upload or Update.
- Webhooks (`webhooks.rs`), under Apps as Integrations, its parts as
  tabs over the page (Webhooks, Channels Followed, and Bots and Apps once
  the server has an app). Webhooks: Discord's words, New Webhook, and a
  card for each with its name and when and by whom it was made; a click
  opens it with its name, its channel as a dropdown, Copy Webhook URL
  (onto the clipboard), Delete Webhook and Save Changes. Delete asks
  Discord's question first. Channels Followed: a card for each followed
  announcement channel, its server and name over "Posting to #channel",
  with Unfollow, which asks first. Bots and Apps: a card for each app with
  its icon (asked for while the tab shows), name and who added it when,
  opening to its granted permissions, scopes, Command Permissions (with
  Manage Roles: the app's own row and a row per command, "Has Overrides"
  on those with any, a search, a locked one dimmed with Discord's words why)
  and Remove App, whose question opens over the settings. A row opens Modify
  Command Permissions over the settings (Required Permissions, Role &
  Member Overrides and Channel Overrides with Allow, Deny, Remove and the
  Add pickers, Cancel and Save), the picker and Discord's refusal of a
  save that would lock this account out over it; Escape closes the
  topmost first (`webhooks.rs`, `command_permissions.rs`).
- Member Applications (`applications.rs`): Pending, Approved and
  Rejected as buttons, each application a card with who applied and when,
  opening to the answers, Approve and Reject on a pending one, and
  Discord's words for an empty tab.
- Soundboard (`soundboard.rs`): Discord's words, Upload Sound, and a row
  per sound with its emoji, name, who added it, and Edit and Delete for
  one this account may change; Upload a Sound's and Edit Sound's form
  over the settings (Browse opens the system's dialog for MP3 and Ogg
  files, Sound Volume is the kit's slider), and Delete's question.
- Community (`community.rs`), under Community: Enable Community's intro
  and its three-step form over the settings, boxes ticked by the server
  already shown ticked and locked, Next waiting for the step; or
  Community Overview's channels and language, with Disable Community and
  its question. Onboarding: its switch, the default channels as a
  dropdown ticking several and staying open while ticked, and the
  questions as cards, the open one with its switches and answers. Welcome
  Screen: its switch, description, and up to five channel cards with
  Move Up, Move Down and Remove Channel, and Add a Channel.
- Official Messages, under Apps on a verified server with Manage Server:
  a preview of an official message, the colour (Default, swatches or six
  hex digits) saved by the bar with the guild's `official_message_color`.
  Marking messages as official is not offered: Discord's call for it
  isn't documented.
- Server Template, after Boost Perks: what templates copy, the link with
  Copy (onto the clipboard), Generate, Sync and Delete Template, Delete's
  question over the settings.
- Delete Server and Transfer Ownership (`ownership.rs`): Discord's
  question with the server's (and the new owner's) name in bold. Delete
  Server asks for the server's name without two-factor authentication;
  Transfer Ownership, from a member's menu on Members, shows both owners'
  avatars, a Verified server's warning and the acknowledgement, then the
  code Discord emailed with Resend. A dialog's field takes the keys when it
  shows, and Escape or a click beside it closes it unless Discord is
  answering.

## Channel settings

A Discord channel's or category's settings (`channel_settings.rs`) open
from Edit channel (or Edit
category) in its menu; a category's heading in the sidebar opens its menu
on a right click. They sit on the same settings frame: the channel's name
in capitals (a text channel's with its `#`) over Overview and Permissions,
and Delete Channel (or Category) in red after a line where the channel's
menu offers it, which closes them and asks. What they hold and may change
is the core's (`ChannelSettingsScreen`); the screen keeps only the bar's
shake, whether Add's search has had the keys, and the sidebar's pages and
Delete as they were while Discord was last online (the core names no page
while it's away, and the sidebar stays as it was), takes the keys from the
composer as it opens and gives them back when it closes. The form kit's
`Unsaved` bar saves the page's draft, and leaving the page or the
settings with changes shakes it. Escape closes an open list, then Add,
then the question, then the settings.

- Overview: the name, and for a text channel the topic, slowmode stepped
  through Discord's intervals with the arrows either side of it, Hide
  After Inactivity's four choices with Discord's note, and the
  Age-Restricted Channel switch.
- Permissions (the page fills the frame and scrolls its own list): the
  notice of whether a channel's permissions follow its category, with
  Sync Now when they don't; Private Channel (or Category), which takes
  View Channel (and a voice channel's Connect) from @everyone, locked
  with why when this account lacks them; and under Advanced Permissions
  the roles and members with an overwrite, 180 px wide with Add, beside
  the chosen one's permissions in Discord's groups, each a `tri_line`
  (denied, left to the roles, or allowed; locked with Discord's words
  where this account lacks it), then Remove for any but @everyone.
- Invites (a channel's, with Manage Channels): Discord's note, then the
  server Invites page's headings and rows, each revoked by its X;
  Loading... until they come.
- Integrations (a text channel's, with Manage Webhooks): the server
  settings' Webhooks page (`server_settings/webhooks.rs`'s `Hooks`) for
  the channel's own webhooks, with its delete question over the page;
  Escape cancels that first.
- Over the page: Delete Permission Settings, Sync permissions? and
  Discord's refusal to deny a permission to the account's own roles, and
  Add, its search taking the keys, listing the roles without an overwrite
  that match and the members Discord finds, one chosen added at once.
