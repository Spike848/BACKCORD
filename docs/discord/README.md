# Discord in BACKCORD

| Area | Works on Linux | Open |
| --- | --- | --- |
| [Linking](#account-linking) | QR code from Settings, or the sign-in of a build without Matrix; unlinking; Discord's captcha, in the browser | Verify against real Discord that a solved captcha goes with the next QR code's ticket |
| [Sign-in and account recovery](#sign-in-and-account-recovery) | A login from a new location confirmed with the email's link or the phone's code; Forgot your password and the one-time login link; taking back an account whose email was changed; a report's review link; a suspended account's violations and review request; a password reset for an account with two-factor authentication (authenticator, texted or backup code); email links handed to BACKCORD | A check against real Discord; a passkey or security key for the reset's two-factor step |
| [Voice](voice.md) | Server voice channels, [a card of who is in one](voice.md#who-is-in-a-voice-channel), [its status, and setting it](voice.md#a-voice-channels-status), mute, deafen, per-person volume, [moving people to another channel](servers.md#someones-menu-in-a-voice-channel) from their menu or [by dragging them](servers.md#dragging-someone-to-another-voice-channel), voice gate with its sensitivity, [push-to-talk](voice.md#push-to-talk) and [keybinds](../keybinds.md) for mute, deafen and the input mode, [DeepFilterNet noise suppression](voice.md#microphone) and its strength, [camera video](voice.md#camera-video), [the soundboard](voice.md#soundboard), [stages](voice.md#stages) with their topic, audience, raised hands and speakers | [How long each channel's call has gone on](voice.md#how-long-a-channels-call-has-gone-on), known but not shown; a check of Windows audio, cameras and keybinds on real Windows, and of keybinds on real Wayland desktops |
| [DM calls](voice.md#dm-calls) | Starting, ringing, answering and declining DM and group DM calls, with cameras | A check by hand through real Discord |
| [Go Live](go-live.md) | Sharing a screen with its sound, watching streams | A check on real Windows |
| [Channels and messages](messages.md) | History, live updates, sending, replies, edits, reactions, files, embeds, custom emoji, stickers, spoilers, unread state and [marking a message unread](messages.md#mark-unread-and-message-links), [bookmarks](messages.md#bookmarks) and [reminders](messages.md#reminders), [reaction notifications](messages.md#reaction-notifications), notifications and their settings, member lists, pinning messages, pins and search, a channel's topic and header, server, category and [channel menus](servers.md#a-channels-menu), [Permissions Viewer](servers.md#permissions-viewer), [forwarding](messages.md#forwarding), [Cancella tutto](messages.md#cancella-tutto), [Export Chat](messages.md#export-chat), [Auto-bump](messages.md#auto-bump) of DISBOARD, pinning channels to the top, [Favorites](servers.md#favorites) of channels and DMs from any server, with their categories, [following channels](servers.md#following-channels), invites, [joining by invite](servers.md#joining-by-invite) and [invite cards in messages](servers.md#invite-cards), [message link cards](messages.md#message-link-cards), [Fake Nitro](messages.md#fake-nitro), [scheduled events from their links](servers.md#event-links) and [a server's Events dialog](servers.md#scheduled-events), with making, changing, starting, ending and deleting them, [making a server](servers.md#making-a-server), from nothing or a template, Discord's own channel, message and profile links, making and changing channels, [server settings](server-settings.md)' Server Profile, [Server Tag](server-settings.md#server-tag), Engagement, Boost Perks with the [Custom Invite Link](server-settings.md#custom-invite-link), [Emoji](server-settings.md#emoji), [Stickers](server-settings.md#stickers), [Members](server-settings.md#members), [Mod View](server-settings.md#mod-view), [Roles](server-settings.md#roles), [Invites](server-settings.md#invites), [Safety Setup](server-settings.md#safety-setup), [AutoMod](server-settings.md#automod), [Audit Log](server-settings.md#audit-log), [Bans](server-settings.md#bans), Integrations' [webhooks](server-settings.md#webhooks), [Channels Followed](server-settings.md#channels-followed) and [Bots and Apps](server-settings.md#bots-and-apps) with their [Command Permissions](server-settings.md#command-permissions), [Server Insights](server-settings.md#server-insights)' charts and tables, read-only, and [Delete Server](server-settings.md#delete-server-and-transfer-ownership), [channel settings](server-settings.md#channel-settings) and their permissions, [two-factor authentication](server-settings.md#two-factor-authentication), threads, a channel's list of them, starting them and [closing and locking them](servers.md#closing-and-locking-a-thread), [forums](servers.md#forums), leaving servers, [bots' buttons, dropdown menus and forms](messages.md#bots-buttons-menus-and-forms), their radio groups, checkboxes and file uploads included, [apps' slash commands](messages.md#apps-commands), [context-menu commands](messages.md#apps) and [who used one](messages.md#who-used-an-apps-command) | The rest of a server's settings, membership forms when joining |
| [DMs](people.md#dms) | DMs, group DMs, message requests and spam, starting a DM, [a DM's menu](people.md#a-dms-menu): pinning, muting, closing and leaving a group; [a group's invite link and Clean Up Inactive Group DMs](people.md#group-dms-invite-links-and-cleaning-up) | |
| [Friends](people.md#friends-and-requests) and [profiles](people.md#profiles) | Friends list, friend requests, adding by username, profile cards with their badges and [the badge directory](people.md#the-badge-directory) a click on one opens, others' server tags and their servers' cards, the DM panel, custom status, [editing one's profile](people.md#editing-ones-main-profile), with its theme, name style and server tag, and [server profiles](people.md#editing-ones-server-profile), notes, friend nicknames, removing friends, ignoring, blocking and unblocking, also [from a profile](people.md#profiles), [reporting a message, a user or a profile](people.md#reports) through Discord's own menus, [the blocked list](people.md#friends-and-requests), [alerts when someone removes this account](people.md#relationship-alerts), [Badge Spoofer](people.md#badge-spoofer) on one's own profile, here alone, [privacy and safety settings](people.md#privacy-and-safety), also a server's | A list of the ignored; a report tried against real Discord |
| [Account security](#account-security) | Account Info, Password & Security and Account Status: the email, phone and age group; claiming the account; [devices](#account-security) signed in, and signing them out; approving another device's login from its QR code's link; changing the username, email, phone and password; two-factor authentication with an authenticator app on and off, texted codes on and off, adding (on Windows), renaming and removing passkeys and security keys, the backup codes; the standing, violations and asking for a review; confirming the age in the browser; disabling or deleting the account | Adding passkeys on Linux (the web app does); removing an assigned age group; regenerating backup codes |
| [Data and email](#data-and-email) | Data & Privacy's How Discord Uses My Data: requesting all the account's data, choosing what to include, what Discord says of the last request and when the next can be asked; the consents to improve and to personalize Discord; Notifications' email settings, one switch a kind of email | A check by hand through real Discord; unsubscribing from all marketing emails in one go; third-party data for Sponsored Content |
| [Connections and authorized apps](#connections-and-authorized-apps) | Settings' Connections and Authorized Apps: the connected accounts, each one's choices, unlinking it, linking a new one or a revoked one again in the browser, with a handle for Bluesky and Mastodon, or a domain by its proof; joining the servers of creators subscribed to; the authorized apps with what they may do, deauthorizing them | The desktop app's own screens for PlayStation, Xbox and Crunchyroll, which open in the browser; a check of a domain and a handle against real Discord; Contact Sync; an app's other authorizations |
| [Family Center](#family-center) | Settings' Family Center for a parent's and a teen's account: the links, requests received and sent, linking with a teen's code or its QR code, unlinking, and the week's activity with its counts and lists | A check against real Discord; the activity of a second teen, lists longer than Discord's first answer, and the settings a parent may change, which have no documented route |
| [Server Boosts and gifts](#server-boosts-and-gifts) | Settings' Billing Settings: where each boost is, moving one to another server or putting an unused one on one, canceling one and keeping it again; the gifts bought with their links, making, copying and revoking links; redeeming a gift code typed by hand | Buying boosts or gifts; the cancellation's billing date and its invoice preview; the gift styles |
| [Nitro, Subscriptions and Billing](billing.md) | Nitro's plans at the country's prices, subscribing with a saved payment method and changing plan at the total of Discord's preview, once per confirmation; subscriptions with their renewal, canceling at the period's end and resuming; payment methods, the default one, removing one, its address on a click; the payments made | A check against real Discord; trials, offers, pausing, changing a subscription's method; adding a method, which stays on Discord's page |
| [Shop](shop.md) | The Shop in the DM list: categories, search, filters and sort, cards previewed on one's own avatar or name, prices in money and Orbs, Owned, details, Use Now; buying with a saved payment method at the total and taxes Discord's preview gives, once per Buy, claiming with Orbs, gifting to a friend; bank authentication and adding payment methods in the browser | A check against real Discord; variants past the first; verifying the purchase token |
| [App Directory](#app-directory) | The DM list's App Directory: Discord's categories, searching apps by name, pages of results with each app's icon, summary and servers, an app's page with its description, screenshots, popular commands and links, Add to Server and Add to My Apps through the OAuth dialog or the app's own install link; the composer's App Launcher of the channel's apps' commands and Activities | A check against real Discord; the directory's collections and featured rows; ratings |
| [Quests](quests.md) | The rail's Quests page: quests with their art, rewards, tasks, progress and end, All and Claimed, sorting and filters, Accept Quest, Claim Reward with its captcha in the browser and its code, Hide This, the details; video quests watched in BACKCORD's player, counting only what played | Game and stream quests, which Discord counts only from its desktop app; Activity, console and mobile quests; the Quest bar and Orbs shop |
| [Mirroring](#mirroring-into-matrix) | | Planned and not started |

Each area has a doc of its own: [voice](voice.md) and calls, [Go
Live](go-live.md), [channels and messages](messages.md), [servers](servers.md)
with their menus, invites, channels, threads and forums, [server
settings](server-settings.md) with channel settings and two-factor
authentication, [DMs, friends and profiles](people.md) with presence, game
detection and Spotify, and [Quests](quests.md). The [later list](#later) has what's left to do, and
[adding a feature](adding-a-feature.md) walks a new one through each layer.

BACKCORD connects to Discord directly, so a person who links their Discord account
doesn't need the Discord desktop app. BACKCORD joins Discord voice as that person,
shows their servers, channels and DMs, and sends and receives messages. BACKCORD must still be complete without Discord: nothing
Discord-related appears until someone links an account, and Discord work doesn't
replace beta features of BACKCORD itself.

Protocol references: Discord doesn't document what its own client sends. The
community's
[discord-userdoccers](https://github.com/discord-userdoccers/discord-userdoccers)
does, for example in `pages/gateway/gateway-events.mdx`,
`pages/topics/read-state.mdx`, `pages/resources/relationships.mdx`,
`pages/remote-authentication/desktop.mdx` and `pages/topics/cloud-uploads.mdx`.
The settings protobuf is in
[discord-protos](https://github.com/discord-userdoccers/discord-protos).

## Risk to accounts

Discord's terms don't allow third-party clients to use personal accounts.
Bans are uncommon, but they happen, and Discord can change its protocol and
break BACKCORD at any time. Linking is opt-in per person. BACKCORD shows this warning
before linking, and each person decides for their own account.

Behave like the official client to keep the risk low. Respect rate limits,
never act without a user action behind it, and don't poll. Keep all Discord code
in one crate, so a protocol change breaks only that part and BACKCORD can disable it
without affecting Matrix.

### Staying within Discord's limits

BACKCORD follows the rules Discord documents for every client:

- **HTTP rate limits.** Each request's route maps to the bucket Discord names in
  `X-RateLimit-Bucket`. Discord counts a bucket apart for each major ID, the
  channel, server or webhook, so BACKCORD keys its count by both: sending in one
  channel doesn't hold back another. An invite's code or a stream's key isn't
  one: they share their route's bucket. An answer counts only the requests
  Discord had by then, so those still on their way stay counted beside it
  (`Bucket::answered`). BACKCORD waits for an empty bucket to reset
  before it asks again, and lets one request go to learn how much a refilled
  bucket holds: the rest go as soon as its answer says, and only as many. It
  also waits after a global 429, marked so in the
  headers or the body. If Discord still answers 429, BACKCORD waits the body's
  `retry_after`, or `Retry-After`, or a second when Discord names neither, and
  tries once more. A wait longer than a minute fails at once, with a message to
  try again later.
- **Invalid requests.** Discord bans an IP that sends 10,000 requests in a
  10-minute window answered 401, 403 or 429. BACKCORD doesn't ask for what it knows
  will be refused: a channel the account's roles hide shows a notice instead
  of fetching messages. A 401 without a code of its own stops every request,
  as a refused login, only once `GET /users/@me` answers 401 twice, two
  seconds apart; while the account still answers, the one request fails and
  the rest go on. Even then the stop lasts a minute, after which one request
  goes again to see, the rest waiting another minute unless it's answered
  (`limits::Refusals`), so a login refused by mistake comes back by itself;
  lifted for every request, all those queued went at once, each refused and
  each counted against the address.
- **Gateway resume.** When the connection drops, BACKCORD resumes the session at
  READY's `resume_gateway_url` with op 6 and the last sequence number, and
  Discord replays what was missed. BACKCORD also resumes after op 7, after op 9
  with `d: true`, and when a heartbeat goes unacknowledged. It identifies again
  only when Discord won't resume: op 9 with `d: false`, close codes 4007 and
  4009, six failed attempts (about a minute, waiting twice as long each
  time), or three minutes without the connection. After op 9 it waits a random one to five
  seconds first, or longer when sessions keep ending: a wait for the new
  IDENTIFY, so the connection it goes on opens within its last second
  (`gateway::Early`), and says nothing until it's over. Opening a connection,
  Discord's HELLO and each send give up after 10 seconds, so a dead connection
  fails rather than hangs. A host's addresses are tried 250 ms apart, IPv6 and
  IPv4 in turn, and the first to answer is used (`net::connect_any`, for voice
  too), so an address that says nothing, as on a network whose IPv6 leads
  nowhere, doesn't use up those 10 seconds. BACKCORD drops a connection without a close frame,
  because a close with 1000 or 1001 ends the session.
- **The network.** The system tells BACKCORD as the network changes and as the
  computer wakes (`network.rs`: on Windows `NotifyUnicastIpAddressChange`,
  `NotifyNetworkConnectivityHintChange` and
  `PowerRegisterSuspendResumeNotification`, looked up as it runs; on Linux
  rtnetlink's address groups, on a thread that sleeps in the kernel).
  Nothing polls, and no server is asked. A connected gateway then sends a
  heartbeat at once and resumes elsewhere if no acknowledgement comes in 5
  seconds, rather than learn it in up to two heartbeats. The next request goes
  through a new HTTP client (`fresh_http.rs`), as the HTTP/2 connection of
  before is likely dead, which its pings find out in up to 20 seconds;
  requests on their way finish on the old one. A wait to
  reconnect ends within a second and the backoff starts over, as Reconnect
  does too (`Action::RetrySync`); never past the hourly IDENTIFY limit, nor
  sooner than asked after op 9. With no network at all, a lost session waits
  up to three minutes for one, and its resume attempts don't count; a change
  of network has the next go at once, and one already under way 2 seconds to
  finish (`OLD_NETWORK`) before another goes on the new network. A new session costs an IDENTIFY of the
  hour's ten, which a train's tunnels used up. A lost connection is said only
  once it's lasted 3 seconds, and calls stay as they are meanwhile
  (`Session::run`, `Publisher::offline`). A change of network before READY
  waits for it, rather than identify twice. Settings › Advanced › Connection
  tells how it goes (`gateway_stats::health`): since when it's connected, the ping,
  the last drop and why, the last resume, the new sessions of the hour and the
  time to the next try, to copy without the login. While the system says there's no
  network, no internet, or a sign-in page (Windows'
  `GetNetworkConnectivityHint`), the status says that instead of "Can't
  reach Discord", and a banner over the conversation has Reconnect, and Open
  sign-in page for the last (`banners::offline_banner`).
- **Gateway send limit.** A connection may send 120 commands a minute and is
  closed with 4008 past that. BACKCORD holds commands back at 110, so heartbeats
  always fit. The connection runs in a task of its own, so heartbeats go on
  time while commands wait. What nobody waits for (op 30, one for each partial
  server at a start) leaves 30 of the 110 free (`Command::Later`), so a call
  joined or a server opened meanwhile goes at once.
- **Backoff.** Reconnects back off from 2 to 60 seconds, and start over only
  once a session has stayed up for a minute. Each wait is a random 50% to 100%
  of the step, so clients cut off together don't return together. BACKCORD sends
  at most 10 IDENTIFYs an hour: an account that keeps identifying gets flagged,
  so past that BACKCORD waits until the hour's first one is an hour old,
  saying in how many minutes it connects again, and then goes on by itself
  (stopping for good left a network that kept dropping offline until
  BACKCORD restarted). The first
  heartbeat comes after a random part of the interval, as Discord asks.
- **Typing.** Mention search waits 300 ms after the last key before it asks
  Discord for members, so typing a name sends one search, not one per letter.
- **Cookies.** BACKCORD keeps the cookies Discord's servers set and sends them
  back where they apply, as any HTTP client with a cookie jar does. These are
  Discord's device cookies and Cloudflare's rate limiting and bot management
  cookies. One jar serves the whole process. Persistent cookies are saved,
  readable only by the user, in `discord-cookies.json` in the data directory,
  so BACKCORD stays the same device across restarts; when the file or its key
  can't be read at a start, that run's stay in memory and the file as it was.
  BACKCORD can't pass a Cloudflare
  challenge or captcha, so it never has a `cf_clearance` cookie.
- **Headers.** Every API request carries what the web client's carry:
  `X-Super-Properties`, the same description of the client as the gateway's
  identify, `X-Discord-Locale` and `Accept-Language` for English, and
  `X-Discord-Timezone` with this machine's time zone. `X-Debug-Options`
  stays off, as it does in the web client until a debug option is on.
- **One app, described one way.** BACKCORD says it is Discord's desktop app,
  and every part of that agrees with a real one: the version and the native
  build (`native_build_number`, the update manifest's `metadata_version`)
  come from Discord's update server each run, asked as the app's updater asks
  with this install's id, and the user agent, `browser_version` and the
  `Sec-CH-UA` client hints name the Electron and Chromium that version
  ships (Electron 44.13.2, Chromium 152 for 1.0.9275). Discord revokes a
  login whose description doesn't hold together: with a current version on
  Electron 37 and an old native build, some accounts lost every new login
  about three seconds after the gateway's identify.
- **Downloads.** Pictures and files from Discord's CDN download eight at a
  time, over one HTTP/2 connection, as a browser's requests to one host go.
  Avatars, server icons, banners, emoji and stickers have eight turns of
  their own, apart from previews and files, so neither waits behind the
  other. Their newest batch goes first, in its order: rows on screen now
  come before rows scrolled past, and opening the emoji picker queues its
  pictures in the picker's order instead of asking for hundreds at once.
  Moving pictures (not emoji) hold at most four of those eight turns together
  with those fetched ahead, which hold two at most, so a still on screen never
  waits for a large animation to end (`discord::Turns`).
  A start fetches the sticker picker's pictures ahead into the disk cache,
  which decodes none of them and holds none.
  One kept on disk shows without waiting for a turn. A file someone asked
  for, such as the image the viewer shows or one they save or copy, skips
  the queue. A
  download that gets nothing from Discord for 20 seconds gives up, so a
  connection lost to a network change or sleep doesn't hold the queue; while
  requests wait, an HTTP/2 ping that goes unanswered closes that connection.
  A file being saved, or a GIF being kept, whose connection breaks goes on
  from the bytes it has, up to four times in a row after 1, 2, 4 and 8 seconds
  (`Api::fill`: `Range` with `If-Range`, so a file that changed meanwhile
  comes whole again); a refusal isn't asked again. A GET to Discord's API whose
  connection breaks before any answer goes once more, within the rate limits;
  nothing else does, as Discord may have done it already. A GET that Discord
  doesn't begin to answer within 30 seconds gives up (`SILENCE`); anything
  else only after 15 minutes (`LONGEST`), as Discord may be doing it still. A slow answer that began is waited for as long as its bytes
  come, whatever was asked, and given up once they stop for 20 seconds
  (`STALL`). A preview or picture
  that breaks off goes on from its bytes once, after a second, before its own
  tries start it over.
- **Sizes.** No answer is read without a limit: `file_fetch::read`, or
  `file_fetch::part` for one kept in the parts it came in, stops at it as
  unpacked, whatever length the answer says it has. Discord's API gets 64 MiB,
  a refusal 1 MiB, an encrypted DNS 1 MiB. A request whose answer was too large
  counts as one Discord took. A test there (`no_answer_is_read_without_a_limit`)
  fails when code reads an answer whole; what takes the parts itself is named
  in it with its limit. WebSockets have theirs in `websocket.rs`: 64 MiB
  compressed and 256 MiB unpacked for a gateway message, 8 MiB for voice and
  Spotify, 1 MiB for linking by QR code. OBS Remote Control's (`obs.rs`) takes
  1 MiB.

## Why not an existing bridge

[mautrix-discord](https://github.com/mautrix/discord) bridges messages through
a service hosted next to Synapse. It has no voice, and voice matters most here.
It also adds a Matrix user for every Discord contact, so the homeserver learns
who each person talks to. Beeper uses the same bridge and also has no Discord
calls.

A Discord bot relaying voice into a Matrix room, like
[matrix-discord-voice-bridge](https://github.com/lukacsi/matrix-discord-voice-bridge),
follows Discord's rules. But Discord users would hear every BACKCORD user as one bot,
it only works in servers that install the bot, and bots can't join DM calls.

## Account security

Settings' Account Info, Password & Security, Devices and Account Status pages read
and change the account as Discord's own do (`backcord_discord::security`
and `safety_hub`, the core's `discord_text/security.rs` and
`application/security.rs`). Each change Discord protects goes with the
password, and Discord may hold any of them back for two-factor
authentication, which asks as [server
settings](server-settings.md#two-factor-authentication) describe
(`Discord::stepping_up`). Passwords, codes, keys and tokens go to Discord
alone: the commands carrying them name only themselves in logs, and a dialog
forgets what was typed in it as it closes, as Settings close, or as their
page changes.

- **The account.** `GET /users/@me` is read each time one of the pages
  shows: its `email` (none on an account made without one: unclaimed,
  with no `phone` either), `verified`, `has_bounced_email`, `phone`,
  `age_verification_status` (1 unconfirmed, 2 teen, 3 adult, 4 an adult by
  Discord's own signals) and `authenticator_types` (3 for texted codes),
  with the security keys from `GET /users/@me/mfa/webauthn/credentials`
  (none when Discord won't list them). Each change below reads it again.
- **Claiming the account.** `PATCH /users/@me` with `email` and a new
  `password`; `POST /auth/verify/resend` sends the verifying email again.
- **Phone.** As
  [docs.discord.food](https://docs.discord.food/topics/phone-verification)
  has it: `POST /users/@me/phone` with `phone` (E.164, written with its
  country code; spaces, dashes, dots and brackets go) and
  `change_phone_reason` `user_settings_update` has Discord text a code,
  which `POST /phone-verifications/verify` trades for a token, then `POST
  /users/@me/phone` with `phone_token` and `password` adds it. `DELETE
  /users/@me/phone` with the password removes it, after Discord's 2FA
  prompt when it asks.
- **Devices.** `GET /auth/sessions` lists them each time the page shows,
  with their system, client, rough place and when they were last used;
  READY's `auth_session_id_hash` marks this one, which shows apart and
  can't be signed out here. `POST /auth/sessions/logout` with
  `session_id_hashes` signs out one, or all the others at once (up to 64),
  each after a question.
- **Username.** `PATCH /users/@me` with `username` and `password`. While
  it's written, half a second after the last key, `POST
  /users/@me/pomelo-attempt` says whether it's taken, as Discord's client
  asks; letters other than lowercase ones, digits, `_` and `.`, or a
  length outside 2 to 32, are said before asking. The title bar's Identity
  asks the same of up to 200 names (its own, those like it, then other
  random ones) until one is free, or until Discord asks it to slow down,
  which a note says. The display name is the
  profile editor's ([people](people.md#editing-ones-main-profile)).
- **Email.** A verified address changes in two steps, as
  [docs.discord.food](https://docs.discord.food/topics/email-verification#changing-your-email-address)
  has it: opening the dialog has Discord email a code there (`PUT
  /users/@me/email`), which `POST /users/@me/email/verify-code` trades for a
  token; then `PATCH /users/@me` with `email`, `email_token` and
  `password`. An unverified one skips the code. Discord then emails the new
  address a link, which its page verifies: BACKCORD can't. The address
  itself isn't shown, only whether it's verified (READY's and USER_UPDATE's
  `verified`).
- **Password.** `PATCH /users/@me` with `password` and `new_password`
  (8 to 72 characters, typed twice). Discord ends every login and answers
  with a new `token`, which takes the old one's place as READY's refreshed
  login does (`session::relogin`): requests ask with it at once, the
  credential store and the files the cache keeps take it, and the gateway
  connects with it next; a session Discord closes because its login went
  connects again with the new one rather than stopping.
- **Two-factor authentication.** Turning it on, as Discord's client does:
  `POST /users/@me/mfa/totp/enable` with the password alone, which Discord
  refuses with code 60005 when it's right; then a new secret, 20 random
  bytes in base32, shown as text in groups of four and as a QR code of
  `otpauth://totp/Discord:{username}?secret=...&issuer=Discord` (the
  sign-in screen's `qr_code`, made once while it shows), and the same
  request with `secret` and the app's 6-digit `code`. Discord answers with
  a new token, kept as a new password's, and the backup codes, which show
  with Copy codes, the used ones greyed. `POST
  /users/@me/mfa/totp/disable` turns it off, after Discord's own 2FA
  prompt, with a new token too. The backup codes show again with the
  password (`POST /auth/verify/view-backup-codes-challenge`, which emails a
  key) and that key (`POST /users/@me/mfa/codes-verification`).
  Regenerating them isn't offered. USER_UPDATE's `mfa_enabled` says which
  buttons show. `POST /users/@me/mfa/sms/enable` and `/disable` with the
  password turn texted codes on and off (Discord takes them only with 2FA
  on, an email and a phone). A security key is renamed (Rename: "New Key
  Name", 1 to 32 characters) with `PATCH
  /users/@me/mfa/webauthn/credentials/{id}` and `{"name"}`, and removed
  with `DELETE` on the same path, each perhaps after Discord's own 2FA
  prompt. Register a passkey or security key (Windows only) asks a name
  (1 to 32 characters), then `POST /users/@me/mfa/webauthn/credentials`
  with no body, after Discord's 2FA prompt if it holds it back, gives a
  `ticket` and the creation options as a JSON string; Windows' own dialog
  (`WebAuthNAuthenticatorMakeCredential` in `webauthn.dll`, as Phoenix
  calls it) makes the credential for origin `https://discord.com`, leaving
  out the account's keys; the same endpoint with `name`, `ticket` and the
  credential's JSON (attestation object, client data, transports) adds it.
  A first key that turns 2FA on shows its backup codes. Elsewhere there's
  no WebAuthn API to ask: the page says so, and Open Discord opens the web
  app to add one there.
- **Approve a Login.** Devices' Approve a Login takes the link another
  device's login QR code carries (`https://discord.com/ra/{fingerprint}`,
  pasted, as Phoenix's desktop takes it: it has no camera to scan with).
  `POST /users/@me/remote-auth` with the fingerprint gives a handshake
  token; "Log in on a new device?" with Discord's warning to approve only
  logins one started, then Yes, log me in, is `POST
  /users/@me/remote-auth/finish` with it and `temporary_token` false,
  which signs the other device in. Closing the dialog before is `POST
  /users/@me/remote-auth/cancel`, as "Not me, start over" is.
- **Account Status.** `GET /safety-hub/@me`'s `account_standing.state`
  (100 all good, 200 limited, 300 very limited, 400 at risk, 500
  suspended) and its `classifications` and `guild_classifications`, each
  with its `description`, `actions`' descriptions,
  `max_expiration_time` (still counting until then, or for ever without
  one), its snowflake's day, `explainer_link` and `appeal_status`. A
  review is asked here (`PUT /safety-hub/request-review/{id}` with an
  appeal `signal`, 0 to 3, and `user_input` of at most 1000 characters)
  when `is_appeal_eligible` and `appeal_ingestion_type` 2 say so and it's
  neither spam nor COPPA; type 0 opens Discord's web form, type 1 the age
  check. Done, the standing is read again.
- **Age group.** Confirm Age or Update Age asks `POST
  /age-verification/verify` for its partner's page
  (`verification_webview_url`), which opens in the browser
  (`Effect::OpenPage`); the window coming back to the front reads the
  account again, so the age group shows as the check left it. An
  age-restricted channel's gate offers the same check to an account
  Discord doesn't let in ([servers](servers.md#channels-and-categories)).
  Removing an age Discord assigned has no documented endpoint, so it
  isn't offered.
- **Disabling or deleting the account.** `POST /users/@me/disable` or
  `/users/@me/delete` with the password, after Discord's 2FA prompt when
  it asks; Discord ends every login, and BACKCORD signs out. An account
  that owns servers is refused with code 40011, said as Discord's client
  says it.

## Data and email

Data & Privacy's How Discord Uses My Data and Notifications' email
settings (`backcord_discord::data_privacy`, `discord_text/data_privacy.rs`,
`application/data_privacy.rs`, read as each page shows, with `Loaded` as
Account Status does).

- **The data request.** `GET /users/@me/harvest` gives the latest harvest
  (204 for none), `POST /users/@me/harvest` asks for a copy of the data and
  gives the harvest: its `status` (0 queued, 1 running, 2 failed, 3
  completed, 4 cancelled), `state` (DELIVERED once emailed), `email`,
  `created_at` and `harvest_metadata.user_is_staff`. The kinds to include go
  as `backends`: Discord's client names Messages, Servers, Activities, Your
  Activity and Support Tickets (`messages`, `guilds`, `activities`,
  `analytics`, `zendesk`, after the harvest's own backend names, which the
  docs list; account information, `users`, always goes with them). With
  all five chosen no `backends` is sent, which asks for everything, Discord
  says. docs.discord.food gives no cooldown; Discord's help centre says a
  request every 30 days, so the page says when the next can be asked
  (`created_at` plus 30 days) and the button waits, except after a failed or
  cancelled request. A request Discord refuses shows its words in the card.
  The email Discord sends when the data is ready isn't BACKCORD's to show.
- **Consents.** `GET /users/@me/consent` gives `personalization` and
  `usage_statistics`, each `{consented}`; `POST /users/@me/consent` with
  `grant` and `revoke` lists changes them (the docs show only
  `personalization` in the answer of the change; the web client changes
  both with it). Third-party data for Sponsored Content and the Quests
  switches are settings of the user settings protobuf, not consents, and
  aren't here.
- **Email settings.** `GET` and `PATCH /users/@me/email-settings`:
  `{initialized, categories}`, the change `{settings: {categories:
  {name: on}}}`. Only the categories Phoenix lists are shown
  (`communication`, `social`, `tips`, `recommendations_and_events`,
  `updates_and_announcements`; `family_center_digest`, Family Center's,
  isn't offered). Phoenix's "Unsubscribe" from all marketing
  emails has no endpoint of its own that could be verified, so it isn't
  offered: each switch does the same one at a time.

Not verified against real Discord: the `backends` names of a partial
request, and the answer's shape of `POST /users/@me/consent`.

## Connections and authorized apps

Settings' User Settings has Discord's Connections, with Authorized Apps
under them on the one page as in Discord's desktop app
(`backcord-discord/src/connections.rs`, `discord_text/linked.rs`,
`application/linked.rs`). Each list is read as the page shows (or with
Refresh or Retry), only for a Discord account.

- **Connections.** `GET /users/@me/connections`, Contact Sync left out.
  Each shows its service's logo and name, its account's name and whether
  it's verified. Display on profile (`visibility`), Display details on
  profile (`metadata_visibility`, for one with `metadata`), Display
  {service} as your status (`show_activity`, for the services whose
  activity Discord shows) and Sync friends to Discord (`friend_sync`, for
  Battle.net and Steam, or any while it's on) each go with `PATCH
  /users/@me/connections/{type}/{id}`: shown changed at once and put back
  if Discord refuses. Disconnect asks, as Discord's Unlink does, then
  `DELETE`s it. A `revoked` one offers Reconnect instead of its choices.
- **Adding one.** Add New Connection, and the row of logos over the list
  (ten of them, then View more), as the desktop app has them. `GET
  /connections/{type}/authorize` gives a service's `url`, which opens in the
  browser (`Effect::OpenPage`), as Discord's desktop app does; the browser
  finishes it on discord.com, signed in there. Bluesky and Mastodon ask for
  the handle first (`handle` in the query). A domain is added with `POST
  /users/@me/connections/domain/{domain}`: until Discord finds its proof it
  refuses (50187) with the `proof` to publish, in a TXT record of
  `_discord.{domain}` or at `https://{domain}/.well-known/discord`, both to
  copy, and Verify asks again. The list is read again as the window has the
  focus back (`Action::WindowFocused`) and at
  `USER_CONNECTIONS_UPDATE`. PlayStation, Xbox and Crunchyroll open their page
  in the browser too: the desktop app's two-way screens for them, with the
  consoles' codes, aren't here.
- **Creators' servers.** A connection's `integrations` (Twitch and YouTube
  subscribers') each show their server with Join, `POST
  /integrations/{id}/join`.
- **Authorized Apps.** `GET /oauth2/tokens`: each application's icon
  (`/app-icons/{id}/{icon}.png`), name and description, the day its
  authorization's snowflake was made, and its `scopes` in the words of
  Discord's authorization page (`oauth::scope_wants`, the scope itself
  for one without). Deauthorize asks, then `DELETE /oauth2/tokens/{id}`.

## Family Center

Settings' Family Center (`backcord-discord/src/family_center.rs`,
`discord_text/family.rs`, `application/family.rs`) uses only what
[docs.discord.food](https://docs.discord.food/resources/family-center)
documents.

- **Links and activity.** `GET /family-center/@me` gives `linked_users`
  (`link_type` 1 where this account is the teen, 2 where it's the parent;
  `link_status` 1 pending, 2 connected, 3 disconnected, 4 declined,
  5 expired) and `teen_audit_log`, the last 7 days of one teen: `actions` by
  `display_type` and `totals`. The docs call the totals' keys action types,
  but their example agrees with the display types, so they're read so, and
  never as less than what's listed. It's read as the page shows, with
  Refresh, after a change, and when a `USER_UPDATE` with `linked_users`
  comes while the page is open. A 403 says Family Center isn't for this
  account; any other failure has Try Again.
- **Linking.** A teen's Show code asks `GET /family-center/@me/link-code`
  and draws the address with the code as a QR code until `expires_at`. A
  parent's request is `POST /users/@me/linked-users` with the `recipient_id`
  and `code` of that address.
- **Changes.** `PATCH /users/@me/linked-users` with the other account's id as
  `linked_user_id` and `link_status` 2 accepts, 4 declines and 3 unlinks;
  `DELETE` there takes back a request sent. The docs name the route and the
  statuses, not which of them each side may send.
- **Kept nowhere.** The answers are in memory while the page is open, for
  that opening only, and are dropped as it closes, or the account changes.
  Nothing of them goes to disk, a backup or the log; DevTools' network list
  hides these requests' bodies and `linked_users`, and plug-ins don't get
  `linked_users`. The people's pictures aren't asked for, since pictures
  are kept on disk: initials show, or a picture already in memory. The core
  drops a code as this account shares its screen.

More pages of activity, one teen's among several, and a parent's settings for
a teen have no documented route: the page opens Discord's own for them. Not
verified against real Discord: accepting, declining and taking back a request,
and what an account without Family Center is answered.

## Server Boosts and gifts

Settings' Billing Settings group holds what Discord's client has as Server
Boost and Gift Inventory (`backcord-discord/src/inventory.rs`,
`discord_text/inventory.rs`, `application/inventory.rs`). Each list is
read as its page shows (or with Retry), only for a Discord account.
Nothing is bought here; Nitro is, in [its own page](billing.md).

- **Your plan.** READY's `user.premium_type` gives the Nitro, and its
  `premium_state` whether it comes from a Nitro Squad, Discord's group
  plan (`premium_source` 4), with `premium_subscription_group_role` 1
  for the owner who pays, 2 for a member (`Account::premium_group`).
  Only that is shown: the squad's members, invites and leaving have
  endpoints only in Discord's client code (`/users/@me/premium-group/
  membership`, `/invites`), undocumented, and Discord ends Nitro Squads
  after December 2026, so BACKCORD doesn't call them.
- **Server Boost.** `GET /users/@me/guilds/premium/subscription-slots`:
  each slot of the account's subscription, with the server its
  `premium_guild_subscription` boosts (none, or one that `ended`, is an
  unused boost), since the day that subscription's snowflake was made,
  whether it's `canceled` (Pending Cancellation) and its
  `cooldown_ends_at`, from when it's free to move. Until when it lasts
  (`inventory::Term`) is its `ends_at` when Discord gives one, else the
  `current_period_end` of the subscription its `subscription_id` names in
  `GET /users/@me/billing/subscriptions`: it ends then when the boost or
  the subscription is canceled, renews then when the subscription is active,
  and is paid until then when that has no payment method and no other store
  bills it. With any other status, or no answer, the card says that Discord
  doesn't say. The list is read again, once somebody read it, on
  `USER_PREMIUM_GUILD_SUBSCRIPTION_SLOT_CREATE`, `_UPDATE`, `_DELETE` and
  `USER_SUBSCRIPTIONS_UPDATE`. While the cooldown runs
  the boost can't move, which its card says as Discord's countdown does.
  Transfer Boost, or Select a Server for an unused one, lists the Discord
  servers this account is in, but the one it boosts, eight at a time with
  a search by name, then asks (the server it leaves and the one it goes
  to, and the 7-day cooldown it starts) before `PUT
  /guilds/{id}/premium/subscriptions` with
  `user_premium_guild_subscription_slot_ids` moves it; the list is read
  again after. Cancel Boost Subscription and Uncancel Boost Subscription
  ask, then `POST .../subscription-slots/{id}/cancel` or `/uncancel`, whose
  answer is the slot as changed. Discord's cancel dialog also shows an
  invoice preview, which BACKCORD's doesn't.
- **A boost about to end** (`boost_ends.rs` in the window) notifies 7 days
  before and 1 day before, once each (`boost_warned` in `layout.json`), the
  nearer alone when both passed; one that renews never does. For this the
  list is read 20 seconds after connecting, an hour later if that failed,
  and again before a notice when it's over an hour old. Then one timer waits
  for the next notice, none with nothing ending. Power-ups with an end count
  too, but only of servers whose Server Boosts page was opened since
  BACKCORD started: no other server is asked. Off with Notifications' Warn
  before a Boost ends.
- **Gift Inventory.** `GET /users/@me/entitlements/gifts` (the gifts the
  account may give, `consumed` ones left out) and `GET
  /users/@me/entitlements/gift-codes` (the links it made), read together:
  the gifts by SKU and subscription plan, named by the entitlement's
  `sku` or, for Nitro's own SKUs, by Nitro's name, with the plan's
  length and how many copies there are, and each link that's neither used
  up nor expired: hidden, Copy (`https://discord.gift/{code}`), Revoke
  (`DELETE /users/@me/entitlements/gift-codes/{code}`) and how many hours
  it has left. Generate Link shows while a kind has more copies than
  links, and `POST /users/@me/entitlements/gift-codes` with `sku_id` and
  `subscription_plan_id` makes one.
- **Redeem Codes.** A code typed by hand, or a gift link pasted, opens the
  dialog a clicked gift link opens (`Action::OpenGiftCode`), which looks
  it up and redeems it as that does, naming no channel.

## App Directory

The DM list's App Directory row opens Discord's directory of apps
(`backcord-discord/src/app_directory.rs`, the screen in
`backcord-iced/src/app_directory.rs`). It asks for the categories once
(`GET /application-directory-static/categories`) and searches with
`GET /application-directory-static/search`, its words, its category and
its page, 24 apps a page; each result shows its icon, name, summary, the
servers it's in and its categories. An app's page
(`GET /application-directory-static/applications/{id}`) shows its
description, screenshots, popular commands and links. Add to Server and
Add to My Apps go through the same OAuth dialog as a bot's invite link,
asked for a server install (`integration_type=0`, with the permissions
the app asks for) or a user install (`integration_type=1`); an app with an
install link of its own opens that link instead, and one with neither says
it can't be added from the directory. The next page is of the words last
searched, whatever is typed since; each page opens at its top, and one that
didn't come has Try Again. Back from an app's page returns to where the
results were left (`App::app_directory_at`).

The composer's Apps button (`app_launcher.rs`) opens the App Launcher:
the channel's apps, each with its slash commands, and the Activities
Discord offers there, searched by name or description. A command chosen
is written in the composer with its options as pills, as if picked after
`/`; an Activity starts in the voice call this account is in on the same
server, and otherwise the launcher says to join a voice channel. Every
text of the directory and the launcher wraps inside its box, also a name
with no spaces (`tests/shop.rs`). The fake server's directory and its test
are `browses_the_app_directory` in `tests/fake_server/account.rs`.

## Account linking

Link by QR code, the method mautrix-discord uses. BACKCORD shows a code from
Discord's remote login service, and the person scans it with the Discord phone
app. A build with
Matrix links from Settings, under Discord; one without Matrix links on its
sign-in screen, and signing out there unlinks. In Settings, BACKCORD first says
that Discord doesn't allow third-party clients, so linking puts the account at
risk, and shows the code only when asked. The sign-in card of a build without
Matrix starts its code as it opens, as Discord's login page does
(`signin::wants_code`), and drops it once the account is in.

The code goes beside the form, as on Discord's page: its linking is
`AppState::discord_qr` (`QrLink`), with a task slot of its own in the window's
client (`Message::LinkingQr`), so a password typed, a failed sign-in, the
register form or a recovery screen doesn't stop it, and a code scanned while
a password's sign-in waits wins and stops the other. Who scanned shows by
picture and name, with "Not you? Start over" (`Action::RestartDiscordQr`) for a
new code; one cancelled on the phone gets a new code too. A username's check on
the register form has its slot as well. A task that ends without its result
(`Message::LinkingEnded`) leaves "Something went wrong. Try again." rather than
a card that waits for ever.

## Sign-in and account recovery

What Discord asks for besides the password, all without a login
(`discord_link.rs`, the `Api` calls in
`crates/backcord-discord/src/api/sign_in.rs`, the links' parsing in
`recovery.rs`, the screens in `signin/recover.rs`). Each answer is a phase of `DiscordLink`; the person answers with
`Action::DiscordStep`, which the core turns into a `LinkStep` for the task.

- **Wrong login or password.** `POST /auth/login`'s form error says it, as
  Discord's page does, beside both fields: "Email or Phone Number - Login or
  password is invalid." in red (`application::INVALID_LOGIN`), not in a line
  under the form.
- **Empty fields.** Log In always answers: a field left empty says "This
  field is required" in red, as Discord's, and takes the keys; so does an
  empty two-factor code. The password stays typed until the account is in,
  so a sign-in that failed on the way goes again without typing it; signing
  in lets go of it, the register form, the code and the recovery screens'.
  Forgot your password? starts with the email or phone number typed.
- **Two-factor step.** An account with two-factor authentication answers
  `{"mfa": true, "ticket": ...}` with the methods it offers (`totp`, `sms`,
  `webauthn`) and `login_instance_id`, which goes back with the code, as
  Discord's client sends it; the step takes the authenticator's or a backup
  code (spaces and dashes dropped, `abcd-1234` as `abcd1234`), the account's
  passkey, and, when `sms` is true, a texted code: "Receive auth code via SMS"
  sends `POST /auth/mfa/sms/send` with the ticket (it answers the partly
  hidden number, which the step then names, with "Send the code again"), and
  the code goes to `POST /auth/mfa/sms` (`Api::sms_login`). After a text,
  "Use your authenticator app or a backup code" goes back to the others
  (`Action::LinkDiscordMfaApp`); an account without an authenticator asks
  for a backup code. A ticket Discord no longer takes (60006, 60009) ends the
  step with "Your login session expired. Log in again.", the form back.
- **One fingerprint.** The sign-in's requests (`/auth/login`, the two-factor
  step, `authorize-ip`, the phone's code, Forgot, the reset, one-time login)
  carry one `X-Fingerprint` from `/experiments`, kept a day and dropped
  once signed in (`Api::sign_in`, `Api::signed_in`), as Discord's web
  client keeps its own until it signs in: the email that confirms a new
  location may be opened long after, and the sign-in that goes again keeps
  the fingerprint it began with. `/experiments` is asked twice, a second
  apart, before a sign-in goes without one (the first request on a phone
  hotspot often fails). Requests that may carry a solved captcha go once
  (`json_once`, or `json_unless_solved` where one without a captcha may
  go again): a 429 isn't sent again with a captcha already used, and
  the sign-in says how long Discord holds it back, in minutes once it's
  long, with the QR code as the way that doesn't wait
  (`discord_link::slowed`). A captcha Discord asks for that isn't an
  hCaptcha BACKCORD can show sends the person to the QR code too
  (`CAPTCHA_UNSHOWN`).
- **Words for a failure.** Every step says what to do rather than what broke
  inside BACKCORD (`discord_link::said`): offline, a network without the
  internet or with a sign-in page of its own, Discord's servers failing (a
  5xx), a QR code whose exchange broke, a password store that didn't answer.
  What Discord itself answers stays in its words, and the log keeps the rest.
- **The login's check.** A login Discord just gave a sign-in (a password's,
  a two-factor code's, a passkey's, a reset's, a one-time link's, a new
  account's; a scanned code's links without the check) is checked with `GET /users/@me` and links unless Discord
  refuses it with a 401 (`discord_link::with_login`): a check that can't
  reach Discord, or a 5xx or 429, links it anyway rather than throwing away a
  sign-in that took a captcha, an email and a code. A pasted token or a saved
  account's login is linked only once Discord takes it; one Discord refuses
  there is kept as signed out (`token::saved_ended`), its files with it, and
  the sign-in screen offers it to sign in to again, the linked login as it was. The web page read for
  the build number waits at most 10 s. When the OS credential store won't
  keep the login (Windows' Credential Manager turned off by a policy, a
  profile that can't save credentials), it's linked for as long as BACKCORD
  runs (`token::store_signed_in`), and the next start asks for a sign-in
  again.
- **Can't log in? Reset everything.** Under the sign-in card, a red button
  ("NON RIESCO A LOGGARMI, RESETTA TUTTO" in Italian) does what deleting
  `%LOCALAPPDATA%\Spike848` by hand did for someone whose every new login
  Discord revoked seconds after it: after a confirmation that says what goes,
  it leaves `reset-everything` in the data folder and restarts, and the next
  start empties the folder before anything opens a file in it, the log
  included (`backcord_core::reset_if_asked`, retried for 3 s while the
  BACKCORD that ended still holds a file). The folder itself stays, so a
  portable BACKCORD stays portable. The linked login and every saved
  account's (those to switch to, and those Discord signed out) are forgotten
  on this computer only: Discord isn't told and signs nothing out. An
  account's own window (One More Window) empties its own folder alone, and
  forgets no login. The log's first lines say how many entries went and which
  stayed.
- **Password to change.** A sign-in that answers `required_actions` with
  `update_password` (a password found in a breach) signs in, and the banner
  asks for a new password with Change Password, until it's changed
  (`REQUIRED_PASSWORD`).
- **Disabled or deleted account.** `POST /auth/login` refused with code
  20013 (disabled by its owner) or 20011 (scheduled for deletion;
  `AccountDisabled`): the screen says so, as Discord's does, with
  Restore Account, which signs in again with `"undelete": true` and the login
  and password the phase held in memory. It restores the account and, for a
  deletion, cancels it.
- **New login location.** `POST /auth/login` refused with the form error
  `ACCOUNT_LOGIN_VERIFICATION_EMAIL` (`LoginVerification`): Discord emailed a
  link to `discord.com/authorize-ip#token=...`. BACKCORD has no window for it,
  so the person pastes the link (or the bare token), and
  `POST /auth/authorize-ip` takes the token; the sign-in then goes again with
  the login and password the phase held in memory. The email's button goes
  through Discord's click tracker (`click.discord.com/ls/click?upn=...`),
  whose address carries no token: BACKCORD asks the tracker where it leads,
  following its redirects without opening Discord's page, and reads the
  token there (`Api::email_link`; the same for any link pasted on "I have a
  link from Discord's email"). A link opened on the phone or in a browser
  first confirmed the location on Discord's own page and spent its token:
  when `authorize-ip` refuses a pasted link, the sign-in goes again anyway,
  and gets in if the location was confirmed; asked again, the screen says the
  link works once and to use the newest email or the QR code
  (`LOCATION_OPENED`). "Opened the link on your phone or in a browser? Log
  In again" signs in again without pasting anything. Asked again right after
  a confirmation that worked, it says the network's address changed, as it
  can on a phone hotspot (`LOCATION_AGAIN`). A phone number gets code
  70007 and a texted code instead: `POST /phone-verifications/verify` trades
  it for the token (`POST /phone-verifications/resend` texts it again).
- **Forgot your password.** `POST /auth/forgot` answers `one_time_login` for an
  account that can use the emailed login link (`POST /auth/one-time-login`
  with its `ticket` gives the login), or otherwise sends a reset link (a
  phone number, code 70007, a texted code): `POST /auth/reset` with the token
  and the new password (8 to 72 characters) gives the login, and BACKCORD
  signs in with it, as Discord's client does. Discord's captcha shows as in
  the sign-in, for the reset too. A phone number whose account can't reset by
  text (70009) says to use the email address.
- **Reset with two-factor authentication.** For such an account
  `POST /auth/reset` answers `{"mfa": true, "ticket": ...}` with the
  methods it offers (`totp`, `sms`, `backup`, and `webauthn`'s options;
  `Reset::Mfa`, `mfa::Required::from_login`). The screen asks, as
  Discord's "Multi-Factor Authentication" does, for the first method
  BACKCORD can use, with "Verify with something else" listing the others
  (`Recover::Mfa`, `ResetMfa`): the authenticator's six digits, a backup
  code (its dashes dropped), or a texted code, which
  `POST /auth/mfa/sms/send` with the ticket asks for as the method is
  chosen (and again with Resend Code; it answers the partly hidden number).
  The same `POST /auth/reset` then goes again with `ticket`, `method` and
  `code`, and its login signs in. A passkey or security key needs Discord's
  app: the screen says to use another method. A code Discord refuses (60008)
  or a wait it asks for (429) stays on the step with its words; a form error
  (code 50035: an expired token, a password Discord's rules refuse, a ticket
  it no longer takes) goes back to the new password, whose next try asks for
  a new ticket. The token, new password and ticket stay in memory only and
  never show in logs.
- **Any link from an email.** The screen "I have a link from Discord's email"
  reads the path of what is pasted: `/authorize-ip`, `/one-time`, `/reset`,
  `/revert` (`POST /auth/revert` with the token and a new password gives the
  email back, and drops the logins, phone numbers and two-factor methods), and
  `/report-review` (`POST /reporting/review`, a report's second look).
  The same links handed to BACKCORD (`https://discord.com/reset#token=...`,
  or a `discord://` app link with such a path; `recovery::handed`) open
  there without an account linked, in the link's field: any page can hand one
  over, so nothing goes to Discord until Continue, and a link that acts at once
  (a one-time login, a new location, a report's review) says what it does
  (`discord::email_link_does`). With one linked, the page opens in the browser,
  an app link as its page on discord.com (`link::page_of`).
- **Required actions.** READY's `required_action` (and
  `USER_REQUIRED_ACTION_UPDATE`, which says when it's done) is what Discord
  asks of the account before it may go on: `REQUIRE_VERIFIED_EMAIL`,
  `REQUIRE_VERIFIED_PHONE`, their `REVERIFIED` and `..._OR_...` mixes, or
  `AGREEMENTS`. A banner over the chat (`banners::required_banner`) says
  it as Discord's own does: Resend Verification Email or Add Email, Add or
  Verify Phone opening their dialog in Account Info, Accept for new terms
  (`PATCH /users/@me/agreements` with `terms` and `privacy`), and Open
  Discord for one it doesn't know. The account's snapshot keeps it
  (`Account::required_action`).
- **Suspended account.** `POST /auth/login` (or the two-factor step) refused
  with 403 and a `suspended_user_token` (`Suspended`, never printed): the token
  goes in the body of `POST /safety-hub/suspended/@me` for the standing and
  violations, and of `PUT /safety-hub/suspended/request-review/{id}` with the
  appeal signal and note, as Account Status asks a review. Confirming the age
  of an underage suspension, which Discord's page does with a partner, isn't
  offered.

The fake Discord answers all of them for fixed logins and tokens (see its
header); `signs_in_and_recovers_accounts_without_a_login` runs them, and
`resets_a_password_with_two_factor_authentication` the reset with each
method, a wrong code, a wrong ticket and the rate limit. The core's
`discord_link::tests` drive the same reset through the sign-in's steps
against the fake.

HTTPS requests and WebSockets alike trust the certificates the system trusts,
through `rustls-platform-verifier`, so a reverse proxy whose CA is in the
system's store works. The WebSockets share one TLS setup,
`backcord_discord::websocket`.

The remote login gateway (`wss://remote-auth-gateway.discord.gg/?v=2`, with
Discord's web origin) works as Discord's own login page does,
`backcord_discord::remote_auth`:

1. BACKCORD makes a 2048-bit RSA key and sends its public half, as base64 DER.
2. Discord sends a nonce encrypted to it (RSA-OAEP with SHA-256), and BACKCORD
   answers with the SHA-256 of the nonce, base64url, which proves it holds the
   key.
3. Discord sends a fingerprint, the base64url SHA-256 of the key it was
   handed, which BACKCORD checks before it shows the code carrying
   `https://discord.com/ra/{fingerprint}`; one for another key ends the code.
4. Scanning it sends who scanned (`id:discriminator:avatar:username`, encrypted
   to the key), and BACKCORD shows "Confirm on your phone".
5. Confirming sends a ticket, which `POST /users/@me/remote-auth/login` trades
   for the login, encrypted to the key again.

The gateway closes the connection when the QR session times out, and BACKCORD
connects again for a new code while the code is on screen. `hello`'s
`timeout_ms` (about five minutes) is kept too: past it, with ten seconds to
spare, the code is over even if no close came, and a heartbeat not answered
(`heartbeat_ack`) by the next one ends a connection that dropped without a
word. Saying no on the phone shows a new code. The key lives only in memory for the
one attempt. The `rsa` crate carries the Marvin timing advisory
(RUSTSEC-2023-0071), which needs an attacker to time many decryptions; BACKCORD
decrypts three messages from Discord per attempt. Linking connects Discord at
once, without restarting: voice reaches it through a slot the chat backend
fills. When Discord can't start then, or as BACKCORD starts, such as when the
credential store can't be read, BACKCORD says why, and when it tries again:
with a login kept, the chat backend starts again by itself, 2 s later, then
twice as long after each failure in a row up to a minute, as it does when its
actor panics (see [Sign-in](../client/people.md#sign-in)). The sign-in opens
only without a login, or for one Discord refused. What waits on Discord, such as
a friend request, the custom status or a profile, fails with that reason
rather than waiting, as it does when the chat backend stops.

Discord may ask for a captcha when trading the ticket, as it does of logins
from devices it doesn't know ([captcha
handling](https://docs.discord.food/topics/captcha-handling)): a 400 with
`captcha_key`, an hCaptcha site key that changes, and often `captcha_rqdata`,
`captcha_rqtoken` and `captcha_session_id`. `captcha.rs` serves a page with the challenge on `127.0.0.1`, at a random path,
and BACKCORD opens it in its web view on Windows, else in the browser, which it
asks about first while a proxy or tunnel is on; the dialog says so and can open it again. The page
loads hCaptcha's `api.js` with `host=discord.com`, as hCaptcha's mobile SDKs
name the host they stand for, sets the rqdata, and posts the solution back.
Discord spends the ticket as it asks for the captcha: the same ticket traded
again with the solution comes back 404, code 20042 ("Invalid remote
authentication ticket"), as other clients found once their captcha was solved
(yapfast#281, RustCord#330, DiscordPhoenixPatcher#21; the docs say nothing of
the ticket's life). So BACKCORD never trades a ticket twice: once the challenge
is solved it closes that code and shows a new one, and the person scans and
confirms again; the new ticket goes with `X-Captcha-Key`, `X-Captcha-Rqtoken`
and `X-Captcha-Session-Id`, which Discord checks before the ticket. A solution
is sent only while hCaptcha takes it (two minutes after it's made, 110 s with
a margin, `SOLUTION_KEPT`); one older goes without, and Discord asks again.
It shows up to three challenges per attempt, each with one more scan. The
trade goes as the login page sends it: with the sign-in's `X-Fingerprint`,
`Origin: https://discord.com` and `Referer: https://discord.com/login`, from
one client for the whole link, whose connection is already open. The listener
lives only while the page waits, so nothing stays loaded afterwards. It serves
browser requests independently so an idle connection can't delay the
challenge. If Discord still rejects a ticket with code 20042, a new code shows
at once. The fake server spends a ticket answered with a captcha as Discord
does, and `links_by_qr_code` checks that each ticket goes once, the solution
with the next, and the headers (`GET /_control/qr-exchanges`). [Joining by invite](servers.md#joining-by-invite)
shows Discord's captchas the same way.

Store the Discord token in the OS credential store, next to the Matrix session.
The token gives full control of the account, so it never goes into Matrix, not
even encrypted. A device that links appears in Discord as its own session.

Unlinking a device, from Settings or by signing out of a build without Matrix,
leaves any Discord call, ends the session with `POST /auth/logout`, and deletes
its token, asking a credential store that fails for a moment again, and even
when the saved entry beside it can't be forgotten. Switching writes the other
login over the linked one: when it can't be written, the account linked stays
(`token::use_saved`). One switched from before Discord said whose it is, is
kept too, by the id its login says (`token::linked_account`); when the store or
the login can't tell whose it is, nothing is switched. As an account is
left, the dialogs open with its messages, passwords or questions close, and what
was typed or picked for it goes (`App::account_left`, `app/left.rs`, which
names every field of `App`, so a new one doesn't compile until it says whether
it's the account's). Sign out asks what goes with it: kept, the account's files wait
under its login's hash as those of a login Discord refused do, and its next
sign-in takes them back whatever the new token (`token::claim`,
`cache::adopt`); deleted, they go, and the other accounts' stay either way.

## A smaller READY

IDENTIFY tells Discord what BACKCORD already has, in `client_state`
([client state](https://docs.discord.food/gateway/gateway-events#client-state-structure)),
and READY sends only what changed since:

- `guild_versions`: each server's `version`, as the READY or GUILD_CREATE it
  was built from gave it, kept with the server in the saved snapshot
  (`Server::version`). Discord sends a server whose version matched with
  `data_mode: "partial"`: no channels, roles, emoji, stickers, stage instances
  or events, but `partial_updates` with those changed or deleted since, and
  `channel_updates` with its channels' newest messages. `Server::merge_partial`
  puts them into the saved server; what Discord leaves out stays as saved, and a
  list it does send replaces the saved one. Events applied after that version
  only bring the saved copy closer to now, and Discord's changes since apply
  to it again as they did.
- `highest_last_message_id`: the newest message known in those servers'
  channels, less ten minutes, so a message a passive update told BACKCORD of
  late is still listed. A channel with newer messages comes in
  `channel_updates`.
- `read_state_version` and `user_guild_settings_version`: READY's read states
  and notification settings come `partial`, with only those that changed,
  and go over the saved ones.
- `api_code_version`, as READY last gave it.

The unread state those versions describe (each channel's newest message, its
read state and the notification settings, `unread::Unreads`) is saved in
`discord-account.json` beside the snapshot, in the same write, so a version
is never saved without what it describes (`service::ClientState`); a save of
only what changed (`discord-account-latest.json`) has all of it too. The saver
asks the session for a copy as it writes, and drops it after. A reconnect
within one run uses what the session that ended had, without a copy. A cache
from before, or none, identifies with an empty `client_state` and gets
everything. This account's roles in a partial server come from its member in
`merged_members`, or else stay as saved.

A partial server with `unable_to_sync_deletes` doesn't say what was deleted.
BACKCORD waits up to two seconds, as Discord asks, and sends op 30 with the
Murmur3 hash of each list's ids, the server on screen first. Discord answers with DELETED_ENTITY_IDS,
listing the ids that exist for each list whose hash didn't match, and the rest
go. If READY sends a partial server that BACKCORD doesn't have, which only a
cache that doesn't match its versions would cause, the session ends and the
next IDENTIFY asks for everything.

BACKCORD doesn't send `private_channels_version`. With it Discord moves the
DMs it didn't change from READY to READY_SUPPLEMENTAL's
`lazy_private_channels`, so the total is the same. It doesn't send
`user_settings_version` either, since the settings protobuf it leaves out
isn't saved, or `initial_guild_id`, since BACKCORD shows the saved account
before READY anyway. The capabilities it sends already include
`CLIENT_STATE_V2`, the versioned read states and settings, and
`PRIORITIZED_READY_PAYLOAD`.

Each connect logs one line, the first from the process's start and later ones
from when that connect began:
`startup: window … ms | cached snapshot shown … | gateway connect … | hello … |
READY … ms (… KB wire, … KB json, N of M servers partial) | first snapshot
published …` (`startup.rs`). A start logs another, once both happened:
`startup: settings … ms | fonts … | graphics … | window … | first frame … |
presented … | session restored … | chat shown …`: when the window had read its
settings and could be made, when the threads that read the fonts and make the
graphics card's device and pipelines were done (`-` on the processor; before
`graphics`, `card … | device …` say when that thread had found the card and made
its device, so the rest is compiling shaders), when the
window opened, began its first frame and handed it to the screen, when the
account as last saved went to it, and when the open chat first had messages,
from the disk or from Discord. A start that shows no chat logs none, but one on
the preview logs it with its first frame, with `chat shown -`.
Settings › Performance shows the same marks as steps (`startup::report`), with
the time Settings sync took when it's on.
An account's HTTP client is made beside reading its saved files, at the start
and when switching account (`Discord::start`), and its gateway connection
opens beside them too, up to Discord's HELLO (`gateway::Early`): only once
the proxy or tunnel is in place (`net::wait_released`), and IDENTIFY goes on
it as soon as the account is read. If it failed before that, is ten seconds
old, its first heartbeat is due, Discord closed it, or the network or the
version BACKCORD says changed meanwhile, another opens in its place. So
`gateway connect` and `hello` may come before `cached snapshot shown`, and a
`reconnect:` line after a refused resume counts from up to a second before the
wait's end. A first start, with no build number kept, reads Discord's page and
its update server at once before it connects.

A server READY leaves equal in every field stays the same object in the
snapshot, and so do its marks (`Tracker::keep_same`), so the window keeps its
rooms rather than make them again. Its member count, version and boosts count
too: a busy server is seldom equal. With `BACKCORD_LOG=debug` each READY logs how
many were (`servers READY left as they were`). After Better God Mode was on,
none is kept until the next start.

## Later

In rough order. The browser covers these until then.

- Making server folders other than by dropping one server on another,
  and taking a folder apart from its menu.
- A server's privacy settings: direct messages, message requests and
  activity status from its members.
- Discord's voice settings beyond those above, and push-to-talk's sounds,
  key combinations as its key, and more than one key.
- A server's soundboard sounds in its settings.
- Activities, and the rest of a server's settings.
- [Mirroring into Matrix](#mirroring-into-matrix).
- The blocked on the friends page, beside Online and All.
- A thread's own member list: Discord gives it to user accounts only over
  the gateway (`GET /channels/{id}/thread-members` isn't for them), so a
  thread shows its channel's member list.
- Copying custom emoji: copied text has their private code points, not
  `:name:`.
- A custom status's end while BACKCORD is closed, or set from a device whose
  clock is off: BACKCORD trusts the time Discord gives.
- Opening embed pictures from a card in the viewer with their neighbours.

## Mirroring into Matrix

Planned, not started: copying Discord DMs and chosen server channels into
Matrix rooms on the person's homeserver, so devices without a Discord login
can read and reply, and history builds up there. DMs would mirror by
default and server channels only when chosen, because large servers would
fill the homeserver with other people's history. One linked device at a
time would run the mirror, and the rooms' names and Discord details would
be encrypted, so the homeserver sees only counts, sizes and timing.

## Memory

The Discord connection and its server state count towards the same targets as
the rest of BACKCORD: under 250 MiB settled idle and under 400 MiB in a ten-person
call. Large servers carry big member lists, so request members only for the
channel on screen. Measure settled idle and a Discord call with the method in
[measurements](../measurements/README.md).

## Testing

`testing/fake_discord.ts` is a local Discord: the gateway, the parts of the
HTTP API BACKCORD uses, a voice server that answers the handshake without DAVE,
Go Live signalling, and the remote login gateway. Set
`BACKCORD_DISCORD_TEST_SERVER` to it, and BACKCORD uses a test token instead of
the linked account, kept in memory. With `BACKCORD_DISCORD_TEST_UNLINKED=1` too,
BACKCORD starts unlinked and links against the fake, whose controls scan and
confirm the code. The fake resumes a dropped gateway session, replaying what it
missed, and can send op 7. The tests in `crates/backcord-discord/tests/fake_server/`
run against it, each test on a fake of its own; `scripts/test-fake-discord
FILTER` runs one area, such as `forum`. With `--env PATH`, the fake serves an environment's content in
place of its fixture, for demos and screenshots; see
[building](../building.md#networks) and `testing/fake_discord_env.ts`.
`crates/backcord-discord/tests/fake_env.rs` runs against
`testing/envs/example.json`. It counts the audio a call sends, which the
ignored `discord_audio` test `a_call_sends_what_the_microphone_hears` checks:
BACKCORD joins the Lounge, unmutes and beeps into a microphone that hears its
speakers, as a private PulseAudio of null sinks does, named by `PULSE_SERVER`
with `BACKCORD_TEST_AUDIO=1` set. What the fake can't show,
such as media and DAVE with Discord's servers, needs real Discord. Use a
separate test account, which the owner provides, in a private test server. Run
these tests by hand, never in CI: repeated automated logins are what gets
accounts flagged. Keep the QR-linked test token in the developer's OS
credential store, like any other Discord login.

## Licences

davey is permissive, so closed-source BACKCORD can use it. GPL clients
such as [Abaddon](https://github.com/uowuo/abaddon) are reference
material only.
