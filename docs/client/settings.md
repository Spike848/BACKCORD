# Settings

Settings (`settings/`) is a card over the window dimmed by 70%, 72 px in
from its edges, down to 12 px where a small or zoomed window has no room to
spare (`margin`), and at most 1400 px wide, centred; on its left, on the chat's ground, the account with Edit Profile,
a search that keeps the sections whose names hold it, the sections from what's
used most to what costs money: User Settings (the account, its devices and
connections), App Settings (from Themes to Performance and Advanced), PLUGINS
(Plugins, Tools and Backy's pages), Privacy & Security (Security, Data &
Privacy, Content & Social, Activity Privacy, Streamer Mode, Services &
Privacy), Games & Clips, BACKCORD (What Discord changed, Blocked accounts,
Updates and Help) and Billing Settings; then What's New, which opens Updates, and Log Out, which
asks first on whatever page shows (Back to sign in in the preview); and
which build this is, which a click copies. Blocked accounts, Content &
Social, Registered Games and Activity Privacy show only outside the
preview, and the Discord account's pages only with one linked. A search
also finds a page by the name it had here before (Messages, Privacy &
Safety, Game Activity, Stream Proof), and Connections with Authorized Apps
by Activities & Authorizations. The account's avatar there moves and wears
its decoration (as on Account Info), still with Reduced motion, and its
name is drawn in its display name style when it fits, else plain; a name
of characters that draw nothing gives way to the username, there and
wherever BACKCORD shows someone's name (`ready::blank_name`), as a server
nickname of them does to the name outside the server, but where it's edited. On
the right the section's title and the close button over its page, a
column at most 696 px wide that starts at its top for each section. The
account card's gear opens it on the section it last showed (Account Info at
first), a device menu's Voice Settings on Voice & Video. Edit Profile
closes it under the profile editor. Escape closes an open dropdown, then a dialog over
the page (not while Discord answers it), then stops recording a
key, then Settings; so does a click outside or the close button.

It's a screen on the contract in [Screens](structure.md#screens): its
state (`Settings`)
lives in the app's slot only while it's open, and closing it lets go of
the theme being edited, the camera being tried, the gate's meter and the
recording. Each change is kept at once in
`layout.json` under its own key (`layout::Prefs` and
`layout::Voice` read them) and handed to the core.

The secrets among them (services' API keys, tokens and passwords, webhooks'
addresses, the Authenticator's keys, Bot Manager's bots, the login of a proxy or
of Voice Relay's server) are
written sealed where they stand, as `bck-sealed-1:` and base64, with
XChaCha20-Poly1305 under the key in the OS credential store that the cache
uses, and the key's name as associated data
(`backcord-discord/src/kept_secrets.rs`). So is every text of Mute Topics'
map (`mt1_text`), whatever its key. Unlike secrets, a backup
holds them, open (`open_private`), and the daily copies hold them as sealed;
but the conversations muted for some hours (`topic:`) are in neither, and a
restore leaves those of now.
Floating Notes' texts (`notes_by_room`, by the server's, channel's or DM's
id) and Workspaces', Server Hours', My Channel Order's and Quiet Chats Folder's
(`ms1_text`) stay as written.
What doesn't open now, as while the credential store fails, is left out of an
export, which names it, and stays where it is in an import that has nothing for
it. A copy's that doesn't open stays out of a restore, which leaves what's set
now, and Check the copies counts it. Whoever changes any of these, the
Authenticator's keys, Bot Manager's bots or the words with a sound asks
`layout::reads` first: still sealed, it's opened if the key is there by now, or
else nothing is written over it and a notice says so. With some sealed as
BACKCORD starts and no key, the key is asked for every five minutes for an hour,
and what opens then opens in memory too (`Heard::KeyCame`).
One is replaced only once it opened again; those an earlier version left in the clear are sealed at the next
start, in Startup Integrity Check's copy too, which is made on a thread of its
own after the file is sealed. Without a credential store they
stay as written, and it's asked for the key again five minutes after it gave
none, so what's written once it answers is sealed. The thread that writes
`layout.json` asks, before it holds the changes waiting (`kept_secrets::ask`);
the window's uses the last answer and never waits for one, but as BACKCORD
starts, before there's a window. Till the store's first answer in a run, a
secret isn't written in the clear: its key in `layout.json` (a plugin's group
or a list whole) stays as the file had it, or is left out, while the rest is
written, and the writer's thread writes it once the answer is there; the last
write at closing asks first. On another computer they don't open, and have to be written
again: until then Socket, the MCP server, IRC Bridge and Share to a Browser
don't listen with one, as every copy of the file says it. Copied from Settings, a secret stays on the clipboard for a minute and
out of its history (`copy_secret`).

- Account, the column's first row (its User icon and a chevron), folds
  its pages away under it or unfolds them, as Discord's own sidebar does:
  a click on it while one of them shows folds them, and otherwise unfolds
  them on Account Info. Its pages sit under it indented past a guide line
  down their left, the one showing on the chosen ground. A search unfolds
  it with the pages whose names hold it (all three when "Account" does).
  An account not linked to Discord has Account Info alone. Showing any of
  them reads what Discord says of the account again (its email, phone, age
  group and security keys, `GET /users/@me`).
