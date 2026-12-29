# Dialogs

Over the dimmed window, in the frame `dialog::dialog` draws; Escape or a
click outside closes
each, and what each lists or makes is the core's. The frame stays 24 px
inside the window each way, and a dialog built of parts (`Look::framed`)
scrolls them when the window is shorter than they are; one that can be long
(a poll, an app's form, a ban, the custom status with its presets, a camera's
preview, Forward) scrolls them over its foot (`dialog::footed`,
`widgets::beside::footed`), so what went wrong and its buttons stay in sight. Tab and Shift+Tab go
among its fields and its controls, never to one behind it; Space and Enter
press the control they're on, and Page Up and Page Down move a slider four
steps at once.

A dialog goes with what it's about (`application/gone.rs`): a server left, a
channel, category or thread deleted closes those asked about it and the
thread beside, which closes too once this account can't read it any more,
as when it's removed from a private one; a message deleted, or marked
deleted by the message logger, closes its delete, publish, poll and reactions dialogs, its picture's viewer,
its select menu, and the reply or edit begun on it, and with them its
right-click menu and the picker of a reaction to it
(`menus::close_deleted`). One already saving waits
for Discord's answer. A server left takes its messages out of the inbox's
mentions too. A stage's topic dialog goes with the call, or as
it moves to another stage, and one
changing a live topic, or End Stage's question, with the stage
(`server_dialogs/stage.rs`).

- The account's popover (`status.rs`), from the account card's picture
  or name: the account
  as Discord's own card shows it (the core's `account_profile`, asked for
  as it opens, its card made while the popover shows and let go as it
  closes): the banner's picture, else its colour, the theme's, or with
  neither the avatar's own colour, the avatar with its decoration and
  status, the name in its style with the server tag, and the badges; then
  the custom status, the game played and for how long (to the minute),
  and its 40 px rows: Edit Profile, the Discord status (its row shows the
  four to choose, and "Until" when it ends by itself, to the time today
  or with the day; Idle, Do Not Disturb and Invisible each have a chevron
  that shows Discord's For 15 Minutes, For 1 Hour, For 8 Hours, For 24
  Hours, For 3 Days and Forever under it), Set or Change custom status,
  Copy User ID and User Settings. Tab goes among its rows. Taller than the
  window leaves it, the popover scrolls by the wheel.
- Set a custom status (`status.rs`): an emoji from the picker (opened over
  the dialog, beside its button; its badge takes it off), the words, and
  Clear After; it starts from the status set, and Save, Clear status and
  Cancel go to the core, which says while it saves and why it couldn't. Only
  its own save closes it: Status Cycler or the lyrics changing the status
  meanwhile leave it open (`chat::StatusFrom`). A Mode's custom status, set
  with no dialog open, says in a notice why it couldn't.
