# Quests

Discord's Quests (Phoenix's Quest Home), on a page of their own: the rail's
Quests tile, right under Add a server, opens it. What it reads and does is
Discord's API as [docs.discord.food](https://docs.discord.food/resources/quests)
describes it, and nothing more. No progress is ever made up: a video counts
only as far as it really played here, and a game only as Discord's own client
would report it.

Code: `backcord-discord/src/service/quests.rs` and the requests in
`api/shopping.rs`;
`backcord-core/src/quests.rs` (what a quest is, read from Discord's JSON, and
`VideoWatch`); `discord_text/quests.rs` (the page's asks and the heartbeat
driver); `application/quests.rs` (the page's state); the window's
`server_dialogs/quests.rs` and the rail's tile in `rail/items.rs`.

## The page

- **Tabs.** All Quests and Claimed Quests. All lists `GET /quests/@me`'s
  quests (not Discord's previews), without those claimed, ended and not
  completed, or hidden and not accepted; Claimed lists
  `GET /quests/@me/claimed`, read the first time the tab opens.
- **Sort.** Suggested (Discord's order), Most Recent (`starts_at`) and
  Expiring Soon (`expires_at`), as Phoenix's.
- **Filters.** Watch and Play (by the tasks' types), Avatar Decoration
  (collectible rewards), In-Game Rewards (code and in-game rewards) and Orbs,
  any of those chosen.
- **A card.** The quest's art (`assets.hero`, decoded at a profile banner's
  size), the game's tile, its name, game and publisher, "Ends {date}" or,
  once completed, "Claim by {date}" (`rewards_expire_at`), the reward, what
  to do (Phoenix's words: "Play {game} for {n} minutes with your Discord
  client open and win {reward}.", "Stream {game} to a friend for {n} minutes
  and win {reward}.", "Watch the video to win {reward}!"), and once accepted
  "Quest progress: {n}%" with its bar, from `user_status.progress`.
- **Accept Quest.** `POST /quests/{id}/enroll` with `location` 11 (the
  desktop Quest Home). "Quest Accepted" shows with what to do. While
  `quest_enrollment_blocked_until` (or QUESTS_USER_COMPLETION_UPDATE) says so,
  none can be accepted, and the page says until when.
- **Claim Reward.** `POST /quests/{id}/claim-reward` with `location` and
  `platform`: 0 when the reward is for any platform, else the one chosen in
  the details (Xbox, PlayStation, Switch, PC; PC first). A captcha Discord
  asks for opens in the browser (`captcha::solving`, as joining a server's),
  and the claim goes once it's solved; "Open the captcha" opens it again.
  The list and Claimed Quests are read again afterwards.
- **Codes.** A code reward's code comes from `GET /quests/{id}/reward-code`
  right after the claim, and from Show code on Claimed Quests: "Your Reward
  Code!", Copy, the redemption instructions for its platform and Redeem
  (`redemption_link`). Orbs and collectibles need nothing more: Discord
  gives them with the claim.
- **Hide This.** `POST /quests/{id}/dismissible-content/1/dismiss` (the Quest
  bar), with an empty body, as the docs give none; Discord's
  `dismissed_quest_content` bit 2 then takes the quest off the page unless it
  was accepted. Its tip is Phoenix's "Not interested in this Quest?".
- **Details.** Each task with its progress against its target, whether any
  one or all are needed (`join_operator`), the reward's instructions by
  platform and when a collectible lasts, the platform to claim for, "Quest
  completion can take up to 36 hours to confirm", and the game's page
  (`cta_config`).
- **Why am I seeing this Quest?** In the details, in BACKCORD's own words:
  Discord chooses the quests it offers each account and gives apps no
  reason, and what it may use to personalize is in Data & Privacy.
- **Links.** `discord.com/quests/{id}` opens the page with that quest first
  and its details open, or a line that Discord doesn't offer it to this
  account. Under a message, a card shows for each quest its text links to,
  at most three and none for a link in code (`discord::quest_links`,
  `message/quest.rs`): when it ends, its name, game and reward. One in the
  account's list comes from there; any other is read once with
  `GET /quests/{id}` (`AppState::quest_cards`), and says so when Discord
  doesn't know it. Questify's "Disable all Quest features" turns the cards
  off and leaves the links to the browser.
- **Live changes.** QUESTS_USER_STATUS_UPDATE's `user_status` replaces the
  quest's, so progress made elsewhere (Discord's desktop app, a console)
  shows at once.

## The Quest bar

One quest over the account's row in its card (`quest_bar.rs`,
`QuestsPage::bar`): the first with a reward to claim, else the first under
way, with its progress, else the first Discord suggests that has started,
hasn't ended and wasn't hidden. A click opens the page on it, with its
details; its cross closes it on the bar alone, on this device
(`quest_bar_closed` in `layout.json`), and asks Discord nothing: Hide This
is the page's. It doesn't show while the page is open, in a window under
480 px tall, for a quest Questify hides or ignores, or with Questify's
"Disable all Quest features". It draws only as the quest changes.

## Doing a quest

- **WATCH_VIDEO.** Watch video plays `task.assets.video.url` (or
  `video_low_res`) in BACKCORD's own player, on the card, from its start,
  with Play or Pause, "Resume where you left off" and Stop, and no speed or
  skipping. The window tells the core each second of the video it shows
  (`QuestInput::Watched`); `VideoWatch` counts a stretch only when it starts
  within what was already watched and plays no faster than the clock, so a
  jump ahead, a faster speed or a seek adds nothing. Every 10 s watched, at
  the target, and when paused, ended or stopped, the furthest second goes to
  `POST /quests/{id}/video-progress` as `{timestamp}`, as Discord's client
  does. One Discord didn't take goes again when the video next pauses, ends
  or stops. It starts from the progress Discord already has.
- **PLAY_ON_DESKTOP and STREAM_ON_DESKTOP.** Discord counts these from
  `POST /quests/{id}/heartbeat` (`application_id`, or `stream_key` for a
  Go Live stream; `terminal` for the last), adding the time since the last
  beat, two minutes at most. It takes them only from its desktop app, whose
  requests' User-Agent says Electron, and answers anything else with a 401.
  BACKCORD's requests say Firefox, as the web client's, so it sends no
  heartbeat rather than claim to be the desktop app, and the card says
  Phoenix's "Use the desktop app to make progress!", as the web client
  does. The driver (`discord_text/quests.rs`) is there for a client
  Discord takes them from (`Discord::quest_heartbeats_taken`): it beats once
  a minute for each accepted, unfinished quest whose game BACKCORD's game
  detection finds running (`Discord::detected_game`, never a Custom
  Activity or Rich Presence), streamed with this account's own Go Live for
  a stream's, and sends a last beat once that stops. The 401 of a refused
  heartbeat doesn't stop BACKCORD's requests, as a refused login's does.
- **Everything else** (PLAY_ACTIVITY, PLAY_ON_XBOX, PLAY_ON_PLAYSTATION,
  WATCH_VIDEO_ON_MOBILE, achievements) says to do it in Discord;
  console quests' `/console/start` is left out.

## Questify

Equicord's Questify (by Etorix, GPL-3.0-or-later), ported as an entry of
Plugins, off by default; its texts are Questify's, adapted. Code:
`application/questify.rs` (groups, counts, sorting, notifications and
auto-enroll), the window's `questify.rs` and `settings/pages/questify.rs`.

- **Quest button.** The rail's Quests tile, shown Always, while there are
  Unclaimed quests, or Never; Pill (a thin ring in the accent), Badge (the count, in
  its own colour), Both or None. A quest counts while it's unclaimed, not
  ignored, not expired unless completed, and of a task and reward kind
  Quest Relevancy keeps. Left, middle and right click each open the page,
  open the menu (Mark All Ignored, Reset Ignored List, Fetch Quests), open
  Questify's settings, or do nothing.
- **Notifications.** A quest completed, new quests and new excluded quests,
  each a notification and a sound (one of BACKCORD's, at its own volume;
  Discord's Phoenix sounds aren't BACKCORD's). New quests are those the
  list didn't have the last time it was read, never at the first reading.
  Excluded quests (`excluded_quests` in `GET /quests/@me`) are read one by
  one with `GET /quests/{quest.id}`, a second apart, and told of when they
  count; their ids go to the log rather than to a console. The fetch
  interval reads `GET /quests/@me` again every 30 minutes to 12 hours (45
  by default) while Discord is connected.
- **The page.** A Questify sort: by groups (Unclaimed, Claimed, Ignored,
  Expired) in a chosen order, each with its subsort, completed unclaimed
  quests after the others; hidden groups are left out with any sort. Each
  group's tile colour tints its cards, with a gradient over the art
  (Intense, Default, Subtle Black or none). A card's right click: Enroll in
  Quest and Mark or Unmark as Ignored, the ignored kept in `layout.json` on
  this device. The last sort and filters are remembered, unless turned off.
- **Disable all Quest features** hides the button and page, and Discord's
  quests aren't read. **Hide the Quest badge** removes `quest_completed` and
  `orb_profile_badge` from profiles. Questify's account-panel and friends
  promos and members-list quest icon have nothing to hide: BACKCORD doesn't
  show them.
- **Video focus.** With Questify on, a quest's video pauses when the window
  loses its focus, as Discord's does; Prevent Video Quests from pausing
  keeps it playing. Only what really plays counts either way.
- **Auto-enroll** (off by default): `POST /quests/{quest.id}/enroll` for
  each quest that counts, isn't accepted, ignored or expired, one at a time,
  stopping at the first error or while enrollment is blocked. The first goes 15 to 30 seconds after the
  list is read, and each next one 45 to 90 seconds after the last.
- **Auto-complete** (off by default, `application/questify_auto.rs`): with
  *Automatically complete Quests* on, Questify reports progress that wasn't
  made. Every five seconds, each accepted, unfinished video quest gets
  `video-progress` 7 seconds further on, never more than 10 seconds past the
  time since it was accepted; when Discord doesn't take a report, the next
  goes a minute later from what Discord has. A desktop quest gets a heartbeat each minute
  with its game's `application_id`, and an Activity quest gets one with
  `stream_key` `call:{channel}:1`. Like every request to Discord, they go with the desktop app's
  User-Agent (`client::user_agent`), the only one Discord takes them from. Streamed quests are left alone. This breaks
  Discord's terms and risks the account.

## Not done

- The Orbs shop apart from the Shop's Orbs filter.
- Console quests' start and stop.
- The profile's quest badge comes with Discord's badges already ("Completed
  a Quest"), so nothing is added for it (Questify can hide it).
- A stream started before Discord connected is heard of at its next
  STREAM_UPDATE.

## Tests

`backcord-core`'s `quests` tests read the docs' example quest and check
`VideoWatch`; `discord_text::quests` checks which quests a heartbeat would go
for; `application::tests::quests` the page's asks, a linked quest's card and Questify's sorting,
notifications and auto-enroll; the window's
`the_quests_page_lists_quests_and_accepts_one` and
`questify_counts_unclaimed_quests_and_ignores_one`. The fake Discord
(`testing/fake_discord.ts`, "Quests") serves three quests, one excluded
quest with its config at `GET /quests/{id}`, and every route,
refuses heartbeats without an Electron User-Agent, and
`GET /_control/quest-state` says what it received;
`fake_server/quests.rs` runs the API against it.
