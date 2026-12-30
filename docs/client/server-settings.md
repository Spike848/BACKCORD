# Server and channel settings

## Server settings

A Discord server's settings (`server_settings/`) open from the server's
menu (Server settings): on
the settings frame (`sheet.rs`), a layer over the whole window, the pages
this account may change down its left on the sidebar's ground, 264 px
wide, headed by the server's name, a line before each of Discord's groups
(Expression, People, Apps and Moderation under their headings), App
Directory under Apps, which closes the settings and opens there, with
Delete Server under Server Template for its owner; the open page beside
them, at most 660 px wide, with the round close button and ESC at its
right. A wide window's spare room is shared between the two sides, and a
page's name too long for the column ends in "…". What each page
holds, what this account may do there and what saving sends are the
core's (`ServerSettings`); the screen keeps only its own (an open
dropdown, the description's field, the bar's shake) and lets go of it,
and of the pages' pictures, when they close. Once a page's draft differs
from what Discord has, the form kit's `Unsaved` bar floats over its foot
with Reset and Save Changes; leaving the page or the settings then shakes
it red instead, as Discord's does. Escape closes an open dropdown, then a
dialog over the page, then the settings; AutoMod's, a sticker's or a
sound's form with something unsaved stays the first time, saying so. When
the connection stops with a change on its way, the page or the dialog over
it says so and keeps what was written, to be sent again. A click beside a
sound's, a sticker's or a command's form with something changed does
nothing. A page or list Discord didn't send says why with Try Again
(`unsent`), or in one line where it has other things on it
(`unsent_line`), never the words for an empty one.

- Server Profile (`profile.rs`): the name, the icon with Change and
  Remove (the file dialog, then the core reads it), the banner's colour
  (the icon's own or one of Discord's nine, the chosen one in a ring),
  five traits, each field with a button at its start that opens the emoji
  picker and shows its emoji, and an X at its end that clears both, the
  description with what's left of its 300 characters, and Private Profile
  beside the card strangers then see. In a window over 1024 px wide the
  profile as others see it stands beside them, following the draft, with
  the server's tick and tag; its icon changes with a click too. Discord's
  banner fades from a point under it, which iced has no gradient for, so
  it fades downwards.
- Server Tag (`server_tag.rs`), on a server whose boosts unlock one:
  Discord's words, Enable Server Tag, and faint until it's on: Choose
  Name's large field with the badge before its letters, and a warning
  once other letters would take the tag off members; Choose Badge's grid,
  the packs' badges the server hasn't folded under it with Unlock with
  Boosting; and Choose Color's tiles, the chosen badge in each of
  Discord's 13 pairs, in its own colours, and in any two from an
  eyedropper's card with a pad and a code for each. Beside them, or under
  them in a narrow window, the tag in a sample chat, and on this account
  with Adopt Tag. The badges are the client's own drawings
  (`tag_badges.rs` in the kit); Discord's picture shows in the previews
  while the draft's badge is the one saved.
- Engagement, its parts 40 px from the lines between them: the four
  system messages' switches, which wait for a channel, over their channel;
  the default notifications; the inactive channel beside its timeout,
  which waits for one; Server Widget's switch and, while it's on, its
  invite channel (text or voice), the server's id, the JSON address and
  the HTML that embeds it, each with a Copy, and what the widget looks
  like. A dropdown's channels carry the sidebar's icons.
- Boost Perks: the progress bar's switch beside what the bar looks like,
  the banner and invite background beside their words, and the Custom
  Invite Link's card: `discord.gg/` in the code's field, its uses, Remove
  Custom Invite Link, and the link it makes. Each perk says "Unlocked" or
  the level that unlocks it; a locked one has Unlock with Boosting, which
  closes these settings and opens User Settings' Server Boost. A picture's
  box changes it with a click, with Remove under it, and an empty one is in
  Discord's boosting colours, or grey while locked.