- The quick switcher (`switcher.rs`), from Ctrl+K wherever the keys are
  (the key in K's place where the layout has no Latin letters, as every
  shortcut's letter the window takes):
  the core's `switcher_places` for what's typed, or while nothing is its
  `switcher_sections`, each section under its heading (PREVIOUS CHANNELS,
  DRAFTS, MENTIONS, UNREAD CHANNELS), each place with its picture or
  channel icon, where it is and its mentions; a Discord link pasted shows
  first the row `switcher_link` makes of it, with the link icon; Up, Down
  and Tab move to the place Enter goes to, keeping a section's heading in
  view with its first place; the light stays on its place as others found
  meanwhile move the rows (`switcher::relit`). Each row's name lights what the search
  matched (`Found::marks`, from `name_search::marks`, drawn by
  `Elide::marks`); only the rows in view and four either side are made,
  the rest kept as space. With Voice Channel Search on (Plugins, off
  unless turned on), a search starting with `!` is the window's own
  (`switcher::voice_places`): each voice channel of the servers whose
  name, server or someone in it holds what follows (each one for nothing),
  those with people first, the busiest first, else in the channel list's
  order, each saying how many are in it and the first three names, with
  Join, which closes the switcher and joins it there and then (none where
  this account may not join or is in that call).
- The command palette (`palette.rs`), as VS Code's and Raycast's: the
  quick switcher with a search starting with `>`, which Ctrl+Shift+K
  opens (pressed again, it closes), as does the keybind Toggle Command
  Palette with any keys, from any app
  ([keybinds](../keybinds.md)), always there, in the same layer. It
  lists what the app can do, each section headed before a search: the
  app's own actions (`palette::ACTS`, a table: mute and deafen with
  whether they're on, and out of a call how the next starts; in a call
  disconnecting, the camera and Jump to Current Call; Stream Proof,
  Friends, Direct Messages, the Inbox, New Message, Create or Join a
  Server, Mark All as Read with its question, with a conversation open
  the member list and its search, a custom status, Edit Profile, Add an
  Account, Keyboard Combos, Restart BACKCORD), the keybinds' other
  actions (`palette::KEYS`; Toggle Screen Share opens the share window, as
  its button), what the menus of the server and the conversation open
  offer that needs no place to open at (`palette::of_place`; each runs as
  the menu's click, so leaving, deleting and the like ask first), the four
  statuses with the one set, every page of Settings in its column's order, every switch on
  Plugins with whether it's on (gathered from the page itself,
  `settings::plugin_switches`, so a card added there is listed too) and
  the custom plugins, the themes with the one chosen, and the accounts
  saved. A fuzzy search (`palette::fuzzy`: the letters in order, together
  and at words' starts counting more; by the name, or less by its group
  and name) puts the best first; Up, Down and Tab move, and Enter or a
  click closes the palette and runs the command, a plugin's switch or a
  theme as Settings would with Settings closed (`App::settings_apply`).
  Something typed finds the settings too (`palette::add_settings`), by
  Settings' own search and so by either language and other words for them:
  up to twelve, after the commands that have the words whole and before
  those that only have their letters. A switch that only sets a preference
  flips there and then and says whether it's on; any other setting opens
  Settings at its place, as the search's result does. The pages are laid
  out for it one at a time from the first letter typed
  (`settings::Finder`, `palette::gather`), and let go as it closes.
  The commands are made once as it opens, and again when the accounts
  saved come; the core asks Discord for no people for a `>` search.
- New message, from the DM list's pencil: the people the core finds for
  what's typed, each with Message, and what the search came to. Enter
  starts with the first of them, or with the user id typed. A friend also has
  a box to tick, up to nine: those ticked stay in the list whatever is
  searched, Enter ticks the first found, and the button under the list makes
  a group DM of them (Message, for one alone), which opens once it's listed.
- Create a Poll, from the composer's + menu: the question with its count,
  the answers each with an emoji from the picker and a bin, Add another
  answer, the duration, Allow Multiple Answers, what's too long, and Post.
  Closing it with something written is held back once, and says so; a poll
  Discord refuses after its dialog was closed says why as a notice.
