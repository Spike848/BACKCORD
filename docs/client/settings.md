# Settings

Settings (`settings/`) is a card over the window dimmed by 70%, 72 px in
from its
edges and at most 1400 px wide, centred; on its left, on the chat's ground, the account with Edit Profile,
a search that keeps the sections whose names hold it, the sections under
User Settings, Billing Settings (Server Boost and Gift Inventory), Experience, App Settings (Discord, Privacy & Safety, Game
Activity and Activity Privacy only
outside the preview), Extra Features and, last, Activities &
Authorizations (which a search for its name finds whole), and which build
this is, which a click copies; on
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
  Reconnect while offline, Edit profile, the custom status, and Sign out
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
- Password & Security (`pages/account_security.rs`, `pages/devices.rs`):
  Change Password; Multi-factor Authentication's security keys, each with
  when it was last used, Rename and Remove, and Open Discord for adding
  one, which only Discord's own apps do; the authenticator app's state with Enable
  Authenticator App or Remove 2FA; with 2FA on, SMS Authentication (the
  phone's last four digits and Remove, Enable SMS Authentication with an
  email and a phone, or what's missing, with a link to Account Info) and
  Backup Codes' View Backup Codes; then Devices, with Approve a Login for
  another device's QR code link (see [account
  security](../discord/README.md#account-security)), listed again each time
  the page shows, this one under Current Device, the rest under Other
  Devices, each with its system and client, its place and how long ago it
  was used, and an X that signs it out; then Log out all known devices.
  Each asks first, in a dialog Escape closes.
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
- Voice & video (`voice.rs`): the microphone, speakers and camera, each a
  dropdown of the devices the core lists (listed again as the page shows),
  the microphone's and speakers' volumes, which play while dragged and are
  kept when let go, and under the speakers' the Voice limiter, in dB, the High-pass filter's
  switch, the Voice gate, in dB, and the Voice compressor's switch (see
  [voice](../discord/voice.md#voice-limiter)); Discord's mic test (Let's check), which runs the
  gate's meter with playback and lights its notches to the level, with
  Discord's captions (read as they're drawn), saying why it hears nothing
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
  twenty times a second, only while it shows) or push to talk's keybind and release delay;
  then in Discord calls the soundboard's volume (Discord
  keeps it; the slider follows a drag and what it's left at is sent); after the
  camera, joining unmuted, the entrance sound for every server or one (Choose, with
  Nitro, opens the sounds Discord has as the call's soundboard does,
  `soundboard::sound_board`, a click choosing one) and, on Windows,
  Windows' own effects. Leave when alone (`leave_alone_after`: Never,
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
  [Go Live](../discord/go-live.md)). Where no global key works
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
  its button does. [Keybinds](../keybinds.md) has the rest.