- Roles (`roles/`: the list, the editor and its members' tab each a
  file): @everyone's card,
  the search with Create Role, and the roles in their order with how many
  hold each (which opens them), Edit (View for a locked one) and More, also
  on a right click (Duplicate Role, View Server As Role, Copy Role ID, which
  says Copied! before the menu closes, Move
  Up, Move Down, Delete); without roles, what they're for and Create Role.
  A role at or above this account's highest is
  locked, with Discord's words why under its lock; the others move by
  dragging their handle, which shows under the pointer, or from More. A row is 61 px with a line under it,
  its mark the role's icon, or a shield in the role's colour. Only the rows
  in view and a little beyond are built, here and beside the editor
  (`near_end.rs`, which sends a message as the list nears their end), with
  the one being dragged and the one whose menu is open wherever they are, so
  a role is dragged past them all the same. The two lists of powerful and
  unused roles are worked out again only once a role or the server changed
  (`KeptReport`). Edit opens the
  editor beside every role, or alone under Back where the page is under
  560 px wide (Back and Create Role over them, each with its
  colour's dot and its lock, @everyone last), the two scrolling apart: the
  role's name, a notice for a locked or managed role, and the Display
  (name, Role Style's Solid, Gradient and Holographic tiles, each a small
  message in that style, with a gradient's Primary and Secondary Color,
  colour swatches, a pad and a custom hex, which applies as soon as it's
  whole, the icon with Choose Image and
  Choose Emoji (the emoji picker, `Target::RoleIcon`), the "Wumpus"
  preview on four grounds, hoist and mention switches, View Server As
  Role),
  Permissions (searchable, a permission this account lacks or would lose
  locked with why, Discord's dangerous-permissions warning over it), Links
  (the Linked Roles requirements in their groups, Clear all) and Manage Members (search, among
  all its holders for a role with more than are listed, Add Members,
  remove, the others staying listed while Discord takes it, and the list and
  count going back when it refuses) tabs. Delete Role's and Remove member's question, and Add
  members (search, up to 30 ticked), open over the settings; Escape closes
  the More menu, then them. What may change is the core's `RoleRules`.
- Members (`people.rs`): the search,
  sent once the typing has stopped for 300 ms (a timer task numbered by
  the typing, so only the last one's ending searches; Enter at once) with
  its glass and X, Sort's menu of the orders, Select by List and Prune on
  one line over a table in a card, whose columns' headings share the row as
  Discord's grow, Join Method only with Manage Server; the page is as wide
  as Server Profile's. The members on the page are rows of
  56 px, only those in view built and their pictures asked for: the
  avatar, the name in its highest coloured role's colour, the username,
  Member Since and Joined Discord as Discord words them (the date in a
  tip, in the accent while the list goes by it), the join method, the first
  role as a chip with "+N" opening the list of them, a + under the pointer
  with Manage Roles (`mod_view::add_role_menu`), Discord's signals (unusual
  DMs, timed out with what's left, spam, quarantined) as icons with tips,
  and round View Profile and More Options buttons, View Profile where the
  page is at least 800 px. A click opens the member's profile over the settings, More Options and a
  right click their menu; Escape closes either before the settings, and
  the composer under them doesn't take the keys back. The headings open
  the filters (`selection.rs`): Member Since and Joined Discord one time
  each as radio buttons, with Manage Server, as Join Method; Roles (with a
  search, each by its dot) and Signals ticking several and staying open
  while ticked; Clear takes them all away. A box begins each row and the
  headings, and with members selected a bar under the list holds how many,
  Clear selection, Edit Roles, Ban Members and, behind More Options,
  Timeout, Remove Timeout while one of them is timed out, and Kick, each
  opening its dialog over the settings, as Select by List's and Prune's do;
  Escape closes them first. What the last action came to shows over the
  list, with those Discord refused still selected, and a list with none its drawing and Discord's words. The footer:
  the page size, how many in all, and the pages by number, seven at most,
  those past what Discord sent waiting their turn; another page, size,
  order or search starts at the list's top.
- Access (`server_settings/access.rs`): how people join, to read; Server
  Rules, a switch over rows with a field each, dragged by their dots
  (`Reorder`), Add a Rule and examples; and Age-Restricted Server.
- Invites: Pause or Enable Invites (Security Actions: how long, invites,
  DMs, Save once changed), Create Invite Link (the invite dialog), chips
  for paused invites and DMs with the time left, and
  the invites in rows of 62 px over a line, with their inviter, code, uses
  and a countdown read each second as it's drawn, in the code's font,
  "Bypass Join Applications" on those that let people past them, and
  roles, "+N" listing them in its tip; at 80% while paused, the round X
  under the pointer revokes. Only the rows in view are built, and only their
  inviters' pictures asked for.
- Safety Setup (`moderation.rs`): the verification level and the content
  filter, each a card with the one chosen, whose Change opens the kit's
  radio `options` under it, in Discord's colours, those a Community
  server can't choose with Discord's words why; the switch requiring 2FA
  for moderators, locked with why unless its owner has 2FA, with Discord's
  note; the one leaving pruning to administrators, the owner's; Activity
  Alerts' switch, locked until they have a channel, over the channel's
  dropdown. A Community server's is a checklist instead, as Discord's:
  Raid Protection and CAPTCHA, DM and Spam Protection, AutoMod (which
  then has no row in the column) and Permissions, each with its icon on a
  round tinted ground, how much of it is on (AutoMod's once its rules come),
  and Edit, which opens that part under Back. There the verification level
  is a card with the one chosen in a pill, which opens them all in a dialog. What Discord keeps on for
  every Community server shows on and locked, and the risky
  permissions @everyone has are named under Permissions, with Edit Roles
  where Roles may be opened. Each choice goes to
  Discord as it's made.
- AutoMod (`automod.rs`): under Members and Content, a card for each kind
  of rule with what it does, in pills what a new one would do, and Set Up or
  Create, or for each rule with its switch and a More menu, a right click
  too; a press on a rule opens its form in its card's
  place, in numbered steps, with Cancel and Save Rule: each response is a
  card with its icon, its box and, while ticked, what else it asks (the
  timeout's list ends with the rule's own length when it's none of
  Discord's, and the timeout waits for Timeout Members, saying so); the
  regex patterns and the allowed words fold; the exempt roles, with their
  colours, and channels, with their kinds' icons, show as pills under their
  lists. Remove Rule asks
  first; Escape closes that, then the menu, then the form.
- Audit Log: filters by user, with their avatars, and by action, with its
  icon in its colour, each list with a search that takes the keys as it
  opens and whose first match Enter takes; the rows in bordered cards (who
  did what in bold, when on the chosen clock, an arrow for a row with
  lines, before the avatar an icon of what it was done to), the icon and an
  open row's line numbers in its kind's colour (`live`, `idle` or
  `danger`); Load More,
  and older entries loading as the list is scrolled to its end, which
  sends a message only as it nears the end of the rows built (`NearEnd`, as
  Members, Invites, Roles, Bans and Emoji do):
  those in view and a little beyond, at the heights they were measured at
  (`AuditList`); without entries, or without
  any the filters match, words for each; and why with Try Again for a page
  Discord refused, the first or an older one.
- Bans: the search, Copy List (Copy Loaded Bans while Discord has more), the
  bans a page at a time with the pager (only the rows in view built and
  their pictures asked for, another page starting at its top), No Bans, or
  that none matches, and a ban's dialog with its reason and Revoke Ban.
- Emoji (`expressions.rs`): Discord's
  words with the slots, Upload Emoji while one is free (the file dialog,
  then the core reads it), and the two tables, newest first, under their
  headings with the slots left and None in an empty one, or No Emoji for a
  server without any. The list is rows of 64 px,
  only those in view built and their pictures asked for: the emoji, its
  name (a field this account may change, its ground showing under the
  pointer or while it has the keys, the name going to Discord on Enter, a
  click beside it, once another row's is written, or as another page,
  Upload, Delete or closing the settings is chosen), who uploaded it, and
  Delete under the pointer; an unavailable one is dimmed, its tip saying
  why. For 6 seconds after a delete, here and on Stickers, a bar over the
  page's foot names what was deleted beside Undo (`deleted_bar`). Upload Emoji's dialog is Emoji Studio: the picture in a 192 px
  square that a drag moves (`widgets::Pan`), Zoom out, a slider and Zoom in,
  Rotate and Flip, then the emoji at chat's large and reaction sizes over
  the name, its field taking the keys. What it holds is the core's
  `EmojiUpload` (the `Framing` and the picture's source, see
  [Discord server settings](../discord/server-settings.md#emoji)).
- Stickers: Discord's four cards (Free Slots, then Levels 1 to 3, a lock
  and the boosts it takes on one the server hasn't reached) with their
  tiles wrapping 140 px apiece, a sticker's glyph standing in for a picture
  not here yet or that can't be shown, Edit and Delete in a tile's corner
  under the pointer, and Upload Sticker where the next one goes. The sticker
  form: the preview, Browse for a new one's file, the related emoji, name
  and description, Upload or Update.
- Webhooks (`webhooks.rs`), under Apps as Integrations: its first page has
  a row for Webhooks and one for Channels Followed, each with how many and
  opening its own page, whose heading leads back, over Bots and Apps.
  Webhooks: Discord's words, New Webhook, and a
  card for each, under the channel it posts in, with its avatar, its name
  and when and by whom it was made; a click opens it with its avatar (a
  press chooses a picture, Remove takes it away) beside its name and its
  channel's dropdown, Copy Webhook URL (as a secret, `copy_secret`), Delete Webhook and Save Changes (in a
  page under 480 px wide one under another, the buttons on as many lines
  as they take); with none, Create
  Webhook in the middle. Delete asks
  Discord's question first. Channels Followed: the same cards, each with
  its channel and server, opening to its name, where it posts and
  Unfollow, which asks first. Bots and Apps: a card for each app with
  its icon (asked for while the first page shows), name, who added it when
  and whether it has a bot and commands, with a search over more than four,
  opening on its own page to its granted and denied permissions in two
  columns, scopes, Command Permissions (with
  Manage Roles: the app's own row and a row per command, "Has Overrides"
  on those with any, a search, a locked one dimmed with Discord's words why)
  and Remove App, whose question opens over the settings. The empty lists
  have a drawing composed of the kit's icons (`roles::empty`). A row opens Modify
  Command Permissions over the settings (Required Permissions, Role &
  Member Overrides and Channel Overrides with Allow, Deny, Remove and the
  Add pickers, Cancel and Save), the picker and Discord's refusal of a
  save that would lock this account out over it; Escape closes the
  topmost first (`webhooks.rs`, `command_permissions.rs`).
- Member Applications (`applications.rs`): Pending, Rejected and Approved
  as tabs, a table of who applied (avatar, name, username) and when, or when
  it was reviewed, whose heading flips the order, with More Options opening
  their menu; the open application in a card beside it, or in its place
  under 800 px: who it's from, Approve and Reject, or what was decided, by
  whom, when and why, the answers, and since when they're on Discord; and
  Discord's words for an empty tab under a tick.
- Soundboard (`soundboard.rs`): Discord's words, Upload Sound while a
  slot is free, the slots left, and a table with a row per sound: its emoji
  (a custom one's picture), name, who uploaded it with their avatar, and
  Edit and Delete under the pointer for one this account may change; or No
  Sounds with Upload Sound under it; Upload a Sound's and Edit Sound's form
  over the settings (Browse opens the system's dialog for MP3 and Ogg
  files, Sound Volume is the kit's slider), and Delete's question. A new
  sound, webhook, role or template that Discord made without listing the
  rest after (asked for twice) shows as made, from Discord's own answer. A
  new webhook opens only when it was made here.
- Community (`community.rs`), after a line: Enable Community's intro (a
  picture made of the icons, the button and three cards) and its
  three-step form over the settings, its steps as bars, what the server
  has already under a green tick, Next waiting for the step; or Community
  Overview: a card of what to set up next until it's closed, then each
  channel and the language (with its flag) beside what it's for, the
  server's description, and Disable Community with its question. A list
  of channels marks each with its kind's icon here and on the pages
  below.
- Welcome Screen (`community/welcome.rs`): whether it's on, with Preview
  and Enable or Disable, over the screen edited in place: the server's
  icon and name, its description and up to five channels, each with its
  emoji's button, which opens the emoji picker, its words, its channel and
  Remove, dragged into order by its dots; and Add a Channel. Preview shows
  it over the settings as a member would get it.
- Onboarding (`community/onboarding.rs`): what it is with Get Started
  while nothing's set up; then its switch over its two parts, each with how
  it stands and Edit. Default Channels is a list to tick beside the
  channel list a new member gets. Customization Questions says how many
  public channels the setup reaches, then has the questions asked before
  joining and after, dragged by their dots while none is open; an open one
  has its words (with Discord's examples while it has none), its answers
  as cards, the one clicked with its fields, and its boxes. While
  Onboarding isn't on the parts go one after another, as a set-up's steps
  with Back and Next, over a checklist of what Discord wants first. Preview asks the questions one by one.
- Official Messages, under Expression on a verified server with Manage
  Server: the colour (Default, swatches or six hex digits) saved by the
  bar with the guild's `official_message_color`, over a preview of an
  official message.
  Marking messages as official is not offered: Discord's call for it
  isn't documented.
- Server Template, last: what templates copy, the link with
  Copy (onto the clipboard, then Copied!) in its box, whether it's up to date with the
  server, Generate, Sync (while it isn't) and Delete Template, Delete's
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
settings with changes shakes it; after two tries it says the next closes
the settings without them. Escape closes an open list, then Add,
then the question, then the settings.

- Overview: the name, and for a text channel the topic as an `area`,
  slowmode and Hide After Inactivity as dropdowns, and Content Visibility
  as the kit's radio `options` between them; for a forum what its posts
  start with (`forum_overview`), its default reaction from the emoji
  picker (`Target::PostReaction`), and its Edit Tags, which save on their
  own, and hold the settings open once if they're left unsaved; for a voice channel its
  sliders, video quality and region.
- Permissions (the page fills the frame and scrolls its own list): the
  notice of whether a channel's permissions follow its category, with
  Sync Now when they don't; Private Channel (or Category), which takes
  View Channel (and a voice channel's Connect) from @everyone, locked
  with why when this account lacks them; and under Advanced Permissions
  the roles and members with an overwrite, 180 px wide with Add, beside
  the chosen one's permissions in Discord's groups, each a `tri_line`
  (denied, left to the roles, or allowed; locked with Discord's words
  where this account lacks it), then Remove for any but @everyone.
- In a window under 640 px high Permissions scrolls whole, its lists at
  their full height. A member's overwrite shows their avatar.
- Invites (a channel's, with Manage Channels): Discord's note, then the
  server Invites page's headings and rows, each revoked by its X;
  Loading... until they come, or why they didn't, with Try Again
  (`server_settings::unsent`), as Overview and Integrations have it.
- Integrations (a text channel's, with Manage Webhooks): the server
  settings' Webhooks page (`server_settings/webhooks.rs`'s `Hooks`) for
  the channel's own webhooks, with its delete question over the page;
  Escape cancels that first.
- Over the page: Delete Permission Settings, Sync permissions? and
  Discord's refusal to deny a permission to the account's own roles, and
  Add, its search taking the keys, listing the roles without an overwrite
  that match and the members Discord finds, one chosen added at once.