- Permissions (`permissions.rs`), Permissions Viewer's, from a member's
  menu, My Permissions in a place's or a role's card: whose and where at
  its top, what gives them everything if something does, then each group
  under its heading, every permission with a green tick or a red cross and
  what gives or takes it; it shows over a server's settings, and its X,
  Escape or a click outside close it
  ([servers](../discord/servers.md#permissions-viewer)).
- Mod View (`mod_view.rs`), from Open in Mod View in a member's menu:
  the member's name in their role's colour, a gradient role's in all of
  its own (one of Custom User Colors' first), then Account, Signals, their roles as chips with an
  X and Add Role (whose menu opens over it), Mod Permissions with All
  (Permissions Viewer, over it), and Server Activity's newest messages,
  each jumping to itself, then the Moderator Action Log with Show All in
  Audit Log, which opens that page on them alone, and Try Again on top when
  something didn't come, in a scrolled list, with the moderation their
  menu offers as buttons along its foot, whose dialogs open over it. Its
  X, Escape or a click outside close it, and so do Message, a message and
  the search's buttons ([server settings](../discord/server-settings.md#mod-view)).
- Report (`report.rs`, the layer `Report`), from Report Message, Report User
  and Report User Profile: Discord's own questions, one node at a time, as
  choices, checkboxes, a dropdown or a text; Back, Next and Submit Report,
  then Thanks for reporting with Block, Ignore and Delete Message. Its X,
  Escape or a click outside close it
  ([reports](../discord/people.md#reports)).
- Export chat (`chat_export.rs`, the layer `ChatExport`), from a channel's,
  DM's or group's menu: the format, how much of the history (with its
  number or first day field), Include attachments as links, and Export,
  which opens the system's save dialog in Downloads with the file named
  for the place and the day; while it runs, how many messages came so far
  with Stop; then how it ended. Its X, Escape or a click outside close it,
  leaving the export going
  ([messages](../discord/messages.md#export-chat)).

The dialogs a server's and a channel's menus lead to are
`server_dialogs.rs`'s.
An opening one's field takes the keys, else nothing under it does, and
Escape closes it.

- Invite to an Activity, from its invite button under a voice channel:
  the invite dialog as "Invite friends to" the Activity, its channel "in"
  its server, the link to the Activity under "Send an activity invite
  link to a friend", and Edit invite link without the temporary
  membership and guest switches, which an Activity's invite hasn't.
  Invite sends that link as it is.
- Invite, as Discord's: "Invite friends to" the server and the channel
  the link lands people in, a search, the friends and then the server's
  members (those of the open channel's member list, when it's in the
  server) each with Invite, which sends them the link in a DM and turns to
  Sent, then the link with Copy (Copied once copied), how long it lasts
  and how often it works, and Edit invite link, which turns the dialog to
  Expire after, Max number of uses and the Grant temporary membership
  switch with Discord's explanation (and for a voice channel Invite a
  Guest, with its own), starting from the link's, with
  Cancel and Generate a new link. Every word is in the Italian table, and
  the title wraps rather than runs out of the dialog.
- Notification Settings, from a click on a server's Notification
  settings row (`server_dialogs/notifications.rs`): Mute with what it
  means, the four levels as radio rows, the server's switches with
  Discord's notes, and Notification Overrides: "Select a channel or
  category" to add one, then a row each, its four radios, Mute's box and
  an X to take it off, under Discord's column headings; Done or Escape
  closes it.
- Create Your Server, from the rail's button or a clicked `discord.new`
  link (`server_dialogs/new_server.rs`): Create My Own, Discord's
  templates and a field for a template's link or code, then who it's
  for, a template's preview with its channels, and Customize Your Server
  with Upload for the icon (the system's file dialog) and the name; its
  "Join a Server" opens the dialog below.
- A server's Events dialog, from its "N Events" row
  (`server_dialogs/events.rs`): a card per event, its cover, its
  description with its Markdown and custom emoji (`abouts_sync`), with Interested, "N interested" (Who's interested, with
  avatars), Share, Invite, Add to Calendar (its choices under the card;
  Download ICS file asks where to save with the system's dialog), Events
  in series, developer mode's Copy Event ID and Copy Recurrence ID, and
  Edit, Start or End, Cancel and Delete for those who may (Edit this
  Event, Cancel this Event and Restore Event for one occurrence); Create
  Event's form in Discord's three steps, Location, Event Info and Review
  (a preview of the card), every field the core's, the description
  several lines high (Enter breaks the line), Event Frequency a
  dropdown worded by the core, Upload Image for the cover; and questions
  before deleting, cancelling, ending one somewhere else and saving a
  whole series. Escape closes it.
- The Quests page, from the rail's Quests (`server_dialogs/quests.rs`;
  see [Quests](../discord/quests.md)): All Quests and Claimed Quests, the
  sort and filters as buttons, a card per quest with its art, tile,
  reward, what to do, the end date and the progress bar, Accept Quest,
  Watch video (the video on the card, at 640 by 360, with Play or Pause,
  Resume where you left off and Stop, and no skipping or speed), Claim
  Reward, Open the captcha, Details (with "Why am I seeing this Quest?"),
  Hide This; "Quest Accepted" and "Your
  Reward Code!" with Copy over the list. A quest's link opens it with that
  quest first and its details open (`QuestInput::Show`). Escape closes it, and stops and
  reports the video.
- Join a Server, from Create Your Server or a clicked invite link: the
  field (Join's alone; Enter finds the invite), the server once found
  with its background, icon, who is online, when it was made, its badge if
  it's verified and what it says of itself, how joining goes (looking up, joining,
  already in it, a captcha or a form to finish in the browser), and Find
  Invite, Join Server or Open Server. Another link typed after one is
  found is looked up, not joined; Open the captcha again and Open in
  browser go through the core to `browser.rs`. With other accounts kept
  to switch to, a found invite shows Phoenix's "Joining as" with this
  account chosen and the others beside it: picking one switches to it
  (`server_dialogs::join_as`) and keeps the invite as a pending link,
  which opens again, for that account, once it's online.
- Create channel (Text, Voice or Forum, and in a Community server
  Announcement or Stage, each with its icon and what it's for) and Create
  category, in the server or the category the menu was for, each with a
  Private switch: on, Next goes to Add members or roles, the server's
  roles and the members a search finds, each ticked or not, and Skip makes
  it with none (Enter in the search makes nothing). Duplicate channel with its name to change,
  and Delete channel or category in red, which Delete Channel in the
  channel's settings opens too; Enter does what the button does, and the
  core says while it saves and why it couldn't.
- Move People (`crowd.rs`), from a voice channel's menu, and before any move of
  several with Preview Group Moves on: see [the channel list](navigation.md).
- Channel Health (`channel_health.rs`, Plugins, off by default), from a
  server's menu: its text channels by their newest message, the longest quiet
  first, in parts of 90 days or more, 30 or more, and the last 30; one nobody
  wrote in counts from when it was made. Then its voice channels: who is in
  them now, or when each was last seen in use, from Voice Watch's log and the
  days Voice Stats counted. The newest messages are those READY and the gateway
  told of (`Discord::newest_messages`), so Discord isn't asked. It says first
  what can't be known: how many messages there are, whether the last is still
  there, what threads hold, and voice while BACKCORD was closed.
- Channel Templates (`channel_templates.rs`, Plugins, off by default), from the
  menu of a server where this account may create channels. A template is text,
  a channel a line: `=` a category (alone, it ends one), `#` text, `>` voice,
  `!` announcement, `*` stage, `?` forum, and `|` before a text channel's
  topic. It's kept by name in `layout.json` (`mq8b_text`, `templates:NAME`),
  or written from the server's own channels, those this account sees but
  media channels. It holds no permissions, slowmode or limits, and says so.
  Preview lists what would be made and what stops it: names over 100
  characters, topics over 1024, announcement channels and stages outside a
  Community server, over 50 channels in a category, over 500 in the server.
  Its button makes them (`room_template.rs`, `POST /guilds/{id}/channels`),
  500 to 750 ms apart, a category before its own, waiting out each 429. One
  whose answer got lost isn't asked again, as it may have been made; the
  channels of a category Discord refused aren't made. Stop leaves those made.
- Leave a server or group, in red: a group's offers to leave without
  notifying its other members, and says how many of them this account
  blocked; Enter leaves.
- Select Friends, from a DM: when the people chosen are those of a group
  there already is, a line names it, with Open.
- The Board tab's windows, in the profile editor: adding games, and Edit
  Tags for a favorite game or one in rotation.

The system's file dialogs open one at a time (`file_dialog.rs`): while one
is up, another button that opens one does nothing. The file chosen, and a
video's download, are kept if Settings closed meanwhile, a notice saying
what their page would have (`Event::outlives` in `settings/mod.rs`).

A clicked event, gift or authorization link opens its dialog
(`link_dialogs.rs`), saying what the core's `event_prompt`, `gift_prompt`
and `oauth_prompt` say. Each has its title
with a close button, what it found on the sunken ground, how it goes, why
it couldn't, and Close, or Cancel beside its main button.

- An event: its name, when and where it is, who made it and how many are
  interested, what it says, in its maker's own words, and Interested or
  Remove interest.
- A gift: what it grants, its plan and who sent it, and Redeem Gift, or
  Open in Browser for one only Discord redeems.
- An application's authorization: the application with its picture, in
  red what of it can take over the account or a server, what it asks
  for, the server it's added to (a list to choose from, or the one its
  link names), the address Discord sends on to with Copy where BACKCORD
  won't open it, and Authorize. A program on this computer asking through
  Discord's local RPC opens the same dialog, the window coming forward;
  authorizing gives it the code and closes the dialog, and closing it tells
  the program no ([Local RPC](../discord/people.md#local-rpc-for-sites-and-apps)).

The Shop's (`shop.rs`), over its screen:

- A product's details, from its card: the larger preview on the account,
  what a bundle holds, its prices in money, with Nitro and in Orbs, the
  Orbs there are, and Buy, Claim with Orbs, Buy Gift, or Use Now.
- The checkout, from those: the product; for a gift the friends, with
  what Discord said of the one chosen; the saved payment methods, one
  Discord can't charge greyed, and Add Payment Method (Discord's billing
  page in the browser); the subtotal, tax and Total Due in the currency
  Discord's preview gave, or the Orbs price, balance and what's left;
  Discord's terms; and Buy or Claim with Orbs, lit only when all of that
  is there. While the purchase is sent neither Buy nor closing works;
  then "Purchase Complete!" with a gift's link and Copy, the bank's
  confirmation to finish on Discord's page, or why it didn't go through
  ([buying](../discord/shop.md#buying)). Both keep their words inside them
  at any width ([narrow windows](../discord/shop.md#narrow-windows)).