- Account Info (`pages/`, a file a page, with the preferences' changes in
  its `mod.rs`): the account's card, where its login is kept,
  Reconnect while offline, Edit profile, the custom status, and Sign out,
  which asks whether to keep what this computer has of the account or delete it
  (Back to sign in in the preview); then for a Discord account (and in the
  preview, which has its own) what the last change did, Claim Account for
  an account made without an email, a notice for an email Discord can't
  reach (Change Email) or one not verified (Resend Verification Email), and
  the username, the email (masked to its domain until Reveal) and the
  phone number (masked to its last four digits; Add, Edit and Remove) with
  Edit; the age group (Adult, Teen or Unconfirmed, "Assigned by Discord."
  for Discord's own guess) with Learn more and Confirm Age or Update Age;
  and Account Removal's Disable Account and Delete Account
  (`pages/account_security.rs`).
- The search (`search.rs`) finds every page, every setting and button on
  one, and every plug-in, by its name in English or Italian, whatever the
  language shown, the accents, the capitals and the order; by the words
  people use for one another (`ALIKE`: "cancella" finds what deletes,
  "rumore" the noise suppression) and by what a plug-in does. Small words
  ("the", "del") count for nothing, and when nothing matches as it's
  written a slip of the fingers is forgiven: a letter in a word of four to
  seven, two in a longer one, a missing, extra, wrong or swapped one.
  What there is to find isn't a list to keep: each page is laid out once
  for its names alone (`form::listing`: titles, headings, switches, sliders,
  colours and buttons of two words or more say theirs; a control drawn by
  hand calls `form::note_name`), Voice in its advanced mode too, and the
  plug-ins are Plugins' own cards. No picture is scaled, drawn or played for
  a page laid out so (`form::is_listing`). A button with an icon alone, as
  Make a sound in each sound's row, is gone to by the words beside it
  (`lands_on`). The pages come a few a message
  (`Event::Gather`), as many as go in 3 ms and one at least (`TOGETHER`), as
  each message has the window built again; 30 ms apart, from 400 ms after
  Settings open, so no frame waits for them all; words typed before the last find what's there by
  then, and the rest as it comes. They're kept until Settings close, and
  begun anew when the language or the pages listed change; `cargo test
  search_pages_cost -- --ignored --nocapture` prints what each costs. `ENTRIES` only
  adds other words for a setting ("autostart", "hotkey"), and settings a
  page has at times (`sometimes`): once their page is laid out, those it
  hasn't now, as Go back one version in a BACKCORD built by hand, aren't found.
  When what shows them changes (`unfolded`: the overlay or the spellcheck
  turned on, a translator chosen, a custom status set, an account blocked,
  Stream Proof turned off, and the switches on Themes, Voice, Security and
  Notifications that show others under them), that page alone is laid out
  again, Voice with its advanced settings. A page's new conditional setting
  goes in `unfolded` too.
  Pages come best first (its whole name, its start, a word's start, within
  it, other words, what it does), up to three settings under each, and up
  to six plug-ins under Plugins, each with the page it's on. A click on one
  opens the page scrolled to it, as Enter does with the best (unless what's
  typed starts a word of a page's own name: Enter opens that page), and
  lights it for about a second (`Settings::lit`): a setting under a band
  that fades, a plug-in's own card (`Settings::marked`), or with Reduced
  motion an outline that stays still. One of Voice's advanced settings
  turns them on first, Themes unfolds its More options, and Plugins the
  plug-in's section. The last row looks for the same words among the
  plugins.
- Help (`pages/help.rs`), the last page under BACKCORD, which the command
  palette lists as every page: a field for what one wants to do, answered
  with up to ten of what the search finds, best first, and up to four
  shortcuts (`shortcuts::matching`). Each answer has its name, what it does
  (a switch's own line, `Named::about`, or a plug-in card's), the page it's
  on and Open, which goes there as the search does; Enter opens the first.
  It keeps no list of its own: the answers are the search's index, so
  what's added to a page is answered with nothing else to write. With
  nothing asked it has Coming from Discord: what comes with the account,
  what BACKCORD keeps on this PC and so is to set again (Import from Other
  Mods too), and where the usual things are, with the keys that find the
  rest and Discord's own help, which opens in the browser. The settings it
  points at (`AGAIN`, `WHERE`) are labels of their pages, and a test fails
  for one that's gone. The title bar's Help and Ctrl+Shift+H still open
  Discord's help.
- Accessibility (`pages/accessibility.rs`; what it does is `access.rs`, and
  the kit's `access.rs` for the widgets): reduced motion and high contrast,
  each Automatic, On or Off. Automatic (`reduce_motion`, `high_contrast`
  not kept) follows Windows' Animation effects and contrast themes
  (`Desktop::access`), also while BACKCORD runs: the window hears Windows'
  `WM_SETTINGCHANGE` (`src/system_settings.rs`) and asks again then, and
  as it comes to the front; nothing polls. Windows' Text size sets the zoom
  the same way until one is chosen here, and again after Automatic; moving pictures stop only
  with On. High contrast works over the chosen theme, and Saturation
  (`saturation`, percent) over the theme's colours and the roles', never
  over pictures. Role colours (`role_colours`) are in names, on a dot next
  to them, or nowhere. Then Always underline links (`underline_links`),
  marks on the switches (`switch_marks`), Color-blind mode, the
  easy-reading font (below), new messages read to a screen reader
  (`read_new_messages`, off; see [the timeline](timeline.md)), the space between message groups
  (`group_space`), the density of the lists of channels, DMs and members
  (`list_space`: 4 px a row less or more, and Touch's 12 more), bigger
  click areas (`touch_areas`, below), and, also elsewhere, the text's size, the zoom and which
  pictures move.
- Color-blind mode (`colour_blind`, off): online and what's well, idle, do
  not disturb, code added and removed, and what's too loud take Okabe and
  Ito's colours over any theme (`access::theme`, before the saturation), and
  `style::green` gives the same blue. The dots on avatars have Discord's
  shapes always; where a status is a plain dot (the Terminal theme's lines,
  Messenger Skin's buddy list) it takes a shape too (`access::presence_mark`).
  Off, every colour and dot is as it was.
- Bigger click areas (`touch_areas`: 0 off, 1 For touch, 2 Touch and mouse;
  off): what it does is the kit's `widgets/near.rs`, round the window's
  content and in each open popup. A press on nothing goes to the nearest
  control within 12 px, up to an area of 44 px each way: the controls are
  those Tab goes among, looked for as the press misses. A press on anything
  stays its own, a link and what deletes, leaves or closes a call
  (`near::exact`; any control with a trash can, a red X, or an X that isn't
  said to close, by itself) take only presses on them. A miss nearest to one
  of those presses nothing, not its neighbour. None crosses the edge of an
  open menu or dialog, so a press outside still closes it. With either
  choice a finger does what the mouse does: a tap is a click, held half a
  second a right click (but on what follows fingers, which it takes: a
  slider isn't reset), moved it scrolls as a touchpad, or drags what
  follows fingers (`near::follows`: sliders, a picture cropped or zoomed,
  the call's corner). Rows, tiles and tabs aren't dragged by a finger, which
  scrolls. Nothing runs while no finger is down. Off, fingers are iced's
  alone, as before: plain buttons and scrolling. The window's own title bar
  and the videos' own windows are as they were.
- Easy-reading font (`easy_font`, off): the window's text in Open Sans, which
  BACKCORD has for Frutiger Aero (OFL), so nothing is downloaded. The Terminal
  theme keeps its monospace face, and Font Loader's font goes over it.
- "Reset this page", at the end of Accessibility, Chat, Notifications and
  Registered Games (`pages/page_reset.rs`): it asks first (the question goes with the page) and says what
  stays, then takes the page's own keys out of `layout.json` and applies
  what's then the first value. The zoom, the sounds with their volumes and presets, the learned
  words, the games named by hand, the activities shown, the plug-ins on the
  page and what the Discord account keeps aren't touched.
- Password & Security (`pages/account_security.rs`):
  Change Password; Multi-factor Authentication's security keys, each with
  when it was last used, Rename and Remove, and Open Discord for adding
  one, which only Discord's own apps do; the authenticator app's state with Enable
  Authenticator App or Remove 2FA; with 2FA on, SMS Authentication (the
  phone's last four digits and Remove, Enable SMS Authentication with an
  email and a phone, or what's missing, with a link to Account Info) and
  Backup Codes' View Backup Codes.
- Devices (`pages/devices.rs`): Approve a Login for
  another device's QR code link (see [account
  security](../discord/README.md#account-security)), listed again each time
  the page shows, this one under Current Device, the rest under Other
  Devices, each with its system and client, its place and how long ago it
  was used, and an X that signs it out; then Log out all known devices.
  Each asks first, in a dialog Escape closes. A list that couldn't be read
  says why, with Try again.
- Family Center (`pages/family_center.rs`, `application/family.rs`): the
  accounts linked with this one, a parent's or a teen's, each with how it
  stands and Unlink; the requests received (Accept, Decline) and sent
  (Cancel request); the last 7 days of the teen Discord gives the activity
  of, each kind with its count and its people or servers, five at first and
  ten more with Show more; a teen's Show code, a QR code that works for a
  few minutes; and a parent's field for that code's link, or a picture of
  the QR code copied to the clipboard. Each change asks first, in a dialog
  Escape closes. The code is drawn only after a press, and hidden while the
  screen is shared or Stream Proof is on. All of it stays in memory while
  the page shows and is dropped as it closes. See [Family
  Center](../discord/README.md#family-center) for what's only on Discord.
- Nitro, Subscriptions and Billing (`pages/billing.rs`,
  `application/billing.rs`): the plans of Nitro at this country's prices,
  subscribed to or changed to with a saved method; each subscription with
  its renewal, canceled at its period's end or resumed; the saved methods
  and the payments made. An order's dialog says the total, the renewal, its
  date and the method, and its button the amount; Enter doesn't press it.
  Nothing goes while BACKCORD is locked, Stream Proof is on or the screen is
  shared, and all that was read is dropped as Settings closes. Adding a
  method opens Discord's page. See [Billing](../discord/billing.md).
- Streamer Mode (`pages/streamer.rs`) is Stream Proof (`stream_proof.rs`):
  a switch that turns it on now, and the same options as its dialog in
  Plugins but its button's place. Turn On with OBS or XSplit
  (`stream_proof_programs`, off unless chosen) turns it on while either
  runs. Turned off in Plugins, the page has only the switch that brings it
  back.
- Account Status (`pages/account_status.rs`): the standing read again as
  it shows (`GET /safety-hub/@me`): "Your account is all good" (in the
  live colour), limited, very limited, at risk or suspended (in red), with
  what it means and Terms of Service and Community Guidelines, which open
  Discord's pages; then Active and Expired Violations with their counts,
  each a card with the rule broken (the server's, for a server's), the day,
  What this means for you, until when it counts, and its review: Let us
  know (a dialog), Request a review on Discord's web form, Confirm Age, or
  that one was asked, kept or removed; Learn more about this policy when
  Discord has a page for it; Learn how Discord enforces its rules; and the
  age group. A failed read shows Something went wrong... with Retry.
- Each of Account's pages' changes opens a dialog over the card, a step at
  a time: what it changes and the current password, the code Discord
  emails a verified address first, the number then the code texted to it
  then the password for a phone, the authenticator app's QR code and key
  then its code, the backup codes with Copy codes, a review's reason (one
  of four) and a note of at most 1000 characters, the age check's page
  opened in the browser, and for disabling or deleting the account
  Discord's warning and the password (done, the account signs out). What's
  typed is said wrong as it's typed (a username's letters and length, a
  password's length and its second typing, an email's shape, a phone
  number without its country code, a note too long), and whether a
  username is free half a second after the last key; Discord's refusals
  show under the fields. Escape or Cancel closes it, forgetting what was
  typed, except while Discord answers; leaving the page or closing
  Settings closes it even then. What changed is said on the page. See [account security](../discord/README.md#account-security).
- Voice & Video (`voice.rs`): the microphone, speakers and camera, each a
  dropdown of the devices the core lists (listed again as the page shows),
  the microphone's and speakers' volumes, which play while dragged and are
  kept when let go, Even out people's volumes for Discord calls, and under the speakers' the Voice limiter, in dB, the High-pass filter's
  switch, the Voice gate, in dB, and the Voice compressor's switch (see
  [voice](../discord/voice.md#voice-limiter)); Discord's mic test (Let's check), which runs the
  gate's meter with playback and lights its notches to the level, with
  Discord's captions (read as they're drawn, each a part of its own), saying why it hears nothing
  with Visit Windows settings under Windows' own mute, and the call's deafening
  while it runs (see [Voice](../voice.md#microphone-test)); the camera's
  preview, filmed only while Test video
  is on (`camera:settings` among the window's video sources, at 400 by
  225), and under the camera Always preview video, whether turning the
  camera on in a call asks first with its preview (see
  [calls](calls.md)); under the microphone's volume, in its column beside the speakers',
  the input mode and, for Discord calls, studio mode (with its bit rate
  under it while on: a slider, or typed, from 1 to 510 kbit/s, 320 unless
  chosen, kept as `studio_bitrate`), noise suppression
  and its strength, and echo reduction, the last two applying in studio
  mode too; under the mic test either the gate's sensitivity
  over the microphone's level as the gate hears it (read as it's drawn,
  with every frame of the screen, only while it shows) or push to talk's keybind and release delay;
  the input profile over them (Voice Isolation, Studio, Custom), and in
  Advanced mode Each microphone keeps its own noise settings, off unless
  turned on (see [Discord voice](../discord/voice.md#each-microphones-own-noise-settings));
  there too (`voice/comforts.rs`) the
  [order of devices](../voice.md#devices-plugged-in) to take as they come and
  go, and by the mic test Hear the difference and Tell me when my voice
  distorts (see [Voice](../voice.md#microphone-test)); in Discord
  calls [attenuation](../voice.md#attenuation); under Refresh devices, Reset
  Voice Settings, which asks, then puts the page back as it started, but for
  devices, keybinds and people's volumes;
  then in Discord calls the soundboard's volume (Discord
  keeps it; the slider follows a drag and what it's left at is sent) and the
  speakers it plays on, the call's unless others are chosen (see [Discord
  voice](../discord/voice.md#the-soundboards-own-speakers)); after the
  camera, joining unmuted, the entrance sound for every server or one (Choose, with
  Nitro, opens the sounds Discord has as the call's soundboard does,
  `soundboard::sound_board`, a click choosing one) and, on Windows,
  Windows' own effects. Connection has Discord's Quality of Service
  (`quality_of_service`) and the persistent verification codes
  (`persistent_codes`), both off unless turned on; see
  [Discord voice](../discord/voice.md#how-fast-a-call-joins). Leave when alone (`leave_alone_after`: Never,
  the default, or after 1, 5, 10 or 30 minutes) leaves a call this account
  has been alone in that long, with an in-app card a minute before ("You're
  alone in this call") and one after, in the words of Discord's own message
  ("It appears you've been by yourself in this call for more than N
  minutes."); anyone joining, or leaving the call, starts the count again.
  After the camera, Screen share's Show cursor, Go
  Live's own choice (`StreamQuality::cursor`, see
  [calls](calls.md)), which the core takes at once
  (`Command::StreamQuality`), the stream live too; and Show Stream
  Previews, Discord's account setting (`Action::HideStreamPreviews`; see
  [Go Live](../discord/go-live.md)); and Show what limits my stream
  (`stream_limit_line`, off unless turned on; see [calls](calls.md)). Where no global key works
  (the root crate's `keybinds` says why), the window's own key events
  hold it while the window has the focus: an event
  filter hands each key's scan code to the root crate with no message.
  What the watcher tells of where keybinds work comes from its thread as
  a message (`Message::Keybinds`), kept by the root (`keybinds.rs`) for
  the note under the key whether Settings show or not.
  Record keybind records it as the Keybinds page records one (below).
- Keybinds (`keybinds.rs`), as Discord's page: Add a Keybind, and each
  keybind on the sunken ground with its action (Discord's six), its keys
  with Record keybind, a remove button, Discord's words for what the
  action does, and what the desktop gave it while the desktop runs them;
  over them, where keybinds work. Recording takes the keys pressed
  together, wherever the keys are, up to four, showing them as they're
  pressed, and ends once they're all up again (or the focus goes);
  Escape, pressed first, stops without changing anything; on Windows
  Mouse 4 and 5 record too. Each key is its scan code as winit gives it
  (iced's key codes are winit's by name), its name and its keysym, as the
  core's `keybinds::Key` keeps it, and the keybinds are kept in
  `layout.json` as `keybinds`. While one records, keybinds rest (the root
  crate's `pause`). The root crate's watcher watches push to talk's and
  the page's as one list, started again as they change; a toggle's press
  comes as a message and mutes, deafens or switches the input mode as
  its button does. [Keybinds](../keybinds.md) has the rest. Under them,
  Keyboard shortcuts lists every shortcut of the window itself, with a search
  by what it does or by its keys (`shortcuts::matching`): see
  [navigation](navigation.md#keyboard-shortcuts).
- Language (`pages/language.rs`), as Discord's page: Select a Language,
  English, US or Italiano, each in its own words. Until one is chosen the
  interface follows the system's language (`i18n::Language::of_system`:
  Italian on an Italian system, English on any other); a choice is kept
  in `layout.json` as `language` by Discord's locale code (`en-US`,
  `it`). It shows at once: the kit's `i18n::set_language` makes `tr` and
  `t` give English back as written, and the sidebar, the rows and the
  member list are made again (`sync::lists_rest` holds the language). It's
  BACKCORD's own: Discord's account keeps its own locale, which this
  doesn't change. In Italian a template's words are fitted to it: 1,234
  reads 1.234, "until" takes the article of its time or day ("fino alle
  21:41", "fino al 5 dicembre"), and "{} members" is only filled by a
  number, so a name isn't read as one, nor is a name with "of" or "and" in
  it ("League of Legends") taken apart; names from outside go in as they
  are with `i18n::tf`; `i18n::grouped` writes a count with
  the language's thousands. The tray's menu reads in it as it's next made, after a
  restart at the latest. [The interface's languages](languages.md) has the
  tables and how one is added. Under it, Translate Messages: the translation
  service (None until chosen, LibreTranslate, DeepL, Google Translate),
  its address and API key, the language messages are translated into and
  Translate before sending, with what's written's own language (see
  [Translating messages](timeline.md#translating-messages)).
- Chat (`Section::Messages`): a message as the clock and text size show it; Discord's Chat
  Message Display, Default or Compact (`compact` in `layout.json`:
  no avatars, the first message of a group with its time in the gutter
  and its author's name before its text, the rest with their time under
  the pointer, as `message::message_content` lays them); the text size
  (which the timeline's text takes), the clock and its seconds, the date's
  order (message times are worked out again for each), when GIFs and emoji
  play, Discord's "Show spoiler content" (On click, On servers I moderate,
  where this account has Manage Messages, or Always, which uncovers text
  and attachment spoilers alike), "Official message style" (Default, No
  text color, No background color, No styling: official messages, flag
  `1 << 19`, show in the server's official colour on a tint and an edge
  and with coloured text, unless this takes them away; kept locally in
  `layout.json` as `official_style`), "Show emoji reactions" (off, the chips
  under messages go; reacting stays in the menu), link previews (hidden ones leave "A card, hidden while link
  previews are off." where a card was the whole message), Spellcheck
  and, while it's on, its languages (see
  [Writing](writing.md#spellcheck)), long messages
  folding, long code blocks and quotes folding (`fold_blocks`, off until
  turned on), Code block colours (`code_colours`, on unless turned off:
  `highlight::set_on`) and Markdown tables (`markdown_tables`, on unless
  turned off: `markdown::set_tables`), each laying the rows out again (see
  [the timeline](timeline.md)), boost gems in the member list, sharing that this account types
  (off, the core's typing commands go nowhere), mentioning those replied
  to, tracking taken out of links, and, off until turned on, Search on This PC
  (`search_here`, see [search](../discord/people.md)), Search Inside Files
  under it (`search_files_here`, greyed while that is off), Pin for Me
  (`pin_for_me`) and Bookmark Folders (`bookmark_folders`, see
  [Bookmarks](../discord/messages.md#bookmarks)).
- Notifications (desktop notifications on or off, in-app notifications,
  Discord's Enable Unread Message Badge and Enable Taskbar Flashing, and
  Focus Mode, see [the window](window.md); how long notifications show
  (`notice_time`: 4, 6 or 12 seconds, or until closed; with the last two,
  Windows' long toasts); Send a test notification, which shows one
  whatever the switches say and tells if Windows has BACKCORD's turned off
  (`Desktop::notifications_off`; it doesn't know of Do Not Disturb), with a
  button to Windows' settings for them; on Windows, Read notifications aloud
  (`speak_notifications`, off unless turned on: Voice Narrator's voice,
  one every five seconds at most, silent whenever the message's sound
  would be; the voice keeps the three latest sentences waiting at most,
  Voice Narrator's of a call go as it's left, and Disable All Sounds
  silences it) and Recent conversations in the taskbar's menu
  (`taskbar_places`, see [the tray](../tray.md#the-taskbars-menu)); with
  Discord linked,
  Phoenix's Friend Gaming Activity (`friend_games`, off unless turned on: a
  friend starting a game notifies), Warn before a Boost ends (`boost_ending`,
  on unless turned off: `boost_ends.rs`, see [Server
  Boosts](../discord/README.md#server-boosts-and-gifts)) and Discord's "Someone reacts to my
  messages": All Messages, Only Direct Messages or Never, New Servers
  (`new_servers`: the notification switches set in each server joined
  from then on, see [New Server Settings](../discord/messages.md#new-server-settings)),
  and the Email
  Notifications (`pages/data_privacy.rs`): the kinds of email Discord
  lists (Communication, Social, Tip, Recommendations, Announcements and
  Update Emails, each with what it sends), a switch each that shows at
  once and goes back if Discord refuses; then the sounds: Discord's "Disable All Notification
  Sounds" (`disable_all_sounds`, off unless turned on; the tray's menu has it
  too), which stops every BACKCORD sound, joining and leaving, mute and
  deafen, streams, messages and mentions, the settings' own Play, and a
  call's ring and ringback, leaving each sound's settings as they were; the
  volume, the preset playing, which plays a sound when chosen, New preset,
  Import Pack, and for a preset its name, Export Pack and Delete preset; each sound's own volume with
  its play button, a button choosing a file for it, one that makes a sound
  under it (Notes, a small grid, or Record, a few seconds of the microphone;
  see [the sounds](../voice.md)), one going back to
  Discord's, and the file it plays) and Advanced.
  Advanced holds Enable Game Mode (see [the window](window.md)), Start when you sign in,
  Close to tray, Allow multiple windows, Allow discord.com to open links in
  BACKCORD (on unless turned off, kept in `layout.json` as `discord_pages`:
  whether discord.com's Open in app reaches the [local
  RPC](../discord/people.md#local-rpc-for-sites-and-apps); games and apps on
  this computer reach it either way), Local access (`local_access.rs`: the
  servers that listen on this computer, the programs and pages connected to
  the local RPC with Disconnect, and the apps let send game invites and
  the Activities let use this account (`activity_grants`) with
  Remove), saying where
  there's no tray, and the renderer's switch: while it differs from the
  renderer drawing, when it takes effect and Restart BACKCORD. Under it a
  line says what draws the window (the graphics card's name and Direct3D 12
  or Vulkan, or the processor), and, turned off by a GPU that failed, Try
  the GPU again turns it back on. Prefer the
  power-saving GPU (`gpu_low_power`; until it's set, on where Windows says
  the computer is a laptop or a tablet, off on a desktop:
  `graphics::low_power`) asks wgpu for the low-power
  adapter from the next start (`iced_wgpu::LOW_POWER`, a patch in
  vendor/iced_wgpu); Trim memory when away (`trim_memory`, off) hands
  memory back after five quiet minutes (`backcord_core::memory::trim`: the
  working set on Windows, `malloc_trim` on Linux). Detailed logs
  (`detailed_logs`, off) adds BACKCORD's own debug lines to its log at once,
  as `BACKCORD_LOG=debug` does; other crates' stay out. Themes' Glow and
  motion has Reduce motion (`reduce_motion`, off): every animation shows at
  once (`motion::set_reduce_motion`), before Phoenix animations. After
  Developer Mode, the picture cache: what the pictures and previews kept
  on disk take, read from the cache's index as the page draws; a row of the
  sizes it may take, 256 MB to 4 GB, the chosen one lit, which the cache
  keeps beside its files rather than in `layout.json`, as it reads it before
  the window's settings; Clear cache; and Move to another disk
  (`pages/picture_place.rs`), which copies them to a new folder in the one
  picked, away from the window's thread, with Back to the data folder. It says
  where they are, and when that disk isn't there (see
  [messages](../discord/messages.md)). Under it, Smaller pictures on disk
  (`smaller_previews`, off) asks for PNG previews in messages loaded from
  then on without `quality=lossless`; the viewer's stay without loss. Then
  Storage (`pages/storage.rs`):
  Show what takes space counts the data folder and the clips' folder, on a
  thread of its own and only when pressed, and lists pictures, videos and
  sounds played, recent chats and profiles, GIF previews, web pages and
  Activities, the log, crash and hang reports (with the slow frames noted), clips, fonts and emoji packs, other
  accounts' windows and everything else. Under pictures it says what each kind takes
  (WebP, without loss, moving, GIF, moving PNG, others), read from each kept
  file's first bytes (`cache/media/kinds.rs`) after the sizes show, and read
  again only by a count or once the pictures were cleaned. Clean is on the parts that come back
  by themselves; recent chats, web pages and the reports ask first, as not
  all of them does. A folder is moved aside whole (`.wiped-` and a number)
  and then deleted: one with a file in use stays, and the page says so. Clips
  only open their page, and settings, logins, fonts and other accounts are
  counted, never cleaned. Then App Icon (`custom_icon`,
  `custom_icon.rs`): Choose a Picture, checked as it's chosen, and Use
  BACKCORD's Icon; from the next start the window, the taskbar and the tray
  show it, cut square and kept at 256 px. Then Folders, as Discord's: Open data
  folder (the data folder), Open cache folder (its `discord-media`, or where
  it was moved) and, on
  Windows, Open logs folder (where `backcord.log` is), each made if missing
  and opened in the file manager (`xdg-open`, Explorer). Last, Settings
  Backup (`settings/backup.rs`, BACKCORD's own): Export settings writes one
  JSON file where the person says (`backcord-settings.json`): `format`
  (`backcord-settings`), `version` (1), the BACKCORD that made it,
  `settings` (the keys of `layout.json` that are settings: Settings' pages,
  themes and the person's own, keybinds, Plugins, people's volumes,
  pinned DMs and DM folders, the friends list's groups), `pictures` (the
  background and DM icon, in base64) and `sounds` (the sound presets'
  and Place Sounds' files, in base64). This device's use and state stay out (the window's
  place, the last channels and voice channel, tabs, reactions and stickers
  counted, searches, NEW tags, the first steps seen, audio devices ignored, updates skipped, the
  GPU switch, the clips' folder), and so does every key named as a
  secret's (token, password, cookie, secret, credential, session, a key's),
  at any depth, and a proxy with a login in it; nothing is read from the
  data folder's other files, where the login, cookies, keys, drafts and
  caches are. Discord's synced settings stay with the account. Import
  settings reads a file (200 MiB at most): one that isn't a backup, or of a
  later version, says so; what an earlier BACKCORD kept under another
  name comes under the name of now; keys this version doesn't know, or whose value
  it can't read, are left out. A chat window (Pop Out Chat) keeps no settings, so
  Apply and Restore there say to do it from the main window. It lists what would change, each setting by
  its key with its value now and the backup's ("Compact: Default → On"),
  a setting set here that the backup doesn't have going back to Default,
  with Apply and Cancel; what weakens a protection (Encrypted Messages,
  App Lock, the proxy: `ASK` in `settings/backup/rules.rs`) changes only
  where its own switch there is turned on; Apply writes the files and `layout.json` and
  restarts BACKCORD, which reads them as it starts, or says it couldn't
  write them and stays. Under it, Copy the settings every day
  (`settings_copies`, on; `settings/backup/copies.rs`): half a minute after
  the first start of a day, or as a setting is first written on one, a
  thread copies the settings into the data folder's `settings-copies`,
  unless they're as the last copy has them. Those made before trying another
  BACKCORD ([packaging](../packaging.md#trying-another-backcord)) are named as
  ones before a restore, which older versions know, and marked inside
  (`trying`). The last 7 stay, and as many of
  those made before a restore, an import, an undo or a Reset (Voice, Themes'
  sections, the DM icon, the icons, Free Layout, the camera's image,
  LarpCord, Security's lists, the clips' folder, "Reset this page"), which
  are made with the switch off too. The pictures, icons and sounds the
  settings name are kept once each in its `files`. The page lists the copies by date,
  each with Restore, and Undo the last restore or reset. Check the copies
  opens each for real, off the window's thread: its settings are restored
  in an empty folder beside the copies, read back and the folder deleted,
  and the line under it says how many settings came back, the names of
  those this version doesn't read any more, and how many of its pictures
  and sounds aren't there whole (looked for, not copied); nothing set now
  changes. An import names what it leaves out the same way. What a copy has under an earlier
  name comes under the name of now. Restore and Undo both ask, copy what
  is set now, put the copy back off the window's thread and restart. A copy
  leaves out what a backup does, App Lock and the settings that stay on this
  computer (`HERE`), and says where a secret or an address with a login was:
  there, and for all it leaves out, a restore keeps what is set now, and a
  copy changed by hand is cleaned the same way as it's read. A restore turns on
  nothing that deletes messages by itself (Auto Delete, timed messages, Solo
  media and Solo testo). Under App Lock's screen none of it is taken
  (`app_lock::refuses`). Choosing a built-in theme, which puts its look back,
  and "Reset everything" make no copy. After it, Settings sync (off;
  `settings/backup/shared.rs`): Share the settings with your other PCs asks for
  a folder that something else carries between them. Each BACKCORD writes one
  file there, `backcord-settings-ID.json`, and only reads the others' (8 MiB
  each and the 16 latest at most), so none writes another's. In it go the
  settings a backup has, less what's sealed or would be, what names a path or a
  login, pictures, the sound presets, and what suits one PC (`LOCAL`: widths,
  zoom, volumes, the graphics card's switches); one left out for what it holds
  is named (`held`), so nobody takes it for one back at its default. What two
  PCs last agreed on is in the data folder's `settings-sync.json`, with this
  one's id, which a data folder copied elsewhere changes. A setting changed on
  one alone is taken by the others; changed on both, or one that asks (`ASK`),
  both keep theirs and the page lists the two, with Keep this PC's and Use the
  other's. A choice to keep is told to the other, which takes it unless it
  asks. The folder is read as Advanced shows, on Sync now, as BACKCORD starts
  (only when a file there changed, for 1.5 s at most, before the settings are
  read) and as it closes (3 s at most): only these last two write
  `layout.json`, after a copy that Undo the last restore goes back to. Nothing
  watches the folder. Turned off, its files stay there.
- Themes (`appearance.rs`, the Appearance section in the code): the page's
  sections, each a card
  with its title, a line on what it's for and a Reset of its own, the rarer
  settings under More options: Theme, Default Discord themes, Color themes
  (`colour_themes.rs`, with its Customize your theme panel; see
  [Color themes](../themes.md#color-themes)), Colours, Shapes and rounding,
  Transparency and blur, Background, Glow and motion and Window (see
  [Themes and Performance](../themes.md#themes-and-performance)). While a
  slider or colour changes, a small preview of just the part it changes
  (`theme_preview.rs`) shows over its row for about 1.5 s. Tab and
  Shift+Tab go from field to field, as on every page. What's under More
  options is made only while it's open, or as the search lists it. The Theme section has each theme as a
  small window in its own colours, as many 150 px or wider across as fit;
  a click shows one and keeps it. While Black Glass (or a copy of it) is
  the theme, Glass opacity and Glass blur follow the themes (see
  [Black Glass](../themes.md#black-glass)). New theme opens the editor on a copy of
  the theme shown (Start from takes another, and its name unless it was
  renamed); From a picture opens it on a theme made in a picture's colours,
  and Paste a theme on one shared as a code or a picture, which Share theme
  makes (see [From a picture](../themes.md#from-a-picture) and
  [Share a theme](../themes.md#share-a-theme)); each custom theme's pencil edits it. The editor groups the colours by the
  part of the window they paint, each with a label and a line saying where
  it shows (`theme_parts.rs`). A colour's field shows its
  change at once, or says "Not a colour"; Save keeps the theme among the
  person's own and chooses it, Cancel (or leaving Themes or Settings)
  shows the theme from before, and a saved one's Delete asks once more.
  Performance (the same file) has the system title bar's switch, where
  BACKCORD can draw its own, and the profile switches, which the core is
  told of. This start (`pages/usage.rs`) has what the start spent its time on,
  from the marks its log lines are made of (`startup::report`), read once as
  the page opens: a bar for each step, and when the fonts, the graphics card,
  the saved account and the open chat were ready beside them. What comes a
  minute after the start isn't there, nor is the window of a start in the tray. Its Data and battery group (`pages/advanced.rs`,
  `performance_tweaks`) has two switches, each off unless turned on:
  - Data Saver (`data_saver`, `backcord_core::data_saver`) stands over the
    person's own choices and changes none, so off they count again. A
    message's previews come as stills at half their width and height from
    the media proxy (`data_saver::lighter`), unless the whole one is on disk;
    a GIF shows its still, with the GIF mark, and plays in the viewer once
    clicked, videos wait for a click as ever, and moving avatars and
    decorations not fetched yet stay still. The viewer takes the proxy's
    copy though Original Images is on. What's fetched ahead (emoji,
    stickers, server icons, the Shop, favourite GIFs, a picture under the
    pointer) waits until it's off. Cameras are asked for (op 15) at 360
    lines at most, or the received quality limit's when lower; streams come
    at their streamer's quality whatever a viewer asks, so they're left as
    they are, as are avatars' sizes and the GIF picker. Turned off, the
    open channel and the thread beside it ask for their previews whole at
    once (`Wake::Saver`), the lighter ones showing until those come; a
    lighter one still on its way then isn't kept in the whole one's place. Under it a line says what was
    downloaded this session and this month: files, Discord's answers, the
    gateway, calls and the streams watched (`backcord_discord::data_use`),
    not updates, plug-ins or web pages. It's counted on this computer
    whether Data Saver is on or not; the month is `data_month`, written
    each 50 MB and as BACKCORD ends (`data_use.rs`).
  - Battery mode (`battery_mode`, on Windows): see
    [the window](window.md).

  Last on the page (`pages/usage.rs`): What moves, a bar for each thing that
  was drawn by itself (moving pictures, streams, Animated Background, each
  kind of moving part of the window, by the file that draws it: `MOVERS`) and
  for the window drawn whole, with how many times a second and how many
  thousandths of a second of the processor's time, the dearest first. It's
  counted (`widgets::parts::cost`) from when the page opens, read by the
  memory's clock, and ends by itself once nobody reads it; otherwise each
  frame of a moving thing only looks at a flag. A file that draws a part and
  isn't in `MOVERS` fails a test. Then Memory, all that's taken and a bar for
  each part, the largest first and what nothing names last; the bars add up
  the areas of DevTools' memory table ([where the memory
  is](../measurements/README.md)), whose rows Details shows, and glide to
  their new sizes. It's worked out as the page opens and every 10 seconds
  while it shows, by the table's own collector, and let go of with the page.
  Then [slow frames](window.md#slow-frames) (`pages/slow_frames_page.rs`): the
  switch that has them noted (`slow_frames`), a line for each day, a bar for
  each of the five dearest causes, Copy report and Delete. What was noted shows
  with the switch off too, until deleted.
  Then the times the window stopped answering ([hangs](window.md#hangs)),
  read once as the page opens, with Open folder and Copy report.
- Blocked accounts (`Section::Discord` in the code): linking, as the
  sign-in screen's panel, while none is linked; then Unlink in a build
  with Matrix, blocked people's messages hidden, and those blocked, with
  their pictures, five more at a time, each with Unblock. Reads marked on
  Discord are among Chat's switches, and Show Hidden Channels among
  Plugins. Whether someone is
  using BACKCORD (`away.rs`): a key, a click or the
  wheel counts; once nobody has for 15 s, Discord hears since when, and
  goes AFK, so the phone gets notifications, never showing idle;
  moving pictures play on. Input while someone is using
  it costs no message, only a time noted; one timer checks it.
  What wasn't used for an hour goes (`sleep_parts.rs`), looked at every 30
  minutes while someone uses BACKCORD and a last time an hour after: the
  emoji picker's pictures, styled names not drawn, the previews of messages
  no row holds, the files of GIFs searched for and, once nobody used BACKCORD
  for the hour, avatars and icons off screen. All but those GIFs come back from
  the disk or are drawn again; what Discord would be asked for again, drafts,
  chats and scroll places stay.
- Content & Social (`pages/privacy.rs`), the Discord account's own
  settings: Allow DMs from other server members, which asks (Server
  Privacy, No or Yes, inline under it) whether the change goes for the
  servers joined already; who can send friend requests (Everyone, which
  takes the other two, Friends of friends, Server members); the spam
  filter's three choices; Mature Sexual Media's Show, Blur or Block for
  DMs from friends, DMs from others and server channels; whether apps'
  age-restricted commands are offered in DMs, to an adult's account; and
  who sees the full profile. A change shows at once and goes back if Discord refuses
  it. See [privacy and safety](../discord/people.md#privacy-and-safety).
- Data & Privacy, How Discord Uses My Data (`pages/data_privacy.rs`): the switches
  Use data to improve Discord (turning it off asks first, in a card under
  it, as Discord's client does) and Use data to personalize my Discord
  experience, each with Learn more; and Request all of my data, whose
  Request My Data opens a card (Submit Data Request) with the kinds to
  include (Messages, Servers, Activities, Your Activity, Support Tickets)
  and I've changed my mind or Request My Data, then Request received. What
  Discord says of the last request shows under it: it's being prepared and
  goes to the account's email, or why a new one can't be asked for now
  (the email isn't verified, a staff account, or the date it can be
  asked again). See [data and email](../discord/README.md#data-and-email).
- Registered Games: sharing the game played (Discord keeps it), Status while
  playing (`status_while_playing`, off unless turned on, and
  `playing_status`: Do Not Disturb, Idle or Invisible, Do Not Disturb
  unless chosen), Per-game settings (`per_game`, off unless turned on, and
  `per_game_rules`: a row a game, added from those seen this run or named
  by hand; see [the window](window.md#the-window-and-the-desktop)),
  ACTIVITIES SHOWN, Ignore Activities' list of the games
  and activities seen this run and those listed, each with a switch
  (`ignored_activities`, or with Show only the ones turned on,
  `only_allowed_activities`, `allowed_activities`), see
  [Game detection](../discord/people.md#game-detection), and the games
  named by hand, added, edited and removed, which detection takes at once.
- Activity Privacy (`pages/privacy.rs`): which servers joined later see
  the activity (all, those of 200 members or fewer, none), a switch a
  server for those joined already, and whether friends and voice channel
  participants join the game without asking.
- Clips (`pages/clips.rs`) and Game Overlay (`pages/overlay.rs`), both off
  unless turned on; see [Calls](calls.md#clips).
- Updates (Aggiornamento in Italian; the About page in the code): the build with Copy version, the update switches (Go back if a new version doesn't start among them, where a copy replaces itself), Go back one version, Try another BACKCORD ([packaging](../packaging.md#trying-another-backcord)), the releases
  (Updates in [the window](window.md#the-window-and-the-desktop)), and
  the links.
- Services & Privacy (`pages/trust.rs`): every service outside this computer
  BACKCORD can talk to (`pages/trust/services.rs`), with its hosts, what it's
  sent, when, and Go to Its Switch, which opens the setting or the plug-in's
  card; Discord alone is marked as needed, and those without a switch say why.
  The list is written by hand, and `tests/trust.rs` looks for hosts in the
  code of every crate: one that's in none of the lists fails it, as does one
  that's gone. It can't tell an address made as BACKCORD runs, nor one
  written without `https://` under an ending it doesn't know (`ENDS`). Then a
  table of the custom plug-ins and what each may use (internet, files,
  programs, Discord), from their `plugin.toml`; and the problem report
  (`backcord_core::problem_report`): the version, Windows and its build, the
  graphics cards, a few settings, the times the window stopped answering, the
  week's slow frames while they're noted, and the last 20 different warnings and errors of `backcord.log`. It's made when asked, shown, and copied only then;
  nothing is sent. Its cleaning keeps what's known to be harmless rather than
  taking out what looks private: only words in `problem_report/words.txt` and
  short numbers on their own stay, and names BACKCORD knows go even when
  they're such words. An error said in words that aren't in the list reads
  `[removed]`: add them there, never a name.
- What Discord changed (`pages/discord_changes.rs`): what BACKCORD noticed by
  itself (`backcord-discord/src/changes.rs`), the newest first, with Copy Report
  and Clear; NEW marks what came since the page was last open, and nothing
  else in the window tells of it. It has the gateway's and the calls' events
  and opcodes BACKCORD doesn't know (`IGNORED_EVENTS` are known and of no use),
  answers and messages it can't read, with the field gone or of another type,
  requests refused with 404, 410 or 400 and a code it has no words for on that
  route, and message, channel, component and relationship types newer than it.
  A new event has its fields too, two levels deep, by name and type
  (`voice_states[].user_id: text`): only names in small letters, and none of an
  object with ids for names, so what an unknown event is can be read off the
  report. An event BACKCORD then manages to read leaves the list
  (`changes::event_read`), as [voice batches](../discord/voice.md#voice-states-in-batches) do.
  Each has when it was first and last seen, how many times, and Discord's
  build number then. Names and types alone are kept, never a value: a route
  keeps only the words in `ROUTE_WORDS`, so a new route's words go there. The
  code that reads a payload calls it once reading failed, so what works costs
  nothing, and it asks Discord nothing. At most 200 are kept, in
  `discord-changes.json`, written off the window's thread at most once a
  minute and as BACKCORD ends.
- Security (`pages/security.rs`): a proxy and encrypted DNS for every
  connection (`backcord-discord/src/net.rs`), which take effect on the next
  start. Every HTTP client is made through `net::configure` or
  `net::https_client`, which a test there checks, and follows no redirect from
  HTTPS to HTTP (`net::never_to_http`). [What each connection
  obeys](#what-each-connection-obeys) lists the rest. The saved account is read
  while the window still reads these settings, so its client waits until
  they are in place (`net::hold`, released in `App::new`). A SOCKS5 proxy looks the
  hosts' names up itself; when the encrypted DNS fails, the lookup fails
  rather than asking the system's. A proxy, or VLESS
  Tunnel (`vless_tunnel.rs`: Xray's SOCKS5 port on 127.0.0.1, a free one
  unless one is written, with a login made anew each run; its config is
  deleted once Xray has read it; it opens on a thread of its own while the
  window is up, up to 8 s, in which everything waits for it or fails,
  `net::hold_for_tunnel`, and a banner says so after one), that is on and can't be used closes the
  network (`net::block`): nothing connects, and a banner, on the sign-in
  screen too, says why, with Retry and Connect directly, which starts
  BACKCORD again without it for that run alone (`tunnel.rs`). With a proxy
  or tunnel on:
  - Web views (Activities, videos, captchas) go through it by a SOCKS5 door
    without a login at a free port of 127.0.0.1 (`net::web_way`), as
    Chromium signs in to no SOCKS5 proxy. It is open only while a web view
    is, and on Windows takes only the connections of BACKCORD's own web
    views, known by the process each comes from (`web_door.rs`): any other
    program is refused, and so is one whose process can't be told.
    SmartScreen's check of their pages is off meanwhile, as it may ask
    Microsoft around the proxy. Encrypted DNS without a proxy doesn't reach
    web views: they follow the proxy and the lookups Windows has set, as a
    door around those would show the address a Windows proxy hides and could
    break an Activity's own voice. The setting says so.
  - The browser doesn't go through it. A video that can't play in its web
    view isn't handed to the browser, and a captcha is only once the person
    says so, in a banner or by opening it again.
  - Plug-ins with Network or full access get an error from `backcord.http`,
    and Network Diagnostic, Trace Route and Video Download don't run: all go
    straight. No
    plug-in runs before the proxy or tunnel is in place (`net::wait_released`).
    A program a plug-in with full access runs is not held back.
  - Calls' sound and video go over UDP straight to Discord unless [Voice
    Relay](../discord/voice.md) is on. In a call that goes so, a notice over
    the conversation says it once, until Voice Relay is set otherwise
    (`call_tools::say_direct`).
  - Matrix, in builds with it, goes through it for messages and files
    (`net::matrix_client`). Its calls can't: LiveKit's library opens
    connections of its own, so BACKCORD doesn't join one with a proxy, a
    tunnel or the encrypted DNS on, and says why.

  What's fetched from an address a stranger chose (Link Check, page
  previews, Unlock Embeds, plug-ins' files) goes through them too, without
  cookies, and never to this computer or the local network, by name,
  address or redirect (`backcord-discord/src/safe_fetch.rs`); then PROTECTIONS, each off unless turned on and acting at once,
  switched in the core's `security.rs`:
  - Invisible Characters (`invisible_chars`): what's sent and edited loses
    its zero-width, direction-changing and other invisible characters
    (`without_invisible`, before anything else reads the text), but the
    zero-width joiners inside an emoji sequence, which would split it.
  - Suspicious Files (`suspicious_files`): an attachment's card says, in
    red with a red edge, when its name is a program's (`.exe`, `.scr`,
    `.bat`, `.js`, `.lnk`, `.apk`, `.desktop`...), a program's behind a
    harmless extension (`photo.jpg.exe`), an Office document with macros
    (`.docm`, `.xlsm`, `.pptm`, `.xlam`, `.dotm`), or has control or
    format characters (Unicode's Cc and Cf), slashes, or dots and spaces at
    its end. Names alone are checked. Hidden characters show as
    `[U+XXXX]` with it off too.
  - Scam Links (`scam_links`): the Discord AntiScam project's list of scam
    domains (`backcord-discord/src/scam_links.rs`), read from GitHub, kept
    in `scam-links.txt` and read again after 12 hours, held as one block of
    text and the sorted starts of its lines. A message whose text or embed
    links go to a listed domain, or one under it, has a red warning under
    it (`ChatMessage::scam_links`); a new list renders the channels' messages
    again the next time they show.
  - Encrypted Messages (`encrypted_messages`): a Discord channel's, DM's
    or group's menu has Encryption Password… (`secret_chat.rs`): a password
    of 8 characters or more, shown or hidden, and Encrypt the messages I
    send here (on). The passwords are kept by channel id in
    `discord-secret-chats.json`, encrypted for the login as the drafts are.
    While the system won't read them (an antivirus or a backup holds the
    file, or the credential store gives no key), a message, an edit or a
    forward's note in the clear isn't sent to any Discord chat whose
    password isn't known, and says why (`security::unsealed_refusal`); they're
    read again every 15 seconds. One the last start left never goes by
    itself: it shows as not sent, with Send again.
    One written before its chat's password was set, and still waiting (Undo
    Send, a slowmode, no connection, its files uploading), isn't sent in the
    clear either (`security::written_clear`, `unless_sealed`): sent again,
    with Send again too (`Pending::seal`), it's encrypted, or stays unsent and
    says so when that makes it too long for Discord. A GIF picked goes as its
    public link, not encrypted.
    IRC Bridge, Folder Mirror's text files, the headless panel, `backcord
    cli send` and custom plug-ins can't encrypt: they refuse text for a chat
    that sends encrypted, and for any whose password can't be told now
    (`security::clear_refusal`). Their files alone still go, as the
    window's do, unencrypted. Headless mode and `backcord cli` read the
    linked login's passwords as they start (`cache::secret_chats_in`), so
    one set in the window later is known at their next start.
    A notification says "Encrypted message", not what it opens to.
    A message sent where it's on goes as `🔒bkc1:` and, in URL-safe base64,
    a random 12-byte nonce and the text sealed with AES-256-GCM, its channel
    id as associated data, under a key made from the password and the
    channel id by PBKDF2-HMAC-SHA256 in 600,000 rounds, made once and kept
    in memory (`backcord-discord/src/secret.rs`). Each part of a long
    message is sealed on its own and holds less, so it fits Discord's limit
    once sealed; an edit is sealed too. One that comes is opened before
    anything else reads it and shows with a small lock, or as "Encrypted
    message" when the chat's password doesn't open it
    (`ChatMessage::sealed`). Encrypted messages ping no one, and Discord's
    search doesn't find them.
  - App Lock (`app_lock`, `app_lock_password_hash`, `app_lock_after`),
    under LOCK (`app_lock.rs`): a password of 8 characters or more, kept
    only as `pbkdf2-sha256$600000$salt$hash` (`secret::lock_hash`, compared
    in constant time); BACKCORD starts locked, and locks again after the time
    chosen with nobody using it (never, 1, 5 or 15 minutes, an hour; 5 by
    default, checked every 15 seconds) or with Lock Now, and unless it's
    never, on Windows as Windows is locked or goes to sleep
    (`src/session_end.rs`). Locked, the window shows only the password
    field, which has the keys, under a title bar with only its own buttons;
    the inbox, notices, DevTools, tabs and panels aren't drawn, the call's
    popped out videos, the overlay and picture in picture are empty, a video
    from the web stops, the title names nothing, and the taskbar's badge has
    no count. A video or voice message
    playing pauses; the mic test, the microphone's meter, a camera tried in
    Settings or before a call, and a voice message being recorded end. The chat windows lock
    with it, or once they've been idle as long themselves, and open with it;
    a new password or time, or App Lock turned off, reaches them at once.
    So does a window of another account (Account Windows, Double Call) with no
    App Lock of its own (`account_lock.rs`). It reads the main window's from
    `layout.json` two folders up as it starts, so it starts locked, also with
    the main window closed, and opens with that password written there or in
    the main window; a main window that starts locked locks those open. One
    that can't read those settings starts locked too, and reads them again as
    a password is tried. The lock says whose password it asks and that
    unlocking the main window opens it too, or what to do when those settings
    can't be read (`account_lock::whose`). Its Settings say it goes by the main window's, which
    is turned off only there; a new password, with the main one's written,
    gives it an App Lock of its own, and it hears the main one no more. It
    listens on a named pipe, or off Windows a socket only this account may
    write to, with a random name it leaves in `app-lock.WORD.link` in its
    folder. The main window writes there, as it locks, opens or changes its
    settings, a line of JSON (`account_lock::Told`) with those settings, the
    salted hash among them, which never goes in an argument, the environment
    or a log. A line it can't read, or a pipe it can't listen on, locks it; the
    main window closed or crashed changes nothing, and its own time without
    use goes on locking it.
    The login is in the system's credential store, one for every data folder,
    so a BACKCORD started on another folder (`--data-dir`) with no App Lock of
    its own goes by the usual folder's (`backcord_core::app_lock_file`), read
    as it starts: the portable folder's, or the user's own. A portable folder
    whose App Lock was never turned on or off goes by the user's own too.
    Usual settings that can't be read lock it when they, or a copy of them,
    name a password, or when Windows won't give the file; where none was
    ever set nothing shows. The preview has no account and isn't locked by
    another folder's; left for the sign-in screen, it is
    (`account_lock::left_preview`). The fake Discord of the tests,
    which never reads the saved login, isn't locked by one either.
    While App Lock is on in the folder, or over it, `backcord cli` runs only
    `help` and `status` and ends the others, `enable` among them, with code 6;
    `backcord --headless` doesn't start. Neither asks for the password.
    What asks for something from outside waits for the password
    (`app_lock::refuses`, `heard` and `keybind`): shortcuts, dropped files,
    a notification's click and buttons, links and commands of a later start,
    the tray's Settings and statuses, a controller; MCP Server answers that
    BACKCORD is locked, and an Activity asking to use the account is refused.
    The connection and calls go on, and muting,
    deafening, leaving a call and ending a stream work. Notifications say
    "New message" or "Incoming call" with no picture, name or button, and
    those shown before go. After four wrong passwords each one more waits,
    15 seconds and then twice as long, up to 15 minutes. The count
    and the wait are kept on disk: starting BACKCORD again takes none away, and
    the windows under one lock count together. Each try counts before it's looked
    at, and the right one clears the count. Changing the
    password and turning App Lock off ask for the current one; forgotten,
    `app_lock_password_hash` taken out of `layout.json` with BACKCORD closed
    takes the lock away. Settings Backup leaves the hash out, its daily copies
    all of App Lock, and `--repair`
    puts Startup Integrity Check's copy back with App Lock as it is now, or,
    when `layout.json` doesn't read, as the last start read it.
  - Private Bookmarks (`private_bookmarks`): Bookmark Privately keeps the
    message in `discord-private-bookmarks.json`, encrypted for the login,
    rather than in Discord's saved messages; they list among Discord's, newest
    first, read from there before the first is added and again as Discord's
    list comes. Each change is made to what's on disk then, off the window's
    thread, so a chat window's and the main one's are both kept. A reminder set on one moves it to Discord, which keeps reminders;
    the copy here goes once Discord took it. A bookmark of the same message
    taken away on Discord leaves the one here.
  - OpSec Autocorrect (`opsec`, `backcord_core::opsec`): before a message
    goes, its own English and Italian lists put back accents and
    apostrophes and fix common typos and shorthand; spaces, repeated
    `!!`/`??`/`,,` and sentence capitals are evened out. Code, links,
    `<...>`, mentions, `:emoji:` and slash commands stay as they are.
  - Clean Delete (`clean_delete`): deleting one of this account's
    messages (one it may edit) edits it to `.` first, its files kept, then
    deletes it (`Command::Delete::scrub`), so other clients' loggers keep a
    dot. Deleting goes on if the edit fails.
  - Encrypted Archives (`encrypted_archives`): Modify Attachment has
    ENCRYPTED ZIP, a password and Encrypt as ZIP, which replaces the file
    waiting with a ZIP of it encrypted with AES-256 (`security::encrypted_zip`,
    Deflate under 32 MiB), written in the temporary folder's
    `backcord-encrypted-zips` off the window's thread. Until it's there the
    file says Encrypting… and its message doesn't go; a ZIP over the room's
    limit leaves the file as it was, and a notice says why.
  - Image Metadata (`strip_metadata`) and Anonymous File Names
    (`anonymous_names`), under FILES: a JPEG, PNG or WebP goes without its
    EXIF, XMP and comments, and any file with a random name. They act on
    what's sent to Discord, by External Upload and Anon.li Drop, and by
    Folder Mirror and `backcord cli` (`security.rs`'s `outgoing_file`,
    `outgoing_copy` and `private_file`). A picture the metadata can't be
    taken out of (HEIC, AVIF, JPEG XL, TIFF, DNG or a damaged one) isn't
    sent: its message stays, not sent, with its text and files and says why,
    to send again once the setting is off. For a host outside Discord a
    picture that had metadata is copied clean in the temporary folder's
    `backcord-outgoing`, deleted as the upload ends; any other file is read
    where it is.
  - Anon.li Drop (`anonli`, `anonli_api_key`, `anonli_days`), under FILES:
    the composer's + menu has Upload with Anon.li Drop, which encrypts the
    file here with AES-256-GCM in 50 MiB chunks and uploads it to anon.li
    with the account's API key (`ak_...`), kept 1, 3, 7 or 30 days; the
    link, with the key after its `#`, goes into the draft of the
    conversation the file dialog was opened in, or is copied if another is
    open by then (`backcord-discord/src/anonli.rs`). Settings Backup leaves
    the key out.

- Advanced protection (`hardening.rs`), at the foot of Security's page
  under its ADVANCED PROTECTION heading, which folds it all (no page of its
  own; a search for its settings, or for Hardening, finds Security):
  a client mod's hardening plug-in (credits in `THIRD_PARTY.md`) where a
  native client has something to protect; the browser-identity spoofs, Electron's and the CSP have nothing
  to act on here and are left out, and its proxy is Security's. Its logs
  are looked at each second while Security shows, and read again as they
  change. In groups:
  - ATTACHMENTS AND EMBEDS: Warn about suspicious attachments is
    Suspicious Files; Block embeds from unknown sites (`block_embeds`,
    `embed_domains`) hides an embed unless every address it names
    (`Embed::sources`, as the site gave them, and its icons) is https,
    without credentials or port, on the allowlist or under it
    (`backcord_core::hardening`); a line "Embed from <host> hidden" shows
    it once when clicked. Don't autoplay GIFs is Messages' `animate`
    (Pointed, or Always); videos never autoplay.
  - NETWORK PROTECTION: the request firewall (`firewall` and its lists,
    `backcord-discord/src/firewall.rs`). `net::configure` gives clients a
    `reqwest::Proxy::custom` while it or the request log is on, which
    reqwest asks for each new connection with only `https://host/`; a
    blocked one goes to `http://127.0.0.1:9` and fails at once. The
    Discord API's `send_checked` and `send_file` ask again per request,
    with the whole address and method. Exact allowed, exact blocked,
    wildcards, then blocked patterns unless an allowed one matches. Record
    blocked events keeps 100 in memory, grouped by rule within 10 s.
    Don't send typing status is Silent Typing.
  - REQUEST LOG (`request_log`, `request_log_retention`,
    `request_log_limit`): addresses without query, method, state, source
    and time, in memory, searched, filtered, a page at a time, ruled into
    the exact lists, and exported as JSON.
  - MICROPHONE AND MEDIA: Allow camera, microphone and screen sharing
    (`allow_*`), each refused in the core (`Camera::open_at`, the call's
    microphone, `GateMeter`, `Recording`, `voice_command`) with a
    notice, and allowed for 1, 5 or 15 minutes; when that ends, the camera,
    stream, call microphone, voice message being recorded and mic test stop
    (one recorded already waits on to go). Block the
    microphone outside calls; release push-to-talk on losing focus (off:
    BACKCORD's is global); push-to-talk's time limit (`ptt_limit`, 60 s,
    `push_to_talk::held`). The microphone's level in the call's menus and
    for the animated avatar doesn't open it either, nor does Voice's
    sensitivity bar, which stops with the permission. Muted, the microphone is already closed, and
    it closes on leaving a call.
  - LINKS: Block unsafe links (`hardening::link_refusal`, in
    `browser::open`, which every link goes through; on or off, a web
    view's page gets only web pages opened, and links to files, scripts
    and Windows' own parts (`search-ms:`, `ms-msdt:`, `shell:` and others,
    `hardening::SYSTEM_HANDLERS`) stay closed) and Open links in, a
    browser found on this computer (`links_browser`,
    `links_browser_path`); one gone keeps links closed, with a notice.

A setting that came with an update has a NEW tag after its name, and its
page's row in the list one too, until Settings leaves that page; what was
seen is kept in `layout.json` (`seen_new`), with the version a fresh
install has met (`first_version`). Which settings are tagged and when one
is new is the core's (`backcord_core::new_tags`); `form::new_tag` draws
it.

## What each connection obeys

A source test (`net.rs`: `no_http_client_goes_around_the_proxy`,
`nothing_connects_on_its_own`, `reqwest_is_the_only_http_library`) fails when
something new connects without being made by one of the shared builders or
named there with why. A closed network is `net::block`'s.

| What connects | Made by | Proxy or tunnel | Closed network | Encrypted DNS | HTTPS to HTTP |
| --- | --- | --- | --- | --- | --- |
| Discord's API, a bot's, and files | `api.rs` (`connecting`), `bot_api.rs` | yes | refused | yes | never |
| Updates, scam links, DeArrow, Invidious, the desktop identity | `net::https_client`, `scam_links.rs` | yes | refused | yes | never |
| DISBOARD, Spotify, music and media services, voice regions, webhooks, translations, Anon.li, file hosts, sign-in links | `net::configure` | yes | refused | yes | never |
| Addresses strangers choose | `safe_fetch::builder` | yes | refused | yes | never |
| Plug-ins' requests | `net::plugin_client` | refused with one on | refused | yes | never |
| The encrypted DNS itself | `net.rs` (`doh_client`) | yes | refused | the system's, for its own name | never |
| A LibreTranslate and osu!'s tosu or gosumemory on this computer | `net::here_client` | never leave this computer, nor by a redirect | | | |
| Gateway, voice signalling, Spotify's socket, linking by QR code | `websocket::connect` | yes | refused | yes | no redirects |
| Web views | `net::web_way` | yes, by the door | not opened | no: Windows' proxy and lookups, unless a proxy or tunnel is on | the browser's rules |
| Calls' sound and video | `voice_relay::connect` | only with Voice Relay | refused | no names | |
| Network Diagnostic, Trace Route | `nat_check.rs`, `trace_route.rs` | not run with one on | not run | yes | |
| Video Download | yt-dlp, a program of its own | not run with one on | not run | no: the system's | yt-dlp's rules |
| OBS, Aurora, XSOverlay, Xray's port | this computer alone | | | | |
| Matrix's messages, files and sign-in, in builds with it | `net::matrix_client`, given to its library | yes | refused | yes | never |
| Matrix's calls, in builds with it | LiveKit's library | not joined with one on | not joined | not joined with it on | |

A Matrix homeserver's redirect is followed within that server. Only a file's
download or thumbnail, or a `.well-known` lookup, may go on to another
server, over HTTPS, on the internet as far as its address says itself, and
without the access token; a sign-in or anything else sent on is an error
(`net::refused_by_matrix`). A homeserver on this computer, for development,
is asked straight. The local test stack's own tools (`experiment.rs`,
`voice_demo.rs`) make their accounts on `localhost` alone, with the
library's client.

## Activities & Authorizations

Deauthorizing an app here also forgets that an Activity of its name was
allowed to use the account, so it asks again.

Discord's Connections, with Authorized Apps under them on the one page
(`pages/linked.rs`), in User Settings; a search for this name or for
Authorized Apps finds it. Each of the two reads its list as the page shows (`AppState::linked`), says Loading...
until then, Something went wrong... with Retry when the read fails, and
for an account with no Discord only "Link a Discord account to see this
page."

- Connections: what they're for, the logos of ten services with View more,
  Add New Connection and Refresh; then how many there are, and each
  connection's card, its logo, name, service and verified tick, Disconnect,
  and its switches, or for a revoked one Reconnect, and Join for the servers
  it opens. A refused change or link says why above.
- Add New Connection and View more open a dialog with every service, each
  opening its page in the browser. Bluesky and Mastodon ask for the handle
  first; Domain for the domain, then shows what to put in its DNS record or
  its file, each with Copy, and Verify. Escape closes it.
- Authorized Apps: each app's card, its icon, name, the day it was
  authorized, Deauthorize, its description and PERMISSIONS, what each scope
  lets it do.

Disconnect and Deauthorize ask first in a dialog over the card (Unlink
{name}, Deauthorize Application), which Escape, Cancel or a click outside
closes; its error stays in it. Discord's protocol is in
[Connections and authorized apps](../discord/README.md#connections-and-authorized-apps).

## Billing Settings

The last group has Nitro, Subscriptions and Billing, which
open on Discord, and (`pages/inventory.rs`) Server
Boost and Gift Inventory, which a search finds by their names or by Transfer
Boost, Active Boosts, Redeem Codes and Gifts I Purchased. Each page reads
its list as it shows (`AppState::inventory`), says Loading... until then,
Something went wrong... with Retry when the read fails, and for an account
with no Discord only "Link a Discord account to see this page." The
preview has its own boosts and gifts, and says it can't change them.

- Server Boost: Discord's words on boosting and its 7-day cooldown; a
  Your Plan card with the account's Nitro (Nitro, Nitro Basic, Nitro
  Classic or No Nitro) and, when it comes from a Nitro Squad, whether as
  its owner or a member; what the last change did (in the live colour); the unused boosts under "You
  have N unused Boosts", each with Select a Server; then Active Boosts,
  each card the server's icon and name (Unknown Server for one this
  account isn't in), Since its day, Cooldown until a day with Discord's
  countdown under it, or Pending Cancellation in red, with Transfer Boost
  (greyed while the cooldown runs) and Cancel or Uncancel Boost
  Subscription. Transfer Boost and Select a Server open a dialog over the
  card with Search servers, which takes the keys, and up to eight of the
  Discord servers whose names hold it, the boost's own left out; a click
  asks before moving it (the current server and where it goes) or
  putting it there, with the cooldown it starts. Cancel asks with Yes,
  Cancel Boost, Uncancel with Yes, Uncancel Now. Escape, Cancel or a
  click outside closes the dialog, except while Discord answers; its
  error stays in it.
- Gift Inventory: Redeem Codes, a field that takes a code or a gift link,
  whose Redeem (or Enter) opens the gift's dialog as a clicked link does,
  or says Invalid code entered; then Gifts I Purchased, each kind's card
  with its name and length, its copies, each link hidden with Copy and
  Revoke and when it expires, and Generate Link while there are more
  copies than links. A refused link says why above the list.

See [Server Boosts and gifts](../discord/README.md#server-boosts-and-gifts).

## Plugins

Plugins (`pages/extras.rs`: its cards in `extras/cards.rs`, the page in
`extras/page.rs`, the gears' dialogs in `extras/dialogs.rs` and beside it),
the first page of the column's PLUGINS group,
has a card for each feature, its switch with what it does and its
own choices under it while it's on, each kept in `layout.json`. The cards
are in sections, in this order: Writing and sending, Messages and chat,
People and friends, Notification plugins, Servers and lists, Voice and
calls, Streams and camera, Media and files, Status and activity, Profile
and Nitro, Other tools. `PluginGroup::of` picks a card's section from its
switch; a section the search leaves empty isn't shown, and a test fails
for a card no section names. A click on a section's heading, which shows
how many cards it has, folds it shut or opens it again; the folded ones
are kept (`folded_plugin_groups`), and a search opens them all. The search
takes every word of a name in any order, whatever the accents, a phrase of
what a plugin does (its card then says it), and the English name in any
language; the cards it finds by name come first, and it looks through the
custom plugins too. Beside it, All, Turned on and Turned off narrow the
page, with or without a search. A switch that changes what messages are
drawn with (Role Colors Everywhere, Mark user, Local Nicknames, User PFP,
Edit Users, Disguise, LarpCord, Link Scams, Encrypted Messages) has the
conversation shown rendered again at once (`Action::RenderAgain`), with no
request. The cards
about another page's subject show on that page instead, under a Plugins
heading of its own (Themes, Chat, Voice & Video, Notifications,
Content & Social, Security and Advanced), and those that are tools of
their own on Tools; Plugins' search still finds every card. A plug-in of a
batch names its page beside its name (`BatchPlugin::home`), and the other
cards' are in `pages/plugin_homes.rs`. How to add one is in
[Adding a plug-in](plugins.md).

Of the cards below, these start on: where someone is online (Emulate
Platforms), Follow, Mark user, Quick Reply, Message Click Actions,
Clickable Roles, Permissions Viewer, View Icons, Stream Proof (its button in
the header bar, with Local Blur and Auto Stream Proof on), Message Logger
(with Log my own messages), Silent Typing (this account's typing isn't
shared), Split Long Messages, No Push To Talk, Message Link Previews, Play
videos in messages, Relationship Notifier and LarpCord. The rest start off:

- Emulate Platforms (`platform_indicators`, `emulated_platform`,
  `emulation_depth`): where someone is online shows beside their name in
  the member list, a message's author line and a profile's username line
  (`Ctx::platforms` in `looks.rs`), a monitor, phone, globe, gamepad or VR
  headset for each platform, in its status's colour, its name on a
  tooltip. Its dialog chooses the platform this account says it's on, none
  by default, in two rows, and how much of it it says, low, medium or high;
  [people](../discord/people.md#where-someone-is-online) has what each says.
- Anti-Disconnect (`anti_disconnect`, off by default), Auto Unmute
  (`auto_unmute`, off by default) and Follow (`follow_voice`): see
  [voice](../discord/voice.md#anti-disconnect-and-follow). Anti Nickname
  Change (`keep_nickname`, off by default): see
  [people](../discord/people.md#anti-nickname-change). Mark user
  (`mark_users`, on by default): see
  [people](../discord/people.md#mark-user). Anti Group Call
  (`anti_group_call`, off by default): see [DM calls](../discord/voice.md#dm-calls).
  Room mode (`room_mode`, off by default) adds a button to the call's
  controls: its popup (`call::popups::room`) is a square with this account
  at its middle and the others' faces dragged anywhere on it, kept in
  `room_places`, and a Reverb slider (`room_reverb`). `backcord_core::room`
  pans each voice with the far ear a little later, muffles and quietens the
  back and the distance, and adds a Freeverb-like room over the call. Stereo,
  as a music bot's, is never made mono: its two channels are two points
  around its place, at the ears in the middle and nearer together at a side.
  It's taken for stereo after 100 ms of it, not one odd frame, and then for
  the rest of the call, so it starts as wide each time it's heard again.
  A voice dragged elsewhere, or found to be stereo, gets there over 20 ms.
  Summon Henchmen (`summon_henchmen`, off by default) shows its button
  beside the soundboard in Discord calls; turned off, those summoned are
  dismissed (`backcord_core::henchmen`). While it's on, a Discord
  message with reactions has **Henchmen: react with all** and **Henchmen:
  take the reactions back** in its menu: see
  [messages](../discord/messages.md#henchmen-react-with-all).
  Media Only and Text Only ("Solo media", "Solo testo"; Messages and chat;
  `auto_purge_on` keys `media_only` and `text_only`, off by default,
  and `media_only_others` and `text_only_others` for "Others' messages
  too, where I may", off by default; `auto_purge_text` keys
  `media_only_minutes` and `text_only_minutes` for a time of one's own,
  1 to 10080 minutes; `auto_purges`, the chats they run in, as the core
  keeps them, rewritten each time they change): a chat's menu and a
  thread's More offer "Media Only every…" and "Text Only every…" with the
  times, and Stop; the header shows which runs and how often (`auto_purge.rs`,
  `settings/pages/purge_plugins.rs`). See
  [messages](../discord/messages.md#media-only-and-text-only).
  Auto Delete (`auto_delete`, off by default, `auto_delete_after`, the
  place of its dialog's time, 5 minutes unless chosen, and
  `auto_delete_since`, when it was last turned on or off, in Unix ms, never
  in a backup): see
  [messages](../discord/messages.md#auto-delete).
  Auto-bump (`auto_bump`, off by default, `auto_bump_channel`, the
  channel's ID as written, `auto_bump_user`, the account that set it up,
  which it bumps as alone, and `auto_bump_last`, when it last bumped, in
  Unix ms, kept as the core says): its dialog has the switch with the
  warning that automating commands goes against Discord's and DISBOARD's
  terms under it in red, the channel's ID, with an error under it when it
  isn't one or Discord's side can't bump there, and the last and next
  bump, as calendar words (`AppState::auto_bump`). On with a channel's ID,
  it reaches the core as `extras::set_auto_bump`, at start too; see
  [messages](../discord/messages.md#auto-bump).
  Auto Voice Status (`auto_voice_status`, off by default, and
  `auto_voice_status_text`): its dialog writes the status in the same field
  as the bio's, Markdown shown as it's written, with the emoji picker's
  button and the formatting panel's (`format::Target::AutoStatus`), up to
  500 characters, and lays out how it shows under it, custom emoji as their
  pictures; see [voice](../discord/voice.md#anti-disconnect-and-follow).
  Custom Activity (`custom_activity`, off by default, and
  `custom_activity_data`): its dialog writes the Rich Presence shown, as
  Vencord's CustomRPC does: a name, a type (Playing, Streaming, Listening,
  Watching, Competing), two lines with their links, a stream's address,
  times (none, since it's set, the time of day, or from a start to an end
  `HH:MM` today), an application's id with a large and a small image and
  their texts, two buttons and a party's size. See
  `backcord_discord::custom_activity`: it goes before what a game says over
  Rich Presence and what detection finds, while sharing the game is on;
  an image's name is the application's own Rich Presence image, an address
  goes through Discord's media proxy (`/applications/{id}/external-assets`).
  Music Rich Presence (`music_presence`, off by default, and
  `music_presence_data`): its dialog chooses Last.fm or ListenBrainz, the
  username and, for Last.fm, the account's API key, and whether the linked
  Spotify's song goes first (on unless turned off). See
  `backcord_discord::music_presence`: the service is asked every 20 s
  while it's on (Last.fm's `user.getrecenttracks`, ListenBrainz's
  `/1/user/{user}/playing-now`), and the song playing shows as Listening,
  in the music's place beside the game, with its title, artist, album,
  cover through Discord's media proxy and an Open song button; it goes
  once nothing plays.
  Follow adds Follow, ticked while following them, to the menus of another
  Discord user, after Call: theirs in the member list, by a message, as a
  friend, and their voice menu in a channel's list or on a call's tile;
  turned off, it stops following.

- Quick Reply (`quick_reply`), Message Click Actions (`click_actions`,
  with `click_double` and `click_delete`, on), Reply Ping Control
  (`reply_ping_control`, `reply_ping_mode`, `reply_ping_always`,
  `reply_ping_never`), Silent Message Toggle (`silent_toggle`,
  `silent_toggle_stays`), Text Replace (`text_replace`,
  `text_replace_rules`) and Scheduled Messages (`scheduled_messages`),
  the first two on by default and the rest off (`pages/composing.rs`): see
  [writing](writing.md#plugins-for-writing).
- Blanks in Saved Replies (`reply_blanks`, off by default), in Custom
  Commands' gear over the list of its texts (`custom_commands`;
  `pages/saved_replies_page.rs`): see [writing](writing.md#plugins-for-writing).
- Quick Delete (`quick_delete`), Send Timestamps (`send_timestamps`, with
  `timestamp_keys` for its Alt+T) and Game Activity Toggle
  (`game_activity_toggle`), all off by default (`pages/quick_tools.rs`,
  the window's side `quick_tools.rs`): see
  [writing](writing.md#plugins-for-writing) for the first two.
  Game Activity Toggle puts a gamepad on the account card, after the
  microphone's and the headphones' pairs, while Discord is linked: it flips
  Game activity's Share the game you play (`Action::ShowGame`, the
  account's `show_current_game`), and is struck through and red while the
  game isn't shared.
- Clickable Roles (`clickable_roles`): a role's chip on a profile opens the
  card of who holds it (`info_cards.rs`), as a role mention does.
- Permissions Viewer (`permissions_viewer`): a member's menu in a server
  offers Permissions, a server's, channel's and category's menus My
  Permissions, and a role's card a Permissions button, each opening its
  window (`permissions.rs`, the layer `Permissions`); see
  [servers](../discord/servers.md#permissions-viewer).
- View Icons (`view_icons`, `icon_format`, `icon_size`): a large profile's
  avatar and any profile's banner open large (`icon_viewer.rs`), and the
  menus of a person and a server offer View Avatar and View Icon. A
  picture on Discord's CDN is asked for at the format and size chosen; a
  moving one as a GIF.
- Stream Proof (`stream_proof*`, `stream_proof.rs`; the chat windows follow
  the main one's, `chatwin::tell_proof`): a button on the chat
  bar or the header turns it on and off. While on, Local Blur shows
  messages as "Hidden by Stream Proof." until shown one by one, Blackout
  Stream leaves the window, Picture in Picture, a video popped out and the
  web player over it out of captures on Windows
  (`SetWindowDisplayAffinity`), and Auto Stream Proof follows this
  account's Go Live, but for a whiteboard or a video file, which show nothing
  of this PC, and leaves on what was turned on by hand. A screen isn't shared
  before the chats are hidden for real: the order waits until the main window,
  Picture in Picture and those popped out of a call have presented a frame
  drawn since (`iced_runtime::work::presented_at`) and each chat window and
  account's window has answered that it has, then 100 ms more. A
  window that hasn't after 400 ms (under a game in full screen, with the
  graphics card busy), and the main window at once while it's minimized, is
  left out of captures on Windows until it presents such a frame, and the share
  goes on; each chat window and account's window does so for itself before it
  answers. On this screen the window looks as ever. Where captures can't leave
  it out, or a window answers nothing, nothing is shared after 2 seconds, what
  was shared before stays, and a notice says so. The last thing picked counts,
  and Toggle Screen Share pressed again calls it off. The accounts' windows
  hide and show with the main one's (`account_lock::tell_proof`), and answer
  in `stream-proof.done` in their folder; `windows/stream-proof.json`, replaced
  whole, tells one that starts meanwhile. It's the same whichever window shares: a chat
  window asks the main one (`chatwin::tell_asks`), and an account's window
  leaves what it asks in `stream-proof.asks` in its folder and says so to the
  main window (`account_lock::tell_asks`), which listens as they do once it
  has accounts' windows, for that alone. The main one hides its chats, has
  every other window hide theirs, and answers once all have, the account's in
  `stream-proof.heard` in its folder. With the main window closed the account's
  window tells the others itself. They come back once the last share is over,
  once a chat window that shared ends, or within about ten seconds of an
  account's window that shared ending by itself: it's looked for every five
  seconds, only while one shares. Turned off by hand in one window, that one
  shows its chats until the next share. With Local Blur and Blackout Stream
  off, or Stream Proof turned off by hand, nothing waits. Turn
  On with OBS or XSplit turns it on as well: it looks for `obs` and `XSplit.Core.exe` among
  the running programs every 15 seconds, only while it's on
  (`game_detection/broadcasters.rs`, which takes the game scan's own list
  while that's fresh). Turned off by hand, it stays off until the next
  start; with both a stream and OBS on, it goes off after the last.
- Message Logger (`message_logger`, the core's `extras.rs`): a deleted
  message stays in a loaded channel, red, with "(deleted)", and an edited
  one shows what it said before each edit above its text, its spoilers
  covered until a click on them. Its menu has
  Remove from chat, for it, and Remove deleted messages, for every one the
  chat kept; a channel's, DM's or group's menu has Remove deleted messages
  too while it's on screen, greyed while it shows none
  (`Action::DismissDeleted`). They go only here, not from the log. Each deleted or
  edited message it catches, in any channel, goes in its log (the core's
  `message_log.rs`, filled by `discord_text/logger.rs`): those of the
  loaded channels and the newest 1,000 that came live, up to 5,000
  entries. It's read from disk at the first message or as its window opens,
  and one read for an account never shows for the next. Its settings (`message_log_*`, `ghost_ping_alert`):
  - Keep the log after restarting (on): kept encrypted for the login, as
    the message cache is (`discord-message-log.json`); off, it lives in
    memory and the files go. Two seconds after a change only the newest
    entries are written, up to 250, to `discord-message-log-latest.json`;
    the whole log is written again past that, once an older entry changed or
    one of the newest names a saved file, as BACKCORD closes, and at the
    start when it couldn't then: a BACKCORD before 1.9.9 reads only the whole
    log, and deletes the files it doesn't name. Each write waits its turn
    (`discord-message-log.lock`) and first takes in what another window on
    the account wrote since, such as a chat window's Remove or Clear log:
    what either logged is kept, what either took out stays out. While
    another is still writing, on a slow disk, a write waits for later.
    Cleared, an empty log takes its place at once: none there would have the
    other window write its own whole again.
  - Save deleted files (on), in 100 MB to 2 GB (250 MB): a deleted
    message's own files, up to 50 MB each, are downloaded from Discord's
    CDN as it's deleted (while the CDN still serves them) and kept
    encrypted in `discord-message-log/`, one another account kept there under
    the same name left beside; the oldest go past the space, and
    those no entry names, nor the log on disk, go at the start and once
    the log is written without them, one written in the last minute left as
    another window's log may not name it yet. While part of the log or the folder
    can't be read none goes, and an entry keeps a file that can't be read now.
  - Ghost ping warning (on): a deleted message that mentioned this
    account, @everyone or @here (not a role) notifies as a mention does,
    "Ghost ping: …", and is marked "Ghost ping" in the log.
  - Ignore bots, and IGNORED USERS, CHANNELS and SERVERS (ids, any
    separator): their messages are neither logged nor kept in the chat.
  - Open Message Log (`message_log.rs`, over Settings): the entries, the
    newest 100 that match first, searched by words, names, places and
    ids and filtered to All, Deleted, Edited or Ghost pings; each with Save
    for its kept files, Jump to message (closes Settings and opens it in
    its channel), Ignore user, channel or server (added to the fields
    above), and Remove. Clear log asks, then empties it, files and all.
    Open, it looks each second for what another window logged or took out
    (`message_log::look_again`), and is built again only for a change. Its
    entries are shared with the log, not copied, and searched as the query,
    the filter or the log changes, not at each view.
- Show Me Your Name (`show_me_your_name`, with `name_format` for its
  dialog: Name (username), Name (display name) or Name (display name,
  username)), Show Roles in Chat (`roles_in_chat`) and Staff Tags
  (`staff_tags`, with `staff_owner`, `staff_admin` and `staff_moderator`
  for its dialog's switches, each on), all off by default: what shows by
  an author's name, and Staff Tags' marks in the member list, a voice
  channel's list and a profile (`name_tags.rs`); see
  [the timeline](timeline.md). A change lays the rows and the member list
  out again.
- Silent Typing: this account's typing is Messages' `share_typing`; Hide
  others typing (`hide_others_typing`) drops the typing line and the
  channel list's typing dots.
- Split Long Messages (`split_long_messages`, on unless turned off): see
  [long messages](writing.md#long-messages).
- No Push To Talk (`no_push_to_talk`): on, a channel that denies Use Voice
  Activity is spoken in as any other; off, push to talk is required there,
  as Discord's client requires it (`push_to_talk::set_required`).
- Message Link Previews (`message_link_previews`): a card under a message
  for each Discord message it links to (`message/linked.rs`); see
  [message link cards](../discord/messages.md#message-link-cards). Off, the
  core is told (`Action::HideMessageLinks`) and looks none up.
- Play videos in messages (`web_videos`, on unless turned off): a
  YouTube, TikTok or Instagram card's video plays in its place, in the
  site's own player, where the desktop has a web view (Windows); see
  [videos in cards](timeline.md). Off, or without a web view, its play
  button opens the page in the browser, and turning it off lets a video
  playing go.
- Relationship Notifier (`relationship_notifier`, and `relationship_friends`,
  `_requests`, `_groups`, `_servers` and `_offline` for its dialog's
  switches, each on by default): the removals it tells of reach the core as
  `extras::set_relationship_alerts`, none while it's off. Its alerts list
  in the inbox's Friend Alerts tab (`window_bar.rs`), with Clear alerts; see
  [relationship alerts](../discord/people.md#relationship-alerts).
- Status Alerts (`pages/localedit.rs`; `status_alerts`, off by default,
  with `status_alerts_friends` and `status_alerts_friend_events` for every
  friend, `status_alert_people` for the people chosen from their menu's
  Status alerts…, each with their name and events, `status_alerts_cooldown`
  in seconds and `status_alerts_sound`): handed to the core as
  `localedit_status::set`, which compares each Discord snapshot's friends
  and DMs with the last (`localedit_status::watch`) and notifies as
  `OwnNotice::Status`: coming online, going offline, a change of status,
  an activity started or stopped, a custom status changed. Nothing tells
  for 15 s after Discord connects, within a person's cooldown, or in Do
  Not Disturb unless `status_alerts_dnd` is turned off; nothing is asked
  of Discord.
- Local Edits (`pages/localedit.rs`; `local_edits`, off by default): Edit
  locally… in a Discord server's, channel's and category's menu opens its
  dialog on that place; a server's roles are picked there. The edits (name,
  icon and banner links, colour, emoji) are kept beside the cache in
  `local-edits.json` (`backcord_discord::localedit`) and laid over the copy
  of each server a snapshot publishes (`service/tracker.rs`), so the
  lists, headers, mentions and role names read them; a channel's colour is
  read where its row and the header draw (`sidebar/channels.rs`,
  `header.rs`) and given to its mentions (`discord_text/render.rs`). The
  dialog writes a draft, kept on Save or Enter; an icon or banner is a link
  or a picture file, kept as a `file://` address that only a kept edit's
  picture is read for. Discord isn't told: the published copy holds the
  server as Discord has it (`Server::real`), which the names that seed a
  channel's settings, a copy of it and the Server Profile page come from,
  and `localedit::real_out` takes a name or colour that is only shown here
  out of the bodies that change or make a server, channel or role.
- The notification plug-ins (`pages/notify_plugins.rs`, each off by
  default, its settings in its dialog), handed to Discord's side as
  `extras::set_notify_rules` (see [messages](../discord/messages.md)):
  One Ping per DM (`one_ping`, with `one_ping_places`: DMs and group
  DMs, Only DMs or Only group DMs, `one_ping_mentions`, on unless turned
  off, and the ids it leaves out in `one_ping_excluded`); Bypass Do Not
  Disturb (`bypass_dnd`, with the ids of `bypass_dnd_users`,
  `bypass_dnd_channels` and `bypass_dnd_servers`, which the menus of
  people, channels, DMs and servers add and take off with Notify in Do Not
  Disturb); Quiet Hours (`quiet_hours`, from `quiet_from` to `quiet_to`,
  23:00 to 08:00 unless written, the range crossing midnight when it ends
  sooner than it starts): `Shell::alert` plays no message sound in it, and
  with Hide notifications too (`quiet_popups`) shows no notification in the
  window or on the desktop, while calls still ring; Keyword Notify
  (`keyword_notify`, with `keywords` written apart by commas,
  `keyword_pattern`, whose error shows under it, `keyword_case`,
  `keyword_ignore_bots` and `keyword_ignore_own`, both on, and
  `keyword_excluded`): its messages list in the inbox's Keywords tab while
  it's on, each a click from where it is, with Clear keywords; Message
  Notifier (`message_notifier`, the ids in `notify_people`) and Silence
  Users (`silence_users`, the ids in `silenced_people`), whose people
  someone's menu adds and takes off with Notify When They Write and
  Silence Pings, each taking them off the other; Voice Alerts
  (`voice_alerts`, its friends and its people in `voice_alert_people`,
  whom Notify When in Voice in someone's menu adds while it's on), which
  with Only when they're all in voice (`voice_alerts_together`) tells of
  those people once, as the last of them comes to the channel the others
  are in, or to any with Anywhere in voice (`voice_alerts_anywhere`), and
  again only after one of them left (`watch_alerts::VoiceAlerts::gathered`); and Anti Ping
  (`anti_ping`, with the servers and people that still ping in
  `anti_ping_servers` and `anti_ping_users`). Notifications' Volume and
  each sound's own (A message, A mention) set the notification sounds'
  loudness, apart from calls'.
- Today Page, Read Later, Message Tasks, Drafts Page and Waiting for You
  (`pages/inbox_to_do_page.rs`, each off by default; `mi1_on`) give the inbox
  its To do, a list each; see [messages](../discord/messages.md#to-do).
- Mute Topics (`pages/mute_topics_page.rs`, off by default; `mt1_on`, and
  `mt1_text`, sealed, with `topic:{room}|{message}` for a conversation, its
  end and how it began, `words:{room}` for a chat's words and
  `mute_mentions`): Mute This Conversation in a message's menu, for 1, 8 or
  24 hours, or Unmute This Conversation, and Mute Words Here in a channel's or
  DM's menu, which opens the dialog with that chat's field. The dialog lists
  both, each with its button to undo it, and under LOCKED those that don't
  open on this PC, with Remove; see [messages](../discord/messages.md).
- Break Timer, Bundle Alerts and Alert History (`pages/alert_extras_page.rs`
  and `alert_extras.rs`, kept by key in `ma1_on` and `ma1_text`, each off by
  default and the main window's only). `shell_sync` gives them each
  notification before it's told (`alert_extras::passes`). A break of 15, 25
  or 50 minutes, taken in the account's menu or the dialog, holds back all
  but calls and reminders, and at its end one notification counts the
  messages still unread, the chats and the mentions; a click opens that chat,
  or the inbox when there are more. It silences this PC only: Discord isn't
  told and the status stays; closing BACKCORD ends it, with nothing told
  after. Bundle Alerts holds the messages of the servers chosen in its dialog
  or in their menus for 15 minutes from the first, then tells of them once
  per server, mentions coming at once unless turned off, and Message
  Notifier's people always; one that's over in a break goes into the break's
  count. What comes through Do Not Disturb (Bypass) is never held. A sum-up
  due while Do Not Disturb, Focus Mode, Stream Proof, Quiet Hours or a game's
  rule holds notifications back waits, and is told at the first change after
  that ends. Each has one timer while it waits and none at rest. Alert History is in
  [messages](../discord/messages.md#alert-history).
- Fake Nitro (`fake_nitro`, off by default, and `fake_nitro_size`,
  `fake_nitro_masked` and `fake_nitro_received` for its dialog): its
  emoji size (32 to 160 px, 48 by default), Use masked links and Show
  received emoji links as emoji, both on, reach the core as
  `extras::set_fake_nitro`. On, the emoji and sticker pickers unlock what
  this account may not use, which goes as a link to its picture; see
  [Fake Nitro](../discord/messages.md#fake-nitro).
- Badge Spoofer (`badge_spoofer`, off by default, and for its dialog
  `badge_spoofer_badges`, a bit per badge ticked, `badge_spoofer_house`,
  `_nitro` and `_boost`, none by default, and `badge_spoofer_real`, on):
  its dialog ticks badges two to a row and chooses the house, Nitro level
  and boost level in rows of choices, and scrolls in a short window. They
  reach the core as `Action::SpoofBadges` (`Prefs::badge_spoofer`), at
  start too; see [Badge Spoofer](../discord/people.md#badge-spoofer).
- LarpCord (`larpcord`, on by default, and `larpcord_button`, on, for
  its dialog's Show the pencil button): the pencil on the title bar, by
  the Inbox, opens its panel; each account's profile is kept in
  `larpcord_profiles` and the saved ones in `larpcord_saved`; see
  [LarpCord](../discord/people.md#larpcord).
- Screen Share Alert (`screen_share_alert`): a notification when someone
  in this account's call starts sharing their screen (`call_sounds`); none
  in Do Not Disturb.
  Silent Calls (`silent_calls`): starting a DM or group call rings no one.
- Stream Bitrate (`stream_bitrate_on`, `stream_bitrate`): 2, 5, 10 (by
  default), 15 or 20 Mbit/s as the most a stream's video may use, from the
  next stream (`stream_connection::set_stream_bitrate`, sent to the stream
  worker with its job).
- Custom Stream Preview (`custom_stream_preview_on`,
  `custom_stream_preview`): its dialog's picture, as a JPEG up to 1280 by
  720 (`extras::set_custom_stream_preview`), is the preview Discord gets of
  this account's stream in place of a frame of it.
- SoundPad (`soundpad`, `soundpad_sounds`, up to 24 files): its dialog
  lists MP3, Ogg and WAV files, each with Play and a bin, and Add Sounds and
  Stop. Play decodes up to two minutes, mixes it into what the microphone
  sends (`backcord-discord/src/soundpad.rs`, 20 ms a frame, not while
  muted) and plays it here at half volume. Stop (also while a sound is still being
  decoded), another sound, muting or deafening, and
  joining or leaving a call end it at both ends. While muted or deafened,
  Play starts nothing (`sounds::soundpad` says why). What's left stops with the
  call, and nothing played outside a call goes into the next one.
- Status Cycler (`status_cycler`, `status_cycler_statuses`, up to 20,
  `status_cycler_minutes`): every 1, 2, 5 (by default), 10 or 30 minutes the
  custom status becomes the next one listed (`Action::CycleStatus`), round
  and round. Typing Friends (`typing_friends`): the Friends list says
  "Typing to you…" for a friend typing in your DM, in place of their status.
- Hide Servers (`hide_servers`, `hidden_servers`,
  `hidden_servers_folder`), Server Pinner (`server_pinner`,
  `pinned_servers`), Unread Count Badge (`unread_count_badge`,
  `unread_count_muted`), Message Peek (`message_peek`) and User Voice
  Show (`user_voice_show`), all off by default: see
  [Counts, peeks and voice in the lists](navigation.md#counts-peeks-and-voice-in-the-lists)
  and the rail's plugins in [Rail and sidebar](navigation.md). Hide
  Servers' and Server Pinner's dialogs list their servers, each with Show
  or Unpin.
- Questify (`questify`, off by default, and `questify_settings`, an object
  with all its dialog's choices; `questify.rs` and `pages/questify.rs`,
  ported from Equicord's Questify by Etorix, GPL-3.0-or-later): its dialog
  has Questify's sections, Quest Features, Quest Button, Quest Relevancy,
  Quest Notifications (each with its sound, a volume and Play, and the
  fetch interval), Quest Tiles and Reorder Quests (positions that swap,
  subsorts, Quest Page Memory). They reach the core as
  `QuestInput::Questify` and `extras::set_quests_off`, at start too; see
  [Questify](../discord/quests.md#questify).

### The "mp4" plug-ins

`pages/call_rules_page.rs` holds eleven cards, each off unless turned on, kept in
`layout.json` as `mp4_on` and `mp4_text` by key: Call
Sleep Timer and Input Mode per Channel (Voice and calls; their clock is
`call_rules.rs`, which ticks only while a call is on or about to be joined
again, one time for both), Unmirrored Camera
(Streams and camera), Sort Friends by Date (People and friends), Change
HypeSquad, Fake Connections and Local Fakes (Profile and Nitro), Forum New
First and AutoMod Context (Servers and lists), Call Summary
(`call_summary.rs`) and Pause Everything Button (`call/pause_all.rs`), both
Voice and calls: see [calls](calls.md). Change HypeSquad is the only
one that asks Discord for anything (`POST` or `DELETE /hypesquad/online`).
AutoMod Context links an alert only when it carries its server's id.

### The guard_extras plug-ins

Six cards of Plugins live in `settings/pages/guard_extras_page.rs`, kept in
`layout.json` as `mp5_on` and `mp5_text` by key, each off unless turned on:

- **Better Backreading** (Reading): a history request asks for the count
  chosen, 50 to 100 (`backcord_discord::api::set_page`), in place of 50.
- **Invidious Embeds** (Media): a YouTube card's player is an Invidious
  instance's (`backcord_core::invidious`, `WebVideo::player_on`): the one
  typed, or the fastest of the healthiest api.invidious.io lists, timed once a
  run. Only the video's id goes there.
- **Impersonation Alert** (People): a warning triangle by the name of someone
  who isn't a friend but writes under a name that passes for a friend's
  (`impersonation.rs`, among `name_tags`' author tags).
- **Hide Personal Info** (Tools): the sessions' places and times and the
  linked accounts' names show as dots, and in full under the pointer
  (`hide_personal.rs`).
- **Mass Mention Shield** (Reading): a message mentioning the count chosen of
  people and roles (5), or @everyone, is covered as Content Warning's until
  clicked (`mention_shield.rs`). A message either covers is covered on its
  card too, in the pins, a search, the missed mentions, a thread's start and
  a message link, until it's shown in the chat (`message::covered_on_card`).
- **Block Keywords** and **Content Warning**: their words match as whole
  words, whatever the case, as Discord's keyword filters do ("ass" isn't in
  "class"); a `*` at a word's start or end lets it be part of a longer word
  on that side (`extras::says`).
- **Gift Auto Redeem** (Tools): the automations redeem each gift link's code
  once as its message arrives (`service/automate.rs`), and tell a webhook,
  without the token, when one is given.

Messages' Animate is at Always until another is chosen, and has a fourth
choice, "Only the message under the pointer" (`when_animated.rs`); Keybinds offers Show BACKCORD and Switch to Next and
Previous Account (`account_keys.rs`); Rotator Suite also turns avatars, from
picture files.

### The compose_extras plug-ins

Nine cards of Plugins live in `settings/pages/compose_extras_page.rs`, kept in
`layout.json` as `mq2_on` and `mq2_text` by key, each off unless turned on:

- **Auto Code Block** (Writing): code of two lines or more pasted in a
  composer goes in a code block naming the language its lines look written in
  (`code_paste.rs`); prose, Paste as Plain Text and a paste inside a block left
  open stay as they are.
- **Remember Reading Position** (Reading): the message at the view's top as a
  conversation is left scrolled up is kept (`mq2_places`, the last 200), and
  opening the conversation jumps back to it (`compose_extras::place_sync`, after each
  message); read to its end, the place is forgotten, as is one whose message
  is gone or that's left for the newest messages while it loads. One whose
  messages wouldn't load stays until others are read.
- **JSON Tree** (Reading): each `json` block of a message that parses shows
  under it as a tree whose objects and lists fold at a click (`json_tree.rs`).
- **LaTeX Preview** (Reading): formulas between `$$` and in `latex` blocks
  are drawn under the message from a small reader of its own
  (`latex_preview.rs`): fractions, roots, scripts, Greek letters and common signs.
- **BUZZ!** (People): the + menu of a DM or group chat sends the message
  `BUZZ!!!`, as Buzzcord does; one received there shakes the window
  (`window::move_to`, sixteen moves) with a sound BACKCORD makes, at most
  every four seconds. With Reduce motion, or while the window is maximized,
  full screen or minimized (`App::can_shake`), it stays put.
- **Image Folder** (Media): the + menu opens a dialog of the pictures of a
  folder of this PC, 24 a page, whose tiles are decoded off the window's
  thread for the page showing only; a click stages the file. A picture's menu
  has Save to Image Folder, which looks for the folder and a free name off the
  window's thread; of two saved at once, neither takes the other's name.
- **GIF Converter** (Media): the + menu's Convert to GIF asks for a picture
  or a video and stages the GIF made of it, in the conversation it was asked
  in (`backcord_core::gif_converter`), frame by frame straight to a file in the
  temporary folder, within the side and frames a second its settings give
  (480, 15).
- **Paste Size** (Writing): a picture pasted alone opens Modify Attachment at
  once, for its size and format; see [writing](writing.md#writing).
- **Paste Tables** and **Answer Tray** (Writing): see
  [writing](writing.md#tables-and-answers-gathered).

### The "automation_extras" plugins

`pages/automation_extras_page.rs` holds six cards, each off unless turned on, kept in
`layout.json` as `mq9_on` and `mq9_text` by key (the model's key,
`llm_api_key`, is named as a secret, so Settings Backup leaves it out, and
the address it's sent to, `llm_url`, with it). The
window's part is `automation_extras.rs`; Discord's is `service/automations.rs`, which the
session hands each MESSAGE_CREATE and which does what it decides at once,
in order.

- **Custom Menu** (Writing and sending): up to six rows of a message's menu,
  each a name and what it does: `send:`, `reply:`, `write:` (into the
  message box, the default), `copy:` or `open:` a web address, with
  `{content}`, `{author}`, `{author_id}`, `{message_id}`, `{channel_id}`,
  `{server_id}` and `{link}` put in (made fit for an address with `open:`).
  `send:` and `reply:` keep what the message box held.
- **Share Setup** (Tools): Attach My Setup Here writes the settings as
  Settings Backup does (so with no secret, and no program BACKCORD starts:
  Bot Manager's bots, External Editor's command, the browser links open in;
  one found in a file is ignored), without any key naming a webhook or text holding a
  webhook's address or a path on a computer (left out of one imported too),
  and, unless asked, without the picture and sound
  files, to `automation_extras-share/backcord-setup.json` in the data folder, and stages
  it in the open conversation. Import Shared Setup, on a message with a
  `.json` file, downloads it (up to 2 MiB, with no account) and opens
  Advanced with what it changes, for Apply or Cancel.
- **Channel Bridge** (Servers and lists): up to four bridges, each source
  channel ids and a Discord webhook. Each message of a source is posted to
  the webhook with its author's name (Discord refuses "discord" in it) and
  avatar, its text and its files' links, and its rich embeds, in more than
  one post when text and links pass 2,000 characters; mentions ping
  nobody, and no bridge's webhook posts are copied again: two bridges
  feeding each other's channels reposted each other's copies without end.
  Posts go one at a time, in order; one Discord limits goes again after the
  wait it asks for, five tries in all, with at most 500 waiting.
- **Giveaway Joiner** (Servers and lists): a bot's message that says
  "giveaway" and not "ended", in the servers chosen (none: all), is told in
  the notice over the conversation and, in a server chosen, unless Only tell
  me is on, entered (with none chosen, none is: any server's bot could have
  a button of its own pressed):
  the button with 🎉 or Enter, Join or giveaway on it (or the only one) is
  pressed as a component interaction, or else a 🎉 is added. Each message
  once. Those still waiting as the account is switched aren't entered as the
  next one. At most 200 of these wait: one more is told as seen, not as
  being entered, and the log says how many were left out.
- **Import from Other Mods** (Tools): looks in `%APPDATA%` (`~/.config`
  elsewhere) for Vencord, Equicord, Vesktop, Equibop and Legcord's
  `settings/settings.json` and BetterDiscord's `data/*/plugins.json`, or
  reads a file chosen. Turn These On turns on the cards whose names are
  the plugins' on there (as written or translated); nothing is turned off.
  Import Themes takes each `themes/*.css` (and QuickCSS) setting at least
  two of Discord's colour variables (`--background-primary`,
  `--text-normal`, `--brand-experiment`...) as a theme of BACKCORD's.
- **Soften Messages** (Writing and sending): Soften My Messages Here
  rewrites this account's messages among the channel's latest (100 unless
  set, at most 1000), and Soften This Message one, with Text Replace's
  rules and, with an address set, an OpenAI-compatible chat completions
  model (HTTPS, or this computer), with its own key; each one changed is
  edited. Stop stops it after the message it's on.
- **Bot Manager** (Tools): the person's own bots, each a name, a command
  line run by the system's shell (`cmd /C` on Windows, `sh -c`
  elsewhere), a working folder and `KEY=VALUE` environment pairs, kept in
  `mr5_text`. Start, Stop, Restart, Output, Edit and Remove on each row;
  Stop ends its process tree (its process group elsewhere), by force after
  5 s. Start with BACKCORD starts it as the main window opens (not in a
  Pop Out Chat window, nor the preview); Start again when it crashes
  starts it after an exit with an error, waiting 1, 2, 4… up to 30 s, and
  gives up after 6 crashes in 2 minutes, with a notice each time. The last
  300 lines of its output show in the dialog, without terminal colours,
  and every line goes to `bot-logs/bot-NAME.log` in the data folder
  (moved to `.old.log` past 2 MiB). Every bot stops when BACKCORD closes or
  restarts, or Bot Manager is turned off (`backcord_core::bot_manager`).
- **Developer Portal** (Tools): the account's applications
  (`GET /applications?with_team_applications=true`) and teams
  (`GET /teams`, `/teams/{id}/members`), on the developer portal's own
  routes only (`backcord_discord::developer_portal_paths`): create an application (the
  account's or a team's), rename it and its description, add a bot, rename
  it, reset its token, move it to a team and delete it; create, rename and
  delete teams, invite a friend as Admin, Developer or Read-only, change a
  member's role and remove one. Deleting, moving and resetting the token
  ask for a second click; a request Discord holds back for two-factor
  authentication asks as Discord's client does. A new token is kept in
  memory only, its first characters shown, with Copy and Use in Bot
  Manager (into the bot form's environment as `DISCORD_TOKEN`, which a
  bot picked with Edit takes in place of its old one).

### Window Material

Window Material (Plugins, `pages/look_extras_page.rs`, the window's part in
`look_extras.rs`) makes the window see-through on Windows 11 and asks the
desktop for Mica, Acrylic or Tabbed under it, its grounds as solid as
GROUNDS says. The window is made see-through as BACKCORD starts, so
turning it on or off or changing the material takes a restart; the
grounds follow at once. The Black Glass theme takes the same path while
Window Material is off, with no system backdrop (Acrylic while its Glass
blur is above 0), and its own Glass opacity and Glass blur in Themes,
which apply at once (see [Black Glass](../themes.md#black-glass)); while Window Material
is on, its own choice wins. Either needs the GPU: drawn on the processor,
the window stays opaque.

### The "fun_extras" plugins

`pages/fun_extras_page.rs` holds five cards, each off unless turned on, kept in
`layout.json` as `mr3_on` and `mr3_text` by key. The window's part is
`fun_extras.rs` and its `fun_extras_*.rs`; Idle Games and Plugin Playground open in
the `FunExtras` layer, over Settings.

- **Animated Background** (Profile and look, `shader_background.rs`): a WGSL shader
  under the whole window, through iced's shader widget: Silk Waves, Aurora,
  Bokeh, Plasma or Starfield, tinted by the theme's accent over its chat
  ground. The grounds become see-through by Show Through (40% unless set; at
  0 they hide all of it, and it stands still and hears no music),
  and a custom background picture wins over it. It's
  drawn at each of the screen's frames, or as many a second as set, on
  their own beat (`Pace`); a frame later than the time limit
  (8 ms, past the screen's frame it had to wait for) counts, and twelve in a row step the pack down: less detail, then
  half the frames, then still until the next start (600 frames in time
  step it back up, but not from still). It's frame pacing measured on the
  CPU, not the GPU's own timer. With software rendering the shader widget
  draws nothing, so a gradient with a handful of round spots is drawn
  instead, still or moving once a second. Not in Pop Out Chat windows.
  **Follow the music** (`fx_music`, off) has the pack go as fast, and glow
  as much, as the sound is loud: what BACKCORD plays (videos, sound files and
  voice messages, previews, profile songs, streams watched, known music bots
  in a call) and what a shared screen is sending, handed to
  `backcord_core::music_level` where each is written. It opens no microphone
  and no capture of its own. After 1.5 s of silence it asks for no more
  frames, and the first sound wakes it (`shader_background::began`); nothing
  is measured while it's off or the window doesn't show.
- **Messenger Skin** (People, `messenger_skin.rs`): in Direct Messages the
  sidebar is a buddy list: friend groups (Friends' Create Friend Group),
  then Online, Away, Busy, Offline, then group chats. A click opens the DM
  in Pop Out Chat when that plugin is on (else in the window), or starts a
  DM with a friend who has none. The 📳 button sends `📳 **Nudge!** sent you
  a nudge.` in that DM; such a message from someone else in the
  conversation shown, or in a notification, shakes the window (Wayland
  can't move windows, and it stays put when it would for BUZZ!) and plays a short buzz, once per conversation in 5
  seconds, and only for a minute after it was sent. A conversation read in
  its own chat window shakes that window, not the main one. A click on a
  section's heading folds it (kept in `mr3_text`, `msn_folds`); Offline
  starts folded with more than 25 people, and a folded section whose people
  wrote has a brighter heading. Classic List brings the DMs back.
- **Retro Discord** (Profile and look, `retro_discord.rs`): adds the custom
  theme "Discord 2017 (Retro)" (2017's greys and blurple #7289da) once, and
  chooses it with corners at 50% and round avatars and icons; while it's
  shown the face is Figtree. Turned off, the theme, color theme and shapes
  from before come back (only the shapes, if another theme was chosen
  meanwhile); the theme stays in Themes.
- **Idle Games** (Activity, `idle_games.rs`): a garden of six plots whose
  plants grow by the clock and sell for coins, fishing whose bite comes 4 to
  30 seconds after the cast and waits to be reeled in (twelve fish, by
  rarity, in a collection), an aquarium where the fish caught swim, and a
  fireplace that burns 20 minutes a log (3 hours at most). Kept in
  `fun_extras-idle.json` in the data folder. A clock put back leaves nothing
  stuck ahead of it (`Progress::settle`).
- **Plugin Playground** (Tools, `plugin_playground.rs`, sandbox in
  `backcord_core::playground_sandbox`): an editor for a Luau plug-in, its name
  and permissions, run against a fake server, channel and friend with the
  plug-ins' own API, time and memory limits. Fake messages, edits,
  deletions, reactions, typing, voice, commands and timers can be sent;
  what it sends, reacts, notifies, stores, reads, runs or fetches is only
  written in the console, each line cut at 2,000 characters; what it stores
  has a plug-in's own limits, 64 tables deep and 16 MB in all
  (`plugins::fits`). Install writes `plugin.toml` and `main.lua` and
  installs it as Plugins' Install does, off.
- **Headless Mode**'s web panel (`backcord_core::headless_panel`): the key in
  `mr4-panel.key` only signs in, at `/?key=KEY`. The browser then has a
  cookie of that run for a random path of that run, where the panel is, and
  the forms another word of the run; neither the key nor a cookie for the
  whole address goes to other programs' pages on the same computer. A new
  start asks for the key again. Bulk Actions' two deletions of the account's
  own messages go on headless from where the window left them; the panel
  shows how far each is and has its Stop, the same as the window's, and
  `status.json` has them in `delete_dms` and `delete_in_servers`.
  Without the panel only the console says one goes on, and closing BACKCORD
  leaves it to the next start. At most 64 connections wait for their
  request at once: past those the oldest is closed, so a program that opens
  many can't keep the browser out. The page runs only its own script
  (`panel.js`) and loads nothing from elsewhere (its
  `Content-Security-Policy`).
- **Plugin from URL** (Tools, `backcord_core::plugin_url`): shows all of the
  downloaded code before Install, 60,000 bytes a page with Previous and
  Next, and Install waits for the last page. Characters that don't show, or
  that turn round how a line reads, are written out as `[U+XXXX]`; what's
  installed is the file as it came.
- **Custom Plugins** (at Plugins' foot, `pages/extras/page.rs`): Load Plugin,
  Remove, and Install in the playground and in Plugin from URL write and
  delete the plug-in's files off the window's thread. Remove asks first, in
  the card. Meanwhile the page
  says so and the button is off; how it went shows there, or as a notice
  once Settings are closed.