- Language (`pages/language.rs`), as Discord's page: Select a Language,
  English, US or Italiano, each in its own words. Until one is chosen the
  interface follows the system's language (`i18n::Language::of_system`:
  Italian on an Italian system, English on any other); a choice is kept
  in `layout.json` as `language` by Discord's locale code (`en-US`,
  `it`). It shows at once: the kit's `i18n::set_language` makes `tr` and
  `t` give English back as written, and the sidebar, the rows and the
  member list are made again (`sync::lists_key` holds the language). It's
  BACKCORD's own: Discord's account keeps its own locale, which this
  doesn't change. The tray's menu reads in it as it's next made, after a
  restart at the latest. Under it, Translate Messages: the translation
  service (None until chosen, LibreTranslate, DeepL, Google Translate),
  its address and API key, the language messages are translated into and
  Translate before sending, with what's written's own language (see
  [Translating messages](timeline.md#translating-messages)).
- Messages: a message as the clock and text size show it; Discord's Chat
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
  folding, Code block colours (`code_colours`, on unless turned off:
  `highlight::set_on`) and Markdown tables (`markdown_tables`, off unless
  turned on: `markdown::set_tables`), each laying the rows out again (see
  [the timeline](timeline.md)), boost gems in the member list, sharing that this account types
  (off, the core's typing commands go nowhere), mentioning those replied
  to and tracking taken out of links.
- Notifications (desktop notifications on or off, in-app notifications,
  Discord's Enable Unread Message Badge and Enable Taskbar Flashing, and
  Focus Mode, see [the window](window.md); with Discord linked,
  Phoenix's Friend Gaming Activity (`friend_games`, off unless turned on: a
  friend starting a game notifies) and Discord's "Someone reacts to my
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
  and for a preset its name and Delete preset; each sound's own volume with
  its play button, a button choosing a file for it, one going back to
  Discord's, and the file it plays) and Advanced.
  Advanced holds Enable Game Mode (see [the window](window.md)), Start when you sign in,
  Close to tray, Allow multiple windows, Allow discord.com to open links in
  BACKCORD (on unless turned off, kept in `layout.json` as `discord_pages`:
  whether discord.com's Open in app reaches the [local
  RPC](../discord/people.md#local-rpc-for-sites-and-apps); games and apps on
  this computer reach it either way), saying where
  there's no tray, and the renderer's switch: while it differs from the
  renderer drawing, when it takes effect and Restart BACKCORD. Prefer the
  power-saving GPU (`gpu_low_power`, off) asks wgpu for the low-power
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
  the window's settings; and Clear cache (see
  [messages](../discord/messages.md)). Then App Icon (`custom_icon`,
  `custom_icon.rs`): Choose a Picture, checked as it's chosen, and Use
  BACKCORD's Icon; from the next start the window, the taskbar and the tray
  show it, cut square and kept at 256 px. Then Folders, as Discord's: Open data
  folder (the data folder), Open cache folder (its `discord-media`) and, on
  Windows, Open logs folder (where `backcord.log` is), each made if missing
  and opened in the file manager (`xdg-open`, Explorer). Last, Settings
  Backup (`settings/backup.rs`, BACKCORD's own): Export settings writes one
  JSON file where the person says (`backcord-settings.json`): `format`
  (`backcord-settings`), `version` (1), the BACKCORD that made it,
  `settings` (the keys of `layout.json` that are settings: Settings' pages,
  themes and the person's own, keybinds, Extra Features, people's volumes,
  pinned DMs and DM folders, the friends list's groups), `pictures` (the
  background and DM icon, in base64) and `sounds` (the sound presets'
  files, in base64). This device's use and state stay out (the window's
  place, the last channels and voice channel, tabs, reactions and stickers
  counted, searches, NEW tags, audio devices ignored, updates skipped, the
  GPU switch, the clips' folder), and so does every key named as a
  secret's (token, password, cookie, secret, credential, session, a key's),
  at any depth, and a proxy with a login in it; nothing is read from the
  data folder's other files, where the login, cookies, keys, drafts and
  caches are. Discord's synced settings stay with the account. Import
  settings reads a file (200 MiB at most): one that isn't a backup, or of a
  later version, says so; keys this version doesn't know, or whose value
  it can't read, are left out. It lists what would change, each setting by
  its key with its value now and the backup's ("Compact: Default → On"),
  a setting set here that the backup doesn't have going back to Default,
  with Apply and Cancel; Apply writes the files and `layout.json` and
  restarts BACKCORD, which reads them as it starts.
- Themes (`appearance.rs`, the Appearance section in the code): the page's
  sections, each a card
  with its title, a line on what it's for and a Reset of its own, the rarer
  settings under More options: Theme, Colours, Shapes and rounding,
  Transparency and blur, Background, Glow and motion and Window (see
  [Themes and Performance](../themes.md#themes-and-performance)). While a
  slider or colour changes, a small preview of just the part it changes
  (`theme_preview.rs`) shows over its row for about 1.5 s. Tab and
  Shift+Tab go from field to field. The Theme section has each theme as a
  small window in its own colours, as many 150 px or wider across as fit;
  a click shows one and keeps it. While Black Glass (or a copy of it) is
  the theme, Glass opacity and Glass blur follow the themes (see
  [Black Glass](../themes.md#black-glass)). New theme opens the editor on a copy of
  the theme shown (Start from takes another, and its name unless it was
  renamed); each custom theme's pencil edits it. The editor groups the colours by the
  part of the window they paint, each with a label and a line saying where
  it shows (`theme_parts.rs`). A colour's field shows its
  change at once, or says "Not a colour"; Save keeps the theme among the
  person's own and chooses it, Cancel (or leaving Appearance or Settings)
  shows the theme from before, and a saved one's Delete asks once more.
  Performance (the same file) has the system title bar's switch, where
  BACKCORD can draw its own, and the profile switches, which the core is
  told of.
- Blocked accounts (`Section::Discord` in the code): linking, as the
  sign-in screen's panel, while none is linked; then Unlink in a build
  with Matrix, blocked people's messages hidden, and those blocked, with
  their pictures, five more at a time, each with Unblock. Reads marked on
  Discord are among Messages' switches, and Show Hidden Channels among
  Extra Features. Whether someone is
  using BACKCORD (`away.rs`): a key, a click or the
  wheel counts; once nobody has for 15 s, Discord hears since when, and
  goes AFK, so the phone gets notifications, never showing idle, and moving
  pictures hold still until someone is back. Input while someone is using
  it costs no message, only a time noted; one timer checks it.
- Privacy & Safety (`pages/privacy.rs`), the Discord account's own
  settings: Allow DMs from other server members, which asks (Server
  Privacy, No or Yes, inline under it) whether the change goes for the
  servers joined already; who can send friend requests (Everyone, which
  takes the other two, Friends of friends, Server members); the spam
  filter's three choices; Mature Sexual Media's Show, Blur or Block for
  DMs from friends, DMs from others and server channels; and who sees the
  full profile. A change shows at once and goes back if Discord refuses
  it. See [privacy and safety](../discord/people.md#privacy-and-safety).
  Last, How Discord Uses My Data (`pages/data_privacy.rs`): the switches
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
- Game Activity: sharing the game played (Discord keeps it), Status while
  playing (`status_while_playing`, off unless turned on, and
  `playing_status`: Do Not Disturb, Idle or Invisible, Do Not Disturb
  unless chosen), ACTIVITIES SHOWN, Ignore Activities' list of the games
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
- Updates (Aggiornamento in Italian; the About page in the code): the build with Copy version, the update switches, the releases
  (Updates in [the window](window.md#the-window-and-the-desktop)), and
  the links.
- Security (`pages/security.rs`): a proxy and encrypted DNS for every
  connection (`backcord-discord/src/net.rs`), which take effect on the next
  start; then PROTECTIONS, each off unless turned on and acting at once,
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
    its end; hidden characters show as `[U+XXXX]`. Names alone are checked.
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
    default, checked every 15 seconds) or with Lock Now. Locked, the window
    shows only the password field, and notifications say "New message" with
    no picture. Settings Backup leaves the hash out.
  - Private Bookmarks (`private_bookmarks`): Bookmark Privately keeps the
    message in `discord-private-bookmarks.json`, encrypted for the login,
    rather than in Discord's saved messages; they list among Discord's, newest
    first. A reminder set on one moves it to Discord, which keeps reminders.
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
    `backcord-encrypted-zips`.
  - Anon.li Drop (`anonli`, `anonli_api_key`, `anonli_days`), under FILES:
    the composer's + menu has Upload with Anon.li Drop, which encrypts the
    file here with AES-256-GCM in 50 MiB chunks and uploads it to anon.li
    with the account's API key (`ak_...`), kept 1, 3, 7 or 30 days; the
    link, with the key after its `#`, goes into the draft
    (`backcord-discord/src/anonli.rs`). Settings Backup leaves the key out.

- Advanced protection (`hardening.rs`), at the foot of Security's page
  under its ADVANCED PROTECTION heading, which folds it all (no page of its
  own; a search for its settings, or for Hardening, finds Security):
  a client mod's hardening plug-in (credits in `THIRD_PARTY.md`) where a
  native client has something to protect; the browser-identity spoofs, Electron's and the CSP have nothing
  to act on here and are left out, and its proxy is Security's. Its logs
  are read again each second while Security shows. In groups:
  - ATTACHMENTS AND EMBEDS: Warn about suspicious attachments is
    Suspicious Files; Block embeds from unknown sites (`block_embeds`,
    `embed_domains`) hides an embed unless every address it names
    (`Embed::sources`, as the site gave them, and its icons) is https,
    without credentials or port, on the allowlist or under it
    (`backcord_core::hardening`); a line "Embed from <host> hidden" shows
    it once when clicked. Don't autoplay GIFs is Messages' `animate`
    (Pointed, or Focused); videos never autoplay.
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
    stream, call microphone, voice message and mic test stop. Block the
    microphone outside calls; release push-to-talk on losing focus (off:
    BACKCORD's is global); push-to-talk's time limit (`ptt_limit`, 60 s,
    `push_to_talk::held`). Muted, the microphone is already closed, and
    it closes on leaving a call.
  - LINKS: Block unsafe links (`hardening::link_refusal`, in
    `browser::open`, which every link goes through) and Open links in, a
    browser found on this computer (`links_browser`,
    `links_browser_path`); one gone keeps links closed, with a notice.

A setting that came with an update has a NEW tag after its name, and its
page's row in the list one too, until Settings leaves that page; what was
seen is kept in `layout.json` (`seen_new`), with the version a fresh
install has met (`first_version`). Which settings are tagged and when one
is new is the core's (`backcord_core::new_tags`); `form::new_tag` draws
it.

## Activities & Authorizations

The column's last group (`pages/linked.rs`) has Discord's Connections and
Authorized Apps under the name BACKCORD gives them; Discord's own client
keeps them under Games & Apps, and Game Activity stays where it is. Each
page reads its list as it shows (`AppState::linked`), says Loading...
until then, Something went wrong... with Retry when the read fails, and
for an account with no Discord only "Link a Discord account to see this
page."

- Connections: what they're for, Add Connection's services as buttons with
  their logos, each opening its page in the browser, and Refresh; then each
  connection's card, its logo, name, service and verified tick, Disconnect,
  and its switches, or for a revoked one Reconnect. A refused change or
  link says why above.
- Authorized Apps: each app's card, its icon, name, the day it was
  authorized, Deauthorize, its description and PERMISSIONS, what each scope
  lets it do.

Disconnect and Deauthorize ask first in a dialog over the card (Unlink
{name}, Deauthorize Application), which Escape, Cancel or a click outside
closes; its error stays in it. Discord's protocol is in
[Connections and authorized apps](../discord/README.md#connections-and-authorized-apps).

## Billing Settings

The group after User Settings (`pages/inventory.rs`) has Discord's Server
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

## Extra Features

Extra Features (`pages/extras.rs`), under its own group at the foot of the
column, has a card for each feature, its switch with what it does and its
own choices under it while it's on, each kept in `layout.json`. The cards
are in sections, in this order: Writing and sending, Messages and chat,
People and friends, Notification plugins, Servers and lists, Voice and
calls, Streams and camera, Media and files, Status and activity, Profile
and Nitro, Other tools. `PluginGroup::of` picks a card's section from its
switch; a section the search leaves empty isn't shown, and a test fails
for a card no section names. A click on a section's heading, which shows
how many cards it has, folds it shut or opens it again; the folded ones
are kept (`folded_plugin_groups`), and a search opens them all. All of
them but Anti-Disconnect, Auto Unmute, Auto Voice Status, Custom Activity, Music Rich Presence, Anti Nickname Change, Anti Group Call, Room mode, Summon Henchmen, Media Only, Text Only, Auto Delete, Auto-bump, Fake Nitro, Badge Spoofer, Show Me Your Name, Show Roles in Chat, Staff Tags and the ones listed
last, from Screen Share Alert on, start on, Message Logger with Log my own
messages, Silent Typing (not sharing this account's typing) and No Push To
Talk included, and Stream Proof's button sits in the header bar, with
Local Blur and Auto Stream Proof on:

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
  back and the distance, and adds a Freeverb-like room over the call.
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
  Auto Delete (`auto_delete`, off by default, and `auto_delete_after`, the
  place of its dialog's time, 5 minutes unless chosen): see
  [messages](../discord/messages.md#auto-delete).
  Auto-bump (`auto_bump`, off by default, `auto_bump_channel`, the
  channel's ID as written, and `auto_bump_last`, when it last bumped, in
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
  all off by default (`pages/composing.rs`): see
  [writing](writing.md#extra-features-for-writing).
- Quick Delete (`quick_delete`), Send Timestamps (`send_timestamps`, with
  `timestamp_keys` for its Alt+T) and Game Activity Toggle
  (`game_activity_toggle`), all off by default (`pages/quick_tools.rs`,
  the window's side `quick_tools.rs`): see
  [writing](writing.md#extra-features-for-writing) for the first two.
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
- Stream Proof (`stream_proof*`, `stream_proof.rs`): a button on the chat
  bar or the header turns it on and off. While on, Local Blur shows
  messages as "Hidden by Stream Proof." until shown one by one, Blackout
  Stream leaves the window out of captures on Windows
  (`SetWindowDisplayAffinity`), and Auto Stream Proof follows this
  account's Go Live.
- Message Logger (`message_logger`, the core's `extras.rs`): a deleted
  message stays in a loaded channel, red, with "(deleted)", and an edited
  one shows what it said before each edit above its text. Its menu has
  Remove from chat, for it, and Remove deleted messages, for every one the
  chat kept; a channel's, DM's or group's menu has Remove deleted messages
  too while it's on screen, greyed while it shows none
  (`Action::DismissDeleted`). They go only here, not from the log. Each deleted or
  edited message it catches, in any channel, goes in its log (the core's
  `message_log.rs`, filled by `discord_text/logger.rs`): those of the
  loaded channels and the newest 1,000 that came live, up to 5,000
  entries. Its settings (`message_log_*`, `ghost_ping_alert`):
  - Keep the log after restarting (on): kept encrypted for the login, as
    the message cache is (`discord-message-log.json`); off, it lives in
    memory and the file goes.
  - Save deleted files (on), in 100 MB to 2 GB (250 MB): a deleted
    message's own files, up to 50 MB each, are downloaded from Discord's
    CDN as it's deleted (while the CDN still serves them) and kept
    encrypted in `discord-message-log/`; the oldest go past the space, and
    those no entry names go at the start and when entries go.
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
  Silence Pings, each taking them off the other; and Anti Ping
  (`anti_ping`, with the servers and people that still ping in
  `anti_ping_servers` and `anti_ping_users`). Notifications' Volume and
  each sound's own (A message, A mention) set the notification sounds'
  loudness, apart from calls'.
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
  in this account's call starts sharing their screen (`call_sounds`).
  Silent Calls (`silent_calls`): starting a DM or group call rings no one.
- Stream Bitrate (`stream_bitrate_on`, `stream_bitrate`): 2, 5, 10 (by
  default), 15 or 20 Mbit/s as the most a stream's video may use, from the
  next stream (`stream_connection::set_stream_bitrate`).
- Custom Stream Preview (`custom_stream_preview_on`,
  `custom_stream_preview`): its dialog's picture, as a JPEG up to 1280 by
  720 (`extras::set_custom_stream_preview`), is the preview Discord gets of
  this account's stream in place of a frame of it.
- SoundPad (`soundpad`, `soundpad_sounds`, up to 24 files): its dialog
  lists MP3, Ogg and WAV files, each with Play and a bin, and Add Sounds and
  Stop. Play decodes up to two minutes, mixes it into what the microphone
  sends (`backcord-discord/src/soundpad.rs`, 20 ms a frame, not while
  muted) and plays it here at half volume. What's left stops with the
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
- Questify (`questify`, on by default, and `questify_settings`, an object
  with all its dialog's choices; `questify.rs` and `pages/questify.rs`,
  ported from Equicord's Questify by Etorix, GPL-3.0-or-later): its dialog
  has Questify's sections, Quest Features, Quest Button, Quest Relevancy,
  Quest Notifications (each with its sound, a volume and Play, and the
  fetch interval), Quest Tiles and Reorder Quests (positions that swap,
  subsorts, Quest Page Memory). They reach the core as
  `QuestInput::Questify` and `extras::set_quests_off`, at start too; see
  [Questify](../discord/quests.md#questify).

### The "mp4" plug-ins

`pages/mp4_plugins.rs` holds ten cards, each off unless turned on, kept in
`layout.json` as `mp4_on` and `mp4_text` by key: Muted Mic Alert, Call
Sleep Timer and Input Mode per Channel (Voice and calls; their clock is
`mp4_voice.rs`, which ticks only while a call is on), Unmirrored Camera
(Streams and camera), Sort Friends by Date (People and friends), Change
HypeSquad, Fake Connections and Local Fakes (Profile and Nitro), Forum New
First and AutoMod Context (Servers and lists). Change HypeSquad is the only
one that asks Discord for anything (`POST` or `DELETE /hypesquad/online`).
AutoMod Context links an alert only when it carries its server's id.

### The mp5 plug-ins

Six cards of Plugins live in `settings/pages/mp5_plugins.rs`, kept in
`layout.json` as `mp5_on` and `mp5_text` by key, each off unless turned on:

- **Better Backreading** (Reading): a history request asks for the count
  chosen, 50 to 100 (`backcord_discord::api::set_page`), in place of 50.
- **Invidious Embeds** (Media): a YouTube card's player is an Invidious
  instance's (`backcord_core::mp5_invidious`, `WebVideo::player_on`): the one
  typed, or the fastest of the healthiest api.invidious.io lists, timed once a
  run. Only the video's id goes there.
- **Impersonation Alert** (People): a warning triangle by the name of someone
  who isn't a friend but writes under a name that passes for a friend's
  (`mp5_lookalike.rs`, among `name_tags`' author tags).
- **Hide Personal Info** (Tools): the sessions' places and times and the
  linked accounts' names show as dots, and in full under the pointer
  (`mp5_private.rs`).
- **Mass Mention Shield** (Reading): a message mentioning the count chosen of
  people and roles (5), or @everyone, is covered as Content Warning's until
  clicked (`mp5_shield.rs`).
- **Block Keywords** and **Content Warning**: their words match as whole
  words, whatever the case, as Discord's keyword filters do ("ass" isn't in
  "class"); a `*` at a word's start or end lets it be part of a longer word
  on that side (`extras::says`).
- **Gift Auto Redeem** (Tools): the automations redeem each gift link's code
  once as its message arrives (`service/automate.rs`), and tell a webhook,
  without the token, when one is given.

Messages' Animate has a fourth choice, "Only the message under the pointer"
(`mp5_animate.rs`); Keybinds offers Show BACKCORD and Switch to Next and
Previous Account (`mp5_keys.rs`); Rotator Suite also turns avatars, from
picture files.

### The mq2 plug-ins

Seven cards of Plugins live in `settings/pages/mq2_plugins.rs`, kept in
`layout.json` as `mq2_on` and `mq2_text` by key, each off unless turned on:

- **Auto Code Block** (Writing): code of two lines or more pasted in a
  composer goes in a code block naming the language its lines look written in
  (`mq2_code.rs`); prose, Paste as Plain Text and a paste inside a block left
  open stay as they are.
- **Remember Reading Position** (Reading): the message at the view's top as a
  conversation is left scrolled up is kept (`mq2_places`, the last 200), and
  opening the conversation jumps back to it (`mq2::place_sync`, after each
  message); read to its end, the place is forgotten, as is one whose message
  is gone.
- **JSON Tree** (Reading): each `json` block of a message that parses shows
  under it as a tree whose objects and lists fold at a click (`mq2_json.rs`).
- **LaTeX Preview** (Reading): formulas between `$$` and in `latex` blocks
  are drawn under the message from a small reader of its own
  (`mq2_math.rs`): fractions, roots, scripts, Greek letters and common signs.
- **BUZZ!** (People): the + menu of a DM or group chat sends the message
  `BUZZ!!!`, as Buzzcord does; one received there shakes the window
  (`window::move_to`, sixteen moves) with a sound BACKCORD makes, at most
  every four seconds.
- **Image Folder** (Media): the + menu opens a dialog of the pictures of a
  folder of this PC, 24 a page, whose tiles are decoded off the window's
  thread for the page showing only; a click stages the file. A picture's menu
  has Save to Image Folder.
- **GIF Converter** (Media): the + menu's Convert to GIF asks for a picture
  or a video and stages the GIF made of it (`backcord_core::mq2_gif`), frame
  by frame straight to a file in the temporary folder, within the side and
  frames a second its settings give (480, 15).

### The "mq9" plugins

`pages/mq9_plugins.rs` holds six cards, each off unless turned on, kept in
`layout.json` as `mq9_on` and `mq9_text` by key (the model's key,
`llm_api_key`, is named as a secret, so Settings Backup leaves it out). The
window's part is `mq9.rs`; Discord's is `service/mq9_auto.rs`, which the
session hands each MESSAGE_CREATE and which does what it decides at once,
in order.

- **Custom Menu** (Writing and sending): up to six rows of a message's menu,
  each a name and what it does: `send:`, `reply:`, `write:` (into the
  message box, the default), `copy:` or `open:` a web address, with
  `{content}`, `{author}`, `{author_id}`, `{message_id}`, `{channel_id}`,
  `{server_id}` and `{link}` put in (made fit for an address with `open:`).
  `send:` and `reply:` keep what the message box held.
- **Share Setup** (Tools): Attach My Setup Here writes the settings as
  Settings Backup does, without any key naming a webhook or text holding a
  webhook's address, and, unless asked, without the picture and sound
  files, to `mq9-share/backcord-setup.json` in the data folder, and stages
  it in the open conversation. Import Shared Setup, on a message with a
  `.json` file, downloads it (up to 2 MiB, with no account) and opens
  Advanced with what it changes, for Apply or Cancel.
- **Channel Bridge** (Servers and lists): up to four bridges, each source
  channel ids and a Discord webhook. Each message of a source is posted to
  the webhook with its author's name (Discord refuses "discord" in it) and
  avatar, its text and its files' links, and its rich embeds; mentions ping
  nobody, and no bridge's webhook posts are copied again: two bridges
  feeding each other's channels reposted each other's copies without end.
- **Giveaway Joiner** (Servers and lists): a bot's message that says
  "giveaway" and not "ended", in the servers chosen (none: all), is told in
  the notice over the conversation and, unless Only tell me is on, entered:
  the button with 🎉 or Enter, Join or giveaway on it (or the only one) is
  pressed as a component interaction, or else a 🎉 is added. Each message
  once.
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
  restarts, or Bot Manager is turned off (`backcord_core::mr5_bots`).
- **Developer Portal** (Tools): the account's applications
  (`GET /applications?with_team_applications=true`) and teams
  (`GET /teams`, `/teams/{id}/members`), on the developer portal's own
  routes only (`backcord_discord::mr5_paths`): create an application (the
  account's or a team's), rename it and its description, add a bot, rename
  it, reset its token, move it to a team and delete it; create, rename and
  delete teams, invite a friend as Admin, Developer or Read-only, change a
  member's role and remove one. Deleting, moving and resetting the token
  ask for a second click; a request Discord holds back for two-factor
  authentication asks as Discord's client does. A new token is kept in
  memory only, its first characters shown, with Copy and Use in Bot
  Manager (into the bot form's environment as `DISCORD_TOKEN`).

### Window Material

Window Material (Plugins, `pages/mq10_plugins.rs`, the window's part in
`mq10.rs`) makes the window see-through on Windows 11 and asks the
desktop for Mica, Acrylic or Tabbed under it, its grounds as solid as
GROUNDS says. The window is made see-through as BACKCORD starts, so
turning it on or off or changing the material takes a restart; the
grounds follow at once. The Black Glass theme takes the same path while
Window Material is off, with no system backdrop (Acrylic while its Glass
blur is above 0), and its own Glass opacity and Glass blur in Appearance,
which apply at once (see [Black Glass](../themes.md#black-glass)); while Window Material
is on, its own choice wins. Either needs the GPU: drawn on the processor,
the window stays opaque.

### The "mr3" plugins

`pages/mr3_plugins.rs` holds five cards, each off unless turned on, kept in
`layout.json` as `mr3_on` and `mr3_text` by key. The window's part is
`mr3.rs` and its `mr3_*.rs`; Idle Games and Plugin Playground open in
the `Mr3` layer, over Settings.

- **Animated Background** (Profile and look, `mr3_fx.rs`): a WGSL shader
  under the whole window, through iced's shader widget: Silk Waves, Aurora,
  Bokeh, Plasma or Starfield, tinted by the theme's accent over its chat
  ground. The grounds become see-through by Show Through (40% unless set),
  and a custom background picture wins over it. Each frame asks for the
  next at the frames a second set (30); a frame later than the time limit
  (8 ms) counts, and twelve in a row step the pack down: less detail, then
  half the frames, then still until the next start (600 frames in time
  step it back up, but not from still). It's frame pacing measured on the
  CPU, not the GPU's own timer. With software rendering the shader widget
  draws nothing, so a gradient with a handful of round spots is drawn
  instead, still or moving once a second. Not in Pop Out Chat windows.
- **Messenger Skin** (People, `mr3_msn.rs`): in Direct Messages the
  sidebar is a buddy list: friend groups (Friends' Create Friend Group),
  then Online, Away, Busy, Offline, then group chats. A click opens the DM
  in Pop Out Chat when that plugin is on (else in the window), or starts a
  DM with a friend who has none. The 📳 button sends `📳 **Nudge!** sent you
  a nudge.` in that DM; such a message from someone else in the
  conversation shown, or in a notification, shakes the window (Wayland
  can't move windows) and plays a short buzz, once per conversation in 5
  seconds, and only for a minute after it was sent. A conversation read in
  its own chat window shakes that window, not the main one. Classic List
  brings the DMs back.
- **Retro Discord** (Profile and look, `mr3_retro.rs`): adds the custom
  theme "Discord 2017 (Retro)" (2017's greys and blurple #7289da) once, and
  chooses it with corners at 50% and round avatars and icons; while it's
  shown the face is Figtree. Turned off, the theme and shapes from before
  come back; the theme stays in Themes.
- **Idle Games** (Activity, `mr3_idle.rs`): a garden of six plots whose
  plants grow by the clock and sell for coins, fishing whose bite comes 4 to
  30 seconds after the cast and waits to be reeled in (twelve fish, by
  rarity, in a collection), an aquarium where the fish caught swim, and a
  fireplace that burns 20 minutes a log (3 hours at most). Kept in
  `mr3-idle.json` in the data folder.
- **Plugin Playground** (Tools, `mr3_play.rs`, sandbox in
  `backcord_core::mr3_playground`): an editor for a Luau plug-in, its name
  and permissions, run against a fake server, channel and friend with the
  plug-ins' own API, time and memory limits. Fake messages, edits,
  deletions, reactions, typing, voice, commands and timers can be sent;
  what it sends, reacts, notifies, stores, reads, runs or fetches is only
  written in the console. Install writes `plugin.toml` and `main.lua` and
  installs it as Plugins' Install does, off.
