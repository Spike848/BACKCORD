// A fake Discord for tests and memory measurements: the gateway and the parts
// of the HTTP API BACKCORD uses, with one deterministic server, "Server", that
// mirrors the Matrix fixture (Alice reads #general, Bob posts, three people sit
// in the Lounge voice channel). Run `bun testing/fake_discord.ts --port 18400`,
// then start BACKCORD with BACKCORD_DISCORD_TEST_SERVER=http://127.0.0.1:18400.
// `--env PATH` puts an environment's content in place of all of the below's,
// for demos, promo recordings and screenshots: the account, people with
// their pictures, presences and friendships, DMs and groups, servers with
// their roles, members, categories, channels and topics, history with
// replies, reactions and attached pictures and videos, unread state, and
// voice channels with people in them, one of whom may stream a video file
// with Go Live. PATH is JSON, or a TypeScript module whose default export is
// the env; testing/fake_discord_env.ts describes the format and types it,
// and testing/envs/example.json uses all of it. Media paths are relative to
// the env file; videos need ffprobe and ffmpeg, which convert a streamed one
// once, kept in the system's temporary directory. The seeding options below
// (--extra, --servers, --dms, --images, --channels, --authors, --folders, --name-styles and
// --unread) don't apply, and the controls that act on the fixture's people
// or channels answer 400; those that only report, such as
// /_control/video, still work. Without --env the fixture is as it is here.
// `--extra N` sets how many history messages follow the four fixture ones
// (default 56, 60 in all). `--servers N` adds N - 1 large, quiet servers, as a
// busy account has, for measuring; POST /_control/busy-start makes Bob post
// in their channels ten times a second, and /_control/busy-stop stops him.
// `--folders` puts them in folders in Alice's server list: the first three in
// a red "Games" folder, the next two in one without a name or colour.
// `--dms N` adds N older DMs, each with a person of its own, every other one
// a friend, as a busy account has. `--images N` attaches a picture of its own
// to every Nth extra history message, for a channel heavy with previews.
// `--channels N` adds text channels room-1 to room-N to "Server", each with 60
// messages, every third with a picture, written in turn by `--authors N`
// people of their own (Bob without it), for a long session across channels.
// `--members N` adds N people, online, to Server's member list, as a busy
// server's first hundred rows are. POST /_control/churn-start takes one of
// them offline or back online ten times a second, each a member list update,
// and /_control/churn-stop stops it. `--member-looks` dresses them, and the
// crowd's posters, as a busy server's people are: name styles, decorations,
// nameplates, server tags, mixed statuses with custom statuses and games,
// every eighth in Mods (with a role icon), and banners on their profiles.
// POST /_control/crowd-start makes someone new post in the last of them, or
// in #general, 50 times a second, and /_control/crowd-stop stops them.
// POST /_control/burst?count=N posts N messages, 150 every 10 ms, for
// measuring: every third in #general, from 40 people in turn, every fourth of
// those with a 960x640 picture and every fifth with an embed's picture, each at
// a URL of its own; the rest in room-1.. and the quiet servers' channels. GET
// /_control/burst tells how many it has posted. POST /_control/speakers-start
// makes Bob, Carol and Dave speak a tone without pause in every call Alice is
// in, and /_control/speakers-stop stops them.
// POST /_control/chat-start makes Bob post in
// #general every 2 s; POST /_control/chat-stop stops him. POST
// /_control/activity-stale says the member list's Activity feed is stale, and
// GET /_control/activity-fetches lists the refresh token of each fetch. POST
// /_control/gallery makes him post three photos in one message. Joining voice
// connects to a voice server here that answers the handshake without DAVE and
// counts the audio each call connection sends: GET /_control/call-audio
// lists it by connection, and GET /_control/voice-audio by SSRC with op 5's
// latest speaking value, and whether it ever said it was speaking. POST /_control/bob-speak makes Bob say two
// seconds of a tone in every call Alice is in. POST /_control/voice-drop closes her call's voice
// connections with 4015, as a voice server restarting does, for them to
// resume with op 7, or with ?code=4006 gives her session up: it neither
// resumes nor identifies again until op 4 asks for a voice server, or with
// ?away=6 refuses every voice connection for 6 seconds, as an outage does,
// and keeps the session; ?maybe=1 says it's fine when no call is up. POST /_control/voice-discovery?off makes the voice
// server ignore UDP address discovery, so that joining fails as a blocked
// network makes it, and without ?off answer again. Each call connection gets an RTCP receiver report about
// its audio every 50 packets, as Discord's voice server sends; POST
// /_control/voice-link?ping=300&loss=7 holds each heartbeat ACK (op 6) back
// 300 ms and reports 7% of the audio lost, and with no parameters sets both
// back to none. POST /_control/discovery-drop?count=2 makes the voice server
// pass over the next two UDP address discovery asks, as if they were lost,
// and GET /_control/discovery-drop counts those lost and answered. POST
// /_control/camera turns Bob's camera on in the call he's in, and with ?off
// off again; ?who=carol or dave turns theirs. Calls
// connected there hear of it with op 12, and get the recording, or the
// Annex B file FAKE_DISCORD_CAMERA names, once they ask with op 15. Alice's camera
// is decrypted and its frames counted; GET /_control/call-video lists what
// each call connection sent and asked for.
// A Go Live stream's video is decrypted and its frames and keyframes
// counted, and AV1's RTP aggregation and OBU framing are checked too. GET
// /_control/video lists what each stream received, the previews Alice
// uploaded (POST /streams/{key}/preview) and the streams she told her friends
// of (`notified`, POST /streams/{key}/notify, a server's only).
// /_control/voice-move moves Alice's call in the server to another voice
// server, or with ?channel=ID moves her to that channel on another voice
// server, as a member who drags her there does (&named=before names that
// server before the old one closes, &named=twice names a stale one first, and
// &crossed has her own voice state cross the move, which takes her back);
// without a channel, ?named=refused names a server that refuses her while the
// old one still would take her. POST /_control/voice-kick
// disconnects her from voice, and with ?crossed a mute of hers that crossed it
// joins her again. GET /_control/voice-asks lists the voice states her client
// asked for (op 4). &opening closes a call still connecting as well, and
// &late=MS names the new server that long after rather than 40 ms.
// GET /_control/voice-identifies lists the tokens voice
// connections identified with, and GET /_control/voice-open what those open
// now are for and how many times each came up. POST /_control/elsewhere has Alice join the
// Lounge on another client, whose session her voice state then names, and
// ends her calls here; ?leave leaves it there. Op 4 with no channel takes
// her out of voice whichever session sent it, as Discord may, so a client
// must not send it for another's call. Joining "Create Room" has a bot move Alice to
// "Alice's room", made the first time, on another voice server; POST /_control/stream-move with a stream key
// moves that stream to another server; POST /_control/stream-drop with a
// stream key cuts Alice's connection to that stream's server without a
// close frame, as a TLS connection Discord drops without close_notify
// reaches a client, or with ?code=4006 closes it with that code; the stream
// may resume with op 7 (`resumed` in /_control/video counts it). POST
// /_control/stream-viewer?user=bob has Bob watch Alice's stream (&of=carol
// Carol's instead; &stop stops him), as STREAM_UPDATE's viewer_ids tell; with
// &decodes=h264,vp8 his client decodes only those, and Alice's stream switches
// to the most wanted codec every viewer decodes, with op 14, as Discord does,
// and back when he stops. Watching
// Bob's stream gets testing/fixtures' recording once the viewer asks for video
// with op 15: VP8 or, after POST /_control/stream-codec with "h264", H264;
// with "h265" or "av1", that codec to viewers that decode it, and H264 to
// the rest.
// Alice has a DM with Bob, whose last two messages she hasn't read, and a
// group DM, "Weekend plans", with Bob and Carol. POST /_control/dm makes Dave
// write to her, opening a DM with her the first time, and POST
// /_control/mention makes Bob mention her in #general; POST
// /_control/ghost-ping makes him mention her there with a picture, then
// delete it at once. #general has a topic
// that mentions Bob, links #general and a page; POST /_control/topic sets
// it to the body, or with none takes it away, and CHANNEL_UPDATE says so. Erin, who shares no
// server with her, sent a message request, and Frank one Discord marked as
// spam; PUT and DELETE /channels/{id}/recipients/@me accept and ignore them,
// and GET /users/@me/message-requests/supplemental-data gives their latest
// messages; POST /_control/request makes Erin write again in hers, and with
// ?delete delete her latest there. Erin also sent her a friend request; see
// "relationships" below.
// POST /_control/call makes Bob call her; see "DM calls" below.
// Bob and Carol are her friends; POST /users/@me/channels opens a DM, as with
// Carol, whom she has none with yet, or with several people makes a group DM,
// and PUT /channels/{id}/recipients/{user} adds someone to a group. Alice
// owns the groups she makes: DELETE on the same path removes someone, and
// PATCH /channels/{id} with {"owner": id} gives the group to them. Adding,
// removing and renaming post Discord's notices (types 1, 2 and 4), the
// person added or removed in `mentions`.
// GET /channels/{id}/messages/pins lists a channel's pins: Bob's welcome in
// #general, his question in his DM and Carol's in the group. PUT and DELETE
// /channels/{id}/messages/pins/{message} pin a message and unpin it, which
// takes Pin Messages in "Server", as Alice's Crew role gives; pinning posts
// Discord's notice, and both send MESSAGE_UPDATE and CHANNEL_PINS_UPDATE. GET
// /channels/{id}/messages/search finds a DM's messages by their text, 25 at
// a time, and GET /guilds/{id}/messages/search a server's, in the channels
// channel_id names or in all of them; both take author_id, mentions, has
// (has=poll among them, -link without links), author_type, link_hostname,
// attachment_extension, attachment_filename, min_id, max_id, pinned and
// sort_by/sort_order too. The first search of each DM or server answers
// 202 with Retry-After: 1, as Discord's does while it indexes it. GET
// /_control/searches lists each search's query string, oldest first.
// POST /_control/typing makes Bob start typing in #general, or with ?dm in
// his DM; GET /_control/typed lists the channels Alice said she was typing in.
// GET /channels/{id}/messages takes `before`, `after` or `around` a snowflake,
// with `limit`; GET /_control/history lists each such request's query, oldest
// first, and POST clears the list.
// POST /_control/send-break?count=N, with a message's text as its body, takes
// the next N sends of that text (all of them with ?count=all) and posts them,
// but answers none and lets the connection drop, as one that breaks on its
// way does; ?count=0 breaks none. POST /_control/sends, with the same body,
// tells how often the text came since and how many messages have it. A send
// with `enforce_nonce` whose nonce Alice used in the last two minutes gets the
// message it made then, as on Discord.
// POST /attachments/refresh-urls gives each of attachment_urls back as it is.
// GET /_control/acks lists Alice's read acknowledgements, oldest first: each
// request's channels, several for POST /read-states/ack-bulk.
// GET /games/autocomplete?q= lists the games whose names hold `q`, each its
// id and name, and GET /games?game_ids= the game objects with those ids,
// without those there aren't; GET /_control/game-searches lists what was
// searched for, oldest first.
// The App Directory: GET /application-directory-static/categories lists
// Games (1) and Moderation (2); GET .../search?query=&category_id=&page=
// gives the apps whose names or descriptions hold the query, in that
// category, two to a page (`page_size` aside) with `num_pages`; GET
// GET /guilds/{id}/analytics/{group}/{list} is Server Insights: for
// "Server" each list has two days of figures (overview, membership, joins,
// joins by source and invite, leavers, text channels, platforms...); any
// other server answers 403. GET /_control/insights lists each asked list
// with its query, oldest first.
// .../applications/{id} an app's entry: Dicey (bot and user install,
// screenshots, popular commands, a link) and Sitely (its own install page
// only). GET /_control/directory-searches lists each search's query,
// category and page.
// POST /hypesquad/online joins the HypeSquad house `house_id` (1 to 3) and
// DELETE leaves it; GET /_control/hypesquad lists the houses asked for,
// oldest first, 0 for leaving.
// GET /_control/manual-acks lists her manual ones, Mark Unread's, oldest
// first: each one's channel_id, message_id and mention_count, which
// MESSAGE_ACK sends back with `manual`.
// GET /users/@me/saved-messages lists Alice's saved messages in `results`,
// each its message (null once deleted) and `save_data`; PUT and DELETE
// /users/@me/saved-messages/{channel}/{message} save one (a bookmark, or a
// reminder with `due_at`) and take it away, with SAVED_MESSAGE_CREATE and
// SAVED_MESSAGE_DELETE. GET /_control/saved-messages lists them as
// "channel/message", the newest saved first.
// GET /users/@me/mentions lists the last 7 days' messages that mention Alice,
// newest first: by name, and through Crew and with @everyone or @here unless
// `roles` or `everyone` is false, of the server `guild_id` names or all;
// DELETE /users/@me/mentions/{message} takes one off her list, with
// RECENT_MENTION_DELETE. GET /_control/recent-mentions gives each GET's query
// string, oldest first, in `queries`, and the ids taken off in `deleted`.
// GET /users/@me/notification-center/items gives her For You: Carol's friend
// request and Bob's reaction. POST .../items/{id}/ack marks one read, and
// DELETE .../items/{id} with item_type "regular" takes one away.
// POST /_control/react makes Carol add or take back a reaction on the newest
// message in #general, a super reaction with ?burst. Alice's super reactions
// (PUT .../reactions/{emoji}/@me?type=1, DELETE .../{emoji}/1/@me) need
// Nitro (`--nitro`), carry burst_colors and count_details, and are listed by
// GET /_control/burst-reactions.
// A moderator's DELETE of a message's reactions, all or one emoji's, sends
// MESSAGE_REACTION_REMOVE_ALL or _EMOJI; GET /_control/reaction-clears lists
// each, as "message emoji" ("all" for every one). A PATCH of a message's
// flags alone (Remove All Embeds) is its author's or a moderator's, and
// takes only SUPPRESS_EMBEDS, which empties its embeds; GET
// /_control/flag-edits lists each, as "message flags". A PATCH of a
// message's `attachments` keeps the files it names by id and adds those
// named by uploaded_filename after them, as Add Attachments sends them; GET
// /_control/edit-uploads lists each added, as "message filename".
// POST /_control/poll makes Bob post a poll in #general that Carol and Dave
// voted in, for one answer, or with ?multi several; with ?alice it's Alice's,
// and with ?closed its time ran out. It answers with the message's id. POST
// /_control/poll-vote?answer=N makes Carol vote for an answer of the newest
// poll, or take her vote back, and GET /_control/poll-votes lists Alice's
// votes. Alice may post polls, which GET /_control/polls lists as she sent
// them. Votes, ending a poll and its voters answer as
// Discord's do, with MESSAGE_POLL_VOTE_ADD and _REMOVE, and once a poll ends,
// a MESSAGE_UPDATE and a "poll closed" notice (type 46).
// A message sent with `tts` keeps it where Alice holds Send TTS Messages,
// or in a DM, as Discord does; GET /_control/tts lists the content of each
// such message of hers.
// GET /users/{id}/profile answers for everyone: Bob has a bio, pronouns, a
// banner, a server bio and three badges, Carol a banner colour, and the rest
// nothing more; Status Bot's says it's a bot. Friendships began at JOINED_AT,
// as `since` on each relationship says. Bob's wishlist is public and Carol's
// private (GET /wishlists/{id}). GET /users/{id}/badges gives Bob's playing time its level
// and the badge directory his badges, with their dates and tiers;
// GET /users/@me/avatars lists her last two avatars, DELETE .../{id} takes one
// off, and PATCH /users/@me with `avatar_id` wears one again. PUT
// /users/@me/widgets replaces her board, within Discord's limits, and GET
// .../suggested-games suggests two games for it. GET /friend-suggestions
// suggests Frank, and DELETE .../{id} dismisses him, which
// FRIEND_SUGGESTION_DELETE tells.
// GET /users/@me/badges gives Alice's, every badge, owned or not,
// GET /_control/badge-reads counts those requests, and /assets/content/ serves
// the level's SVGs.
// POST /_control/components makes Discord's own account write Alice a
// notice made of components (IS_COMPONENTS_V2), as it writes its notices:
// a container with a heading, a picture, sections beside a thumbnail and a
// link button, gaps and buttons. Status Bot posts in #general a message with
// buttons and a menu under its text, and one of components outside a
// container, with a gallery of its attachments and a file. It answers with
// the notice's id.
// POST /_control/unlooked-reply?channel=ID&to=ID makes Bob reply to a message
// in a channel, live and in its history without `referenced_message`, as when
// Discord didn't look the original up, and answers with the reply's id.
// POST /_control/welcome-embed makes the status bot post a server's welcome,
// as such bots write them: a picture's embed, then one with a custom emoji
// in its title and a description of code blocks, quotes with inline code,
// underlines, bold, italics and a channel's mention, and a footer.
// POST /_control/embeds makes Bob post an article link, whose preview arrives
// a moment later in a MESSAGE_UPDATE as Discord's does, a YouTube link and a
// GIF link, and a bot post a card with fields; their pictures come from
// /external/, standing in for Discord's media proxy. They go to #general, or
// with ?channel=ID to that channel or thread.
// A server voice channel's session starts as its first person joins and ends
// as its last leaves, which VOICE_CHANNEL_START_TIME_UPDATE says; the Lounge's
// started 47 minutes before the fake did. Op 43 answers CHANNEL_INFO with the
// server's voice channels and the fields asked for, `voice_start_time` and
// the `status` set, and GET
// /_control/channel-info lists the servers it was asked about. PUT
// /channels/{id}/voice-status sets a voice channel's status, up to 500
// characters, empty or null clearing it, with Set Voice Channel Status there
// and, unless Alice is in the channel, Manage Channels too, as Discord
// checks; VOICE_CHANNEL_STATUS_UPDATE tells everyone. GET
// /_control/voice-statuses lists each body sent, with its channel.
// The soundboard: GET /soundboard-default-sounds gives six of Discord's own,
// and op 31 "Server"'s two, Bob's laugh with :talk: and Carol's applause;
// GET /guilds/{id}/top-soundboard-sounds ranks them, the applause first.
// POST /channels/{id}/send-soundboard-sound plays one in the call Alice is in,
// as Discord checks (not deafened or server muted, a server's sound only in
// its channels without Nitro), sending everyone VOICE_CHANNEL_EFFECT_SEND; GET
// /_control/soundboard-sends lists what she sent. The CDN's
// /soundboard-sounds/ serves Discord's as testing/fixtures' MP3 tone and the
// server's as its Ogg one. POST /_control/soundboard-play?user=bob&sound=ID
// has someone play one where they are in voice, the applause unless named,
// and POST /_control/soundboard-add?name=Bell adds a sound to "Server", with
// GUILD_SOUNDBOARD_SOUND_CREATE. Alice's favourite sounds, the applause and
// the airhorn, and the sounds she played (the quack most), are in
// /users/@me/settings-proto/2; her soundboard volume and join sounds in GET
// /users/@me/settings-proto/1, none set to start with. POST
// /channels/{id}/custom-call-sounds, as she joins a call with Nitro, plays
// the join sound her settings give for its server, or for every server, to
// the others there; GET /_control/custom-call-sounds lists those she asked
// for. POST /channels/{id}/voice-channel-effects sends an emoji to the call
// Alice is in (not deafened or server muted, as Discord checks), sending
// everyone VOICE_CHANNEL_EFFECT_SEND; GET /_control/voice-effects lists what
// she sent.
// The server has two custom emoji, :talk: and the animated :party:, served
// from /emojis/, and three stickers from /stickers/: Wave, the GIF Bounce and
// Lottie. GET /sticker-packs lists Discord's default packs, whose stickers
// come from /stickers/ too, so the sticker picker has both. `--nitro` gives
// Alice Nitro,
// so every server's emoji are hers to use, and `--cdn-delay MS` makes each
// emoji and sticker take that long, as a round trip to the real CDN does. POST /_control/showcase makes
// Bob post a spoiler, custom emoji, stickers, a GIF, a spoilered picture and a reply
// to the start of #general's history, and Alice block Dave, who then posts.
// GET /guilds/{id}/preview answers what the card of one of its emoji shows:
// its partial guild object, with how many members it has and how many are
// around.
// /gifs/trending, /gifs/trending-gifs, /gifs/search and /gifs/suggest find
// ten GIFs, made by testing/make-gif-fixtures and served from /_gifs/; a
// search for "nothing" finds none. GET /_control/gif-selects lists what POST
// /gifs/select reported. Alice's favourite GIFs, two to start with, are in
// /users/@me/settings-proto/2, with the places she used, and a sent GIF's
// page unfurls into a gifv embed a moment later, a direct link to a GIF's
// file into an image embed.
// Alice's custom status, "Testing BACKCORD", is in her settings; PATCH
// /users/@me/settings-proto/1 replaces each top-level field it sends, and GET
// /_control/presence shows the presence her session last sent with op 3, GET
// /_control/settings her settings as GET /users/@me/settings-proto/1 gives them,
// and how many times that was asked.
// POST /_control/other-session brings her phone online playing a song, with
// SESSIONS_REPLACE. POST /users/@me/relationships sends
// a friend request by username: Frank takes none, and unknown names fail.
// Erin's request is a stranger's (`stranger_request`), which PUT accepts only
// with `confirm_stranger_request`, as Discord's client confirms one; without it
// it answers 80013.
// From a DM's menu, PUT /users/@me/relationships/{id} with type 2 blocks,
// DELETE ends a friendship or block, PUT and DELETE .../{id}/ignore ignore and
// stop, and PATCH gives a friend a nickname. GET
// /_control/relationship-changes lists each PUT and DELETE on
// /users/@me/relationships/{id}, oldest first: its method, the user, the
// body's type or null, and the location its X-Context-Properties named.
// GET and PUT /users/@me/notes/{id} read and write Alice's note on someone, GET /_control/note-reads counts the
// reads, POST /_control/note-elsewhere?user=ID&note=TEXT changes a note as
// another of her clients does, DELETE /channels/{id} closes a DM
// or leaves a group, POST /users/@me/channels/bulk-leave leaves up to 1000
// groups at once (Clean Up Inactive Group DMs), and GET
// /_control/group-leaves lists each group left with its `silent` query as
// sent, or "bulk", and PATCH /users/@me/guilds/@me/settings mutes and unmutes DMs. PATCH
// /users/@me/guilds/{id}/settings changes her notification settings for a
// server and its channels, and USER_GUILD_SETTINGS_UPDATE says so; PATCH
// /users/@me/guilds/settings changes several servers' at once, as Discord's
// client pins a channel to the top with its override's flags. POST
// /channels/{id}/invites makes an invite to a channel of "Server" or of a
// `--servers` filler, which @everyone may, as on Discord, a guest invite
// (`flags` 1) only to a voice channel, an Activity's (`target_type` 2,
// Watch Together's `target_application_id`) only to a voice channel, and GET
// /_control/invites lists them, each with the location its
// X-Context-Properties named, as Invite to Server's does. A group DM's
// invite takes only max_age (1 to 604800), as Discord's does. GET
// /channels/{id}/invites lists a channel's, with Manage Channels, and GET
// /channels/{id}/webhooks its webhooks, with Manage Webhooks.
// Alice's Crew role may manage channels: POST /guilds/{id}/channels makes a
// channel or category in "Server", and GET, PATCH and DELETE /channels/{id}
// read, change and delete one, each with its CHANNEL_ event. Deleting a
// category leaves its channels outside any, as Discord does. PATCH
// /guilds/{id}/channels moves channels and categories, as dragging them in
// the channel list does, and GET /_control/channel-moves lists each body
// sent. PATCH /channels/{id} sets a voice channel's bitrate (within the
// boost level's limit), user limit, rtc_region (one of GET
// /guilds/{id}/regions, or null) and video_quality_mode, and in a
// Community server turns a text channel into an announcement one (type 5)
// and back. POST /channels/{id}/messages/{message}/crosspost publishes a
// message of an announcement channel (flags |= CROSSPOSTED, with
// MESSAGE_UPDATE), and POST /channels/{id}/followers with a
// webhook_channel_id follows one into a text channel Alice manages webhooks
// in, making a webhook of type 2 there with its source_guild and
// source_channel; GET /_control/crossposts and /_control/followers list
// them. GET /guilds/{id}/integrations lists "Server"'s apps (Status Bot,
// added by Bob) and DELETE /guilds/{id}/integrations/{id} removes one, both
// with Manage Server. Command Permissions: GET
// /applications/{app}/guilds/{guild}/commands/permissions lists, for Status
// Bot (or DISBOARD once added), an entry for each command (and the app's own,
// under its id) with overrides, with Manage Server, and PUT
// .../commands/{command}/permissions, with Manage Server and Manage Roles,
// replaces one entry's {permissions: [{id, type, permission}]} (at most 100,
// types 1 role, 2 user, 3 channel), moves the server's index on with
// GUILD_APPLICATION_COMMAND_INDEX_UPDATE and shows in the index's
// permissions as it gives Alice's; GET /_control/command-permission-writes
// lists each PUT's command and body. DELETE
// /users/@me/guilds/{id} leaves "Server", owned by Bob, with GUILD_DELETE and
// GUILD_MEMBER_REMOVE, and READY leaves it out until POST /_control/rejoin
// brings her back with its GUILD_CREATE. So does joining by an invite: GET
// /invites/{code} resolves one Alice made, or "server", which lands in
// "Server"'s #general as a vanity code would, and POST /invites/{code} joins
// from her gateway session. GET /_control/invite-joins lists each join with
// its X-Context-Properties and session. POST /_control/invite-captcha makes
// the next join ask for an hCaptcha, as the QR ticket's does, and POST
// /_control/invite-form makes it answer that the server has a form to fill
// in first.
// Authorizing Alien App from its link previews and authorizes the same
// way: GET /oauth2/authorize shows it, POST /oauth2/authorize makes it and
// answers the `location` to go to next, and GET
// /_control/oauth-authorizations lists each one with the query it came with.
// Status Bot's buttons and menu under its deploy message (POST
// /_control/components) answer POST /interactions as an app does through
// Discord: Alice's click (type 3) or form (type 5) is taken with 204 once its
// session_id is her gateway session's and its application_id Status Bot's,
// then INTERACTION_CREATE with her nonce, and by the control's custom_id:
// "ok" (Approve) and the "environment" menu INTERACTION_SUCCESS and a
// MESSAGE_UPDATE of the message (callback 7), "form" (Write notes)
// INTERACTION_MODAL_CREATE with a text display, a text input and a select
// menu, "survey" (Take survey) one with Markdown text, a radio group, a
// checkbox group, a file upload and a checkbox, each label described, and
// "checks", a menu of up to three options with emoji, as "environment"
// does, "fail" (Roll back) INTERACTION_FAILURE with reason 1, and "slow"
// (Check later) nothing, as an app that never answers. Submitting the form
// gives INTERACTION_SUCCESS and an ephemeral MESSAGE_CREATE (flag 64, no
// guild_id) of what was entered, a file upload's files by name, which
// history leaves out. Alice's commands to Status Bot
// (type 2, by data.name; files uploaded first and named in
// data.attachments by uploaded_filename, each option's or file upload's
// value its index as a number) answer as an app does, each answer
// a type 20 message with interaction_metadata (its name with subcommands, as
// "config set") and the deprecated interaction: "ping" "Pong!", "echo" an "is
// thinking…" message (flag LOADING, 128, no content) that a MESSAGE_UPDATE
// fills in a second later with text repeated times, "upload" the name and
// size of the file its option names (INTERACTION_FAILURE without it),
// "secret" an ephemeral answer, and any other "Ran /name.". Her message
// command Quote (data.type 3) answers with a type 23 message replying to its
// target_id, quoting it, and her user command Wave (data.type 2) with a type
// 23 message waving at its target_id; either without a target_id, or with a
// message that isn't in the channel, gets INTERACTION_FAILURE. Her
// autocompletes (type 4) get APPLICATION_COMMAND_AUTOCOMPLETE_RESPONSE with
// the choices that start with the focused value, a second late for "sl".
// GET /_control/interactions lists each body Alice sent, oldest first, with
// the files a command carried as `files`.
// Apps' commands are in three indexes (see "Commands"): "Server"'s, GET
// /guilds/{id}/application-command-index, lists Status Bot's /ping, /echo
// (text, times 1-5), /pick (colour, from choices), /find (query, which
// autocompletes), /upload (a file), /admin (for administrators, which Alice
// isn't) and /config set|get, with its message command Quote and user
// command Wave, all off in #ideas; GET /users/@me/application-command-index
// lists Notes' /note, an app Alice installed for herself; a DM's or group
// DM's, GET /channels/{id}/application-command-index, lists none. GET
// /_control/command-index-fetches lists each index fetched, as
// `guilds/{id}`, `channels/{id}` or `users/@me`, oldest first, and POST
// /_control/commands-changed sends GUILD_APPLICATION_COMMAND_INDEX_UPDATE
// for "Server", with the index's version moved on.
// DISBOARD (application 302050872383242240), for Auto-bump, isn't in "Server"
// until POST /_control/disboard adds it and its /bump to the server's index
// (moving the version on, with GUILD_APPLICATION_COMMAND_INDEX_UPDATE). Its
// /bump (type 2, data.name "bump") answers INTERACTION_SUCCESS and a type 20
// message whose embed says "Bump done! :thumbsup:", or, within two hours of
// the last, an ephemeral one saying "<@Alice>, Please wait another N minutes
// until the server can be bumped". GET /_control/interactions lists its
// bodies with Status Bot's.
// A gift of Nitro from Bob resolves and redeems the same way: GET
// /entitlements/gift-codes/{code} shows it, POST .../redeem redeems it
// once and sends ENTITLEMENT_CREATE and GIFT_CODE_UPDATE, and GET
// /_control/gift-redeems lists each redemption. Gift AbCdEfGhIjKlMnOp needs
// a payment source.
// A scheduled event in "Server"'s Lounge, which READY lists, resolves from
// its link the same way: GET /guilds/{id}/scheduled-events/{id} shows it,
// counting the interested only with ?with_user_count=true, GET
// /users/@me/scheduled-events?guild_ids={id} says whether Alice is
// interested, and PUT (with its {response}) or DELETE on its users/@me
// changes that. GET /_control/event-interest lists each change with the
// response the PUT sent. GET /guilds/{id}/scheduled-events lists it and the
// events Alice made (POST), counted with ?with_user_count=true; GET
// .../users lists those interested (Bob, and Alice when she is), with their
// guild_member given ?with_member=true. PATCH changes, and DELETE deletes,
// an event Alice made, Discord's status steps only (1 to 2 or 4, 2 to 3);
// each sends GUILD_SCHEDULED_EVENT_CREATE, _UPDATE or _DELETE, making one
// sends USER_ADD for her too, and GET /_control/event-writes lists each
// method, event and body. PUT or DELETE on
// .../scheduled-events/{event}/{occurrence}/users/@me answers for one
// occurrence of a recurring event Alice made, which her subscriptions then
// list with its guild_scheduled_event_exception_id.
// Making a server: POST /guilds (the default template's channels when it
// sends none) and POST /guilds/templates/hgM48av5Q69A, whose GET previews
// "Friends & Family", each send GUILD_CREATE for a server Alice owns, and
// GET /_control/servers-made lists each body, template and id.
// Linking by QR code goes through a remote login gateway at /remote-auth/, as
// remote-auth-gateway.discord.gg speaks it. POST /_control/qr-scan scans the
// code shown as Alice, /_control/qr-confirm confirms it (?close also ends
// the gateway connection), /_control/qr-cancel
// says no, and /_control/qr-expire ends the code as the real one does after
// two minutes. POST /_control/qr-captcha makes the next ticket's trade ask
// for an hCaptcha, as Discord does of a login it doesn't trust, until a try
// brings X-Captcha-Key "solved" with the rqtoken and session it was given.
// As Discord, a ticket answered with a captcha is spent: the solution goes
// with the next code's ticket. Add ?twice to ask for a second challenge with
// different request data, and ?reject to reject the ticket traded once the
// challenges are answered. GET /_control/qr-exchanges lists each trade with
// its ticket, Origin, Referer, X-Fingerprint and X-Captcha-Key.
// Start BACKCORD with BACKCORD_DISCORD_TEST_UNLINKED=1 to link. POST
// /auth/logout ends the session, and GET /_control/logouts counts them.
// Signing in and account recovery, all without a login: GET /experiments
// gives a fingerprint. POST /auth/login takes password "password" and
// answers with the token, except for newplace@example.com, which a new
// location holds back (a form error code ACCOUNT_LOGIN_VERIFICATION_EMAIL)
// until POST /auth/authorize-ip takes the token "ip-token" (as the email's
// link carries it); +393331234567, which gets code 70007 and a texted code
// (code 654321, PHONE_CODE) whose POST /phone-verifications/verify token
// POST /auth/authorize-ip takes, and /phone-verifications/resend texts
// again; disabled@example.com and deleted@example.com, refused with codes
// 20013 and 20011 unless the sign-in sends undelete: true, which restores
// them; suspended@example.com, refused 403 with a suspended_user_token that
// POST /safety-hub/suspended/@me trades for a suspended standing with a
// violation, whose review PUT /safety-hub/suspended/request-review/{id}
// asks with the token, a `signal` and a note; and mfa@example.com, whose
// ticket "login-ticket" POST /auth/mfa/totp finishes with the code 123456,
// POST /auth/mfa/sms with 135790 once POST /auth/mfa/sms/send texted it,
// or POST /auth/mfa/webauthn with a passkey's well-formed credential for the
// login's challenge (key "key-one"; no signature is checked). POST
// /auth/passwordless/start gives the ticket "passkey-ticket" and a request
// naming no key, which POST /auth/conditional/finish takes with such a
// credential and the fingerprint, answering with the token.
// POST /auth/forgot answers {"method": "one_time_login"} for
// once@example.com, 70007 for the phone number and 204 otherwise; POST
// /auth/one-time-login takes the ticket "once-token", POST /auth/reset
// "reset-token" (or the phone's verification token) with a password of 8 to
// 72 characters (an account without two-factor authentication), or
// "mfa-reset-token", Alice's with it: the first try answers {"mfa": true}
// with the ticket "reset-ticket" and totp, sms, backup and webauthn, and
// the reset goes again with the ticket, a `method` and its `code`: totp
// 123456, backup 12345678, or sms 135790 once POST /auth/mfa/sms/send
// texted it for the ticket, or webauthn with a passkey's credential; a wrong code is
// 60008, and three in a row are rate limited (429) until a right one.
// POST /auth/revert "revert-token" with a password and
// answers with alice@example.com, and POST /reporting/review
// "review-token". POST /unique-username/username-attempt-unauthed says
// whether a new account's username is taken (alice, sam and taken are),
// and POST /auth/register makes an account: it answers a form's mistakes
// field by field (an email not well formed or alice@example.com's, a
// taken username, a password not 8 to 72 long, a date of birth under 13
// years ago, no consent), then asks for the captcha above until a try
// brings X-Captcha-Key "solved", then gives Alice's token.
// GET /_control/sign-ins lists what came to each of them.
// Alice's devices, username, email, phone, password and two-factor
// authentication, her standing, her connections and authorized apps, her
// Server Boosts and gifts, and stages with their controls
// (/_control/devices, /account-changes, /account-state, /totp-code,
// /linked-state, /family-state, /boost-state, /gift-state, /stage, /stage-audience,
// /stage-invite, /stage-changes, /stage-starts), are described at "Account security",
// "Connections and authorized apps", "Family Center", "Server Boosts and
// gifts" and "Stages" below, and what she pays for (/_control/billing,
// /billing-orders) at "Billing"; Discord's Quests and /_control/quest-state at "Quests"; and the Shop,
// with its large catalogue for measuring (/_control/shop-large) and the order
// its pictures were asked for in (/_control/shop-pictures), at "Shop".
// A gateway session whose connection drops resumes with op 6, getting the
// events it missed; a close with 1000 or 1001 ends it instead. POST
// /_control/gateway-reconnect sends op 7, and GET /_control/sessions counts
// identifies and resumes. POST /_control/gateway-close?code=N closes the
// gateway with that close code, the login still taken by the API, as a
// network in the way or a hiccup of Discord's can. POST /_control/refresh-token with a token ends
// the session with op 9, and the READY after it refreshes the login to that
// token in auth_token, as Discord does; from then on only that token works.
// The API sets a device cookie, as Discord's does, and
// GET /_control/cookies counts how often it was set and sent back.
// GET /_control/list-requests counts member list subscriptions. POST
// /_control/slow with a number of milliseconds slows history, attachments
// and links' pictures, to show loading states.
// POST /_control/clip makes Bob attach clip.mp4, six seconds with sound, and
// link a post whose card plays a video, as vxtwitter's do; Carol forwards
// the clip. They go to #general, or with ?channel=ID to that channel or thread.
// Alice sends a voice message as Discord's apps do: POST
// /channels/{id}/messages flagged IS_VOICE_MESSAGE (1 << 13), with one
// uploaded voice-message.ogg whose attachment has duration_secs and a base64
// waveform, and no content; anything else so flagged is refused. A file a
// message names in `attachments` keeps the `description` (alt text) given
// beside it there, and its attachment says it.
// POST /_control/voice-message makes Bob send a voice message, the two
// seconds of testing/fixtures/voice-tone.ogg, to #general or ?channel=ID.
// POST /_control/bob-away makes Bob idle with a custom status,
// /_control/bob-mobile puts him online on his phone alone, and
// /_control/bob-offline takes him offline.
// Alice has the Crew role, which only she has. `--unread N` sets how many of
// #general's newest messages she hasn't read (default 5). POST
// /_control/mentions makes Bob mention her in #general every way Discord
// highlights for her, and two ways it doesn't: by name, through Crew, with
// @everyone and @here, in a reply to her message, then through Mods, which
// she lacks, and not at all. POST /_control/lounge-chat makes Bob write in
// the Lounge voice channel's chat, mentioning her.
// #general has a thread, "Plans", started from Bob's welcome, which Alice is
// in and has read. POST /_control/thread-reply makes Carol write in it; POST
// /_control/thread-start makes Bob start "Movie night" without a message,
// which Alice isn't in, with its notice in #general and his first message in
// it; POST /_control/thread-archive archives "Plans", and with ?open opens it
// again. Writing in a thread adds Alice to it, as Discord does. #general has
// other threads too: "Book club", which Alice isn't in, a private one she
// can't see, and 30 older, archived ones. Subscribing to the server with
// `threads` sends THREAD_LIST_SYNC with its active threads and each one's
// newest message, and GET /channels/{id}/threads/search lists a channel's
// threads, as Discord's list of threads asks; GET /_control/thread-searches
// lists each search's query. POST /channels/{id}/messages/{id}/threads and
// POST /channels/{id}/threads start threads as Discord does, with
// THREAD_CREATE, THREAD_MEMBERS_UPDATE adding Alice, the message's
// MESSAGE_UPDATE and the THREAD_CREATED notice; GET /_control/thread-creates
// lists each body sent. POST /channels/{id}/thread-members/@me, as Discord's
// client joins a thread (the docs say PUT, which works too), and DELETE,
// which leaves it, answer as Discord does; GET /_control/thread-members
// lists each request's method and `location`. PATCH
// /channels/{id}/thread-members/@me/settings changes Alice's flags and mute
// in a thread she's in, with THREAD_MEMBER_UPDATE; GET
// /_control/thread-settings lists each body. PATCH /channels/{id} of a
// thread with `archived` and `locked` closes, opens, locks or unlocks it,
// with THREAD_UPDATE; GET /_control/thread-states lists each body.
// #ideas is a forum, whose posts are threads with tags: Bob's welcome,
// pinned; Carol's dark theme idea, which Alice is in, with reactions and
// replies; Dave's crash report, with a screenshot; Bob's newest, which Alice
// never opened, posted after she last read the forum; and three older,
// archived ones. A post's first message has its id. POST
// /channels/{id}/post-data gives posts' first messages, as Discord's client
// asks for its cards, and GET /_control/post-data lists each request's ids;
// searching a forum's threads gives theirs too. POST /_control/forum-post
// makes Carol post in it. POST /channels/{id}/threads?use_nested_fields=true
// posts in it, as Discord's client does; POST /_control/forum-require-tag
// (?off) sets whether a post must take a tag. PATCH /channels/{id} with
// `available_tags` gives it its tags whole, a new one an id, with
// CHANNEL_UPDATE; GET /_control/forum-tags lists each set sent.

import { createCipheriv, createDecipheriv, createHmac } from "node:crypto";
import { readFileSync } from "node:fs";
import { parseArgs, promisify } from "node:util";
import { deflate, deflateSync } from "node:zlib";
import { basename } from "node:path";
import type { ServerWebSocket } from "bun";
import {
  type CustomStatus, type Env, type Message as EnvMessage, type Status, type Unread,
  parseColor, parseTime, readEnv, readMedia, readRecording,
} from "./fake_discord_env.ts";

const { values: args } = parseArgs({
  options: {
    port: { type: "string", default: "18400" },
    host: { type: "string", default: "127.0.0.1" },
    // The voice servers' UDP address, if not --host's: WSL's own address,
    // for a Windows BACKCORD that reaches the rest through localhost.
    "udp-host": { type: "string" },
    extra: { type: "string", default: "56" },
    servers: { type: "string", default: "1" },
    dms: { type: "string", default: "0" },
    images: { type: "string", default: "0" },
    channels: { type: "string", default: "0" },
    authors: { type: "string", default: "0" },
    members: { type: "string", default: "0" },
    "name-styles": { type: "boolean", default: false },
    "member-looks": { type: "boolean", default: false },
    nitro: { type: "boolean", default: false },
    folders: { type: "boolean", default: false },
    "cdn-delay": { type: "string", default: "0" },
    unread: { type: "string", default: "5" },
    env: { type: "string" },
  },
});
/** The env of `--env`, read; its content replaces the fixture's once the
 *  fixture is made, as `world`. */
const env = args.env ? await readEnv(args.env) : undefined;
let world: World | undefined;

const TOKEN = "backcord-test-token";
// The login the API and gateway take, which POST /_control/refresh-token
// changes through the next READY.
let apiToken = TOKEN;
let refreshingTo: string | null = null;
// Bot Accounts: Alice's account as a bot's. "Bot backcord-test-bot-token"
// signs requests and the bare token identifies, with intents: READY then
// lists the servers unavailable and a GUILD_CREATE brings each, as a bot
// gets them. backcord-test-bot-limited is a bot whose application has only
// the Server Members privileged intent (GET /applications/@me says so in
// its flags): an IDENTIFY asking for another closes with 4014. A command
// only a person's client may send closes a bot's gateway with 4001. GET
// /_control/bot says what the bots identified with, asked, and sent amiss.
const BOT_TOKEN = "backcord-test-bot-token";
const BOT_LIMITED_TOKEN = "backcord-test-bot-limited";
const BOT_PRIVILEGED = (1 << 1) | (1 << 8) | (1 << 15);
/** The privileged intents each bot's application has. */
const botIntents = (token: string) => (token === BOT_LIMITED_TOKEN ? 1 << 1 : BOT_PRIVILEGED);
const isBotToken = (token: unknown) => token === BOT_TOKEN || token === BOT_LIMITED_TOKEN;
const botSeen = {
  identifies: [] as Record<string, unknown>[],
  requests: [] as { method: string; path: string; client: string[]; agent: string }[],
  amiss: [] as number[],
  refused: 0,
};
/** Whether Alice has Nitro: `--nitro`, or POST /_control/nitro, with ?off
 *  to take it away again, which tells her session with USER_UPDATE. */
let nitro = args.nitro;
const DISCORD_EPOCH = 1_420_070_400_000n;
const HEARTBEAT_INTERVAL = 41_250;
const CHAT_INTERVAL = 2_000;

// Fixed ids, so runs compare.
const GUILD = "1400000000000000100";
/** A server Alice isn't in, which shows its profile only to its members. */
const PRIVATE_GUILD = "1400000000000000990";
const CATEGORY = "1400000000000000101";
const GENERAL = "1400000000000000102";
const LOUNGE = "1400000000000000103";
// A bot makes a room for whoever joins Create Room and moves them there.
const CREATE_ROOM = "1400000000000000104";
const ALICES_ROOM = "1400000000000000105";
// #ideas, a forum: its posts are threads.
const FORUM = "1400000000000000106";
const MODS = "1400000000000000110";
// Only those who may mention everyone can mention Bots.
const BOTS = "1400000000000000111";
// Alice's own role.
const CREW = "1400000000000000112";
// Carol's Leads rank above Alice's Staff, which moderates those below it.
const LEADS = "1400000000000000113";
const STAFF = "1400000000000000114";
const DM_BOB = "1400000000000000120";
const WEEKEND = "1400000000000000121";
const DM_DAVE = "1400000000000000122";
const REQUEST_ERIN = "1400000000000000123";
const SPAM_FRANK = "1400000000000000124";
const EMOJI_TALK = "1400000000000000300";
const EMOJI_PARTY = "1400000000000000301";
const STICKER_WAVE = "1400000000000000310";
const STICKER_BOUNCE = "1400000000000000311";
const STICKER_LOTTIE = "1400000000000000312";
// Discord's default packs' stickers, which the picker offers beside the
// server's own.
const STICKER_WUMPUS = "1400000000000000330";
const STICKER_PARTY = "1400000000000000331";
const STICKER_PUFF = "1400000000000000332";
const ALICE = "1400000000000000001";

/** The profile effect Bob equips: an intro layer and a looping one over the card. */
const PROFILE_EFFECT = "1500000000000000010";
/** The profile frame Dave equips, a staple over the top and a border down
 *  the sides, which GET /collectibles-products/{sku} describes; its layers
 *  are served at /media/v1/collectibles-shop/{sku}/{layer}/static. Dave's
 *  banner moves: its hash starts with `a_`, and its GIF is
 *  testing/fixtures/gifs/hello.gif. */
const PROFILE_FRAME = "1500000000000000011";
// The SKUs that are nameplates, whose pictures are strips.
const nameplateSkus = new Set<string>();
// How many times a collectible's animated picture was asked for.
let collectibleAnimations = 0;
// Dave has no avatar, so he gets a default one; Carol set another for the server.
type User = {
  id: string; username: string; global_name: string | null; avatar: string | null; bot?: boolean;
  /** The SKU of the avatar decoration they wear, and their nameplate. */
  decoration?: string;
  nameplate?: { sku: string; palette: string };
  /** `display_name_styles`: Discord's font and effect ids, and RGB colours. */
  style?: { font: number; effect: number; colors: number[] };
  /** The SKU of the profile effect they equip, which GET
   *  /collectibles-products/{sku} describes. */
  effect?: string;
};
const users: Record<string, User> = {
  alice: {
    id: ALICE, username: "alice", global_name: "Alice", avatar: "alice1", decoration: "1500000000000000003",
    nameplate: { sku: "1500000000000000004", palette: "bubble_gum" },
  },
  // Bob, who has a DM, wears both, as Alice's card does; Carol a nameplate.
  bob: {
    id: "1400000000000000002", username: "bob", global_name: "Bob", avatar: "bob1", decoration: "1500000000000000001",
    effect: PROFILE_EFFECT,
    nameplate: { sku: "1500000000000000006", palette: "sky" },
  },
  carol: {
    id: "1400000000000000003", username: "carol", global_name: "Carol", avatar: "carol1",
    nameplate: { sku: "1500000000000000002", palette: "violet" },
    style: { font: 3, effect: 2, colors: [0xff7eb3, 0x7a5cff] },
  },
  dave: { id: "1400000000000000004", username: "dave", global_name: "Dave", avatar: null },
};
// People Alice shares no server with, who wrote to her anyway.
const strangers: Record<string, User> = {
  erin: { id: "1400000000000000005", username: "erin", global_name: "Erin", avatar: "erin1" },
  frank: { id: "1400000000000000006", username: "frank_deals", global_name: "Free Nitro", avatar: null },
};
for (const user of Object.values(users)) if (user.nameplate) nameplateSkus.add(user.nameplate.sku);
const userById = new Map([...Object.values(users), ...Object.values(strangers)].map((user) => [user.id, user]));

// Alice's relationships by user id: Bob and Carol are friends (1), and Erin
// sent her a friend request (3). Erin shares no friend and no small server with
// Alice, so Discord counts her request a stranger's (`stranger_request`), and
// takes it only once the client confirms it. Alice's own requests are outgoing
// (4); Dave accepts hers after FRIEND_ACCEPT_MS, and nobody else answers.
const relationships = new Map<string, number>([
  [users.bob.id, 1],
  [users.carol.id, 1],
  [strangers.erin!.id, 3],
]);
const strangerRequests = new Set<string>([strangers.erin!.id]);
const FRIEND_ACCEPT_MS = 2000;
// Whom Alice ignores, the nicknames she gave friends and her notes, by user id.
const ignored = new Set<string>();
const nicknames = new Map<string, string>();
const notes = new Map<string, string>();
let noteReads = 0;
const wireRelationship = (id: string, type: number) => ({
  id, type, nickname: nicknames.get(id) ?? null, user_id: id, since: JOINED_AT, user_ignored: ignored.has(id),
  stranger_request: strangerRequests.has(id),
});
// Alice's notification settings by server, "@me" for her DMs, as Discord
// keeps her user guild settings: the server's mute and level, which
// mentions call on her, whether muted channels hide, and each channel's and
// category's override, whose flags pin a channel to the top of her list
// (FAVORITED, 1 << 11) and follow it (OPT_IN_ENABLED, 1 << 12), and the
// server's own flags, which list only the channels she follows
// (OPT_IN_CHANNELS_ON, 1 << 14) in a Community server, or mark it unread on
// every message (UNREADS_ALL_MESSAGES, 1 << 11, a channel's 1 << 10), as
// "@mentions + Unreads" does, and her highlights, new events and mobile
// push switches; POST /_control/guild
// `{"features": ["COMMUNITY"]}` makes "Server" one. PATCH
// /users/@me/guilds/{id}/settings changes them, or PATCH
// /users/@me/guilds/settings several servers' at once.
type MuteConfig = { end_time: string | null; selected_time_window: number };
type ChannelOverride = { muted: boolean; mute_config: MuteConfig | null; message_notifications: number; collapsed: boolean; flags: number };
type GuildSettings = {
  muted: boolean;
  mute_config: MuteConfig | null;
  message_notifications: number;
  suppress_everyone: boolean;
  suppress_roles: boolean;
  hide_muted_channels: boolean;
  overrides: Map<string, ChannelOverride>;
  flags: number;
  mobile_push: boolean;
  mute_scheduled_events: boolean;
  notify_highlights: number;
};
const guildSettings = new Map<string, GuildSettings>();
const settingsOf = (guild: string) => {
  let settings = guildSettings.get(guild);
  if (!settings) {
    settings = {
      muted: false,
      mute_config: null,
      // Her own level in "Server" is mentions; DMs use the default.
      message_notifications: guild === "@me" ? 3 : 1,
      suppress_everyone: false,
      suppress_roles: false,
      hide_muted_channels: false,
      overrides: new Map(),
      flags: 0,
      mobile_push: true,
      mute_scheduled_events: false,
      notify_highlights: 0,
    };
    guildSettings.set(guild, settings);
  }
  return settings;
};
const wireGuildSettings = (guild: string) => {
  const settings = settingsOf(guild);
  return {
    guild_id: guild === "@me" ? null : guild,
    muted: settings.muted,
    mute_config: settings.mute_config,
    message_notifications: settings.message_notifications,
    suppress_everyone: settings.suppress_everyone,
    suppress_roles: settings.suppress_roles,
    hide_muted_channels: settings.hide_muted_channels,
    mobile_push: settings.mobile_push,
    mute_scheduled_events: settings.mute_scheduled_events,
    notify_highlights: settings.notify_highlights,
    flags: settings.flags,
    version: 1,
    channel_overrides: [...settings.overrides].map(([channel_id, override]) => ({ channel_id, ...override })),
  };
};

// Alice's settings as Discord keeps them: a protobuf message in base64, of
// which the fake knows the status, field 11, holding the custom status, and
// reads the join sounds.
const protoBytes = (field: number, bytes: Uint8Array) => {
  const out = [field << 3 | 2];
  for (let length = bytes.length; ; length >>= 7) {
    if (length < 0x80) { out.push(length); break; }
    out.push(length & 0x7f | 0x80);
  }
  return new Uint8Array([...out, ...bytes]);
};
const text = (value: string) => new TextEncoder().encode(value);
const protoFixed64 = (field: number, value: bigint) => {
  const out = new Uint8Array(9);
  out[0] = field << 3 | 1;
  new DataView(out.buffer).setBigUint64(1, value, true);
  return out;
};
/** A protobuf message's fields, each its number and, for a length or a
 *  fixed64, its bytes, else its varint. */
function protoFields(bytes: Uint8Array): [number, Uint8Array | bigint][] {
  const fields: [number, Uint8Array | bigint][] = [];
  let at = 0;
  const varint = () => {
    let value = 0n;
    for (let shift = 0n; ; shift += 7n) {
      const byte = bytes[at++]!;
      value |= BigInt(byte & 0x7f) << shift;
      if (byte < 0x80) return value;
    }
  };
  while (at < bytes.length) {
    const key = Number(varint());
    const size = [0, 8, Number.NaN, 0, 0, 4][key & 7];
    const length = (key & 7) === 2 ? Number(varint()) : size!;
    if (length === 0) fields.push([key >> 3, varint()]);
    else fields.push([key >> 3, bytes.slice(at, at += length)]);
  }
  return fields;
}
/** `patch`'s top-level fields in place of `current`'s of the same
 *  numbers, as Discord applies a settings PATCH; the rest stay. */
function mergeSettings(current: string, patch: string): string {
  const spans = (bytes: Uint8Array) => {
    const out: [number, Uint8Array][] = [];
    let at = 0;
    const varint = () => {
      let value = 0;
      for (let shift = 0; ; shift += 7) {
        const byte = bytes[at++]!;
        value += (byte & 0x7f) * 2 ** shift;
        if (byte < 0x80) return value;
      }
    };
    while (at < bytes.length) {
      const start = at;
      const key = varint();
      const wire = key & 7;
      if (wire === 0) varint();
      else if (wire === 1) at += 8;
      else if (wire === 5) at += 4;
      else { const length = varint(); at += length; }
      out.push([Math.floor(key / 8), bytes.slice(start, at)]);
    }
    return out;
  };
  const patched = spans(Buffer.from(patch, "base64"));
  const replaced = new Set(patched.map(([number]) => number));
  const kept = spans(Buffer.from(current, "base64")).filter(([number]) => !replaced.has(number));
  return Buffer.concat([...kept, ...patched].map(([, raw]) => raw)).toString("base64");
}
const fixed64 = (bytes: Uint8Array) => new DataView(bytes.buffer, bytes.byteOffset).getBigUint64(0, true);

/** The sound Alice's settings have join `guild`'s calls, the one for every
 *  server if it has none: [sound, its server or 0n for Discord's own]. */
function joinSound(guild: string | null): [string, bigint] | undefined {
  const found = new Map<string, [string, bigint]>();
  for (const [number, guilds] of protoFields(Buffer.from(settings, "base64"))) {
    if (number !== 3 || typeof guilds === "bigint") continue;
    for (const [, entry] of protoFields(guilds).filter(([n]) => n === 1)) {
      const parts = protoFields(entry as Uint8Array);
      const key = parts.find(([n]) => n === 1)?.[1];
      const value = parts.find(([n]) => n === 2)?.[1];
      if (typeof key === "bigint" || !key || !value || typeof value === "bigint") continue;
      const sound = protoFields(value).find(([n]) => n === 6)?.[1];
      if (!sound || typeof sound === "bigint") continue;
      const ids = protoFields(sound);
      const id = ids.find(([n]) => n === 1)?.[1];
      const from = ids.find(([n]) => n === 2)?.[1];
      if (id instanceof Uint8Array) {
        found.set(String(fixed64(key)), [String(fixed64(id)), from instanceof Uint8Array ? fixed64(from) : 0n]);
      }
    }
  }
  return (guild ? found.get(guild) : undefined) ?? found.get("0");
}
// How many times GET /users/@me/settings-proto/1 was asked.
let settingsReads = 0;
let settings = Buffer.from(
  protoBytes(11, protoBytes(2, new Uint8Array([...protoBytes(1, text("Testing BACKCORD")), ...protoBytes(3, text("🧪"))]))),
).toString("base64");
// The presence Alice's session last sent, if any.
let alicePresence: unknown = null;

const HISTORY_START = Date.UTC(2026, 9, 1, 9, 0, 0);
const JOINED_AT = "2026-09-01T09:00:00.000000+00:00";
const bit = (n: number) => 2 ** n;
// Invite, view, send, embed, attach, read history, react, connect, speak,
// voice activity, change one's own nickname, make public and private threads
// and write in them, and post polls: Discord's defaults for @everyone.
// Discord's defaults for @everyone, among them using apps' commands (31), the
// soundboard (42) and other servers' sounds (45).
const EVERYONE = [0, 10, 11, 14, 15, 16, 6, 20, 21, 25, 26, 31, 35, 36, 38, 42, 45, 49].reduce((sum, n) => sum + bit(n), 0);
// Kick, ban, view the audit log, manage nicknames, manage roles, moderate
// members, and mute, deafen and move members in voice.
const MODERATION = [1, 2, 7, 27, 28, 40, 22, 23, 24].reduce((sum, n) => sum + bit(n), 0);

function snowflake(ms: number, increment = 0): string {
  return (((BigInt(ms) - DISCORD_EPOCH) << 22n) | BigInt(increment)).toString();
}

function iso(ms: number): string {
  return new Date(ms).toISOString().replace("Z", "000+00:00");
}

function timeOf(id: string): number {
  return Number((BigInt(id) >> 22n) + DISCORD_EPOCH);
}

// What a person equips from the collectibles shop, as user objects carry it:
// `avatar_decoration_data`, and `collectibles.nameplate`. Their pictures are
// served under /media/v1/collectibles-shop/{sku}/static.
const COLLECTIBLES_PATH = /^\/media\/v1\/collectibles-shop\/(\d+)\/(static|animated|video)$/;

function wireUser(user: User) {
  const { decoration, nameplate, style, effect: _effect, typingStyle, ...rest } = user as User & { typingStyle?: unknown };
  return {
    ...rest,
    discriminator: "0",
    public_flags: 0,
    // Bob wears the server's tag, as Discord sends the server a user
    // chose to represent them, and Alice the one she chose with PUT
    // /users/@me/clan; everyone else has none.
    primary_guild:
      user.id === users.bob.id
        ? { identity_guild_id: GUILD, identity_enabled: true, tag: "BOB", badge: "bobtag" }
        : (user as any).clan ?? null,
    avatar_decoration_data: decoration
      ? { asset: `a_${decoration}`, sku_id: decoration, expires_at: null }
      : null,
    collectibles: nameplate
      ? {
          nameplate: {
            sku_id: nameplate.sku, asset: `nameplates/${nameplate.palette}/`,
            label: `A ${nameplate.palette} nameplate`, palette: nameplate.palette, expires_at: null,
          },
        }
      : null,
    display_name_styles: style ? wireStyle(style) : null,
    // The custom typing indicator Alice saved with PATCH /users/@me.
    typing_indicator_style: typingStyle ?? null,
  };
}

function wireStyle(style: NonNullable<User["style"]>) {
  return { font_id: style.font, effect_id: style.effect, colors: style.colors };
}

/** What a member equips for "Server" alone, which member objects carry as
 *  `avatar_decoration_data`, `collectibles` and `display_name_styles`:
 *  Dave wears a decoration and a teal nameplate there, and Bob a green neon
 *  Mainframe name. */
const serverLooks: Record<string, Pick<User, "decoration" | "nameplate" | "style">> = {
  "1400000000000000004": { decoration: "1500000000000000005", nameplate: { sku: "1500000000000000007", palette: "teal" } },
  "1400000000000000002": { style: { font: 14, effect: 3, colors: [0x00ff99] } },
};
for (const look of Object.values(serverLooks)) if (look.nameplate) nameplateSkus.add(look.nameplate.sku);

const profileEffects = new Set<string>([PROFILE_EFFECT]);

/** A profile effect's picture, 450 by 880 and clear but for a few petals, which
 *  differ by name. The intro and the loop are animated, the others still. */
const effectPictures = new Map<string, Uint8Array>();
function effectPicture(name: string): Uint8Array {
  const made = effectPictures.get(name);
  if (made) return made;
  const shade = crc32(new TextEncoder().encode(name));
  const petals = (fall: number) => (x: number, y: number) => {
    const petal = (x * 7 + (y - fall) * 13 + (shade & 255)) % 97 < 2 && (x + y) % 5 < 3;
    return petal ? [255, 150 + (shade & 63), 190, 220] : [0, 0, 0, 0];
  };
  const animated = name === "intro" || name === "loop";
  const picture = animated
    ? apng(450, 880, Array.from({ length: 25 }, (_, frame) => petals(frame * 4)), 25)
    : png(450, 880, petals(0));
  effectPictures.set(name, picture);
  return picture;
}

/** A decoration is a ring around a transparent middle, a nameplate a strip
 *  that fades in from its left. */
function collectiblesOf(spec: Pick<User, "decoration" | "nameplate" | "style" | "effect">) {
  if (spec.nameplate) nameplateSkus.add(spec.nameplate.sku);
  return {
    ...(spec.decoration ? { decoration: spec.decoration } : {}),
    ...(spec.nameplate ? { nameplate: spec.nameplate } : {}),
    ...(spec.style ? { style: spec.style } : {}),
    ...(spec.effect ? { effect: spec.effect } : {}),
  };
}

function collectiblePicture(sku: string, animated: boolean): Uint8Array {
  if (nameplateSkus.has(sku)) {
    const [width, height] = [448, 84];
    const strip = (shade: number) => (x: number) => [255, shade, 255, Math.round((255 * x) / width)];
    return animated
      ? apng(width, height, [strip(255), strip(120)])
      : png(width, height, strip(255));
  }
  const size = 288;
  const ring = (red: number) => (x: number, y: number) => {
    const radius = Math.hypot(x - size / 2, y - size / 2) / (size / 2);
    return radius > 0.83 && radius < 1 ? [red, 120, 180, 255] : [0, 0, 0, 0];
  };
  return animated
    ? apng(size, size, [ring(255), ring(90), ring(255), ring(90)])
    : png(size, size, ring(255));
}

// --- Server members ---------------------------------------------------------
// "Server"'s members as its member menu changes them: roles, nicknames and
// timeouts, and who was kicked or banned. Bob owns it and is a Mod
// everywhere his member object goes, so his name takes its colour. Alice is
// Staff and Crew; Carol, a Lead, ranks above her, and Dave, with no role,
// below. PATCH /guilds/{id}/members/@me renames Alice, and PATCH
// /guilds/{id}/members/{user} renames others or times them out; PUT and
// DELETE .../members/{user}/roles/{role} give and take roles, DELETE
// .../members/{user} kicks, and PUT /guilds/{id}/bans/{user} bans, each as
// far as Alice's roles allow, as Discord checks them. Given Mods, she may
// delete others' messages in "Server", as she can't otherwise. POST
// /_control/timeout-alice with a number of seconds has Bob time her out, which
// leaves her only reading "Server" as it does in Discord, and 0 ends it.
// POST /_control/rename-alice with a nickname has Bob rename her, and an
// empty one takes hers away; GET /_control/alice-nick says what it is. POST /_control/restyle-bob with a name gives
// Bob that display name and a name style, as if set on another client. Staff may also mute,
// deafen and move members in voice: PATCH .../members/{user} with `mute`,
// `deaf` or `channel_id`, null to disconnect them, changes the voice state
// of someone in the server's voice, which VOICE_STATE_UPDATE says, and GET
// /_control/voice-changes lists each. POST /_control/voice-reset puts Carol
// and Dave back in the Lounge as they started. POST /_control/voice-batch
// with [{"user", "channel"}], a null channel out of voice, moves those people
// and tells it in one VOICE_STATE_UPDATE_BATCH, whose real shape isn't known:
// "voice_states" beside "guild_id", with ?servers in each of "guilds", and
// with ?also each state alone after it too; with ?raw the body is the event.
// Moves answer with a rate
// limit's headers, 10 in each 10 seconds, and a 429 beyond them; POST
// /_control/move-limit with {limit, window}, in seconds, sets another, and
// GET says it, with how many moves it refused. POST /_control/voice-crowd
// with a number makes the voice channels Crowd and Hall and puts that many
// people in Crowd; 0 takes them all away. Each answers with
// GUILD_MEMBER_UPDATE, or GUILD_MEMBER_REMOVE and GUILD_BAN_ADD, and the
// member list's operations. GET /_control/audit-log lists the reasons given,
// and POST /_control/members-reset puts everyone back but keeps the log.
// POST /_control/member-leaves with a user id has that member leave "Server"
// with GUILD_MEMBER_REMOVE alone, no operation on the member list's rows, as
// Discord sends it for a list whose rows it isn't sending; POST
// /_control/member-joins brings them back with GUILD_MEMBER_ADD and the
// list synced afresh. GET /_control/member-updates lists the servers a
// session subscribed to with `member_updates`, which Discord takes for
// sending everyone's GUILD_MEMBER_ADD, GUILD_MEMBER_UPDATE and
// GUILD_MEMBER_REMOVE rather than only those of people the account knows.
// Members have server profiles too: Carol a server avatar, Bob a server
// bio. Alice changes hers as Discord's per-server profile editor does: her
// nickname and server avatar with PATCH /guilds/{id}/members/@me, which
// answers with GUILD_MEMBER_UPDATE, and her banner, bio and pronouns with
// PATCH /guilds/{id}/profile/@me, which has no gateway event. An empty
// value or null goes back to her main profile. A picture, a data URI, is
// served back from the CDN as it came; the avatar, banner and bio need
// Nitro, as on Discord: `--nitro`, or POST /_control/nitro (see below).
// GET /_control/server-profile shows hers.
// Alice changes her main profile as Discord's profile editor does: her
// display name and avatar with PATCH /users/@me, and her bio, pronouns,
// banner and banner colour with PATCH /users/@me/profile, each answered
// with USER_UPDATE. Her name style (display_name_font_id, _effect_id and
// _colors, Nitro), decoration (avatar_decoration_sku_id) and nameplate
// (nameplate_sku_id) go with PATCH /users/@me, her theme (theme_colors,
// Nitro), profile effect (profile_effect_id, Nitro) and frame
// (profile_frame_sku_id) with PATCH /users/@me/profile; null takes each off. An empty display name goes by her username, and null
// takes a picture or colour away. The banner needs Nitro, and an animated
// avatar Nitro or Classic, here `--nitro`. PUT /users/@me/clan with
// {identity_guild_id, identity_enabled} chooses the server tag she wears,
// "CREW" for "Server", or takes it off with null. GET /_control/profile shows
// hers, and POST /_control/profile-reset puts it back as it started.
const memberRoles = new Map<string, string[]>();
const memberNicks = new Map<string, string>();
/** Server profiles by user: avatar and banner hashes, bio and pronouns. */
const serverProfiles = new Map<string, { avatar: string | null; banner: string | null; bio: string; pronouns: string }>();
/** Alice's main profile, which PATCH /users/@me/profile changes. */
const aliceProfile = {
  bio: "", pronouns: "", banner: null as string | null, accent_color: null as number | null,
  theme_colors: null as number[] | null,
};
/** The SKU of the profile frame Alice wears, from PATCH /users/@me/profile. */
let aliceFrame: string | null = null;
/** Alice's board, which PUT /users/@me/widgets replaces whole. */
let aliceBoard: any[] = [];
/** Her last avatars, the newest first, which GET /users/@me/avatars lists. */
let recentAvatars = [
  { id: "7001", storage_hash: "alice1", description: "me.png, added May 4" },
  { id: "7002", storage_hash: "alice0", description: null },
];
/** Whom Discord suggests to her as friends. */
let suggestedFriends = ["frank"];
/** What Alice wears as she starts, which POST /_control/profile-reset puts back. */
const aliceLook = { decoration: users.alice.decoration, nameplate: users.alice.nameplate };
/** Pictures uploaded as avatars and banners, by hash, served from the CDN. */
const uploadedPictures = new Map<string, { type: string; data: Uint8Array }>();
function serverProfile(id: string) {
  let profile = serverProfiles.get(id);
  if (!profile) {
    profile = { avatar: null, banner: null, bio: "", pronouns: "" };
    serverProfiles.set(id, profile);
  }
  return profile;
}
const timeouts = new Map<string, string>();
const removed = new Set<string>();
/** The servers a session subscribed to with `member_updates`, for
 *  /_control/member-updates. */
const memberUpdateGuilds = new Set<string>();
/** "Server"'s bans by user id, as Bans lists them: two from before, and
 *  those Alice makes. GET /guilds/{id}/bans pages through them by id, as
 *  Discord does, `/bans/search` finds them by name or id, and DELETE lifts
 *  one, with GUILD_BAN_REMOVE. POST /_control/bans with `{"count": n}` adds
 *  n more, for paging; members-reset puts back the two. */
const bans = new Map<string, { user: ReturnType<typeof wireUser>; reason: string | null }>();
const BANNED: User[] = [
  { id: "1400000000000000901", username: "mallory", global_name: "Mallory", avatar: null },
  { id: "1400000000000000902", username: "trent_42", global_name: null, avatar: null },
];
/** What Alice's PATCH of a member changed in voice, oldest first, for GET
 *  /_control/voice-changes. */
const voiceChanges: Record<string, unknown>[] = [];
/** The rate limit of moves in voice: how many in how many seconds, how many
 *  went since it last refilled, when it does, and how many it refused. */
const moveLimit = { limit: 10, window: 10, taken: 0, reset: 0, refused: 0 };
/** Takes a move from the limit: its headers, and whether it may go. */
function takeMove() {
  const now = Date.now();
  if (moveLimit.reset <= now) Object.assign(moveLimit, { taken: 0, reset: now + moveLimit.window * 1000 });
  const goes = moveLimit.taken < moveLimit.limit;
  if (goes) moveLimit.taken++;
  else moveLimit.refused++;
  const after = (moveLimit.reset - now) / 1000;
  const headers: Record<string, string> = {
    "x-ratelimit-bucket": "fake-member-moves",
    "x-ratelimit-limit": String(moveLimit.limit),
    "x-ratelimit-remaining": String(moveLimit.limit - moveLimit.taken),
    "x-ratelimit-reset": String(moveLimit.reset / 1000),
    "x-ratelimit-reset-after": after.toFixed(3),
  };
  return { goes, after, headers };
}
/** The people of POST /_control/voice-crowd, by id, and their channels. */
const voiceCrowd: string[] = [];
const CROWD = "1400000000000000109";
const HALL = "1400000000000000108";
const auditLog: { action: string; user: string; reason: string | null }[] = [];
/** The server's audit log as Discord keeps it, oldest first: a few entries
 *  by Bob and Alice from before the run, then each kick, ban, unban,
 *  timeout and server settings change Alice makes. GET
 *  /guilds/{id}/audit-logs lists it newest first, 50 at a time, with
 *  `before`, `user_id`, `action_type` and `target_id`, as Audit Log and
 *  Mod View ask, and the users
 *  it names. POST /_control/audit-entries with `{"count": n}` adds n of
 *  Bob's message deletions, for paging; POST /_control/audit-reset puts
 *  back the seeded entries alone. */
type AuditEntry = {
  id: string;
  action_type: number;
  target_id: string | null;
  user_id: string | null;
  reason?: string;
  changes?: { key: string; old_value?: unknown; new_value?: unknown }[];
  options?: Record<string, string>;
};
const auditEntries: AuditEntry[] = [];
let auditIncrement = 0;
function logAudit(action_type: number, target_id: string | null, extra: Partial<AuditEntry> = {}, user = ALICE, ms = Date.now()) {
  auditEntries.push({ id: snowflake(ms, auditIncrement++ % 4096), action_type, target_id, user_id: user, ...extra });
  auditEntries.sort((a, b) => (BigInt(a.id) < BigInt(b.id) ? -1 : 1));
}
function seedAudit() {
  auditEntries.length = 0;
  const [now, minute, day] = [Date.now(), 60_000, 86_400_000];
  const bob = users.bob.id;
  logAudit(1, GUILD, { changes: [{ key: "verification_level", old_value: 0, new_value: 1 }] }, bob, now - 3 * day);
  logAudit(13, GENERAL, {
    options: { id: MODS, type: "0", role_name: "Mods" },
    changes: [
      { key: "id", new_value: MODS },
      { key: "type", new_value: 0 },
      { key: "allow", new_value: String(bit(13) + bit(51)) },
      { key: "deny", new_value: "0" },
    ],
  }, bob, now - 2 * day);
  logAudit(22, BANNED[0]!.id, { reason: "Spamming invites in #general" }, bob, now - 26 * 3_600_000);
  logAudit(22, BANNED[1]!.id, {}, bob, now - 25 * 3_600_000);
  // Two close together, which Audit Log shows as one row.
  logAudit(24, users.carol.id, { changes: [{ key: "nick", new_value: "Caz" }] }, bob, now - 90 * minute);
  logAudit(24, users.carol.id, { changes: [{ key: "nick", old_value: "Caz", new_value: "Carol B" }] }, bob, now - 80 * minute);
  logAudit(31, LEADS, {
    changes: [{ key: "permissions", old_value: "0", new_value: String(bit(13) + bit(27)) }],
  }, ALICE, now - 20 * minute);
}
function resetMembers() {
  memberRoles.clear();
  memberRoles.set(ALICE, [CREW, STAFF]);
  memberRoles.set(users.bob.id, [MODS]);
  memberRoles.set(users.carol.id, [LEADS]);
  memberNicks.clear();
  serverProfiles.clear();
  serverProfile(users.carol.id).avatar = "carol-server";
  serverProfile(users.bob.id).bio = "Keeps #general tidy.";
  timeouts.clear();
  removed.clear();
  bans.clear();
  bans.set(BANNED[0]!.id, { user: wireUser(BANNED[0]!), reason: "Spamming invites in #general" });
  bans.set(BANNED[1]!.id, { user: wireUser(BANNED[1]!), reason: null });
}
resetMembers();
seedAudit();

// --- AutoMod -----------------------------------------------------------------
// "Server"'s AutoMod rules: Bob's from before, on Discord's profanity list,
// and those Alice makes. GET /guilds/{id}/auto-moderation/rules lists them,
// POST makes one, PATCH .../rules/{rule} changes one (its trigger type stays)
// and DELETE deletes it, each with Manage Server, as Discord checks them: at
// most 6 keyword rules and 1 of each other trigger type, the trigger
// metadata's lists and lengths, the actions each trigger type takes, at
// most 20 exempt roles and 50 exempt channels, and regex patterns that
// compile, refused with 50035 and the field's error.
// Each answers with the rule (DELETE with 204) and dispatches
// AUTO_MODERATION_RULE_CREATE, _UPDATE or _DELETE. GET /_control/automod
// lists what Alice sent, oldest first; POST /_control/automod-reset puts
// back Bob's rule alone and empties the list.
type AutomodRule = Record<string, any> & { id: string; trigger_type: number };
const automodRules = new Map<string, AutomodRule>();
const automodSent: { method: string; rule: string | null; body: unknown }[] = [];
let automodMade = 0;
/** How many rules of each trigger type a server may have. */
const AUTOMOD_LIMITS: Record<number, number> = { 1: 6, 3: 1, 4: 1, 5: 1, 6: 1 };
function resetAutomod() {
  automodRules.clear();
  automodSent.length = 0;
  automodRules.set("1400000000000000950", {
    id: "1400000000000000950", guild_id: GUILD, name: "Block Commonly Flagged Words", creator_id: users.bob.id,
    event_type: 1, trigger_type: 4, trigger_metadata: { presets: [1], allow_list: [] },
    actions: [{ type: 1, metadata: {} }], enabled: true, exempt_roles: [], exempt_channels: [],
  });
}
resetAutomod();

/** What Discord finds wrong with a rule, as a 50035's `errors`, or null. */
function automodProblem(rule: AutomodRule): Record<string, unknown> | null {
  const field = (path: string[], code: string, message: string) => {
    let errors: Record<string, unknown> = { _errors: [{ code, message }] };
    for (const key of [...path].reverse()) errors = { [key]: errors };
    return errors;
  };
  const type = rule.trigger_type;
  if (typeof rule.name !== "string" || rule.name.length < 1 || rule.name.length > 100) {
    return field(["name"], "BASE_TYPE_BAD_LENGTH", "Must be between 1 and 100 in length.");
  }
  if (!(type in AUTOMOD_LIMITS)) return field(["trigger_type"], "BASE_TYPE_CHOICES", "Value must be one of {1, 3, 4, 5, 6}.");
  if (rule.event_type !== (type === 6 ? 2 : 1)) {
    return field(["event_type"], "AUTO_MODERATION_INVALID_EVENT_TYPE", "Invalid event type for this trigger type.");
  }
  for (const [key, most] of [["exempt_roles", 20], ["exempt_channels", 50]] as const) {
    const list = rule[key] ?? [];
    if (!Array.isArray(list) || list.length > most) return field([key], "BASE_TYPE_MAX_LENGTH", `Must be ${most} or fewer in length.`);
  }
  const meta = rule.trigger_metadata ?? {};
  const strings = (key: string, most: number, longest: number) => {
    const list = meta[key] ?? [];
    if (!Array.isArray(list) || list.length > most) {
      return field(["trigger_metadata", key], "BASE_TYPE_MAX_LENGTH", `Must be ${most} or fewer in length.`);
    }
    const at = list.findIndex((item) => typeof item !== "string" || item.length < 1 || item.length > longest);
    return at < 0 ? null : field(["trigger_metadata", key, String(at)], "BASE_TYPE_BAD_LENGTH", `Must be between 1 and ${longest} in length.`);
  };
  if (type === 1 || type === 6) {
    const problem = strings("keyword_filter", 1000, 60) ?? strings("regex_patterns", 10, 260) ?? strings("allow_list", 100, 60);
    if (problem) return problem;
    const patterns: string[] = meta.regex_patterns ?? [];
    if ((meta.keyword_filter ?? []).length + patterns.length === 0) {
      return field(["trigger_metadata"], "AUTO_MODERATION_TRIGGER_METADATA_REQUIRED", "A keyword or a regex pattern is required.");
    }
    const bad = patterns.findIndex((pattern) => {
      try {
        new RegExp(pattern);
        return false;
      } catch {
        return true;
      }
    });
    if (bad >= 0) return field(["trigger_metadata", "regex_patterns", String(bad)], "AUTO_MODERATION_INVALID_REGEX", "Invalid regex");
  }
  if (type === 4) {
    const problem = strings("allow_list", 1000, 60);
    if (problem) return problem;
    const presets = meta.presets;
    if (!Array.isArray(presets) || presets.length === 0 || presets.some((preset) => ![1, 2, 3].includes(preset))) {
      return field(["trigger_metadata", "presets"], "BASE_TYPE_CHOICES", "Value must be one of {1, 2, 3}.");
    }
  }
  if (type === 5) {
    const limit = meta.mention_total_limit;
    if (!Number.isInteger(limit) || limit < 1 || limit > 50) {
      return field(["trigger_metadata", "mention_total_limit"], "NUMBER_TYPE_MAX", "int value should be less than or equal to 50.");
    }
  }
  const actions = rule.actions;
  if (!Array.isArray(actions) || actions.length === 0) return field(["actions"], "BASE_TYPE_REQUIRED", "This field is required");
  // A timeout only for keywords and mentions; a member's profile only
  // alerts and blocks interactions.
  const allowed = type === 6 ? [2, 4] : type === 1 || type === 5 ? [1, 2, 3] : [1, 2];
  for (const [at, action] of actions.entries()) {
    const where = ["actions", String(at)];
    if (!allowed.includes(action?.type)) {
      return field([...where, "type"], "AUTO_MODERATION_ACTION_NOT_ALLOWED", "This action isn't allowed for this trigger type.");
    }
    const data = action.metadata ?? {};
    if (action.type === 2 && typeof data.channel_id !== "string") {
      return field([...where, "metadata", "channel_id"], "BASE_TYPE_REQUIRED", "This field is required");
    }
    if (action.type === 3 && !(Number.isInteger(data.duration_seconds) && data.duration_seconds > 0 && data.duration_seconds <= 2419200)) {
      return field([...where, "metadata", "duration_seconds"], "NUMBER_TYPE_MAX", "int value should be less than or equal to 2419200.");
    }
    if (action.type === 1 && data.custom_message !== undefined && (typeof data.custom_message !== "string" || data.custom_message.length > 150)) {
      return field([...where, "metadata", "custom_message"], "BASE_TYPE_MAX_LENGTH", "Must be 150 or fewer in length.");
    }
  }
  if ((rule.exempt_roles ?? []).length > 20) return field(["exempt_roles"], "BASE_TYPE_MAX_LENGTH", "Must be 20 or fewer in length.");
  if ((rule.exempt_channels ?? []).length > 50) return field(["exempt_channels"], "BASE_TYPE_MAX_LENGTH", "Must be 50 or fewer in length.");
  return null;
}

function serverLook(user: User) {
  const look = serverLooks[user.id];
  if (!look) return {};
  return {
    avatar_decoration_data: look.decoration
      ? { asset: `a_${look.decoration}`, sku_id: look.decoration, expires_at: null }
      : null,
    collectibles: look.nameplate
      ? { nameplate: { sku_id: look.nameplate.sku, asset: "nameplates/x/", label: "A nameplate", palette: look.nameplate.palette } }
      : null,
    display_name_styles: look.style ? wireStyle(look.style) : null,
  };
}

function member(user: User, roles: string[] = memberRoles.get(user.id) ?? []) {
  return {
    user: wireUser(user),
    user_id: user.id,
    roles,
    nick: memberNicks.get(user.id) ?? null,
    communication_disabled_until: timeouts.get(user.id) ?? null,
    avatar: serverProfiles.get(user.id)?.avatar ?? null,
    banner: serverProfiles.get(user.id)?.banner ?? null,
    ...serverLook(user),
    joined_at: JOINED_AT,
    premium_since: null,
    deaf: voice.get(user.id)?.deaf ?? false,
    mute: voice.get(user.id)?.mute ?? false,
    pending: false,
    flags: 0,
  };
}

// --- Files ------------------------------------------------------------------

const crcTable = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});

function crc32(bytes: Uint8Array): number {
  let c = 0xffffffff;
  for (const byte of bytes) c = crcTable[(c ^ byte) & 0xff]! ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function chunk(type: string, data: Uint8Array): Uint8Array {
  const out = new Uint8Array(12 + data.length);
  const view = new DataView(out.buffer);
  view.setUint32(0, data.length);
  out.set(new TextEncoder().encode(type), 4);
  out.set(data, 8);
  view.setUint32(8 + data.length, crc32(out.subarray(4, 8 + data.length)));
  return out;
}

/** The Matrix fixture's sunset.png gradient, drawn at any size. */
function sunset(width: number, height: number): Uint8Array {
  return png(width, height, (x, y) => {
    const sx = Math.floor((x * 800) / width);
    const sy = Math.floor((y * 500) / height);
    return [Math.floor(sx / 4) & 255, Math.floor(sy / 3) & 255, 160, 255];
  });
}

/** An avatar or server icon: two tones split diagonally, picked from its path. */
// Banners are wide, as Discord's are.
function picture(path: string): Uint8Array {
  const hue = crc32(new TextEncoder().encode(path));
  const light = [(hue >>> 16) & 255, (hue >>> 8) & 255, hue & 255].map((c) => 96 + (c % 160));
  const dark = light.map((c) => c >> 1);
  const [width, height] = /\/(banners|splashes)\//.test(path) ? [600, 240] : [128, 128];
  return png(width, height, (x, y) => [...(x / width + y / height < 1 ? light : dark), 255]);
}

const IRONCLAD_ICON = "/assets/content/d705628490898f2cc22d669cf8b415bc03fed1ddaf98a2a8cbd97442a509293c.svg";
let badgeReads = 0;
// Bob's wishlist is public and holds one item of each kind (31 of the large
// catalogue's while the Shop sells it); Carol's is private, which GET
// /wishlists/{id} refuses.
const BOB_WISHLIST = "1670000000000000001";
const CAROL_WISHLIST = "1670000000000000002";
/** A shop's product as a wishlist lists it: a bundle by its parts. */
function wishlistItem(product: any) {
  const item = product.items[0];
  const parts = (product.bundled_products ?? []).flatMap((part: any) => part.items);
  return {
    sku_id: product.sku_id, sku_product_line: 7, sku_name: product.name, is_owned: shopOwned.has(product.sku_id),
    ...(item ? { collectibles_item: item } : { bundle_items: parts }),
    sku: {
      id: product.sku_id, name: product.name, product_line: 7, type: item ? 2 : 3,
      ...(item ? { tenant_metadata: { collectibles: { type: item.type, item } } } : {}),
    },
  };
}
// A person's profile as GET /users/{id}/profile gives it, with the server's
// side when asked for with guild_id.
function wireProfile(user: User, guild: string | null, origin: string) {
  if (world) return envProfile(world, user, guild);
  const bob = user.id === users.bob.id;
  const carol = user.id === users.carol.id;
  // Status Bot posts in the server, so Discord lists it as shared.
  const inServer = (Object.values(users).includes(user) && user.id !== ALICE) || user.id === statusBot.id;
  const isMember = Object.values(users).includes(user);
  const dave = user.id === users.dave.id;
  const profile = user.id === ALICE ? aliceProfile : lookProfiles.get(user.id) ?? {
    bio: bob ? "Plays bass in a **ska** band. Ask me about https://example.com/gigs" : "",
    pronouns: bob ? "he/him" : "",
    banner: bob ? "bob-banner" : dave ? "a_davebanner" : null,
    accent_color: carol ? 0x5865f2 : null,
  };
  return {
    user: { ...wireUser(user), banner: profile.banner, accent_color: profile.accent_color, bio: profile.bio },
    user_profile: {
      ...profile, profile_effect: user.effect ? { id: user.effect, expires_at: null } : null,
      collectibles: dave
        ? [{ type: 3, sku_id: PROFILE_FRAME }]
        : user.id === ALICE && aliceFrame ? [{ type: 3, sku_id: aliceFrame }] : [],
    },
    ...(guild === GUILD && isMember
      ? {
          guild_member_profile: guildMemberProfile(user.id),
          guild_member: { ...member(user), bio: serverProfile(user.id).bio },
        }
      : {}),
    mutual_guilds: inServer ? [{ id: GUILD, nick: null }] : [],
    mutual_friends: bob ? [wireUser(users.carol)] : [],
    badges: bob
      ? [
          {
            id: "hypesquad_house_1",
            description: "HypeSquad Bravery",
            icon: "8a88d63823d8a71cd5e390baa45efa02",
            link: "https://support.discord.com/hc/en-us/articles/360035962891",
          },
          { id: "active_developer", description: "Active Developer", icon: "6bdc42827a38498929a4920da12695d9" },
          // A badge that levels up carries only its label and the picture
          // of its level here; GET /users/{id}/badges has the rest.
          { id: "game_time", description: "Spielzeit", icon: "208e1bb66e311286cae364bc6f19277a", simple_icon_url: origin + IRONCLAD_ICON },
        ]
      : [],
    premium_type: null,
    widgets: user.id === ALICE ? aliceBoard : [],
    wishlist_settings: bob || carol
      ? { [bob ? BOB_WISHLIST : CAROL_WISHLIST]: { updated_at: "2026-11-01T00:00:00+00:00", visibility: bob ? 1 : 0 } }
      : {},
  };
}

/** A server profile as GET /users/{id}/profile and PATCH
 *  /guilds/{id}/profile/@me give it. */
function guildMemberProfile(id: string, guild = GUILD) {
  const profile = serverProfile(id);
  return {
    guild_id: guild,
    pronouns: profile.pronouns,
    bio: profile.bio,
    banner: profile.banner,
    accent_color: null,
    theme_colors: null,
    popout_animation_particle_type: null,
    emoji: null,
    profile_effect: null,
  };
}

/** A picture sent as a data URI, kept for the CDN; its hash, or an error. */
function keepPicture(uri: unknown): { hash: string } | { error: string } {
  const found = typeof uri === "string" && uri.match(/^data:(image\/(?:png|jpeg|gif|webp));base64,(.+)$/);
  if (!found) return { error: "Invalid image data" };
  const data = Uint8Array.from(Buffer.from(found[2]!, "base64"));
  if (data.length > 10 * 1024 * 1024) return { error: "File cannot be larger than 10240.0 kb." };
  const hash = (found[1] === "image/gif" ? "a_" : "") + crc32(data).toString(16).padStart(8, "0") + data.length.toString(16);
  uploadedPictures.set(hash, { type: found[1]!, data });
  return { hash };
}

/** Discord's answer to a field only Nitro may set. */
function premiumRequired(field: string) {
  return json(
    {
      message: "Invalid Form Body",
      code: 50035,
      errors: { [field]: { _errors: [{ code: "PREMIUM_REQUIRED", message: "You must be a Nitro subscriber to do that." }] } },
    },
    400,
  );
}

/** Discord's answer to a text longer than it takes. */
function tooLong(field: string, limit: number) {
  return json(
    {
      message: "Invalid Form Body",
      code: 50035,
      errors: { [field]: { _errors: [{ code: "BASE_TYPE_MAX_LENGTH", message: `Must be ${limit} or fewer in length.` }] } },
    },
    400,
  );
}

const deflated = promisify(deflate);

function png(width: number, height: number, pixel: (x: number, y: number) => number[]): Uint8Array {
  const raw = new Uint8Array((width * 4 + 1) * height);
  for (let y = 0; y < height; y++) {
    const row = y * (width * 4 + 1);
    for (let x = 0; x < width; x++) raw.set(pixel(x, y), row + 1 + x * 4);
  }
  return pngOf(width, height, deflateSync(raw));
}

/** A PNG of rows already packed. */
function pngOf(width: number, height: number, packed: Uint8Array): Uint8Array {
  const header = new Uint8Array(13);
  const view = new DataView(header.buffer);
  view.setUint32(0, width);
  view.setUint32(4, height);
  header.set([8, 6, 0, 0, 0], 8);
  const parts = [
    new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk("IHDR", header),
    chunk("IDAT", packed),
    chunk("IEND", new Uint8Array()),
  ];
  return new Uint8Array(Buffer.concat(parts));
}

/** An animated PNG that loops, showing `perSecond` of its frames a second. */
function apng(width: number, height: number, frames: ((x: number, y: number) => number[])[], perSecond = 10): Uint8Array {
  const image = (pixel: (x: number, y: number) => number[]) => {
    const raw = new Uint8Array((width * 4 + 1) * height);
    for (let y = 0; y < height; y++) {
      const row = y * (width * 4 + 1);
      for (let x = 0; x < width; x++) raw.set(pixel(x, y), row + 1 + x * 4);
    }
    return deflateSync(raw);
  };
  return apngOf(width, height, frames.map(image), perSecond);
}

/** An animated PNG of frames whose rows are already packed. */
function apngOf(width: number, height: number, frames: Uint8Array[], perSecond: number): Uint8Array {
  // The first frame's data is the PNG's own IDAT; each other's goes in an fdAT
  // after its number. Numbers count the fcTL and fdAT chunks in turn.
  let sequence = 0;
  const number = (value: number) => {
    const bytes = new Uint8Array(4);
    new DataView(bytes.buffer).setUint32(0, value);
    return bytes;
  };
  const control = () => {
    const body = new Uint8Array(26);
    const view = new DataView(body.buffer);
    view.setUint32(0, sequence++);
    view.setUint32(4, width);
    view.setUint32(8, height);
    view.setUint16(20, 1);
    view.setUint16(22, perSecond);
    return chunk("fcTL", body);
  };
  const header = new Uint8Array(13);
  const view = new DataView(header.buffer);
  view.setUint32(0, width);
  view.setUint32(4, height);
  header.set([8, 6, 0, 0, 0], 8);
  const parts = [new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", header)];
  parts.push(chunk("acTL", new Uint8Array([...number(frames.length), ...number(0)])));
  frames.forEach((frame, index) => {
    parts.push(control());
    parts.push(index === 0
      ? chunk("IDAT", frame)
      : chunk("fdAT", Buffer.concat([number(sequence++), frame])));
  });
  parts.push(chunk("IEND", new Uint8Array()));
  return new Uint8Array(Buffer.concat(parts));
}

/**
 * An animated GIF that loops: each frame's pixels as indexes into `palette`,
 * each shown for `delay` hundredths of a second. Its LZW data is uncompressed:
 * literal 9-bit codes, with a clear code before the code table would grow.
 */
function gif(width: number, height: number, palette: number[][], frames: Uint8Array[], delay: number): Uint8Array {
  const bytes: number[] = [];
  const word = (n: number) => bytes.push(n & 255, (n >> 8) & 255);
  bytes.push(...new TextEncoder().encode("GIF89a"));
  word(width);
  word(height);
  bytes.push(0xf7, 0, 0);
  for (let i = 0; i < 256; i++) bytes.push(...(palette[i] ?? [0, 0, 0]));
  bytes.push(0x21, 0xff, 11, ...new TextEncoder().encode("NETSCAPE2.0"), 3, 1, 0, 0, 0);
  for (const frame of frames) {
    bytes.push(0x21, 0xf9, 4, 0, delay & 255, delay >> 8, 0, 0);
    bytes.push(0x2c);
    word(0);
    word(0);
    word(width);
    word(height);
    bytes.push(0, 8);
    const codes: number[] = [];
    frame.forEach((pixel, index) => {
      if (index % 250 === 0) codes.push(256);
      codes.push(pixel);
    });
    codes.push(257);
    const packed: number[] = [];
    let bits = 0;
    let pending = 0;
    for (const code of codes) {
      pending |= code << bits;
      bits += 9;
      while (bits >= 8) {
        packed.push(pending & 255);
        pending >>= 8;
        bits -= 8;
      }
    }
    if (bits > 0) packed.push(pending & 255);
    for (let i = 0; i < packed.length; i += 255) {
      const block = packed.slice(i, i + 255);
      bytes.push(block.length, ...block);
    }
    bytes.push(0);
  }
  bytes.push(0x3b);
  return new Uint8Array(bytes);
}

/** A dot that crosses a square and comes back, in `count` frames. */
function bouncing(side: number, count: number, color: number[]): Uint8Array {
  const frames = Array.from({ length: count }, (_, frame) => {
    const phase = frame / count;
    const center = side * (0.2 + 0.6 * (phase < 0.5 ? phase * 2 : 2 - phase * 2));
    const pixels = new Uint8Array(side * side);
    for (let y = 0; y < side; y++) {
      for (let x = 0; x < side; x++) {
        if (Math.hypot(x - center, y - side / 2) < side * 0.15) pixels[y * side + x] = 1;
      }
    }
    return pixels;
  });
  return gif(side, side, [[30, 31, 36], color], frames, 10);
}

type File = {
  id: string;
  channel: string;
  filename: string;
  contentType: string;
  data: Uint8Array;
  width?: number;
  height?: number;
  /** Draws the image at a requested size, as Discord's media proxy does. */
  draw?: (width: number, height: number) => Uint8Array;
  /** A voice message's recording: how long it plays, and its loudness. */
  voice?: { seconds: number; waveform: Uint8Array };
  /** Its description (alt text), as the message's `attachments` gave it. */
  description?: string;
};
const files = new Map<string, File>();
const scaled = new Map<string, Uint8Array>();

function addFile(file: File): File {
  files.set(`${file.channel}/${file.id}/${file.filename}`, file);
  return file;
}

function wireAttachment(file: File, origin: string) {
  const path = `attachments/${file.channel}/${file.id}/${encodeURIComponent(file.filename)}`;
  return {
    id: file.id,
    filename: file.filename,
    size: file.data.length,
    url: `${origin}/${path}`,
    proxy_url: `${origin}/media/${path}`,
    content_type: file.contentType,
    ...(file.width ? { width: file.width, height: file.height } : {}),
    ...(file.voice
      ? { duration_secs: file.voice.seconds, waveform: Buffer.from(file.voice.waveform).toString("base64") }
      : {}),
    ...(file.description ? { description: file.description } : {}),
  };
}

/** A PNG's, GIF's or AVIF's size, as Discord gives an image attachment's. */
function imageSize(data: Uint8Array): { width: number; height: number } | undefined {
  const view = new DataView(data.buffer, data.byteOffset);
  if (data.length >= 24 && data[0] === 137 && data[1] === 80) {
    return { width: view.getUint32(16), height: view.getUint32(20) };
  }
  if (data.length >= 10 && new TextDecoder().decode(data.subarray(0, 3)) === "GIF") {
    return { width: view.getUint16(6, true), height: view.getUint16(8, true) };
  }
  // An AVIF says its size in its `ispe` box, after a version and flags.
  const ispe = Buffer.from(data.subarray(0, 4096)).indexOf("ispe");
  if (ispe > 0 && data.length >= ispe + 16) {
    return { width: view.getUint32(ispe + 8), height: view.getUint32(ispe + 12) };
  }
  return undefined;
}

function contentType(filename: string): string {
  const extension = filename.split(".").pop()?.toLowerCase() ?? "";
  const types: Record<string, string> = {
    png: "image/png",
    jpg: "image/jpeg",
    jpeg: "image/jpeg",
    gif: "image/gif",
    webp: "image/webp",
    avif: "image/avif",
    mp4: "video/mp4",
    webm: "video/webm",
    mov: "video/quicktime",
    txt: "text/plain; charset=utf-8",
  };
  return types[extension] ?? "application/octet-stream";
}

// --- Messages ---------------------------------------------------------------

type Reaction = {
  name: string;
  id: string | null;
  users: Set<string>;
  /** Who gave it as a super reaction (type 1), counted apart from `users`. */
  burst?: Set<string>;
};
/** The colours the fake gives every super reaction to glow in. */
const BURST_COLORS = ["#f0ca59", "#e07f45"];
type Poll = {
  question: string;
  answers: { id: number; text: string; emoji?: { id: string | null; name: string } }[];
  /** When it closes, in Unix milliseconds. */
  expiry: number;
  multiselect: boolean;
  /** Who voted for each answer, by answer id. */
  votes: Map<number, Set<string>>;
  finalized: boolean;
};
type Message = {
  id: string;
  channel: string;
  author: User;
  content: string;
  type: number;
  nonce?: string;
  reply?: string;
  /** Sent without `referenced_message`: Discord didn't look its original up. */
  unlooked?: boolean;
  files: File[];
  reactions: Reaction[];
  edited?: number;
  /** Its embeds, given the server's address for their pictures. */
  embeds?: (origin: string) => unknown[];
  /** Its components, given the same; see /_control/components. */
  components?: (origin: string) => unknown[];
  /** Message flags it's sent with, such as IS_COMPONENTS_V2. */
  flags?: number;
  /** A DM call's message: who took part, and when it ended. */
  call?: { participants: Set<string>; ended?: number };
  stickers?: { id: string; name: string; format_type: number }[];
  /** A thread's first message: the message in its channel it was started from. */
  starter?: string;
  /** A notice that a thread was made: the thread. */
  notice?: string;
  /** A forward: the message it carries a copy of, which its own content,
   * files and embeds are empty for. */
  forward?: string;
  poll?: Poll;
  /** Sent with `tts`, which Discord kept. */
  tts?: boolean;
  /** A closed poll's notice (type 46): the poll's message. */
  pollResult?: string;
  /** A pin's notice (type 6): the message pinned. */
  pinned?: string;
  /** A group's notice that someone came or went (types 1 and 2): who. */
  recipient?: User;
  /** An app's answer to a command (type 20, or 23 for a context-menu one):
   *  the interaction, the command's name, type and application, and what a
   *  context-menu command ran on, sent as `interaction_metadata`. */
  interaction?: { id: string; name: string; application: string; type?: number; targetUser?: string; targetMessage?: string };
  /** A Rich Presence invite: its action type (1 join, 3 listen along on
   *  Spotify, 5 asking to join), the game's application (none for Spotify)
   *  and its party, sent as `activity` and `application`. */
  activity?: { type: number; application?: string; party?: string };
};
const messages = new Map<string, Message[]>([
  [GENERAL, []],
  [FORUM, []],
  [LOUNGE, []],
  [CREATE_ROOM, []],
  [DM_BOB, []],
  [WEEKEND, []],
  [REQUEST_ERIN, []],
  [SPAM_FRANK, []],
]);

// DMs and group DMs by channel id, with everyone in them besides Alice. A
// group's owner is its first recipient unless `owner` names someone, as
// Alice is of those she makes.
type Private = { type: 1 | 3; recipients: User[]; name?: string; owner?: string; request?: boolean; spam?: boolean };
const privates = new Map<string, Private>();
/** The DMs she closed, which Discord still gives by their id. */
const closedDms = new Map<string, Private>();
const byId = new Map<string, Message>();
let lastId = 0n;

function nextId(ms: number): string {
  let id = BigInt(snowflake(ms));
  if (id <= lastId) id = lastId + 1n;
  lastId = id;
  return id.toString();
}

function post(
  channel: string,
  author: User,
  content: string,
  ms: number,
  extra: Partial<Message> = {},
): Message {
  const message: Message = {
    id: nextId(ms),
    channel,
    author,
    content,
    type: extra.reply ? 19 : 0,
    files: [],
    reactions: [],
    ...extra,
  };
  messages.get(channel)!.push(message);
  byId.set(message.id, message);
  return message;
}

function wireMessage(message: Message, origin: string, nested = false): Record<string, unknown> {
  const mentions = [...message.content.matchAll(/<@!?(\d+)>/g)]
    .map((match) => userById.get(match[1]!))
    .filter((user) => user !== undefined)
    .map(wireUser);
  // As Discord, only roles and @everyone that the author may mention count;
  // here, Bob and the bots may mention anything.
  const mayMention = message.author.id === users.bob.id || !!message.author.bot || !!world;
  const wire: Record<string, unknown> = {
    id: message.id,
    type: message.type,
    content: message.content,
    channel_id: message.channel,
    author: wireUser(message.author),
    attachments: message.files.map((file) => wireAttachment(file, origin)),
    embeds: (message.flags ?? 0) & 4 ? [] : message.embeds?.(origin) ?? [],
    mentions: message.recipient ? [wireUser(message.recipient)] : mentions,
    mention_roles: mayMention ? [...message.content.matchAll(/<@&(\d+)>/g)].map((match) => match[1]) : [],
    pinned: pins.get(message.channel)?.some((pin) => pin.message === message) ?? false,
    mention_everyone: mayMention && /@(everyone|here)\b/.test(message.content),
    tts: !!message.tts,
    timestamp: iso(timeOf(message.id)),
    edited_timestamp: message.edited ? iso(message.edited) : null,
    // HAS_THREAD, once a thread started from it; a forum post's first
    // message has the post's id, and isn't one.
    flags: (threads.has(message.id) && message.channel !== message.id ? 1 << 5 : 0) | (message.flags ?? 0),
    components: message.components?.(origin) ?? [],
  };
  if (message.nonce) wire.nonce = message.nonce;
  if (message.interaction) {
    wire.application_id = message.interaction.application;
    wire.webhook_id = message.interaction.application;
    wire.interaction_metadata = {
      id: message.interaction.id,
      type: 2,
      name: message.interaction.name,
      command_type: message.interaction.type ?? 1,
      user: wireUser(users.alice),
      // A server install's owner is its server; "0" outside one.
      authorizing_integration_owners: { "0": guildOf(message.channel).guild_id ?? "0" },
    };
    const target = Object.values(users).find((user) => user.id === message.interaction?.targetUser);
    if (target) (wire.interaction_metadata as Record<string, unknown>).target_user = wireUser(target);
    if (message.interaction.targetMessage) (wire.interaction_metadata as Record<string, unknown>).target_message_id = message.interaction.targetMessage;
    // The deprecated object Discord still sends beside it.
    wire.interaction = { id: message.interaction.id, type: 2, name: message.interaction.name, user: wireUser(users.alice) };
  }
  if (message.stickers) wire.sticker_items = message.stickers;
  if (message.activity) {
    const { type, application, party } = message.activity;
    wire.activity = party ? { type, party_id: party } : { type };
    if (application) {
      const known = applications[application] ?? { id: application, name: "Fixture Game", icon: null };
      wire.application = { id: known.id, name: known.name, icon: known.icon, description: "" };
    }
  }
  if (message.call) {
    wire.call = {
      participants: [...message.call.participants],
      ended_timestamp: message.call.ended ? iso(message.call.ended) : null,
    };
  }
  if (message.reactions.length) {
    wire.reactions = message.reactions.map((reaction) => ({
      emoji: { id: reaction.id, name: reaction.name },
      count: reaction.users.size + (reaction.burst?.size ?? 0),
      count_details: { burst: reaction.burst?.size ?? 0, normal: reaction.users.size },
      burst_colors: reaction.burst?.size ? BURST_COLORS : [],
      me_burst: reaction.burst?.has(ALICE) ?? false,
      burst_me: reaction.burst?.has(ALICE) ?? false,
      me: reaction.users.has(ALICE),
      burst_count: reaction.burst?.size ?? 0,
    }));
  }
  if (message.poll) wire.poll = wirePoll(message.poll);
  const result = message.pollResult ? byId.get(message.pollResult) : undefined;
  if (result?.poll) {
    wire.message_reference = { type: 0, channel_id: result.channel, message_id: result.id, ...guildOf(result.channel) };
    wire.embeds = [{ type: "poll_result", fields: pollResultFields(result.poll) }];
  }
  const thread = threads.get(message.id);
  if (thread && !nested && message.channel !== message.id) wire.thread = wireThread(thread);
  if (message.starter && !nested) {
    const original = byId.get(message.starter);
    wire.message_reference = { type: 0, channel_id: original?.channel, message_id: message.starter, guild_id: GUILD };
    wire.referenced_message = original ? wireMessage(original, origin, true) : null;
  }
  if (message.notice) wire.message_reference = { type: 0, channel_id: message.notice, guild_id: GUILD };
  if (message.pinned) wire.message_reference = { type: 0, channel_id: message.channel, message_id: message.pinned, ...guildOf(message.channel) };
  const forwarded = message.forward ? byId.get(message.forward) : undefined;
  if (forwarded) {
    const original = wireMessage(forwarded, origin, true);
    wire.message_reference = { type: 1, channel_id: forwarded.channel, message_id: forwarded.id, ...guildOf(forwarded.channel) };
    // HAS_SNAPSHOT.
    wire.flags = (wire.flags as number) | 1 << 14;
    wire.message_snapshots = [{
      message: {
        type: original.type,
        content: original.content,
        timestamp: original.timestamp,
        edited_timestamp: original.edited_timestamp,
        mentions: original.mentions,
        mention_roles: original.mention_roles,
        attachments: original.attachments,
        embeds: original.embeds,
        flags: (original.flags as number) & IS_COMPONENTS_V2,
        components: original.components,
        ...(original.sticker_items ? { sticker_items: original.sticker_items } : {}),
      },
    }];
  }
  if (message.reply && !nested) {
    const original = byId.get(message.reply);
    wire.message_reference = {
      type: 0,
      channel_id: message.channel,
      message_id: message.reply,
      ...guildOf(message.channel),
    };
    if (!message.unlooked) wire.referenced_message = original ? wireMessage(original, origin, true) : null;
  }
  return wire;
}

/** A poll as a message carries it, with Alice's votes as hers. */
function wirePoll(poll: Poll): Record<string, unknown> {
  return {
    question: { text: poll.question },
    answers: poll.answers.map((answer) => ({
      answer_id: answer.id,
      poll_media: { text: answer.text, ...(answer.emoji ? { emoji: answer.emoji } : {}) },
    })),
    expiry: iso(poll.expiry),
    allow_multiselect: poll.multiselect,
    layout_type: 1,
    results: {
      is_finalized: poll.finalized,
      answer_counts: poll.answers
        .filter((answer) => (poll.votes.get(answer.id)?.size ?? 0) > 0)
        .map((answer) => ({
          id: answer.id,
          count: poll.votes.get(answer.id)!.size,
          me_voted: poll.votes.get(answer.id)!.has(ALICE),
        })),
    },
  };
}

/** The fields of a closed poll's notice's embed, as strings, the winner's
 *  left out when there's no one answer with the most votes. */
function pollResultFields(poll: Poll): { name: string; value: string; inline: boolean }[] {
  const count = (id: number) => poll.votes.get(id)?.size ?? 0;
  const total = poll.answers.reduce((sum, answer) => sum + count(answer.id), 0);
  const most = Math.max(0, ...poll.answers.map((answer) => count(answer.id)));
  const leaders = poll.answers.filter((answer) => most > 0 && count(answer.id) === most);
  const fields: [string, string][] = [["poll_question_text", poll.question], ["total_votes", String(total)]];
  if (leaders.length === 1) {
    const winner = leaders[0]!;
    fields.push(["victor_answer_votes", String(most)], ["victor_answer_id", String(winner.id)], ["victor_answer_text", winner.text]);
    if (winner.emoji) {
      if (winner.emoji.id) fields.push(["victor_answer_emoji_id", winner.emoji.id]);
      fields.push(["victor_answer_emoji_name", winner.emoji.name], ["victor_answer_emoji_animated", "false"]);
    }
  }
  return fields.map(([name, value]) => ({ name, value, inline: false }));
}

/** Closes a poll: Discord sends its message again, finalized, then a notice. */
function endPoll(message: Message, origin: string) {
  message.poll!.finalized = true;
  message.poll!.expiry = Math.min(message.poll!.expiry, Date.now());
  dispatch("MESSAGE_UPDATE", dispatched(message, origin));
  const notice = post(message.channel, message.author, "", Date.now(), { type: 46, pollResult: message.id });
  dispatch("MESSAGE_CREATE", dispatched(notice, origin));
}

/** The server of a channel as events carry it; DMs have none. */
function guildOf(channel: string): { guild_id?: string } {
  return privates.has(channel) ? {} : { guild_id: fillerChannels.get(channel) ?? world?.channelGuild.get(channel)?.id ?? GUILD };
}

/**
 * A message as the MESSAGE_UPDATE that brings its link previews carries it.
 * Discord's unfurler doesn't fetch the message a reply answers, so the update
 * leaves `referenced_message` out: its state is unknown, not deleted, which
 * only `null` means.
 */
function previewUpdate(message: Message, origin: string) {
  const { referenced_message: _, ...update } = dispatched(message, origin) as Record<string, unknown>;
  return update;
}

/** A message as the gateway dispatches it: with the server and the author's member. */
function dispatched(message: Message, origin: string) {
  if (privates.has(message.channel)) return wireMessage(message, origin);
  const { user: _, ...profile } = memberIn(guildOf(message.channel).guild_id, message.author);
  return { ...wireMessage(message, origin), ...guildOf(message.channel), member: profile };
}

/** A DM or group DM as READY lists it, with user ids, or as an event carries it. */
function wirePrivate(id: string, channel: Private, users: "ids" | "objects") {
  return {
    id,
    type: channel.type,
    last_message_id: messages.get(id)!.at(-1)?.id ?? null,
    flags: 0,
    ...(channel.type === 3 ? { name: channel.name ?? null, icon: null, owner_id: channel.owner ?? channel.recipients[0]!.id } : {}),
    ...(channel.request
      ? { is_message_request: true, is_message_request_timestamp: iso(timeOf(messages.get(id)![0]!.id)), is_spam: !!channel.spam }
      : {}),
    ...(users === "ids"
      ? { recipient_ids: channel.recipients.map((user) => user.id) }
      : { recipients: channel.recipients.map(wireUser) }),
  };
}

// The Matrix fixture's conversation, then its extra history.
const sunsetFile = addFile({
  id: snowflake(HISTORY_START + 60_000, 1),
  channel: GENERAL,
  filename: "sunset.png",
  contentType: "image/png",
  data: sunset(800, 500),
  width: 800,
  height: 500,
  draw: sunset,
});
const notesFile = addFile({
  id: snowflake(HISTORY_START + 120_000, 1),
  channel: GENERAL,
  filename: "trip-notes.txt",
  contentType: "text/plain; charset=utf-8",
  data: new TextEncoder().encode("Bring snacks."),
});
const welcome = post(
  GENERAL,
  users.bob,
  "Welcome to **BACKCORD**, with `code` and a [link](https://example.org)",
  HISTORY_START,
);
welcome.reactions.push({ name: "👍", id: null, users: new Set([users.carol.id, ALICE]) });
post(GENERAL, users.bob, "", HISTORY_START + 60_000, { files: [sunsetFile] });
post(GENERAL, users.bob, "", HISTORY_START + 120_000, { files: [notesFile] });
post(GENERAL, users.bob, "The welcome has the plan", HISTORY_START + 180_000, {
  reply: welcome.id,
});

function sample(index: number): string {
  switch (index % 4) {
    case 0:
      return `Message ${index}: short one`;
    case 1:
      return `Message ${index}: a longer line about the plan for the weekend, so it wraps across the timeline at ordinary window widths`;
    case 2:
      return `Message ${index} with **bold**, \`code\` and a list:\n- one\n- two`;
    default:
      return `Message ${index}: 👍 sounds good`;
  }
}

const extra = Number(args.extra);
const cdnDelay = Number(args["cdn-delay"]);
const imageEvery = Number(args.images);
for (let index = 0; index < extra; index++) {
  const ms = HISTORY_START + (4 + index) * 60_000;
  const files: File[] = [];
  if (imageEvery > 0 && index % imageEvery === 0) {
    const shade = [(index * 37) % 200, (index * 71) % 200, 160];
    const draw = (w: number, h: number) =>
      png(w, h, (x, y) => [shade[0]! + Math.floor((55 * x) / w), shade[1]! + Math.floor((55 * y) / h), shade[2]!, 255]);
    files.push(addFile({ id: snowflake(ms, 1), channel: GENERAL, filename: `photo-${index}.png`, contentType: "image/png", data: draw(480, 320), width: 480, height: 320, draw }));
  }
  // The oldest of the latest page is a boost, which BACKCORD doesn't show but
  // which still counts toward the page.
  if (index === extra - 50) post(GENERAL, users.bob, "", ms, { type: 8 });
  else if (index < extra - 1) post(GENERAL, users.bob, sample(index), ms, { files });
  else {
    // The newest has reactions from everyone, more than a tooltip names.
    const newest = post(GENERAL, users.bob, sample(index), ms, { files });
    const everyone = [ALICE, users.bob.id, users.carol.id, users.dave.id];
    newest.reactions.push(
      { name: "🎉", id: null, users: new Set(everyone) },
      { name: "😂", id: null, users: new Set([users.bob.id, users.dave.id]) },
      { name: "❤️", id: null, users: new Set([users.carol.id]) },
    );
  }
}

/** With `--name-styles`, each writer wears the next of Discord's display name
 *  effects in the next of its fonts, named after them. */
function nameStyleSample(n: number): Pick<User, "global_name" | "style"> {
  const effects = ["solid", "gradient", "neon", "toon", "pop", "glow", "prism", "gummy"];
  const fonts = [3, 4, 6, 8, 12, 13, 14, 15, 16, 11];
  const palettes = [[0xff7eb3], [0xff7eb3, 0x7a5cff], [0x00ff99], [0xffaa33], [0x3388ff], [0xff5555, 0xffdd55], [0x66ccff, 0xff66cc, 0xffee66], [0x101010, 0x55aa77]];
  const effect = n % effects.length;
  return {
    global_name: `${effects[effect]} name ${n}`,
    style: { font: fonts[n % fonts.length]!, effect: effect + 1, colors: palettes[effect]! },
  };
}

// The channels of `--channels`, written by the people of `--authors`.
const authors: User[] = Array.from({ length: Number(args.authors) }, (_, n) => ({
  id: (1_700_000_000_000_000_000n + BigInt(n)).toString(),
  username: `writer${n}`,
  global_name: `Writer ${n}`,
  avatar: `w${n}`,
  ...(args["name-styles"] ? nameStyleSample(n) : {}),
}));
for (const author of authors) userById.set(author.id, author);
const ROOM_HISTORY = 60;
const rooms = Array.from({ length: Number(args.channels) }, (_, n) => {
  const id = (1_400_000_000_000_010_000n + BigInt(n)).toString();
  messages.set(id, []);
  for (let index = 0; index < ROOM_HISTORY; index++) {
    const ms = HISTORY_START + (n * ROOM_HISTORY + index) * 1000;
    const author = authors.length ? authors[(n * 7 + index) % authors.length]! : users.bob;
    const files: File[] = [];
    if (index % 3 === 0) {
      const shade = [(n * 53 + index * 11) % 200, (n * 29 + index * 37) % 200, 120];
      const draw = (w: number, h: number) =>
        png(w, h, (x, y) => [shade[0]! + Math.floor((55 * x) / w), shade[1]! + Math.floor((55 * y) / h), shade[2]!, 255]);
      let data: Uint8Array | undefined;
      files.push(addFile({
        id: snowflake(ms, 1),
        channel: id,
        filename: `room-${n + 1}-${index}.png`,
        contentType: "image/png",
        get data() {
          return (data ??= draw(480, 320));
        },
        width: 480,
        height: 320,
        draw,
      }));
    }
    post(id, author, `room-${n + 1} message ${index}: ${sample(index)}`, ms, { files });
  }
  return id;
});
let crowd: ReturnType<typeof setInterval> | undefined;
let churn: ReturnType<typeof setInterval> | undefined;
let crowdCount = 0;
let burst: ReturnType<typeof setInterval> | undefined;
let burstPosted = 0;
let burstTotal = 0;
/** The pictures bursts attach, drawn once: 960x640 PNGs. */
let burstPictures: Uint8Array[] | undefined;
const burstAuthors: User[] = Array.from({ length: 40 }, (_, n) => ({
  id: (1_810_000_000_000_000_000n + BigInt(n)).toString(),
  username: `burst${n}`,
  global_name: `Burst ${n}`,
  avatar: `b${n}`,
}));
for (const author of burstAuthors) userById.set(author.id, author);

// The extra DMs of `--dms`, older than the fixture's.
const fillerPeople: User[] = [];
for (let n = 0; n < Number(args.dms); n++) {
  const user = { id: (1_600_000_000_000_000_000n + BigInt(n)).toString(), username: `person${n}`, global_name: `Person ${n}`, avatar: `p${n}` };
  fillerPeople.push(user);
  userById.set(user.id, user);
  if (n % 2 === 0) relationships.set(user.id, 1);
  const channel = (1_390_000_000_000_000_000n + BigInt(n)).toString();
  messages.set(channel, []);
  privates.set(channel, { type: 1, recipients: [user] });
  post(channel, user, `Hi from ${user.global_name}`, HISTORY_START + n * 1000);
}

privates.set(DM_BOB, { type: 1, recipients: [users.bob] });
privates.set(WEEKEND, { type: 3, recipients: [users.bob, users.carol], name: "Weekend plans" });
const DM_START = HISTORY_START + 86_400_000;
const hike = post(WEEKEND, users.carol, "Hike on Saturday?", DM_START);
post(WEEKEND, users.bob, "I'm in", DM_START + 60_000);
const tripNotes = post(DM_BOB, users.bob, "Did you see the trip notes?", DM_START + 120_000);
// Pinned messages by channel, the latest pinned first.
const pins = new Map<string, { message: Message; at: number }[]>([
  [GENERAL, [{ message: welcome, at: HISTORY_START + 200_000 }]],
  [DM_BOB, [{ message: tripNotes, at: DM_START + 130_000 }]],
  [WEEKEND, [{ message: hike, at: DM_START + 10_000 }]],
]);
/** What a search's query string asks of a message, as Discord's search
 *  takes it: `content`, and each of `author_id`, `mentions`, `has`,
 *  `author_type`, `link_hostname`, `attachment_extension` and
 *  `attachment_filename` repeated for several, a `has` or `author_type`
 *  with a leading `-` asking for messages without it, `min_id`, `max_id`
 *  and `pinned`. */
function searchFilter(url: URL): (message: Message) => boolean {
  const params = url.searchParams;
  const content = (params.get("content") ?? "").toLowerCase();
  const authors = params.getAll("author_id");
  const mentioned = params.getAll("mentions");
  const has = params.getAll("has");
  const authorTypes = params.getAll("author_type");
  const hosts = params.getAll("link_hostname").map((host) => host.toLowerCase());
  const extensions = params.getAll("attachment_extension").map((extension) => extension.toLowerCase());
  const filenames = params.getAll("attachment_filename").map((name) => name.toLowerCase());
  const min = params.get("min_id");
  const max = params.get("max_id");
  const pinned = params.get("pinned");
  // The fake has no webhooks' messages.
  const authorType = (message: Message) => (message.author.bot ? "bot" : "user");
  const linksTo = (message: Message, host: string) =>
    [...message.content.matchAll(/https?:\/\/([^\/\s]+)/g)].some(([, found]) => {
      const name = found!.toLowerCase();
      return name === host || name.endsWith(`.${host}`);
    });
  const asks = (values: string[], holds: (value: string) => boolean) =>
    values.filter((value) => !value.startsWith("-")).every(holds) &&
    values.filter((value) => value.startsWith("-")).every((value) => !holds(value.slice(1)));
  const carries = (message: Message, what: string) => {
    const types = message.files.map((file) => file.contentType);
    switch (what) {
      case "image": return types.some((type) => type.startsWith("image/"));
      case "video": return types.some((type) => type.startsWith("video/"));
      case "sound": return types.some((type) => type.startsWith("audio/"));
      case "file": return message.files.length > 0;
      case "embed": return (message.embeds?.("").length ?? 0) > 0;
      case "link": return /https?:\/\//.test(message.content);
      case "sticker": return (message.stickers?.length ?? 0) > 0;
      case "poll": return !!message.poll;
      default: return false;
    }
  };
  return (message) =>
    message.content.toLowerCase().includes(content) &&
    (!authors.length || authors.includes(message.author.id)) &&
    mentioned.every((id) => message.content.includes(`<@${id}>`)) &&
    asks(has, (what) => carries(message, what)) &&
    (!authorTypes.filter((type) => !type.startsWith("-")).length ||
      authorTypes.includes(authorType(message))) &&
    !authorTypes.includes(`-${authorType(message)}`) &&
    hosts.every((host) => linksTo(message, host)) &&
    extensions.every((extension) => message.files.some((file) => file.filename.toLowerCase().endsWith(`.${extension}`))) &&
    filenames.every((name) => message.files.some((file) => file.filename.toLowerCase().includes(name))) &&
    (!min || BigInt(message.id) > BigInt(min)) &&
    (!max || BigInt(message.id) < BigInt(max)) &&
    (pinned === null || (pins.get(message.channel)?.some((pin) => pin.message.id === message.id) ?? false) === (pinned === "true"));
}
// DMs and servers searched once, which Discord has indexed.
const indexed = new Set<string>();
/** Each message search's query string, as GET /_control/searches lists them. */
const searches: string[] = [];
/** Discord's answer while it indexes what's searched: 202, with the
 *  Retry-After its client reads. */
const stillIndexing = () =>
  Response.json(
    { message: "Index not yet available. Try again later", code: 110000, documents_indexed: 0, retry_after: 1 },
    { status: 202, headers: { "Retry-After": "1" } },
  );
/** A search's page of what it found, newest first unless it asks for the
 *  oldest; by relevance the fake keeps the newest first. */
function searchPage(url: URL, found: Message[], wire: (message: Message) => unknown) {
  if (url.searchParams.get("sort_by") === "timestamp" && url.searchParams.get("sort_order") === "asc") found.reverse();
  const offset = Number(url.searchParams.get("offset") ?? 0);
  const page = found.slice(offset, offset + 25);
  return json({
    analytics_id: "fake",
    doing_deep_historical_index: false,
    total_results: found.length,
    messages: page.map((message) => [wire(message)]),
    // The threads the page's messages are in, as Discord sends them.
    threads: [...new Set(page.map((message) => message.channel))]
      .flatMap((id) => (threads.has(id) ? [wireThread(threads.get(id)!)] : [])),
  });
}
const readBob = post(DM_BOB, users.alice, "Yes, bringing snacks", DM_START + 180_000);
post(DM_BOB, users.bob, "Great", DM_START + 240_000);
post(DM_BOB, users.bob, "See you at nine", DM_START + 300_000);
privates.set(REQUEST_ERIN, { type: 1, recipients: [strangers.erin!], request: true });
privates.set(SPAM_FRANK, { type: 1, recipients: [strangers.frank!], request: true, spam: true });
post(SPAM_FRANK, strangers.frank!, "Claim your free Nitro at nitro-gift.example", DM_START + 360_000);
post(REQUEST_ERIN, strangers.erin!, "Hi Alice, Bob gave me your name. Can I ask about the trip?", DM_START + 420_000);

// --- Threads ----------------------------------------------------------------

// Threads of "Server" by id, each with its messages in `messages`. One
// started from a message has that message's id.
type Thread = {
  id: string; parent: string; name: string; owner: User; type: 10 | 11 | 12;
  archived: boolean; locked: boolean; created: number;
  /** Minutes of quiet that archive it, and when it was last archived or
   *  opened again, in Unix milliseconds. */
  autoArchive: number; archiveChanged: number;
  /** Who is in it, and since when, in Unix milliseconds. */
  members: Map<string, number>;
  /** A forum post's tags, by id, and whether it's pinned to the top. */
  tags?: string[]; pinned?: boolean;
  /** Alice's own settings in it, as PATCH .../thread-members/@me/settings
   *  sets them: her thread member flags, mute and mute config. */
  aliceFlags?: number; aliceMuted?: boolean; aliceMuteConfig?: unknown;
};
const threads = new Map<string, Thread>();

/** Alice's thread member, as a thread she's in carries it. */
function wireThreadMember(thread: Thread) {
  return {
    id: thread.id, user_id: ALICE, join_timestamp: iso(thread.members.get(ALICE)!), flags: thread.aliceFlags ?? 1,
    muted: thread.aliceMuted ?? false, mute_config: thread.aliceMuteConfig ?? null,
  };
}

/** A thread's channel object, with Alice's member when she's in it. */
function wireThread(thread: Thread) {
  const list = messages.get(thread.id)!;
  // Discord doesn't count a thread's first message: the one it was started
  // from, or a forum post's own, whose id is the post's.
  const count = list.filter((message) => message.type !== 21 && message.id !== thread.id).length;
  return {
    id: thread.id, type: thread.type, guild_id: GUILD, parent_id: thread.parent, owner_id: thread.owner.id,
    name: thread.name, flags: thread.pinned ? 1 << 1 : 0, rate_limit_per_user: 0,
    ...(thread.parent === FORUM ? { applied_tags: thread.tags ?? [] } : {}),
    last_message_id: list.at(-1)?.id ?? null,
    message_count: count, total_message_sent: count, member_count: thread.members.size,
    member_ids_preview: [...thread.members.keys()].slice(0, 5),
    thread_metadata: {
      archived: thread.archived, auto_archive_duration: thread.autoArchive, archive_timestamp: iso(thread.archiveChanged),
      locked: thread.locked, create_timestamp: iso(thread.created),
    },
    ...(thread.members.has(ALICE) ? { member: wireThreadMember(thread) } : {}),
  };
}

/** Makes a thread, in #general unless it says otherwise. */
function makeThread(
  id: string, name: string, owner: User, created: number, members: string[], extra: Partial<Thread> = {},
): Thread {
  const thread: Thread = {
    id, parent: GENERAL, name, owner, type: 11, archived: false, locked: false, created,
    autoArchive: 4320, archiveChanged: created,
    members: new Map(members.map((user) => [user, created])),
    ...extra,
  };
  threads.set(id, thread);
  messages.set(id, []);
  return thread;
}

/** Adds Alice to a thread she writes in, as Discord does, telling her. */
function joinThread(thread: Thread) {
  if (thread.members.has(ALICE)) return;
  thread.members.set(ALICE, Date.now());
  dispatch("THREAD_MEMBERS_UPDATE", {
    id: thread.id, guild_id: GUILD, member_count: thread.members.size,
    added_members: [{ ...wireThreadMember(thread), member: member(users.alice), presence: null }],
    removed_member_ids: [],
  });
  dispatch("THREAD_CREATE", { ...wireThread(thread), newly_created: false });
}

/** Takes Alice out of a thread, telling her, as Discord does. */
function leaveThread(thread: Thread) {
  if (!thread.members.delete(ALICE)) return;
  dispatch("THREAD_MEMBERS_UPDATE", {
    id: thread.id, guild_id: GUILD, member_count: thread.members.size,
    added_members: [], removed_member_ids: [ALICE],
  });
}

// "Plans", from Bob's welcome: its first message points back at it.
// It was opened again as the fake started, so it lists under #general for
// its three days, as a thread this quiet otherwise wouldn't.
const plans = makeThread(welcome.id, "Plans", users.bob, HISTORY_START + 20_000, [users.bob.id, users.carol.id, ALICE], { archiveChanged: Date.now() });
post(plans.id, users.bob, "", HISTORY_START + 20_000, { type: 21, starter: welcome.id });
post(plans.id, users.bob, "Saturday works for me", HISTORY_START + 40_000);
const plansRead = post(plans.id, users.carol, "Count me in", HISTORY_START + 50_000);

// "Book club", Carol's, which Alice isn't in, is one of #general's other
// active threads; "Surprise for Bob" is private, and hidden from her.
const bookClub = makeThread(nextId(HISTORY_START + 60_000), "Book club", users.carol, HISTORY_START + 60_000, [users.carol.id, users.bob.id]);
post(bookClub.id, users.carol, "First up: Piranesi", HISTORY_START + 61_000);
post(bookClub.id, users.bob, "Chapter 3 by Friday?", HISTORY_START + 62_000);
const surprise = makeThread(nextId(HISTORY_START + 63_000), "Surprise for Bob", users.carol, HISTORY_START + 63_000, [users.carol.id, users.dave.id], { type: 12 });
post(surprise.id, users.carol, "Cake or pie?", HISTORY_START + 64_000);
// #general's older threads, archived, one a day back from the fixture's
// start, more than a page of them: Alice is in every fourth.
const OLD_TOPICS = ["Game night", "Movie picks", "Lunch spots", "Bug hunt", "Road trip", "Playlist"];
for (let index = 0; index < 30; index++) {
  const created = HISTORY_START - (index + 1) * 86_400_000;
  const owner = [users.bob, users.carol, users.dave][index % 3]!;
  const members = index % 4 === 0 ? [owner.id, ALICE] : [owner.id];
  const thread = makeThread(snowflake(created, 900), `${OLD_TOPICS[index % OLD_TOPICS.length]} ${index + 1}`, owner, created, members, { archived: true });
  post(thread.id, owner, `Wrapping up ${thread.name}`, created + 3_600_000, { id: snowflake(created + 3_600_000, 901) });
}

// #ideas's tags, one moderated with a custom emoji.
const FORUM_TAGS = [
  { id: "1400000000000000140", name: "Feature", moderated: false, emoji_id: null, emoji_name: "🚀" },
  { id: "1400000000000000141", name: "Bug", moderated: false, emoji_id: null, emoji_name: "🐛" },
  { id: "1400000000000000142", name: "Question", moderated: false, emoji_id: null, emoji_name: "❓" },
  { id: "1400000000000000143", name: "Done", moderated: true, emoji_id: EMOJI_TALK, emoji_name: null },
];
const [FEATURE, BUG, QUESTION, DONE] = FORUM_TAGS.map((tag) => tag.id) as [string, string, string, string];

/** Whether #ideas requires a post to take a tag. */
let forumRequiresTag = false;

/** Starts a post in #ideas: a thread with its first message, whose id is
 *  the post's, as Discord makes one. */
function makePost(name: string, owner: User, created: number, content: string, extra: Partial<Thread> = {}, id = nextId(created)): Thread {
  const thread = makeThread(id, name, owner, created, [owner.id], { parent: FORUM, ...extra });
  post(id, owner, content, created, { id });
  return thread;
}

// #ideas's posts: Bob's welcome, pinned; Carol's, which Alice is in, with
// reactions and replies; Dave's, with a screenshot and two tags; Bob's
// newest, made after Alice last read the forum, which she never opened;
// and older, archived ones.
const forumWelcome = makePost("Welcome to #ideas", users.bob, HISTORY_START + 1_000, "Read the guidelines before posting.", { pinned: true });
const darkTheme = makePost("Dark theme for the sidebar", users.carol, HISTORY_START + 2_000, "The sidebar could follow the system theme.", { tags: [FEATURE] });
byId.get(darkTheme.id)!.reactions.push(
  { name: "👍", id: null, users: new Set([users.bob.id, users.dave.id, ALICE]) },
  { name: "talk", id: EMOJI_TALK, users: new Set([users.bob.id]) },
);
darkTheme.members.set(ALICE, HISTORY_START + 2_500);
post(darkTheme.id, users.bob, "Yes please", HISTORY_START + 3_000);
const darkThemeRead = post(darkTheme.id, users.dave, "Same", HISTORY_START + 4_000);
const screenshotDraw = (w: number, h: number) =>
  png(w, h, (x, y) => [40 + Math.floor((120 * x) / w), 60, 90 + Math.floor((100 * y) / h), 255]);
const gifCrash = makePost("Crash when pasting a GIF", users.dave, HISTORY_START + 5_000, "Pasting a GIF from the browser closes the app.", { tags: [BUG, QUESTION] });
byId.get(gifCrash.id)!.files.push(addFile({
  id: snowflake(HISTORY_START + 5_000, 7), channel: gifCrash.id, filename: "crash.png", contentType: "image/png",
  data: screenshotDraw(400, 300), width: 400, height: 300, draw: screenshotDraw,
}));
post(gifCrash.id, users.carol, "Can't reproduce on Linux", HISTORY_START + 6_000);
const shortcuts = makePost("Keyboard shortcut list?", users.bob, HISTORY_START + 7_000, "Is there a list of the shortcuts somewhere?", { tags: [QUESTION] });
for (let index = 0; index < 3; index++) {
  const created = HISTORY_START - (index + 1) * 86_400_000;
  // Dated ids, as the counter has moved past these days.
  makePost(`Old idea ${index + 1}`, users.carol, created, `Idea ${index + 1}, done long ago.`, { tags: [DONE, FEATURE], archived: true }, snowflake(created, 960));
}

/** Each POST /channels/{id}/post-data's ids, as GET /_control/post-data lists them. */
const postDataRequests: string[][] = [];

/** Whether Alice may see a thread: a private one only once she's in it. */
const visibleThread = (thread: Thread) => thread.type !== 12 || thread.members.has(ALICE);

/** When a thread was last active: its newest message, else its start. */
const threadActivity = (thread: Thread) => BigInt(messages.get(thread.id)!.at(-1)?.id ?? thread.id);

/** Each page of reactors asked for, as GET /_control/reactor-pages lists them:
 *  the message, the emoji and the query. */
const reactorPages: string[] = [];
/** Alice's votes, oldest first: the poll's message id and the answers. */
const pollVotes: string[] = [];
/** The polls Alice posted, as she sent them, as GET /_control/polls lists them. */
const polls: unknown[] = [];
/** The content of each message Alice sent read aloud, as GET /_control/tts lists them. */
const spokenAloud: string[] = [];
/** Each reaction a moderator removed, as GET /_control/reactor-removals lists
 *  them: the message, the emoji and the user. */
const reactorRemovals: string[] = [];
/** Each super reaction Alice adds or takes back, as GET
 *  /_control/burst-reactions lists them: "add" or "remove", the message and
 *  the emoji. */
const burstReactions: string[] = [];
/** Each clearing of a message's reactions, as GET /_control/reaction-clears
 *  lists them: the message and the emoji, or "all". */
const reactionClears: string[] = [];
/** Each PATCH of a message's flags alone, as GET /_control/flag-edits lists
 *  them: the message and its flags then. */
const flagEdits: string[] = [];
/** Each search of a channel's threads, as GET /_control/thread-searches lists them. */
const threadSearches: string[] = [];
/** Each time Alice joined or left a thread, as GET /_control/thread-members
 *  lists them: the method, then the `location` Discord's client sends. */
const threadMemberRequests: string[] = [];
/** Each set of tags Alice gave #ideas, as GET /_control/forum-tags lists them. */
const forumTagEdits: unknown[] = [];
/** Each change Alice made to her settings in a thread, as GET
 *  /_control/thread-settings lists them: the thread and the body sent. */
const threadSettings: Record<string, unknown>[] = [];
/** Each PATCH /channels/{id} of a thread's `archived` and `locked`, as GET
 *  /_control/thread-states lists them: the thread and the body sent. */
const threadStates: Record<string, unknown>[] = [];
/** Each file an edit added to a message, as "message filename", which GET
 *  /_control/edit-uploads lists. */
const editUploads: string[] = [];
/** Each thread Alice started: the channel, the message, if any, and the body
 *  she sent, as GET /_control/thread-creates lists them. */
const threadCreates: Record<string, unknown>[] = [];

/** Discord's answer to a thread name that's empty or longer than 100. */
/** A message's `attachments` as the files uploaded for them, which leave
 *  the uploads; undefined if one wasn't uploaded. */
function takeUploads(attachments: any[] | undefined, channel: string): File[] | undefined {
  const named = (attachments ?? []).map((attachment) => attachment.uploaded_filename);
  if (named.some((name) => !uploads.get(name)?.data)) return undefined;
  return named.map((name, at) => {
    const upload = uploads.get(name)!;
    uploads.delete(name);
    const description = attachments?.[at]?.description;
    return addFile({
      id: nextId(Date.now()),
      channel,
      filename: upload.filename,
      contentType: contentType(upload.filename),
      data: upload.data!,
      ...imageSize(upload.data!),
      ...(typeof description === "string" && description ? { description } : {}),
    });
  });
}

function threadNameError(name: unknown): Response | undefined {
  const length = typeof name === "string" ? [...name.trim()].length : 0;
  if (length >= 1 && length <= 100) return undefined;
  return json({
    message: "Invalid Form Body", code: 50035,
    errors: { name: { _errors: [{ code: "BASE_TYPE_BAD_LENGTH", message: "Must be between 1 and 100 in length." }] } },
  }, 400);
}

/** Tells Alice of a thread she started: THREAD_CREATE, then her joining it. */
function announceThread(thread: Thread) {
  const { member: _member, ...wire } = wireThread(thread) as Record<string, unknown>;
  dispatch("THREAD_CREATE", { ...wire, newly_created: true });
  dispatch("THREAD_MEMBERS_UPDATE", {
    id: thread.id, guild_id: GUILD, member_count: thread.members.size,
    member_ids_preview: [...thread.members.keys()].slice(0, 5),
    added_members: [{ ...wireThreadMember(thread), member: member(users.alice), presence: null }],
    removed_member_ids: [],
  });
}

/** A notice in a thread's channel that it started, as type 18. */
function noticeThread(thread: Thread, origin: string) {
  const notice = post(thread.parent, users.alice, thread.name, Date.now(), { type: 18, notice: thread.id });
  dispatch("MESSAGE_CREATE", dispatched(notice, origin));
}

// Alice has read all but the last `--unread` messages of the fixture, and Bob's
// last two in their DM, which count as mentions as in Discord.
const general = messages.get(GENERAL)!;
const readStates = new Map<string, { last: string; mentions: number }>([
  [GENERAL, { last: general[Math.max(0, general.length - 1 - Number(args.unread))]!.id, mentions: 0 }],
  [DM_BOB, { last: readBob.id, mentions: 2 }],
  [plans.id, { last: plansRead.id, mentions: 0 }],
  // Alice read #ideas before Bob's newest post, and Carol's post she's in.
  [FORUM, { last: gifCrash.id, mentions: 0 }],
  [darkTheme.id, { last: darkThemeRead.id, mentions: 0 }],
  [REQUEST_ERIN, { last: readBob.id, mentions: 1 }],
  [SPAM_FRANK, { last: readBob.id, mentions: 1 }],
]);

// --- Voice ------------------------------------------------------------------

// Bob shares his screen with Go Live.
// A voice state's guild is null in a DM or group DM call.
// `mute` and `deaf` are the server's, which a moderator sets.
type VoiceState = {
  guild: string | null; channel: string; self_mute: boolean; self_deaf: boolean; session: string; self_stream?: boolean; self_video?: boolean;
  mute?: boolean; deaf?: boolean;
  /** On a stage: in its audience, and when they asked to speak. */
  suppress?: boolean; request?: string | null;
};
/** The session of Alice's other client, such as her phone. */
const OTHER_CLIENT = "voice-alice-phone";
const startingVoice = (): [string, VoiceState][] => [
  [users.bob.id, { guild: GUILD, channel: LOUNGE, self_mute: false, self_deaf: false, session: "voice-bob", self_stream: true }],
  [users.carol.id, { guild: GUILD, channel: LOUNGE, self_mute: true, self_deaf: false, session: "voice-carol" }],
  [users.dave.id, { guild: GUILD, channel: LOUNGE, self_mute: true, self_deaf: true, session: "voice-dave" }],
];
const voice = new Map<string, VoiceState>(startingVoice());

/** When each busy server voice channel's session started, in Unix seconds,
 *  with its server; the Lounge's 47 minutes before the fake started. */
const voiceStarted = new Map<string, { guild: string; at: number }>();
/** The servers op 43 asked about, for /_control/channel-info. */
const channelInfoRequests: string[] = [];
/** Each voice channel's status, by channel id, while it has one. */
const voiceStatuses = new Map<string, string>();
/** Each PUT /channels/{id}/voice-status, for /_control/voice-statuses. */
const voiceStatusSets: { channel: string; status: unknown }[] = [];

/** Starts the sessions of server voice channels someone is in now and ends
 *  those of channels nobody is, telling everyone with
 *  VOICE_CHANNEL_START_TIME_UPDATE; `at` is when a new one starts. */
function syncVoiceStarted(at = Math.floor(Date.now() / 1000), announce = true) {
  const busy = new Map<string, string>();
  for (const state of voice.values()) if (state.guild) busy.set(state.channel, state.guild);
  for (const [channel, started] of voiceStarted) {
    if (busy.has(channel)) continue;
    voiceStarted.delete(channel);
    if (announce) dispatch("VOICE_CHANNEL_START_TIME_UPDATE", { id: channel, guild_id: started.guild, voice_start_time: null });
  }
  for (const [channel, guild] of busy) {
    if (voiceStarted.has(channel)) continue;
    voiceStarted.set(channel, { guild, at });
    if (announce) dispatch("VOICE_CHANNEL_START_TIME_UPDATE", { id: channel, guild_id: guild, voice_start_time: at });
  }
}
syncVoiceStarted(Math.floor(Date.now() / 1000) - 47 * 60, false);

// Go Live streams by stream key; Bob's is running from the start. A DM
// call's streams are keyed `call:{channel}:{user}`.
/** `decodes`: the video codecs each viewer's client decodes, for those that
 * don't decode them all. */
type Stream = { viewers: Set<string>; paused: boolean; decodes?: Map<string, string[]> };
const streamKey = (guild: string | null, channel: string, user: string) =>
  guild ? `guild:${guild}:${channel}:${user}` : `call:${channel}:${user}`;
/** The channel and streamer a stream key names. */
/** The gateway sessions every watched stream is refused to. */
const staleSessions = new Set<string>();
/** Each stream asked to be watched, and the session that asked. */
const watchAsks: { key: string; session: string }[] = [];

function streamOf(key: string): { channel?: string; user?: string } {
  const parts = key.split(":");
  return parts[0] === "call" ? { channel: parts[1], user: parts[2] } : { channel: parts[2], user: parts[3] };
}
const streams = new Map<string, Stream>([[streamKey(GUILD, LOUNGE, users.bob.id), { viewers: new Set(), paused: false }]]);

function wireStream(key: string, stream: Stream) {
  return { stream_key: key, rtc_server_id: "fake-rtc", region: "fake", viewer_ids: [...stream.viewers], paused: stream.paused };
}

/** A voice state; one that left says where it was in `left`. */
function wireVoiceState(userId: string, state: VoiceState | undefined, left: string | null = GUILD) {
  return {
    guild_id: state ? state.guild : left,
    channel_id: state?.channel ?? null,
    user_id: userId,
    session_id: state?.session ?? "voice-left",
    self_mute: state?.self_mute ?? false,
    self_deaf: state?.self_deaf ?? false,
    self_video: state?.self_video ?? false,
    self_stream: state?.self_stream ?? false,
    mute: state?.mute ?? false,
    deaf: state?.deaf ?? false,
    suppress: state?.suppress ?? false,
    request_to_speak_timestamp: state?.request ?? null,
  };
}

// --- Gateway ----------------------------------------------------------------

type SocketData = {
  sequence: number;
  identified: boolean;
  session: string;
  origin: string;
  voice?: boolean;
  /** The token a voice connection identified with. */
  voiceToken?: string;
  /** A stream connection: its key, from the token it identified with. */
  stream?: string;
  ssrc?: number;
  /** A viewer's stream, which starts once it asks for video with op 15. */
  waiting?: { key: Buffer; ssrc: number };
  /** A call connection's transport key, once it selected the protocol. */
  callKey?: Buffer;
  /** The cameras on in this call, by who films, as op 12 announced them. */
  cameras?: Set<string>;
  /** The member list this session subscribed to last in each server, by its id. */
  listings?: Map<string, string>;
  /** Its server's active threads were synced, as a subscription with
   *  `threads` does once. */
  threadsSynced?: boolean;
  /** The gateway's zlib-stream compression was asked for; its header went
   *  once `zlibStarted`. */
  zlib?: boolean;
  zlibStarted?: boolean;
  /** The gateway's zstd-stream compression, as Discord's desktop client
   *  asks for it; the frame's header went once `zstdStarted`. */
  zstd?: boolean;
  zstdStarted?: boolean;
  /** A remote login: the client's key, the nonce it must prove, and the code. */
  remoteAuth?: { key?: CryptoKey; spki?: Buffer; nonce?: Uint8Array; fingerprint?: string; scanned?: boolean; timer?: Timer };
  /** Bot Accounts: the session identified as a bot. */
  bot?: boolean;
};
type Socket = ServerWebSocket<SocketData>;
const sockets = new Set<Socket>();
let sessions = 0;
/** Sessions whose connection dropped, with the events they missed, until
 *  they resume. A close with 1000 or 1001 ends the session instead. */
const parked = new Map<string, { sequence: number; missed: { name: string; data: unknown }[] }>();
/** How long history and media take to answer, set by POST /_control/slow. */
let slowMs = 0;
/** The texts of POST /_control/send-break: how many more sends of each
 *  break, and how many came. */
const sendBreaks = new Map<string, { left: number; tries: number }>();
/** How long Discord knows a message by its nonce. */
const NONCE_KEPT_MS = 2 * 60_000;
/** #general's topic, which POST /_control/topic changes; an empty body
 *  takes it away. */
let generalTopic: string | null =
  `Co-op nights, plans and links. Ask <@${users.bob.id}> to join, keep <#${GENERAL}> on topic, and read the **house rules** at https://example.com/rules first.`;
/** How often clients asked for a member list, for GET /_control/list-requests. */
let listRequests = 0;
/** How often clients identified and resumed, for GET /_control/sessions. */
const sessionCounts = { identifies: 0, resumes: 0 };

function send(ws: Socket, op: number, d: unknown, t: string | null = null) {
  const s = op === 0 ? ++ws.data.sequence : null;
  sendGateway(ws, JSON.stringify({ op, d, s, t }));
}

/** Sends a gateway payload, in the connection's zlib stream when it asked for
 *  one. The fake stores rather than compresses, which is still a valid zlib
 *  stream: a stored block for each 64 KiB, then the empty stored block that
 *  is a sync flush. A payload over 64 KiB goes in two messages, as
 *  Discord's large ones may. */
function sendGateway(ws: Socket, payload: string) {
  if (ws.data.zstd) {
    sendZstd(ws, payload);
    return;
  }
  if (!ws.data.zlib) {
    ws.send(payload);
    return;
  }
  const data = Buffer.from(payload);
  const parts: Buffer[] = [];
  if (!ws.data.zlibStarted) {
    ws.data.zlibStarted = true;
    parts.push(Buffer.from([0x78, 0x01]));
  }
  for (let at = 0; at < data.length; at += 0xffff) {
    const block = data.subarray(at, at + 0xffff);
    const header = Buffer.alloc(5);
    header.writeUInt16LE(block.length, 1);
    header.writeUInt16LE(~block.length & 0xffff, 3);
    parts.push(header, block);
  }
  parts.push(Buffer.from([0x00, 0x00, 0x00, 0xff, 0xff]));
  const message = Buffer.concat(parts);
  if (message.length <= 0x10000) {
    ws.send(message);
    return;
  }
  ws.send(message.subarray(0, 0x10000));
  ws.send(message.subarray(0x10000));
}

/** Sends a gateway payload in the connection's zstd stream. As with zlib, the
 *  fake stores rather than compresses: one frame for the whole connection,
 *  never ended, its header (no content size, a 128 KiB window) first, then
 *  a raw block for each 128 KiB of each payload, which a decoder hands on
 *  as soon as it has it, as Discord's flushed stream is. */
function sendZstd(ws: Socket, payload: string) {
  const data = Buffer.from(payload);
  const parts: Buffer[] = [];
  if (!ws.data.zstdStarted) {
    ws.data.zstdStarted = true;
    // Magic number, a descriptor with no flags, the window: 2^(10 + 7).
    parts.push(Buffer.from([0x28, 0xb5, 0x2f, 0xfd, 0x00, 0x38]));
  }
  const most = 0x20000;
  for (let at = 0; at < data.length; at += most) {
    const block = data.subarray(at, at + most);
    // Not the last block, raw (type 0), its size in the upper 21 bits.
    const header = block.length << 3;
    parts.push(Buffer.from([header & 0xff, (header >> 8) & 0xff, (header >> 16) & 0xff]), block);
  }
  ws.send(Buffer.concat(parts));
}

function dispatch(name: string, data: unknown) {
  for (const ws of sockets) if (ws.data.identified) send(ws, 0, data, name);
  for (const session of parked.values()) session.missed.push({ name, data });
  // Each move in voice may start or end a channel's session.
  if (name === "VOICE_STATE_UPDATE" || name === "VOICE_STATE_UPDATE_BATCH") syncVoiceStarted();
}

/** A role of "Server" as Discord sends it. */
function serverRole(id: string, name: string, permissions: number, position: number, color = 0, hoist = false, mentionable = false) {
  return {
    id, name, permissions: String(permissions), position, color, hoist, managed: false, mentionable, flags: 0,
    colors: { primary_color: color, secondary_color: null as number | null, tertiary_color: null as number | null },
    icon: null as string | null, unicode_emoji: null as string | null, description: null as string | null,
  };
}

// "Server"'s roles, which Roles in its settings changes as Discord's client
// does: POST /guilds/{id}/roles makes one at position 1, PATCH
// /guilds/{id}/roles moves them, PATCH and DELETE .../roles/{role} change
// and delete one, GET .../roles/member-counts and .../roles/{role}/member-ids
// list who holds them, and PATCH .../roles/{role}/members gives one to
// several members. Each takes Manage Roles and a role below Alice's
// highest, and grants only what Alice holds, as Discord checks them, and
// sends GUILD_ROLE_CREATE, GUILD_ROLE_UPDATE or GUILD_ROLE_DELETE. POST
// /_control/roles-reset puts them back. GET and PUT
// .../roles/{role}/connections/configuration read and set a role's Linked
// Roles requirements, groups of requirements (Crew asks for a Twitch
// account 30 days old), with Manage Roles, PUT below Alice's highest.
const ROLE_CONNECTIONS = (): Map<string, unknown[][]> => new Map([
  [CREW, [[{ connection_type: "twitch", connection_metadata_field: "account_age", operator: 2, value: "30", application_id: null }]]],
]);
const roleConnections = ROLE_CONNECTIONS();
const SERVER_ROLES = () => [
  serverRole(GUILD, "@everyone", EVERYONE, 0),
  serverRole(MODS, "Mods", bit(13), 1, 3447003, true, true),
  serverRole(BOTS, "Bots", 0, 2),
  // Crew may manage channels, the server, webhooks and pin messages, and
  // add emoji and stickers.
  serverRole(CREW, "Crew", bit(4) + bit(5) + bit(29) + bit(51) + bit(43), 3),
  serverRole(STAFF, "Staff", MODERATION, 4),
  serverRole(LEADS, "Leads", 0, 5),
];
const serverRoles = SERVER_ROLES();
let madeRoles = 0;

/** The highest position of a member's roles; the owner is above all. */
function rank(user: string): number {
  if (user === serverSettings.owner) return Infinity;
  const positions = (memberRoles.get(user) ?? []).map((id) => serverRoles.find((role) => role.id === id)?.position ?? 0);
  return Math.max(0, ...positions);
}

/** A member's permissions in "Server", as a BigInt: everything for the owner and administrators,
 * and only viewing channels and reading their history for others while timed out. */
function serverPermissions(user: string): bigint {
  const all = (1n << 53n) - 1n;
  if (user === serverSettings.owner) return all;
  let held = BigInt(EVERYONE);
  for (const id of memberRoles.get(user) ?? []) held |= BigInt(serverRoles.find((role) => role.id === id)?.permissions ?? "0");
  if (held & (1n << 3n)) return all;
  const until = timeouts.get(user);
  return until !== undefined && Date.parse(until) > Date.now() ? held & BigInt(bit(10) + bit(16)) : held;
}

/** Whether Alice may do what `permission`, a bit number, allows to `user`: she holds it and outranks them. */
function aliceMay(permission: number, user?: string): boolean {
  const holds = (serverPermissions(ALICE) & (1n << BigInt(permission))) !== 0n;
  return holds && (user === undefined || (user !== ALICE && rank(ALICE) > rank(user)));
}

/** A channel's or category's change to the permissions of a role (type 0) or member (1). */
type Overwrite = { id: string; type: number; allow: string; deny: string };

/** Alice's permissions in a channel or category of "Server": the server's, then its
 * overwrites for @everyone, her roles and her, as Discord works them out. */
function alicePermissionsIn(channel: { permission_overwrites: unknown[] }): bigint {
  let held = serverPermissions(ALICE);
  if (held === (1n << 53n) - 1n) return held;
  const overwrites = channel.permission_overwrites as Overwrite[];
  const apply = (allow: bigint, deny: bigint) => {
    held = (held & ~deny) | allow;
  };
  const everyone = overwrites.find((overwrite) => overwrite.type === 0 && overwrite.id === GUILD);
  if (everyone) apply(BigInt(everyone.allow), BigInt(everyone.deny));
  const mine = memberRoles.get(ALICE) ?? [];
  let [allow, deny] = [0n, 0n];
  for (const overwrite of overwrites) {
    if (overwrite.type === 0 && mine.includes(overwrite.id)) {
      allow |= BigInt(overwrite.allow);
      deny |= BigInt(overwrite.deny);
    }
  }
  apply(allow, deny);
  const hers = overwrites.find((overwrite) => overwrite.type === 1 && overwrite.id === ALICE);
  if (hers) apply(BigInt(hers.allow), BigInt(hers.deny));
  return held;
}

/** Whether Alice may set `overwrites` on a channel: Manage Roles there, and only bits she
 * holds in the server, unless an overwrite there gives her Manage Roles, as Discord checks. */
function mayOverwrite(channel: { permission_overwrites: unknown[] }, overwrites: Overwrite[]): boolean {
  const manageRoles = 1n << 28n;
  if ((alicePermissionsIn(channel) & manageRoles) === 0n) return false;
  const held = serverPermissions(ALICE);
  const mine = memberRoles.get(ALICE) ?? [];
  const granted = (channel.permission_overwrites as Overwrite[]).some((overwrite) =>
    (BigInt(overwrite.allow) & manageRoles) !== 0n &&
    (overwrite.type === 1 ? overwrite.id === ALICE : overwrite.id === GUILD || mine.includes(overwrite.id)));
  const bits = overwrites.reduce((sum, overwrite) => sum | BigInt(overwrite.allow) | BigInt(overwrite.deny), 0n);
  return granted || (held & bits) === bits;
}

/** An overwrite from a request's body, as Discord keeps it. */
function overwriteOf(body: any, id = String(body?.id)): Overwrite {
  const bits = (value: unknown) => String(BigInt(typeof value === "string" || typeof value === "number" ? value : 0));
  return { id, type: Number(body?.type) === 1 ? 1 : 0, allow: bits(body?.allow), deny: bits(body?.deny) };
}

/** A channel of "Server" as Discord sends it. */
function guildChannel(id: string, name: string, type: number, position: number, parent: string | null, guild = GUILD) {
  return {
    id,
    type,
    name,
    position,
    parent_id: parent,
    guild_id: guild,
    flags: 0,
    permission_overwrites: [] as unknown[],
    ...(type === 0
      ? { topic: (id === GENERAL ? generalTopic : null) as string | null, nsfw: false, rate_limit_per_user: 0, last_message_id: messages.get(id)?.at(-1)?.id ?? null }
      : {}),
    ...(type === 2 ? { bitrate: 64000, user_limit: 0, rtc_region: null, last_message_id: null } : {}),
    ...(type === 15 ? forumFields() : {}),
  };
}

/** What #ideas has as a forum, as Discord gives a forum channel. */
function forumFields() {
  const posts = [...threads.values()].filter((thread) => thread.parent === FORUM);
  return {
    // REQUIRE_TAG, as /_control/forum-require-tag sets it.
    flags: forumRequiresTag ? 16 : 0,
    topic: "One idea per post. Search before posting." as string | null,
    nsfw: false, rate_limit_per_user: 0, default_thread_rate_limit_per_user: 0,
    // A forum's newest message is its newest post.
    last_message_id: posts.map((thread) => thread.id).sort((a, b) => (BigInt(a) > BigInt(b) ? 1 : -1)).at(-1) ?? null,
    available_tags: FORUM_TAGS,
    default_reaction_emoji: { emoji_id: null, emoji_name: "👍" },
    default_sort_order: null, default_forum_layout: 1, default_tag_setting: "match_some",
    default_auto_archive_duration: 4320, template: "",
  };
}
type GuildChannel = ReturnType<typeof guildChannel>;

// Channels and categories of "Server" made, changed and deleted through the
// API: POST /guilds/{id}/channels, PATCH and DELETE /channels/{id}.
const madeChannels = new Map<string, GuildChannel>();
const channelEdits = new Map<string, Partial<GuildChannel>>();
const deletedChannels = new Set<string>();
// Each body of PATCH /guilds/{id}/channels, for GET /_control/channel-moves.
const channelMoves: unknown[] = [];
// The messages published, and the announcement channels followed, for GET
// /_control/crossposts and /_control/followers.
const crossposts: string[] = [];
const followed: { channel: string; webhook_channel_id: string }[] = [];

// Each PUT and DELETE on /users/@me/relationships/{id}, with the type its
// body gave and the location its X-Context-Properties named, for GET
// /_control/relationship-changes.
const relationshipChanges: { method: string; user: string; type: number | null; location: string }[] = [];

// Each group DM Alice left, with the `silent` query DELETE /channels/{id}
// sent, or null, or "bulk" for POST /users/@me/channels/bulk-leave, for GET
// /_control/group-leaves.
const groupLeaves: { channel: string; silent: string | null }[] = [];

// Each login another device's QR code started that Alice's client looked
// up by its fingerprint, with how it was answered, for GET
// /_control/remote-logins.
const loginApprovals: { fingerprint: string; handshake: string; answer: "finished" | "cancelled" | null; temporary: unknown }[] = [];

// Whether Alice left "Server"; see DELETE /users/@me/guilds/{id}.
let leftServer = false;

/** Brings Alice back into "Server", with its GUILD_CREATE. */
function rejoin() {
  leftServer = false;
  dispatch("GUILD_CREATE", {
    ...guild(),
    joined_at: new Date().toISOString(),
    members: [member(users.alice)],
    voice_states: [],
    presences: [],
    threads: [],
    stage_instances: [],
    guild_scheduled_events: [],
  });
}

/** "Server"'s channels as they are now. */
function guildChannels(): GuildChannel[] {
  const channel = guildChannel;
  return [
    channel(CATEGORY, "Channels", 4, 0, null),
    channel(GENERAL, "general", 0, 0, CATEGORY),
    channel(FORUM, "ideas", 15, 1, CATEGORY),
    channel(LOUNGE, "Lounge", 2, 1, CATEGORY),
    channel(CREATE_ROOM, "Create Room", 2, 2, CATEGORY),
    ...(roomMade ? [channel(ALICES_ROOM, "Alice's room", 2, 3, CATEGORY)] : []),
    ...(voiceCrowd.length ? [channel(CROWD, "Crowd", 2, 5, CATEGORY), channel(HALL, "Hall", 2, 6, CATEGORY)] : []),
    ...(stageMade ? [channel(TOWN_HALL, "Town Hall", 13, 4, CATEGORY)] : []),
    ...rooms.map((id, n) => channel(id, `room-${n + 1}`, 0, 2 + n, CATEGORY)),
    ...madeChannels.values(),
  ]
    .filter((channel) => !deletedChannels.has(channel.id))
    .map((channel) => ({ ...channel, ...channelEdits.get(channel.id) }));
}

// Server Settings. GET /guilds/{id}/profile gives "Server"'s profile as
// Server Profile and the card of Bob's tag, "BOB", show it, with its tag and
// badge. PRIVATE_GUILD, a server Alice isn't in that shows its profile only
// to its members, answers 403 Missing Access, as Discord does, and any other
// server 404. PATCH changes its name, icon (a data URI, served back from the
// CDN as it came, or null), description, `brand_color_primary`, `traits`
// and `visibility`, as Manage Server allows, answering with the profile and GUILD_UPDATE; with
// GUILD_TAGS among its features, also its Server Tag: `tag` (2 to 4
// letters or numbers, or null to take it off), `badge` and its two
// `badge_color_*`, each change drawing a new `badge_hash`. GET
// /guilds/{id}/vanity-url gives its Custom Invite Link's code and uses
// with VANITY_URL, and PATCH sets `code` (2 to 25 letters, numbers and
// dashes; "server" is taken, code 50020) or takes it off with null,
// answering with uses 0 and GUILD_UPDATE, whose `vanity_url_code` has it.
// POST /_control/guild-reset puts "Server" back as it started.
// Two-factor authentication: POST /_control/mfa, with an optional JSON body
// {"methods": ["totp", ...], "code": "123456"}, has Discord hold back
// moderation (a member's PATCH, a kick, a ban, a role), channel changes and
// Server Settings' saves with 401 code 60003 and a ticket, as a server that
// requires 2FA for moderation does; `?off` stops it. POST /mfa/finish takes
// the code, "password" as the password, or "12345678" as a backup code, and
// answers with a token the request goes again with in
// X-Discord-MFA-Authorization; anything else is code 60008. POST
// /auth/mfa/sms/send answers with a hidden phone number. GET
// /_control/mfa lists the confirmations tried. POST /_control/guild sets
// the boost level and features, as `{"premium_tier": 2, "features":
// ["BANNER"]}`, the owner, as `{"owner": "<user id>"}`, and whether Alice
// has 2FA on, as `{"alice_mfa": true}`, which USER_UPDATE tells her.
// Safety Setup: PATCH /guilds/{id} takes `verification_level`, 0 to 4,
// and `explicit_content_filter`, 0 to 2, a Community server neither the
// lowest. POST /guilds/{id}/mfa `{"level": 1}` has moderators need 2FA,
// as /_control/mfa does, or 0 not; only the owner may, with 2FA on, and
// Discord asks her to confirm it. Activity Alerts: `safety_alerts_channel_id`,
// a text channel, and `features` with or without RAID_ALERTS_DISABLED,
// which turning them on refuses without a channel.
const SERVER_SETTINGS = {
  name: "Server",
  icon: "server1" as string | null,
  description: null as string | null,
  brand_color_primary: null as string | null,
  traits: [] as any[],
  visibility: 1,
  system_channel_id: GENERAL as string | null,
  system_channel_flags: 0,
  default_message_notifications: 1,
  afk_channel_id: null as string | null,
  afk_timeout: 300,
  // A moving banner and the boost progress bar at 31 boosts, which top its
  // channel list. Its level stays 0 until /_control/guild raises it, for
  // the tests of what each level unlocks.
  banner: "a_serverbanner" as string | null,
  splash: null as string | null,
  premium_progress_bar_enabled: true,
  premium_subscription_count: 31,
  premium_tier: 0,
  features: [] as string[],
  verification_level: 0,
  explicit_content_filter: 0,
  owner: users.bob.id,
  alice_mfa: false,
  invites_disabled_until: null as string | null,
  dms_disabled_until: null as string | null,
  safety_alerts_channel_id: null as string | null,
  // Official Messages' colour (`official_message_color`, 0 to 0xffffff), or
  // null for Discord's default.
  official_message_color: null as number | null,
  // Its content level (`owner_configured_content_level`): 3 for an
  // age-restricted server.
  owner_configured_content_level: 0,
  // The code PUT /guilds/{id}/pincode "emailed" last.
  pincode: null as string | null,
  // Community's: its rules and updates channels and primary language.
  rules_channel_id: null as string | null,
  public_updates_channel_id: null as string | null,
  preferred_locale: "en-US",
  // Its Custom Invite Link and how many joined by it.
  vanity_url_code: null as string | null,
  vanity_uses: 0,
  // Its Server Tag, the one Bob wears; see wireUser.
  tag: "BOB" as string | null,
  badge: 0,
  badge_color_primary: "#ff0000" as string | null,
  badge_color_secondary: "#800000" as string | null,
  badge_hash: "bobtag" as string | null,
};
const serverSettings = { ...SERVER_SETTINGS };

// "Server"'s Community pages and Server Template, each put back by
// /_control/guild-reset; see their routes.
const COMMUNITY_PAGES = () => ({
  widget: { enabled: false, channel_id: null as string | null },
  templates: [] as any[],
  welcome: { description: null as string | null, welcome_channels: [] as any[] },
  onboarding: { prompts: [] as any[], default_channel_ids: [] as string[], enabled: false, mode: 0 },
  // The form new members fill in, `member-verification`, none at first.
  memberForm: null as any,
  // The Server Guide, `new-member-welcome`, none until a test sets one.
  guide: null as any,
  // The tasks of it Alice did, by channel.
  guideDone: {} as Record<string, { completed: boolean }>,
});
let communityPages = COMMUNITY_PAGES();

// "Server"'s emoji and stickers, with who uploaded each: Bob's :talk: and
// :party: to begin with, and the pictures of those uploaded since.
type ServerEmoji = { id: string; name: string; animated: boolean; user: string };
type ServerSticker = { id: string; name: string; tags: string; description: string; format_type: number; user: string };
const SERVER_EMOJIS = (): ServerEmoji[] => [
  { id: EMOJI_TALK, name: "talk", animated: false, user: users.bob.id },
  { id: EMOJI_PARTY, name: "party", animated: true, user: users.bob.id },
];
/** "Server"'s own stickers, as its members' picker lists them. */
const SERVER_STICKERS = (): ServerSticker[] => [
  { id: STICKER_WAVE, name: "Wave", tags: "👋", description: "", format_type: 1, user: users.bob.id },
  { id: STICKER_BOUNCE, name: "Bounce", tags: "🏀", description: "", format_type: 4, user: users.bob.id },
  { id: STICKER_LOTTIE, name: "Lottie", tags: "✨", description: "", format_type: 3, user: users.bob.id },
];
const expressions = {
  emojis: SERVER_EMOJIS(),
  stickers: SERVER_STICKERS(),
  made: 0,
  pictures: new Map<string, { type: string; data: Uint8Array }>(),
};

// Discord's default sticker packs, as GET /sticker-packs lists them: PNG, GIF
// and Lottie stickers, all served from the CDN like the server's own.
const STICKER_PACKS = {
  sticker_packs: [
    {
      id: "1400000000000000400", name: "Wumpus", description: "Wumpus everywhere", sku_id: "1400000000000000500",
      cover_sticker_id: STICKER_WUMPUS, banner_asset_id: null,
      stickers: [
        { id: STICKER_WUMPUS, name: "Wumpus Wave", tags: "wave", description: null, type: 1, format_type: 1, available: true },
        { id: STICKER_PARTY, name: "Wumpus Party", tags: "party", description: null, type: 1, format_type: 4, available: true },
      ],
    },
    {
      id: "1400000000000000401", name: "Animated", description: "The ones that move", sku_id: "1400000000000000501",
      cover_sticker_id: STICKER_PUFF, banner_asset_id: null,
      stickers: [
        { id: STICKER_PUFF, name: "Puff", tags: "puff", description: null, type: 1, format_type: 3, available: true },
      ],
    },
  ],
};

/** A sticker's id, name and format, by id: a server's own or a default pack's. */
function stickerById(id: string): { id: string; name: string; format_type: number } | undefined {
  const own = expressions.stickers.find((sticker) => sticker.id === id);
  if (own) return { id: own.id, name: own.name, format_type: own.format_type };
  for (const pack of STICKER_PACKS.sticker_packs) {
    const found = pack.stickers.find((sticker) => sticker.id === id);
    if (found) return found;
  }
  return undefined;
}

function wireEmoji(emoji: ServerEmoji, uploader = false) {
  const user = Object.values(users).find((known) => known.id === emoji.user);
  return {
    id: emoji.id, name: emoji.name, animated: emoji.animated, available: true, managed: false, require_colons: true, roles: [],
    ...(uploader && user ? { user: wireUser(user) } : {}),
  };
}

function wireSticker(sticker: ServerSticker, uploader = false) {
  const user = Object.values(users).find((known) => known.id === sticker.user);
  return {
    id: sticker.id, name: sticker.name, tags: sticker.tags, description: sticker.description || null,
    type: 2, format_type: sticker.format_type, available: true, guild_id: GUILD,
    ...(uploader && user ? { user: wireUser(user) } : {}),
  };
}

/** Each kind of emoji's slots, as Discord's client counts them. */
function emojiSlots(): number {
  return Math.max(serverSettings.features.includes("MORE_EMOJI") ? 200 : 50, 50 + extraEmojiSlots());
}

function extraEmojiSlots(): number {
  return [0, 50, 100, 200][Math.min(serverSettings.premium_tier, 3)]!;
}

function stickerSlots(): number {
  if (serverSettings.features.includes("MORE_STICKERS")) return 120;
  return [5, 15, 30, 60][Math.min(serverSettings.premium_tier, 3)]!;
}
const mfa = {
  on: false,
  methods: ["totp"] as string[],
  code: "123456",
  tickets: new Set<string>(),
  tokens: new Set<string>(),
  tried: [] as { mfa_type: string; data: string }[],
};
function resetGuild() {
  Object.assign(serverSettings, SERVER_SETTINGS);
  communityPages = COMMUNITY_PAGES();
  expressions.emojis = SERVER_EMOJIS();
  expressions.stickers = SERVER_STICKERS();
  expressions.pictures.clear();
  revokedInvites.clear();
  Object.assign(mfa, { on: false, methods: ["totp"], code: "123456" });
  mfa.tickets.clear();
  mfa.tokens.clear();
  mfa.tried.length = 0;
}

/** Whether Discord holds `method` on `path` back for 2FA while it's on. */
function needsMfa(method: string, path: string): boolean {
  // Discord always asks the owner to confirm this, as she has 2FA on.
  if (method === "POST" && /^\/guilds\/\d+\/mfa$/.test(path)) return serverSettings.alice_mfa;
  if (!mfa.on) return false;
  if (method === "POST" && path === "/auth/sessions/logout") return true;
  if (method === "DELETE" && (path === "/users/@me/phone" || /^\/users\/@me\/mfa\/webauthn\/credentials\/\d+$/.test(path))) return true;
  if (method === "POST" && /^\/users\/@me\/(mfa\/sms\/(enable|disable)|disable|delete)$/.test(path)) return true;
  if (method === "PATCH" && /^\/guilds\/\d+(\/profile|\/vanity-url)?$/.test(path)) return true;
  if (method !== "GET" && /^\/guilds\/\d+\/roles/.test(path)) return true;
  if ((method === "POST" || method === "PATCH") && /^\/guilds\/\d+\/channels$/.test(path)) return true;
  if ((method === "PATCH" || method === "DELETE") && /^\/channels\/\d+$/.test(path)) return true;
  if ((method === "PUT" || method === "DELETE") && /^\/channels\/\d+\/permissions\/\d+$/.test(path)) return true;
  return method !== "GET" && /^\/guilds\/\d+\/(members|bans)\/\d+/.test(path);
}

/** The options of a passkey's request with `challenge` (base64url), as
 * Discord sends them stringified; `allow` names the keys it takes. */
function passkeyOptions(challenge: string, allow: string[]): string {
  return JSON.stringify({ publicKey: { challenge, timeout: 60000, rpId: "discord.com", allowCredentials: allow.map((id) => ({ type: "public-key", id })), userVerification: "preferred" } });
}
/** The fake's one passkey: "key-one", in base64url. */
const PASSKEY_ID = "a2V5LW9uZQ";

/** Whether `sent` is a well-formed PublicKeyCredential's JSON answering
 * `challenge` as a browser on discord.com would: no signature is checked. */
function passkeyAnswers(sent: unknown, challenge: string, allow: string[] = [PASSKEY_ID]): boolean {
  try {
    const credential = JSON.parse(String(sent));
    const response = credential.response ?? {};
    const text = (field: unknown) => typeof field === "string" && field.length > 0;
    if (credential.type !== "public-key" || !text(credential.id) || credential.rawId !== credential.id) return false;
    if (!allow.includes(credential.id) || !text(response.authenticatorData) || !text(response.signature)) return false;
    const client = JSON.parse(Buffer.from(String(response.clientDataJSON), "base64url").toString("utf8"));
    return client.type === "webauthn.get" && client.challenge === challenge && client.origin === "https://discord.com" && client.crossOrigin === false;
  } catch {
    return false;
  }
}

/** Discord's 401 for a request held back for 2FA, unless it carries a token. */
function heldForMfa(req: Request): Response | null {
  const token = req.headers.get("x-discord-mfa-authorization");
  if (token !== null && mfa.tokens.has(token)) return null;
  const ticket = `ticket-${mfa.tickets.size + 1}`;
  mfa.tickets.add(ticket);
  return json({
    message: "Two factor is required for this operation",
    code: 60003,
    mfa: { ticket, methods: mfa.methods.map((type) => (type === "webauthn" ? { type, challenge: passkeyOptions("c3Vkbw", [PASSKEY_ID]) } : { type, backup_codes_allowed: true })) },
  }, 401);
}

/** How many of "Server"'s people aren't offline, Alice among them. */
function onlineCount(): number {
  return Object.values(users).filter((user) => (presences[user.id]?.status ?? "offline") !== "offline").length;
}

/** "Server"'s profile, as GET /guilds/{id}/profile answers. */
function guildProfile() {
  return {
    id: GUILD,
    name: serverSettings.name,
    icon_hash: serverSettings.icon,
    description: serverSettings.description,
    member_count: Object.keys(users).length,
    online_count: onlineCount(),
    brand_color_primary: serverSettings.brand_color_primary,
    banner_hash: null,
    game_application_ids: [],
    game_activity: {},
    // The tag Bob wears; see wireUser.
    tag: serverSettings.tag,
    badge: serverSettings.badge,
    badge_color_primary: serverSettings.badge_color_primary,
    badge_color_secondary: serverSettings.badge_color_secondary,
    badge_hash: serverSettings.badge_hash,
    traits: serverSettings.traits,
    features: serverSettings.features,
    visibility: serverSettings.visibility,
    premium_tier: serverSettings.premium_tier,
    premium_subscription_count: serverSettings.premium_subscription_count,
    custom_banner_hash: null,
  };
}

function guild() {
  const properties = {
    id: GUILD,
    name: serverSettings.name,
    owner_id: serverSettings.owner,
    icon: serverSettings.icon,
    banner: serverSettings.banner,
    splash: serverSettings.splash,
    description: serverSettings.description,
    features: serverSettings.features,
    preferred_locale: serverSettings.preferred_locale,
    rules_channel_id: serverSettings.rules_channel_id,
    public_updates_channel_id: serverSettings.public_updates_channel_id,
    verification_level: serverSettings.verification_level,
    default_message_notifications: serverSettings.default_message_notifications,
    explicit_content_filter: serverSettings.explicit_content_filter,
    mfa_level: mfa.on ? 1 : 0,
    nsfw_level: 0,
    premium_tier: serverSettings.premium_tier,
    // Who may be on a stage while video shows there, which boosts raise.
    max_stage_video_channel_users: [50, 50, 150, 300][Math.min(serverSettings.premium_tier, 3)],
    premium_features: {
      features: [], additional_emoji_slots: extraEmojiSlots(), additional_sticker_slots: 0, additional_sound_slots: 0,
    },
    premium_progress_bar_enabled: serverSettings.premium_progress_bar_enabled,
    system_channel_id: serverSettings.system_channel_id,
    system_channel_flags: serverSettings.system_channel_flags,
    afk_channel_id: serverSettings.afk_channel_id,
    afk_timeout: serverSettings.afk_timeout,
    safety_alerts_channel_id: serverSettings.safety_alerts_channel_id,
    official_message_color: serverSettings.official_message_color,
    owner_configured_content_level: serverSettings.owner_configured_content_level,
    vanity_url_code: serverSettings.vanity_url_code,
    incidents_data: incidents(),
  };
  return {
    id: GUILD,
    properties,
    channels: guildChannels(),
    roles: serverRoles,
    emojis: expressions.emojis.map((emoji) => wireEmoji(emoji)),
    stickers: expressions.stickers.map((sticker) => wireSticker(sticker)),
    // A user account hears of the active threads it's in.
    threads: [...threads.values()].filter((thread) => thread.members.has(ALICE) && !thread.archived).map(wireThread),
    stage_instances: [...stageInstances.values()],
    guild_scheduled_events: [scheduledEvent()],
    activity_instances: [],
    member_count: Object.keys(users).length,
    joined_at: JOINED_AT,
    large: false,
    lazy: true,
    premium_subscription_count: serverSettings.premium_subscription_count,
    data_mode: "full",
    version: 1,
  };
}

/** "Server"'s paused invites and DMs, as its `incidents_data`. */
function incidents() {
  const { invites_disabled_until, dms_disabled_until } = serverSettings;
  if (!invites_disabled_until && !dms_disabled_until) return null;
  return { invites_disabled_until, dms_disabled_until, raid_detected_at: null, dm_spam_detected_at: null };
}

/** How "Server"'s members joined: when, and Discord's `join_source_type`
 *  and invite code. */
const DAY = 86_400_000;
const memberSources: Record<string, [number, number, string | null]> = {
  [users.bob.id]: [Date.parse("2026-01-01T09:00:00Z"), 0, null],
  [ALICE]: [Date.parse(JOINED_AT), 6, "server"],
  [users.carol.id]: [Date.parse(JOINED_AT) + 14 * DAY, 5, "carol1"],
  [users.dave.id]: [Date.parse(JOINED_AT) + 30 * DAY, 3, null],
};
/** Members added by POST /_control/members. */
const extraMembers: User[] = [];
/** The server's webhooks, as Integrations made them. */
const webhooks: any[] = [];
/** What Command Permissions set: each entry's overrides, by "app:command" (the app's own
 *  under its id), as Discord's {id, type, permission}. */
const commandPermissions = new Map<string, { id: string; type: number; permission: boolean }[]>();
/** Each PUT to a command's permissions, for GET /_control/command-permission-writes. */
const commandPermissionWrites: { app: string; command: string; body: unknown }[] = [];
/** "Server"'s integrations: Status Bot, which Bob added. Made on first use,
 *  after Status Bot is. */
let integrations: any[] | undefined;
function serverIntegrations(): any[] {
  return integrations ??= [{
    id: snowflake(Date.parse(JOINED_AT), 7), name: "Status Bot", type: "discord", enabled: true,
    account: { id: statusBot.id, name: "Status Bot" },
    application: {
      id: statusBot.id, name: "Status Bot", description: "Posts deploys.", icon: null, type: null,
      is_verified: false, is_discoverable: false, is_monetized: false, bot: wireUser(statusBot),
    },
    scopes: ["bot", "applications.commands"], user: wireUser(users.bob),
  }];
}
let membersIndexing = false;

/** "Server"'s members as Members searches them. */
function searchable() {
  const start = Date.parse(JOINED_AT) + 31 * DAY;
  return [
    ...Object.values(users).filter((user) => !removed.has(user.id) && !(user.id === ALICE && leftServer)),
    ...extraMembers,
  ].map((user, index) => {
    const [joined, ...source] = memberSources[user.id] ?? [start + index * 60_000, 5, "fill"];
    return { user, joined, source: source as [number, string | null] };
  });
}

/** Invites to "Server" that others made; Alice's are in `invites`. */
const revokedInvites = new Set<string>();
function serverInvites() {
  const made = Date.parse(JOINED_AT);
  const others = [
    { code: "bobinvite", inviter: wireUser(users.bob), max_age: 0, max_uses: 0, uses: 12, created_at: iso(made), roles: [] },
    { code: "carol1", inviter: wireUser(users.carol), max_age: 604800, max_uses: 10, uses: 3, created_at: iso(Date.now() - DAY), roles: [MODS] },
  ].map((invite) => ({ ...invite, type: 0, temporary: false, flags: 0, guild_id: GUILD, channel: { id: GENERAL, type: 0, name: "general" } }));
  const alices = (invites as any[])
    .filter((invite) => invite.guild_id === GUILD)
    .map(({ location: _, guild: __, ...invite }) => invite);
  return [...others, ...alices].filter((invite) => !revokedInvites.has(invite.code));
}

// --- Filler servers -------------------------------------------------------

// What a large account's other servers hold, each: channels, in categories of
// ten, roles and custom emoji.
const FILLER_CHANNELS = 50;
const FILLER_ROLES = 50;
const FILLER_EMOJI = 50;
const FILLER_START = 1_500_000_000_000_000_000n;

/** The filler servers' text channels, with the server each is in. */
const fillerChannels = new Map<string, string>();

function fillerId(server: number, item: number): string {
  return (FILLER_START + BigInt(server) * 1000n + BigInt(item)).toString();
}

const fillers = Array.from({ length: env ? 0 : Math.max(0, Number(args.servers) - 1) }, (_, index) => {
  const id = fillerId(index, 0);
  const role = (n: number) => fillerId(index, 300 + n);
  const channels = [];
  for (let n = 0; n < FILLER_CHANNELS; n++) {
    const category = fillerId(index, 900 + Math.floor(n / 10));
    if (n % 10 === 0) {
      channels.push({ id: category, type: 4, name: `Group ${n / 10 + 1}`, position: n / 10, parent_id: null, guild_id: id, flags: 0, permission_overwrites: [] });
    }
    const channel = fillerId(index, 1 + n);
    fillerChannels.set(channel, id);
    messages.set(channel, []);
    channels.push({
      id: channel,
      type: 0,
      name: `channel-${n + 1}`,
      position: n % 10,
      parent_id: category,
      guild_id: id,
      flags: 0,
      topic: null,
      nsfw: false,
      rate_limit_per_user: 0,
      last_message_id: null,
      permission_overwrites: [
        { id: role(n % FILLER_ROLES), type: 0, allow: String(bit(11)), deny: "0" },
        { id: role((n + 7) % FILLER_ROLES), type: 0, allow: "0", deny: String(bit(10)) },
      ],
    });
  }
  return {
    id,
    properties: { id, name: `Filler ${index + 2}`, owner_id: users.bob.id, icon: null, banner: null, premium_tier: index % 4 },
    channels,
    roles: [
      { id, name: "@everyone", permissions: String(EVERYONE), position: 0, color: 0, hoist: false, managed: false, mentionable: false, flags: 0 },
      ...Array.from({ length: FILLER_ROLES - 1 }, (_, n) => ({
        id: role(n + 1),
        name: `Role ${n + 1}`,
        permissions: "0",
        position: n + 1,
        color: (n * 2654435761) % 0xffffff,
        hoist: n % 5 === 0,
        managed: false,
        mentionable: n % 3 === 0,
        flags: 0,
      })),
    ],
    emojis: Array.from({ length: FILLER_EMOJI }, (_, n) => ({
      id: fillerId(index, 600 + n),
      name: `emoji_${n}`,
      animated: n % 7 === 0,
      available: true,
      managed: false,
      require_colons: true,
      roles: [],
    })),
    stickers: [],
    threads: [],
    stage_instances: [],
    guild_scheduled_events: [],
    activity_instances: [],
    member_count: 1000 + index,
    // Joined before "Server", so it lists first.
    joined_at: "2025-01-01T09:00:00.000000+00:00",
    large: true,
    lazy: true,
  };
});
const fillerList = [...fillerChannels.keys()];

// The server list in Alice's settings, GuildFolders (field 14): a list of
// entries, each a folder of servers or one server on its own. A folder has
// an id, an Int64Value, and may have a name and a colour, wrappers too.
function folderEntry(servers: string[], id?: number, name?: string, color?: number) {
  const varint = (field: number, value: bigint) => {
    const out = [field << 3];
    for (; value >= 0x80n; value >>= 7n) out.push(Number(value & 0x7fn) | 0x80);
    return new Uint8Array([...out, Number(value)]);
  };
  const packed = new Uint8Array(servers.length * 8);
  servers.forEach((server, index) => new DataView(packed.buffer).setBigUint64(index * 8, BigInt(server), true));
  return protoBytes(1, new Uint8Array([
    ...protoBytes(1, packed),
    ...(id === undefined ? [] : protoBytes(2, varint(1, BigInt(id)))),
    ...(name === undefined ? [] : protoBytes(3, protoBytes(1, text(name)))),
    ...(color === undefined ? [] : protoBytes(4, varint(1, BigInt(color)))),
  ]));
}

// --folders: "Server" on its own, then each folder, then the other servers
// on their own.
if (args.folders && !env) {
  const entry = folderEntry;
  const ids = fillers.map((filler) => filler.id);
  const list = [
    entry([GUILD]),
    entry(ids.slice(0, 3), 1, "Games", 0xed4245),
    entry(ids.slice(3, 5), 2),
    ...ids.slice(5).map((id) => entry([id])),
  ];
  const folders = new Uint8Array(list.flatMap((bytes) => [...bytes]));
  settings = Buffer.concat([Buffer.from(settings, "base64"), protoBytes(14, folders)]).toString("base64");
}

function ready(ws: Socket) {
  const { user: _, ...alice } = member(users.alice);
  const own = (guild: string) => {
    const { user: _, ...mine } = memberIn(guild, users.alice);
    return mine;
  };
  return {
    v: 9,
    user: {
      ...wireUser(users.alice),
      email: world?.email ?? "alice@example.org",
      verified: true,
      mfa_enabled: serverSettings.alice_mfa,
      premium_type: nitro ? 2 : 0,
      flags: 0,
      bot: false,
      phone: null,
      locale: "en-US",
      nsfw_allowed: true,
    },
    users: (world ? [...userById.values()] : [...Object.values(users), ...Object.values(strangers), ...fillerPeople])
      .filter((user) => user.id !== ALICE)
      .map(wireUser),
    guilds: world ? world.guilds.map(envGuild) : [...(leftServer ? [] : [guild()]), ...fillers],
    merged_members: world
      ? world.guilds.map((guild) => [own(guild.id)])
      : [...(leftServer ? [] : [[alice]]), ...fillers.map((filler) => [{ ...alice, roles: [filler.roles[1]!.id, filler.roles[4]!.id] }])],
    read_state: {
      entries: [...readStates].map(([id, read]) => ({
        id,
        last_message_id: read.last,
        mention_count: read.mentions,
        last_pin_timestamp: "1970-01-01T00:00:00+00:00",
        flags: 0,
      })),
      partial: false,
      version: 1,
    },
    user_guild_settings: {
      entries: [
        ...(world ? world.guilds.map((guild) => wireGuildSettings(guild.id)) : [wireGuildSettings(GUILD)]),
        wireGuildSettings("@me"),
      ],
      partial: false,
      version: 1,
    },
    private_channels: [...privates].map(([id, channel]) => wirePrivate(id, channel, "ids")),
    relationships: [...relationships].map(([id, type]) => wireRelationship(id, type)),
    connected_accounts: [],
    guild_join_requests: [],
    experiments: [],
    guild_experiments: [],
    sessions: [
      {
        session_id: ws.data.session,
        status: "online",
        activities: [],
        active: true,
        client_info: { client: "web", os: "linux", version: 0 },
      },
    ],
    session_id: ws.data.session,
    session_type: "normal",
    resume_gateway_url: `${ws.data.origin.replace(/^http/, "ws")}`,
    auth_session_id_hash: "fake",
    country_code: "US",
    analytics_token: "fake",
    api_code_version: 1,
    user_settings_proto: settings,
    notification_settings: { flags: 0 },
    consents: { personalization: { consented: false } },
    tutorial: null,
    auth: {},
  };
}

function readySupplemental() {
  if (world) return envReadySupplemental(world);
  const inServer = [...voice].filter(([, state]) => state.guild === GUILD);
  const inVoice = inServer.map(([id]) => id);
  if (leftServer) {
    return {
      guilds: [],
      merged_members: [],
      merged_presences: {
        guilds: [],
        friends: [users.bob, users.carol, users.dave].map((user) => ({ user_id: user.id, ...presences[user.id] })),
      },
      lazy_private_channels: [],
      disclose: [],
      game_invites: [],
    };
  }
  return {
    guilds: [
      {
        id: GUILD,
        voice_states: inServer.map(([userId, state]) => {
          const { guild_id: _, ...wire } = wireVoiceState(userId, state);
          return wire;
        }),
        embedded_activities: [],
        activity_instances: activityRunning ? [activityInstance()] : [],
      },
    ],
    merged_members: [
      inVoice.map((id) => {
        const { user: _, ...profile } = member(userById.get(id)!);
        return profile;
      }),
    ],
    merged_presences: {
      // Who in the server is around, Alice aside.
      guilds: [
        Object.values(users)
          .filter((user) => user.id !== ALICE && !removed.has(user.id) && presences[user.id]!.status !== "offline")
          .map((user) => ({ user_id: user.id, ...presences[user.id] })),
      ],
      friends: [users.bob, users.carol, users.dave].map((user) => ({ user_id: user.id, ...presences[user.id] })),
    },
    lazy_private_channels: [],
    disclose: [],
    game_invites: [],
  };
}

// --- Client state ---------------------------------------------------------
//
// IDENTIFY's `client_state`, as Discord answers it: each guild, and the read
// states and notification settings, has a version, which moves on whenever
// what READY would send of it changed since the last READY. A guild whose
// version the client sent comes `data_mode: "partial"`, without its
// channels, roles, emoji, stickers, stage instances or events: its
// `partial_updates` hold those that changed or went since that version, and
// `channel_updates` its channels with messages newer than
// `highest_last_message_id`. Read states and settings whose version the
// client sent come `partial: true`, with only the entries that changed. One
// the fake doesn't know the version of comes whole. GET /_control/ready-kinds
// lists what each READY sent. POST /_control/offline-changes ends Alice's
// session with op 9 after changing "Server" without telling her: #ideas
// renamed, Create Room deleted, a "Night shift" role made, and Bob posts in
// #general. POST /_control/offline-delete with a channel id deletes it the
// same way; with ?unsynced, the next partial READY says it couldn't sync
// deletes, leaving the id out, and op 30 (Get Deleted Entity IDs Not Matching
// Hash) answers with DELETED_ENTITY_IDS.

/** What READY sent of each versioned thing, by version, and the latest. */
const versions = new Map<string, { version: number; key: string; history: Map<number, any> }>();
/** Each READY's kinds, for GET /_control/ready-kinds. */
const readyKinds: { guilds: Record<string, string>; read_state: string; user_guild_settings: string; bytes: number }[] = [];
let unsyncedDeletes = false;

/** The version of `content` under `name`, moved on if it changed. */
function versionOf(name: string, content: unknown): number {
  const key = JSON.stringify(content);
  let kept = versions.get(name);
  if (!kept) {
    kept = { version: 1, key, history: new Map() };
    kept.history.set(1, JSON.parse(key));
    versions.set(name, kept);
  } else if (kept.key !== key) {
    kept.version++;
    kept.key = key;
    kept.history.set(kept.version, JSON.parse(key));
  }
  return kept.version;
}

/** What a client already had at `version` of `name`, if the fake knows. */
function hadAt(name: string, version: unknown): any {
  if (version === undefined || version === null) return undefined;
  return versions.get(name)?.history.get(Number(version));
}

/** What a guild's version covers: its own fields and lists, without the
 *  channels' newest messages, which `channel_updates` carry. */
function guildContent(guild: any) {
  const unread = ({ last_message_id: _, last_pin_timestamp: __, ...channel }: any) => channel;
  return {
    properties: guild.properties ?? null,
    channels: (guild.channels ?? []).map(unread),
    roles: guild.roles ?? [],
    emojis: guild.emojis ?? [],
    stickers: guild.stickers ?? [],
  };
}

/** The items of `now` that are new or changed since `was`, and the ids gone. */
function changes(was: any[], now: any[]) {
  const before = new Map(was.map((item) => [item.id, JSON.stringify(item)]));
  const ids = new Set(now.map((item) => item.id));
  return {
    changed: now.filter((item) => before.get(item.id) !== JSON.stringify(item)),
    deleted: was.map((item) => item.id).filter((id) => !ids.has(id)),
  };
}

/** READY as `state` asks for it, and what it sent of each part. */
function withClientState(payload: any, state: any) {
  const kinds = { guilds: {} as Record<string, string>, read_state: "full", user_guild_settings: "full", bytes: 0 };
  const unsynced = unsyncedDeletes;
  unsyncedDeletes = false;
  payload.guilds = payload.guilds.map((guild: any) => {
    if (guild.unavailable) return guild;
    const content = guildContent(guild);
    const version = versionOf(`guild:${guild.id}`, content);
    const was = hadAt(`guild:${guild.id}`, state?.guild_versions?.[guild.id]);
    if (!was) {
      kinds.guilds[guild.id] = "full";
      return { ...guild, data_mode: "full", version: String(version) };
    }
    kinds.guilds[guild.id] = "partial";
    const highest = BigInt(state.highest_last_message_id ?? "0");
    const updates: Record<string, unknown> = {};
    for (const [list, deleted] of [["channels", "deleted_channel_ids"], ["roles", "deleted_role_ids"],
      ["emojis", "deleted_emoji_ids"], ["stickers", "deleted_sticker_ids"]] as const) {
      const found = changes(was[list], (content as any)[list]);
      // A changed channel goes whole, with its newest message.
      updates[list] = list === "channels"
        ? found.changed.map((changed: any) => guild.channels.find((channel: any) => channel.id === changed.id))
        : found.changed;
      updates[deleted] = unsynced ? [] : found.deleted;
    }
    return {
      id: guild.id,
      data_mode: "partial",
      version: String(version),
      properties: guild.properties,
      partial_updates: updates,
      channel_updates: (guild.channels ?? [])
        .filter((channel: any) => channel.last_message_id && BigInt(channel.last_message_id) > highest)
        .map((channel: any) => ({ id: channel.id, last_message_id: channel.last_message_id, last_pin_timestamp: channel.last_pin_timestamp ?? null })),
      threads: guild.threads,
      member_count: guild.member_count,
      joined_at: guild.joined_at,
      large: guild.large,
      lazy: guild.lazy,
      premium_subscription_count: guild.premium_subscription_count,
      ...(unsynced ? { unable_to_sync_deletes: true } : {}),
    };
  });
  for (const [part, asked] of [["read_state", state?.read_state_version], ["user_guild_settings", state?.user_guild_settings_version]] as const) {
    const entries = payload[part].entries;
    const version = versionOf(part, entries);
    payload[part].version = version;
    const was = hadAt(part, asked);
    if (!was) continue;
    const key = (entry: any) => entry.id ?? entry.guild_id ?? "@me";
    const before = new Map(was.map((entry: any) => [key(entry), JSON.stringify(entry)]));
    payload[part] = { entries: entries.filter((entry: any) => before.get(key(entry)) !== JSON.stringify(entry)), partial: true, version };
    kinds[part] = "partial";
  }
  return kinds;
}

/** Op 30's answer for "Server" or a filler: the ids of each list whose hash
 *  doesn't match, as Discord's client hashes them. */
function deletedEntityIds(asked: any) {
  const found = [...(leftServer ? [] : [guild()]), ...fillers].find((known: any) => known.id === asked.guild_id);
  if (!found) return null;
  const hash = (ids: string[]) =>
    String(Bun.hash.murmur32v3([...ids].sort((a, b) => (BigInt(a) < BigInt(b) ? -1 : BigInt(a) > BigInt(b) ? 1 : 0)).join(","), 0));
  const answer: Record<string, unknown> = { guild_id: found.id };
  for (const [list, field] of [["channels", "channel_ids_hash"], ["roles", "role_ids_hash"],
    ["emojis", "emoji_ids_hash"], ["stickers", "sticker_ids_hash"]] as const) {
    const ids = ((found as any)[list] ?? []).map((item: any) => item.id);
    if (hash(ids) !== asked[field]) answer[list] = ids;
  }
  return answer;
}

// Factorio, as Discord knows the game: Bob plays it, and its icon comes
// from GET /applications/public and the CDN's /app-icons/.
const FACTORIO = "1400000000000000900";
// Watch Together, the Activity Bob runs in the Lounge (see "Activities").
const WATCH_TOGETHER = "1400000000000000960";
const applications: Record<string, { id: string; name: string; icon: string | null; max_participants?: number }> = {
  [FACTORIO]: { id: FACTORIO, name: "Factorio", icon: "factorioicon" },
  [WATCH_TOGETHER]: { id: WATCH_TOGETHER, name: "Watch Together", icon: "watchicon", max_participants: 8 },
};

// Activities: Bob runs Watch Together in the Lounge, an embedded activity
// instance that READY_SUPPLEMENTAL lists in the server's
// activity_instances. POST /_control/activity?stop ends it, and
// /_control/activity starts it again, each with EMBEDDED_ACTIVITY_UPDATE_V2,
// whose instance has no participants once it has ended.
let activityRunning = true;
function activityInstance() {
  return {
    application_id: WATCH_TOGETHER,
    composite_instance_id: `i-${WATCH_TOGETHER}-gc-${LOUNGE}`,
    instance_id: "1400000000000000961",
    launch_id: "1400000000000000962",
    location: { id: `gc-${GUILD}-${LOUNGE}`, kind: "gc", channel_id: LOUNGE, guild_id: GUILD },
    participants: activityRunning ? [{ user_id: users.bob.id, session_id: "voice-bob", nonce: null }] : [],
  };
}
// Bob has played for 42 minutes when the fake starts, and Carol is 80 seconds
// into an eight-minute song, its cover on /spotify/.
const fakeStarted = Date.now();

// Who is around and what they're doing, as their presence says.
const presences: Record<string, { status: string; activities: unknown[]; client_status?: Record<string, string> }> = {
  [users.alice.id]: { status: "online", activities: [] },
  [users.bob.id]: {
    status: "dnd",
    // A game others may join (flags JOIN), from her session bob-session.
    activities: [{ type: 0, name: "Factorio", application_id: FACTORIO, timestamps: { start: fakeStarted - 42 * 60_000 },
      session_id: "bob-session", party: { id: "bob-party" }, flags: 1 << 1 }],
  },
  [users.carol.id]: {
    status: "idle",
    activities: [
      { type: 4, name: "Custom Status", state: "back later\nafter dinner, probably", emoji: { name: "🌙", id: null } },
      {
        type: 2, name: "Spotify", details: "Weightless", state: "Marconi Union", sync_id: "6kkwzB6hXLIONkEk9JciA6",
        party: { id: `spotify:${users.carol.id}` }, flags: 48,
        timestamps: { start: fakeStarted - 80_000, end: fakeStarted - 80_000 + 8 * 60_000 },
        assets: { large_image: "spotify:ab67616d0000b273fake", large_text: "Distance" },
      },
    ],
  },
  [users.dave.id]: { status: "offline", activities: [] },
};

/** With `--member-looks`, what the nth person of `--members` or the crowd
 *  wears: every second a name style, every third a decoration, every fourth
 *  a nameplate, every fifth a server tag. */
function memberLook(n: number): Pick<User, "style" | "decoration" | "nameplate"> & { clan?: unknown } {
  if (!args["member-looks"]) return {};
  const palettes = ["bubble_gum", "sky", "violet", "teal", "forest", "sunset"];
  const decorations = ["1500000000000000001", "1500000000000000003", "1500000000000000005"];
  const nameplate = n % 4 === 1 ? { sku: String(1_500_000_000_000_000_100n + BigInt(n % 6)), palette: palettes[n % 6]! } : undefined;
  if (nameplate) nameplateSkus.add(nameplate.sku);
  return {
    ...(n % 2 === 0 ? { style: nameStyleSample(n / 2).style } : {}),
    ...(n % 3 === 0 ? { decoration: decorations[(n / 3) % 3] } : {}),
    ...(nameplate ? { nameplate } : {}),
    ...(n % 5 === 2
      ? { clan: { identity_guild_id: GUILD, identity_enabled: true, tag: ["GG", "ZAP", "MOON", "404"][n % 4], badge: "bobtag" } }
      : {}),
  };
}

/** With `--member-looks`, the nth listed person's presence: online, idle,
 *  do not disturb or on a phone in turn, with a custom status or a game. */
function lookPresence(n: number): any {
  if (!args["member-looks"]) return { status: "online", activities: [] };
  const status = ["online", "idle", "dnd", "online"][n % 4]!;
  const activities =
    n % 3 === 1
      ? [{ type: 4, name: "Custom Status", state: `status line ${n}`, emoji: { name: "🌙", id: null } }]
      : n % 3 === 2
        ? [{ type: 0, name: ["Factorio", "Celeste", "Hades", "Balatro"][n % 4] }]
        : [];
  return { status, activities, ...(n % 4 === 3 ? { client_status: { mobile: status } } : {}) };
}

/** With `--member-looks`, the listed people's profiles: every tenth a moving
 *  banner, the other even ones a banner picture, the odd ones a colour. */
const lookProfiles = new Map<string, { bio: string; pronouns: string; banner: string | null; accent_color: number | null }>();

// The people of `--members`, in Server's member list alone.
const listed: User[] = Array.from({ length: Number(args.members) }, (_, n) => ({
  id: (1_750_000_000_000_000_000n + BigInt(n)).toString(),
  username: `member${n}`,
  global_name: `Member ${n}`,
  avatar: `m${n}`,
  ...memberLook(n),
}));
for (const [n, person] of listed.entries()) {
  userById.set(person.id, person);
  presences[person.id] = lookPresence(n);
  if (!args["member-looks"]) continue;
  if (n % 8 === 0) memberRoles.set(person.id, [MODS]);
  lookProfiles.set(person.id, {
    bio: `Member ${n} of a busy server. Likes **bold** things and \`code\`.`,
    pronouns: ["they/them", "she/her", "he/him"][n % 3]!,
    banner: n % 10 === 0 ? "a_memberbanner" : n % 2 === 0 ? `mbanner${n}` : null,
    accent_color: n % 2 === 1 ? 0x5865f2 + n * 997 : null,
  });
}
if (args["member-looks"]) serverRoles.find((role) => role.id === MODS)!.icon = "modsicon";

// The member list's Activity feed, as /content-inventory/users/@me answers:
// Bob and Carol now, Dave's game earlier, this week's top ones, then what no
// panel here shows: someone in no server, and a custom status.
const feedFetches: (string | null)[] = [];
function feedEntries(origin: string) {
  const entry = (
    author: { id: string },
    content_type: number,
    at: number,
    extra: Record<string, unknown>,
    traits: Record<string, unknown>[] = [],
  ) => ({
    id: snowflake(at),
    author_id: author.id,
    author_type: 1,
    content_type,
    traits,
    extra,
    participants: [author.id],
    expires_at: iso(at + 24 * 60 * 60_000),
  });
  const live = [{ type: 3, is_live: true }];
  return [
    entry(users.bob, 1, fakeStarted - 42 * 60_000, { game_name: "Factorio", application_id: FACTORIO }, live),
    entry(
      users.carol,
      5,
      fakeStarted - 80_000,
      {
        entries: [{
          media: {
            title: "Weightless",
            image_url: `${origin}/spotify/ab67616d0000b273fake`,
            artists: [{ name: "Marconi Union" }],
          },
        }],
      },
      live,
    ),
    entry(users.dave, 1, fakeStarted - 3 * 60 * 60_000, { game_name: "Celeste", application_id: FACTORIO }),
    entry(users.bob, 3, fakeStarted - 2 * 24 * 60 * 60_000, { game_name: "Factorio", application_id: FACTORIO }, [
      { type: 4, range: 1 },
      { type: 2, duration_seconds: 13 * 3600 },
    ]),
    entry(users.carol, 6, fakeStarted - 24 * 60 * 60_000, { artist: { name: "Marconi Union" }, media: {} }, [
      { type: 12, count: 31 },
    ]),
    entry({ id: "1400000000000000999" }, 1, fakeStarted - 60_000, { game_name: "Nobody's game" }, live),
    entry(users.bob, 7, fakeStarted - 60_000, {}),
  ];
}

// The member list of a channel everyone reads, as Discord groups it: Bob under
// the hoisted Mods role, then who is online, then Dave, who isn't.
/** A channel's member list id, as Discord's client works it out: everyone
 *  when @everyone sees it and no overwrite hides it, else a hash of the
 *  overwrites that allow or deny seeing it. */
function listId(channelId: string): string {
  const view = BigInt(bit(10));
  const overwrites = (guildChannels().find((channel) => channel.id === channelId)?.permission_overwrites ??
    []) as { id: string; allow: string; deny: string }[];
  if (BigInt(EVERYONE) & view && !overwrites.some((overwrite) => BigInt(overwrite.deny) & view)) return "everyone";
  const readers = overwrites.flatMap((overwrite) =>
    BigInt(overwrite.allow) & view ? [`allow:${overwrite.id}`] : BigInt(overwrite.deny) & view ? [`deny:${overwrite.id}`] : [],
  );
  return String(Bun.hash.murmur32v3(readers.sort().join(","), 0));
}

function memberList(id = "everyone") {
  const offline = (user: User) => presences[user.id]!.status === "offline";
  const present = [...Object.values(users), ...listed].filter((user) => !removed.has(user.id));
  const mods = present.filter((user) => memberRoles.get(user.id)?.includes(MODS));
  const others = present.filter((user) => !mods.includes(user));
  const groups = [
    { id: MODS, count: mods.length },
    { id: "online", count: others.filter((user) => !offline(user)).length },
    { id: "offline", count: others.filter(offline).length },
  ];
  const row = (user: User) => ({
    member: {
      ...member(user),
      presence: { user: { id: user.id }, client_status: {}, ...presences[user.id] },
    },
  });
  const items = [
    ...(mods.length > 0 ? [{ group: groups[0] }] : []),
    ...mods.map(row),
    { group: groups[1] },
    ...others.filter((user) => !offline(user)).map(row),
    { group: groups[2] },
    ...others.filter(offline).map(row),
  ];
  return {
    guild_id: GUILD,
    id,
    member_count: present.length,
    online_count: groups[0]!.count + groups[1]!.count,
    groups,
    ops: [{ op: "SYNC", range: [0, 99], items }],
  };
}

/** Makes a change to the members, which dispatches its own events, then
 *  tells subscribers how the member list's rows changed, as Discord does:
 *  the rows that went, the rows that came, and those that changed in place. */
function changeMembers(change: () => void) {
  const rows = (list: ReturnType<typeof memberList>) => list.ops[0]!.items as any[];
  const before = rows(memberList());
  change();
  const list = memberList();
  const ops = listOps(before, rows(list));
  if (ops.length > 0) dispatch("GUILD_MEMBER_LIST_UPDATE", { ...list, ops });
}

/** DELETE, INSERT and UPDATE operations that turn the rows `before` into
 *  `after`: those outside their longest common run of rows go and come. */
function listOps(before: any[], after: any[]) {
  const key = (item: any) => (item.group ? `group:${item.group.id}` : `member:${item.member.user.id}`);
  const [a, b] = [before.map(key), after.map(key)];
  const common = Array.from({ length: a.length + 1 }, () => new Array<number>(b.length + 1).fill(0));
  for (let i = a.length - 1; i >= 0; i--) {
    for (let j = b.length - 1; j >= 0; j--) {
      common[i]![j] = a[i] === b[j] ? common[i + 1]![j + 1]! + 1 : Math.max(common[i + 1]![j]!, common[i]![j + 1]!);
    }
  }
  const kept: [number, number][] = [];
  for (let i = 0, j = 0; i < a.length && j < b.length; ) {
    if (a[i] === b[j]) kept.push([i++, j++]);
    else if (common[i + 1]![j]! >= common[i]![j + 1]!) i++;
    else j++;
  }
  const ops: any[] = [];
  for (let i = a.length - 1; i >= 0; i--) if (!kept.some(([k]) => k === i)) ops.push({ op: "DELETE", index: i });
  for (let j = 0; j < b.length; j++) if (!kept.some(([, k]) => k === j)) ops.push({ op: "INSERT", index: j, item: after[j] });
  for (const [i, j] of kept) {
    if (JSON.stringify(before[i]) !== JSON.stringify(after[j])) ops.push({ op: "UPDATE", index: j, item: after[j] });
  }
  return ops;
}

/** Tells everyone a member of "Server" changed. */
function memberUpdated(user: User) {
  dispatch("GUILD_MEMBER_UPDATE", { guild_id: GUILD, ...member(user), user_id: undefined });
}


// --- Account security ---------------------------------------------------------
// Alice's devices and account, as Discord's My Account and Devices settings
// change them. GET /auth/sessions lists her devices, this one "fake" (READY's
// auth_session_id_hash), her phone and a browser; POST /auth/sessions/logout
// signs those it names out, which Discord holds back for 2FA while
// /_control/mfa is on, and GET /_control/devices lists those still signed in.
// Her password is "password". POST /users/@me/pomelo-attempt says whether a
// username is taken: those of the fixture's people are. PATCH /users/@me
// changes her username, email or password only with it (a form error on
// `password` otherwise); a new password ends every login and answers with a
// new token, which the API takes from then on, and her verified email
// changes only with the `email_token` POST /users/@me/email/verify-code
// trades for "123456", the code PUT /users/@me/email emails. Each change is
// listed, without the passwords, in GET /_control/account-changes. POST
// /users/@me/mfa/totp/enable with the password alone answers 60005; with
// a 32-character base32 `secret` and the authenticator's current code for
// it, which GET /_control/totp-code?secret=... gives, it turns 2FA on with a
// new token and eight backup codes, and USER_UPDATE says so. POST
// /users/@me/mfa/totp/disable always asks to confirm with 2FA first, then
// turns it off with a new token. POST /auth/verify/view-backup-codes-challenge
// with the password answers with a nonce, and POST
// /users/@me/mfa/codes-verification with it and "backupkey", the key
// emailed, gives the codes. GET /users/@me gives her email, phone (none at
// first), age group (Discord's own "adult" signals) and two-factor methods.
// POST /users/@me/phone with a `phone` in E.164 texts it "654321", which
// POST /phone-verifications/verify trades for a token; POST /users/@me/phone
// again with that `phone_token` and the password adds it; DELETE
// /users/@me/phone with the password removes it. POST
// /users/@me/mfa/sms/enable and /disable, with the password, turn texted
// codes on (with 2FA and a phone) and off. GET
// /users/@me/mfa/webauthn/credentials lists one security key, which PATCH
// .../credentials/{id} renames (1 to 32 characters) and DELETE
// .../credentials/{id} removes. POST .../credentials with no parameters
// starts adding one: a ticket ("key-ticket-N") and the creation options
// (challenge "bmV3LWtleQ", Alice's handle, "key-one" left out); POST again
// with that ticket, a name of 1 to 32 characters and a well-formed new
// credential's JSON (webauthn.create, that challenge, an attestation
// object) adds it, with backup codes when it's her first. POST /users/@me/remote-auth with another
// device's QR code fingerprint gives a handshake token (a fingerprint
// starting "gone" has expired), which POST /users/@me/remote-auth/finish
// or /cancel answers; GET /_control/remote-logins lists them with how. POST /users/@me/disable and /delete with the
// password disable or delete her account, PATCH /users/@me/agreements
// agrees to the new terms (counted in account-state's `agreements`), and
// POST /auth/verify/resend
// resends the verifying email. GET /safety-hub/@me has her limited by a
// spam warning still counting, whose review PUT
// /safety-hub/request-review/{id} asks with a `signal` (0 to 3) and a note
// of at most 1000 characters, after which it's pending, and an expired one.
// POST /age-verification/verify answers with the page that checks her age.
// While /_control/mfa is on, removing the phone or a key, texted codes and
// removing the account wait for 2FA. GET /_control/account-state says
// what of all that changed.
// Her data: GET /users/@me/harvest answers 204 until POST /users/@me/harvest
// asks for her data (a `backends` array of known kinds, or all when it has
// none) and answers with the queued harvest; asking again within 30 days is
// refused (400). GET /users/@me/consent says her personalization and usage
// statistics consents (off, on), which POST /users/@me/consent changes with
// `grant` and `revoke` lists. GET /users/@me/email-settings gives the email
// categories (all on but recommendations_and_events), which PATCH
// /users/@me/email-settings changes with {settings: {categories}}. GET
// /_control/data-state lists the requests and changes the fake took.
// Reports: GET /reporting/menu/{message|user} gives the report menu and POST
// /reporting/{message|user} takes a report; see "Reports" below. GET
// /_control/reports lists the reports taken.
const FAKE_PASSWORD = "password";
const CURRENT_SESSION = "fake";
const startingDevices = () => [
  { id_hash: CURRENT_SESSION, approx_last_used_time: new Date().toISOString(), client_info: { os: "Linux", platform: "Discord Client", location: "Rome, Lazio, Italy" } },
  { id_hash: "fake-phone", approx_last_used_time: "2026-11-20T08:30:00.000000+00:00", client_info: { os: "Android", platform: "Discord Android", location: "Milan, Lombardy, Italy" } },
  { id_hash: "fake-browser", approx_last_used_time: "2026-10-02T19:05:00.000000+00:00", client_info: { os: "Windows", platform: "Chrome", location: null } },
];
let authSessions = startingDevices();
const accountChanges: Record<string, unknown>[] = [];
const EMAIL_CODE = "123456";
let emailCodeSent = false;
const emailTokens = new Set<string>();
let newTokens = 0;
const backupNonces = new Set<string>();
const BACKUP_KEY = "backupkey";
const PHONE_CODE = "654321";
const textedPhones = new Set<string>();
const phoneTokens = new Map<string, string>();
const accountState = {
  phone: null as string | null,
  sms: false,
  removed: null as string | null,
  resent: 0,
  /** PATCH /users/@me/agreements's agreements to the new terms. */
  agreements: 0,
  reviews: [] as { id: string; signal: number; user_input: string }[],
};
const HARVEST_BACKENDS = ["users", "messages", "guilds", "activities", "analytics", "zendesk", "ads", "programs"];
const HARVEST_COOLDOWN_MS = 30 * 24 * 3600 * 1000;
let harvest: Record<string, unknown> | null = null;
const dataState = {
  requests: [] as { backends: string[] | null }[],
  consents: [] as { grant: string[]; revoke: string[] }[],
  emails: [] as Record<string, boolean>[],
};
const consents: Record<string, boolean> = { personalization: false, usage_statistics: true };
const emailCategories: Record<string, boolean> = {
  communication: true,
  social: true,
  tips: true,
  recommendations_and_events: false,
  updates_and_announcements: true,
  family_center_digest: false,
};
const wireConsents = () => Object.fromEntries(Object.entries(consents).map(([kind, consented]) => [kind, { consented }]));
let securityKeys = [{ id: "1219430671865610261", type: 1, name: "AlienKey", last_used: null as string | null }];
/** The tickets POST /users/@me/mfa/webauthn/credentials gave, each taken once. */
const keyTickets = new Set<string>();
/** The challenge a new passkey's creation options carry, in base64url. */
const KEY_CHALLENGE = "bmV3LWtleQ";
const SPAM_WARNING = "1411751868690075770";

/** Alice's account as Discord's settings read it from GET /users/@me. */
function aliceAccount(email: string) {
  return {
    ...wireUser(users.alice),
    email,
    verified: true,
    phone: accountState.phone,
    mfa_enabled: serverSettings.alice_mfa,
    age_verification_status: 4,
    authenticator_types: [
      ...(securityKeys.length > 0 ? [1] : []),
      ...(serverSettings.alice_mfa ? [2] : []),
      ...(accountState.sms ? [3] : []),
    ],
  };
}

/** Alice's Safety Hub: limited by a warning for spam until 2099, and an
 *  older one expired. */
function aliceSafetyHub() {
  const reviewed = accountState.reviews.some((review) => review.id === SPAM_WARNING);
  return {
    account_standing: { state: 200 },
    is_dsa_eligible: true,
    is_appeal_eligible: true,
    username: users.alice.username,
    appeal_eligibility: [2],
    classifications: [
      {
        id: SPAM_WARNING,
        classification_type: 3030,
        description: "Spam",
        explainer_link: "https://discord.com/safety/360043709612-our-policies",
        actions: [{ id: "1", action_type: 4, descriptions: ["Warning"] }],
        max_expiration_time: "2099-01-01T00:00:00+00:00",
        flagged_content: [],
        is_coppa: false,
        is_spam: false,
        appeal_ingestion_type: 2,
        ...(reviewed ? { appeal_status: { status: 1 } } : {}),
      },
      {
        id: "1300000000000000000",
        classification_type: 290,
        description: "Harassment",
        explainer_link: null,
        actions: [],
        max_expiration_time: "2024-01-01T00:00:00+00:00",
        flagged_content: [],
        is_coppa: false,
        is_spam: false,
        appeal_ingestion_type: 2,
      },
    ],
    guild_classifications: [],
  };
}

const fakeBackupCodes = () => ["k3m9x2qa", "p7v4n8tz", "c2w6r5hy", "d8f3j1ls", "q9e4u7bn", "m5t2y8gk", "h6z3x9pw", "r4b7c1vd"]
  .map((code, index) => ({ user_id: ALICE, code, consumed: index === 0 }));

/** A form error on one field, as Discord answers a form it refuses. */
function fieldError(field: string, code: string, message: string) {
  return json({ message: "Invalid Form Body", code: 50035, errors: { [field]: { _errors: [{ code, message }] } } }, 400);
}

/** A new login for Alice, which the API takes from now on. */
function newLogin(): string {
  newTokens++;
  apiToken = `${TOKEN}.new${newTokens}`;
  return apiToken;
}

/** RFC 6238's code for a base32 secret now, as an authenticator app shows it. */
function totpCode(secret: string, at = Date.now()): string | null {
  const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
  let bits = "";
  for (const char of secret.toUpperCase().replace(/=+$/, "")) {
    const value = alphabet.indexOf(char);
    if (value < 0) return null;
    bits += value.toString(2).padStart(5, "0");
  }
  const key = Buffer.from((bits.match(/.{8}/g) ?? []).map((byte) => parseInt(byte, 2)));
  const counter = Buffer.alloc(8);
  counter.writeBigUInt64BE(BigInt(Math.floor(at / 30_000)));
  const mac = createHmac("sha1", key).update(counter).digest();
  const offset = mac[mac.length - 1]! & 15;
  const code = (mac.readUInt32BE(offset) & 0x7fffffff) % 1_000_000;
  return String(code).padStart(6, "0");
}

/** Answers Alice's account security's requests, or null for any other. */
async function accountSecurity(req: Request, method: string, path: string): Promise<Response | null> {
  const body = async (): Promise<any> => req.json().catch(() => ({}));
  if (method === "GET" && path === "/auth/sessions") return json({ user_sessions: authSessions });
  if (method === "POST" && path === "/auth/sessions/logout") {
    const hashes: string[] = ((await body()).session_id_hashes ?? []).map(String);
    if (hashes.length === 0 || hashes.length > 64) return fieldError("session_id_hashes", "BASE_TYPE_BAD_LENGTH", "Must be between 1 and 64 in length.");
    authSessions = authSessions.filter((session) => !hashes.includes(session.id_hash));
    return empty();
  }
  let analytics: RegExpMatchArray | null = null;
  if (method === "GET" && (analytics = path.match(/^\/guilds\/(\d+)\/analytics\/([a-z-]+\/[a-z-]+)$/))) {
    insightsAsks.push({ list: analytics[2], query: new URL(req.url).search.slice(1) });
    if (analytics[1] !== GUILD) return json({ message: "Missing Permissions", code: 50013 }, 403);
    return json(INSIGHTS[analytics[2]] ?? []);
  }
  if (method === "GET" && path === "/application-directory-static/categories") {
    return json([{ id: 1, name: "Games" }, { id: 2, name: "Moderation" }]);
  }
  if (method === "GET" && path === "/application-directory-static/search") {
    const params = new URL(req.url).searchParams;
    const query = (params.get("query") ?? "").toLowerCase();
    const category = params.get("category_id");
    const page = Math.max(1, Number(params.get("page") ?? 1));
    directorySearches.push({ query, category: category === null ? null : Number(category), page });
    const found = DIRECTORY_APPS.filter((app) => (category === null || app.categories.some((each) => String(each.id) === category)) && (app.name.toLowerCase().includes(query) || app.directory_entry.short_description.toLowerCase().includes(query)));
    const pages = Math.max(1, Math.ceil(found.length / 2));
    return json({ results: found.slice((page - 1) * 2, page * 2).map((data) => ({ type: 1, data })), num_pages: pages, counts_by_category: {}, type: 1, load_id: "load" });
  }
  let directoryApp: RegExpMatchArray | null;
  if (method === "GET" && (directoryApp = path.match(/^\/application-directory-static\/applications\/(\d+)$/))) {
    const found = DIRECTORY_APPS.find((app) => app.id === directoryApp![1]);
    return found ? json(found) : json({ message: "Unknown Application", code: 10002 }, 404);
  }
  if (method === "GET" && path === "/games/autocomplete") {
    const typed = (new URL(req.url).searchParams.get("q") ?? "").toLowerCase();
    gameSearches.push(typed);
    return json(MENTION_GAMES.filter((game) => typed && game.name.toLowerCase().includes(typed)).map((game) => ({ id: game.id, name: game.name, icon: null })));
  }
  if (method === "GET" && path === "/games") {
    const ids = new URL(req.url).searchParams.getAll("game_ids");
    return json(MENTION_GAMES.filter((game) => ids.includes(game.id)));
  }
  if (method === "POST" && path === "/hypesquad/online") {
    const house = Number((await body()).house_id);
    if (![1, 2, 3].includes(house)) return fieldError("house_id", "BASE_TYPE_CHOICES", "Value must be one of (1, 2, 3).");
    hypesquad.push(house);
    return empty();
  }
  if (method === "DELETE" && path === "/hypesquad/online") {
    hypesquad.push(0);
    return empty();
  }
  if (method === "POST" && path === "/users/@me/pomelo-attempt") {
    const username = String((await body()).username ?? "").toLowerCase();
    const known = [...Object.values(users), ...Object.values(strangers)].some((user) => user.username === username && user.id !== ALICE);
    return json({ taken: known });
  }
  if (method === "PUT" && path === "/users/@me/email") {
    emailCodeSent = true;
    return empty();
  }
  if (method === "POST" && path === "/users/@me/email/verify-code") {
    if (!emailCodeSent || String((await body()).code) !== EMAIL_CODE) return fieldError("code", "INVALID_CODE", "Invalid verification code.");
    const token = `email-token-${emailTokens.size + 1}`;
    emailTokens.add(token);
    return json({ token });
  }
  if (method === "POST" && path === "/users/@me/mfa/totp/enable") {
    const sent = await body();
    if (sent.password !== FAKE_PASSWORD) return fieldError("password", "PASSWORD_DOES_NOT_MATCH", "Password does not match.");
    if (serverSettings.alice_mfa) return json({ message: "This account already has two-factor authentication.", code: 60001 }, 400);
    if (!sent.secret || !sent.code) return json({ message: "Valid password provided", code: 60005 }, 400);
    const secret = String(sent.secret);
    if (secret.length !== 32 || totpCode(secret) === null) return fieldError("secret", "INVALID_SECRET", "Invalid secret.");
    if (String(sent.code) !== totpCode(secret)) return json({ message: "Invalid two-factor code", code: 60008 }, 400);
    serverSettings.alice_mfa = true;
    accountChanges.push({ mfa: true });
    dispatch("USER_UPDATE", { ...wireUser(users.alice), mfa_enabled: true });
    return json({ token: newLogin(), backup_codes: fakeBackupCodes() });
  }
  if (method === "POST" && path === "/users/@me/mfa/totp/disable") {
    // Discord always confirms turning it off with it.
    const held = heldForMfa(req);
    if (held) return held;
    serverSettings.alice_mfa = false;
    accountChanges.push({ mfa: false });
    dispatch("USER_UPDATE", { ...wireUser(users.alice), mfa_enabled: false });
    return json({ token: newLogin() });
  }
  if (method === "POST" && path === "/auth/verify/view-backup-codes-challenge") {
    if ((await body()).password !== FAKE_PASSWORD) return fieldError("password", "PASSWORD_DOES_NOT_MATCH", "Password does not match.");
    const nonce = `view-nonce-${backupNonces.size + 1}`;
    backupNonces.add(nonce);
    return json({ nonce, regenerate_nonce: `regenerate-${nonce}` });
  }
  if (method === "POST" && path === "/users/@me/mfa/codes-verification") {
    const sent = await body();
    if (!backupNonces.delete(String(sent.nonce))) return json({ message: "Invalid nonce", code: 60011 }, 400);
    if (sent.key !== BACKUP_KEY) return json({ message: "Invalid key", code: 60011 }, 400);
    return json({ backup_codes: fakeBackupCodes() });
  }
  const passwordWrong = (sent: any) =>
    sent.password !== FAKE_PASSWORD ? fieldError("password", "PASSWORD_DOES_NOT_MATCH", "Password does not match.") : null;
  if (method === "POST" && path === "/users/@me/phone") {
    const sent = await body();
    if (typeof sent.phone === "string") {
      if (!/^\+\d{8,15}$/.test(sent.phone)) return fieldError("phone", "PHONE_NUMBER_INVALID", "Invalid phone number.");
      textedPhones.add(sent.phone);
      return empty();
    }
    const phone = phoneTokens.get(String(sent.phone_token ?? ""));
    if (!phone) return fieldError("phone_token", "PHONE_TOKEN_INVALID", "Verify the phone number first.");
    const wrong = passwordWrong(sent);
    if (wrong) return wrong;
    phoneTokens.delete(String(sent.phone_token));
    accountState.phone = phone;
    dispatch("USER_UPDATE", { ...wireUser(users.alice), phone });
    return empty();
  }
  if (method === "POST" && path === "/phone-verifications/verify") {
    const sent = await body();
    if (!textedPhones.has(String(sent.phone)) || String(sent.code) !== PHONE_CODE) return fieldError("code", "INVALID_CODE", "Invalid verification code.");
    const token = `phone-token-${phoneTokens.size + 1}`;
    phoneTokens.set(token, String(sent.phone));
    return json({ token });
  }
  if (method === "DELETE" && path === "/users/@me/phone") {
    const wrong = passwordWrong(await body());
    if (wrong) return wrong;
    accountState.phone = null;
    accountState.sms = false;
    return empty();
  }
  if (method === "POST" && (path === "/users/@me/mfa/sms/enable" || path === "/users/@me/mfa/sms/disable")) {
    const wrong = passwordWrong(await body());
    if (wrong) return wrong;
    const on = path.endsWith("enable");
    if (on && (!serverSettings.alice_mfa || !accountState.phone)) return json({ message: "SMS authentication needs 2FA and a phone number.", code: 60004 }, 400);
    accountState.sms = on;
    return empty();
  }
  if (method === "GET" && path === "/users/@me/mfa/webauthn/credentials") return json(securityKeys);
  if (method === "POST" && path === "/users/@me/mfa/webauthn/credentials") {
    const sent = await body();
    if (sent.ticket === undefined && sent.credential === undefined) {
      const ticket = `key-ticket-${keyTickets.size + 1}`;
      keyTickets.add(ticket);
      const challenge = JSON.stringify({ publicKey: { challenge: KEY_CHALLENGE, timeout: 60000, rp: { id: "discord.com", name: "Discord" }, user: { id: Buffer.from(ALICE).toString("base64url"), name: "alice", displayName: "Alice" }, pubKeyCredParams: [{ type: "public-key", alg: -7 }, { type: "public-key", alg: -257 }], excludeCredentials: [{ type: "public-key", id: PASSKEY_ID }], authenticatorSelection: { residentKey: "preferred", userVerification: "preferred" }, attestation: "none" } });
      return json({ ticket, challenge });
    }
    if (typeof sent.ticket !== "string" || !keyTickets.delete(sent.ticket)) return json({ message: "Invalid MFA ticket", code: 60006 }, 400);
    if (typeof sent.name !== "string" || sent.name.length < 1 || sent.name.length > 32) return json({ message: "Invalid Form Body", code: 50035, errors: { name: { _errors: [{ code: "BASE_TYPE_BAD_LENGTH", message: "Must be between 1 and 32 in length." }] } } }, 400);
    let made: { id?: unknown; rawId?: unknown; type?: unknown; response?: { clientDataJSON?: unknown; attestationObject?: unknown } };
    try {
      made = JSON.parse(String(sent.credential));
      const client = JSON.parse(Buffer.from(String(made.response?.clientDataJSON), "base64url").toString("utf8"));
      const ok = made.type === "public-key" && typeof made.id === "string" && made.rawId === made.id && typeof made.response?.attestationObject === "string" && made.response.attestationObject.length > 0 && client.type === "webauthn.create" && client.challenge === KEY_CHALLENGE && client.origin === "https://discord.com";
      if (!ok) throw new Error("not a new credential");
    } catch {
      return json({ message: "Invalid WebAuthn credential", code: 60011 }, 400);
    }
    const first = securityKeys.length === 0 && !serverSettings.alice_mfa;
    const added = { id: String(1219430671865610300n + BigInt(keyTickets.size + securityKeys.length + 1)), type: 1, name: sent.name, last_used: null as string | null };
    securityKeys.push(added);
    return json({ id: added.id, type: "WEBAUTHN", name: added.name, backup_codes: first ? [{ user_id: ALICE, code: "keycode1", consumed: false }] : [] });
  }
  let renamed: RegExpMatchArray | null;
  if (method === "PATCH" && (renamed = path.match(/^\/users\/@me\/mfa\/webauthn\/credentials\/(\d+)$/))) {
    const found = securityKeys.find((key) => key.id === renamed![1]);
    if (!found) return json({ message: "Unknown authenticator", code: 10079 }, 404);
    const name = (await body()).name;
    if (typeof name !== "string" || name.length < 1 || name.length > 32) return json({ message: "Invalid Form Body", code: 50035 }, 400);
    found.name = name;
    return json(found);
  }
  // Approving another device's login from its QR code's link: the
  // fingerprint gives a handshake token, which finishes or cancels it. A
  // fingerprint starting "gone" is one whose code expired.
  if (method === "POST" && path === "/users/@me/remote-auth") {
    const fingerprint = (await body()).fingerprint;
    if (typeof fingerprint !== "string" || !/^[\w-]{16,}$/.test(fingerprint)) return json({ message: "Invalid Form Body", code: 50035 }, 400);
    if (fingerprint.startsWith("gone")) return json({ message: "Unknown remote auth session", code: 10012 }, 404);
    const handshake = `handshake-${loginApprovals.length + 1}`;
    loginApprovals.push({ fingerprint, handshake, answer: null, temporary: undefined });
    return json({ handshake_token: handshake });
  }
  if (method === "POST" && (path === "/users/@me/remote-auth/finish" || path === "/users/@me/remote-auth/cancel")) {
    const sent = await body();
    const login = loginApprovals.find((known) => known.handshake === sent.handshake_token && !known.answer);
    if (!login) return json({ message: "Unknown remote auth session", code: 10012 }, 404);
    login.answer = path.endsWith("finish") ? "finished" : "cancelled";
    login.temporary = sent.temporary_token;
    return empty();
  }
  let key: RegExpMatchArray | null;
  if (method === "DELETE" && (key = path.match(/^\/users\/@me\/mfa\/webauthn\/credentials\/(\d+)$/))) {
    if (!securityKeys.some((found) => found.id === key![1])) return json({ message: "Unknown authenticator", code: 10079 }, 404);
    securityKeys = securityKeys.filter((found) => found.id !== key![1]);
    return empty();
  }
  if (method === "POST" && (path === "/users/@me/disable" || path === "/users/@me/delete")) {
    const wrong = passwordWrong(await body());
    if (wrong) return wrong;
    accountState.removed = path.endsWith("delete") ? "deleted" : "disabled";
    return empty();
  }
  if (method === "POST" && path === "/auth/verify/resend") {
    accountState.resent++;
    return empty();
  }
  if (method === "PATCH" && path === "/users/@me/agreements") {
    accountState.agreements++;
    return empty();
  }
  if (method === "GET" && path === "/users/@me/harvest") return harvest ? json(harvest) : empty();
  if (method === "POST" && path === "/users/@me/harvest") {
    const sent = await body();
    const created = harvest ? Date.parse(String(harvest.created_at)) : 0;
    if (harvest && Date.now() - created < HARVEST_COOLDOWN_MS) return json({ message: "You are on cooldown for requesting your data.", code: 0 }, 400);
    const asked = Array.isArray(sent.backends) ? sent.backends.map(String).filter((kind) => HARVEST_BACKENDS.includes(kind)) : [];
    dataState.requests.push({ backends: Array.isArray(sent.backends) ? asked : null });
    const now = new Date().toISOString();
    harvest = {
      harvest_id: "1319498748052639754",
      user_id: users.alice.id,
      email: world?.email ?? "alice@example.org",
      state: "INCOMPLETE",
      status: 0,
      created_at: now,
      completed_at: null,
      polled_at: null,
      backends: Object.fromEntries((asked.length ? asked : HARVEST_BACKENDS).map((kind) => [kind, "INITIAL"])),
      updated_at: now,
      shadow_run: false,
      harvest_metadata: { user_is_staff: false, sla_email_sent: false, bypass_cooldown: false },
    };
    return json(harvest);
  }
  if (method === "GET" && path === "/users/@me/consent") return json(wireConsents());
  if (method === "POST" && path === "/users/@me/consent") {
    const sent = await body();
    const list = (value: unknown) => (Array.isArray(value) ? value.map(String) : []);
    const [grant, revoke] = [list(sent.grant), list(sent.revoke)];
    // usage_statistics is only read by GET; the web client changes it with the same call.
    for (const kind of [...grant, ...revoke]) if (!(kind in consents)) return fieldError("grant", "BASE_TYPE_CHOICES", "Value must be one of {'personalization', 'usage_statistics'}.");
    dataState.consents.push({ grant, revoke });
    for (const kind of grant) consents[kind] = true;
    for (const kind of revoke) consents[kind] = false;
    return json(wireConsents());
  }
  if (method === "GET" && path === "/users/@me/email-settings") return json({ initialized: true, categories: emailCategories });
  if (method === "PATCH" && path === "/users/@me/email-settings") {
    const sent = (await body()).settings?.categories ?? {};
    for (const kind of Object.keys(sent)) if (!(kind in emailCategories)) return fieldError("settings", "BASE_TYPE_CHOICES", "Unknown email category.");
    dataState.emails.push(sent);
    for (const [kind, on] of Object.entries(sent)) emailCategories[kind] = Boolean(on);
    return json({ initialized: true, categories: emailCategories });
  }
  if (method === "GET" && path === "/safety-hub/@me") return json(aliceSafetyHub());
  let review: RegExpMatchArray | null;
  if (method === "PUT" && (review = path.match(/^\/safety-hub\/request-review\/(\d+)$/))) {
    const sent = await body();
    if (!aliceSafetyHub().classifications.some((found) => found.id === review![1])) return json({ message: "Unknown classification", code: 10000 }, 404);
    const signal = Number(sent.signal);
    if (!Number.isInteger(signal) || signal < 0 || signal > 3) return fieldError("signal", "BASE_TYPE_CHOICES", "Value must be one of {0, 1, 2, 3}.");
    const note = String(sent.user_input ?? "");
    if (note.length > 1000) return fieldError("user_input", "BASE_TYPE_MAX_LENGTH", "Must be 1000 or fewer in length.");
    accountState.reviews.push({ id: review[1]!, signal, user_input: note });
    return json({ appeal_id: `${accountState.reviews.length}` });
  }
  if (method === "POST" && path === "/age-verification/verify") {
    return json({ verification_request_id: "00000000-0000-4000-8000-000000000000", verification_vendor_name: "K_ID", verification_webview_url: "https://example.org/age-check" });
  }
  let menu: RegExpMatchArray | null;
  if (method === "GET" && (menu = path.match(/^\/reporting\/menu\/(\w+)$/))) {
    const found = reportMenu(menu[1]!);
    return found ? json(found) : json({ message: "Unknown report menu", code: 10000 }, 404);
  }
  let report: RegExpMatchArray | null;
  if (method === "POST" && (report = path.match(/^\/reporting\/(\w+)$/))) {
    const kind = report[1]!;
    if (!reportMenu(kind)) return json({ message: "Unknown report menu", code: 10000 }, 404);
    const wrong = reportRefused(kind, await body());
    if (wrong) return fieldError("report", "BASE_TYPE_INVALID", wrong);
    return json({ report_id: String(reportsTaken.length) });
  }
  return null;
}

// --- Reports -------------------------------------------------------------------
// GET /reporting/menu/message and /reporting/menu/user answer with a report
// menu in the shape of docs.discord.food's Report Menu: nodes with children
// (name, target) and a next or submit button, elements (checkbox, dropdown,
// free_text, previews, breadcrumbs), a success node whose elements offer to
// block, ignore or (a message) delete, and a fail node. Anything else is 404.
// POST /reporting/{message|user}, the menu's postback_url (`/api/reporting/...`),
// takes the way through the menu (`breadcrumbs`, from the root to a node with a
// report_type), `elements` (name to a list of strings, only the submitting
// elements of the nodes passed, as the menu allows), the menu's `name`,
// `version`, `variant` and `language`, and the reported thing: `channel_id` and
// `message_id` of a message not Alice's, or `user_id` of someone else.
// A body with any other field, or one the menu wouldn't allow, is 400. It
// answers {report_id}. GET /_control/reports lists the reports taken.
const reportsTaken: Record<string, unknown>[] = [];
const REPORT_ROOT = 1;
const REPORT_SUCCESS = 90;
const REPORT_FAIL = 91;
type ReportNode = {
  id: number; key: string; header: string; subheader: string | null; info: string | null;
  children: [string, number][]; elements: ReportElement[]; button: { type: string; target: number | null } | null;
  report_type: string | null; is_multi_select_required: boolean; is_auto_submit: boolean;
};
type ReportElement = { name: string; type: string; data: unknown; should_submit_data: boolean; skip_if_unlocalized: boolean; is_localized: boolean };
const reportElement = (name: string, type: string, data: unknown = null, submit = false): ReportElement =>
  ({ name, type, data, should_submit_data: submit, skip_if_unlocalized: false, is_localized: true });
const reportNode = (id: number, key: string, header: string, rest: Partial<ReportNode> = {}): ReportNode => ({
  id, key, header, subheader: null, info: null, children: [], elements: [], button: null, report_type: null,
  is_multi_select_required: false, is_auto_submit: false, ...rest,
});
function reportMenu(kind: string) {
  if (kind !== "message" && kind !== "user") return null;
  const preview = reportElement(`${kind}_preview`, `${kind}_preview`);
  const crumbs = reportElement("breadcrumbs", "breadcrumbs");
  const submit = { type: "submit", target: null };
  const nodes: ReportNode[] = [
    reportNode(REPORT_ROOT, `${kind.toUpperCase()}_ROOT`, "What's going on?", {
      subheader: kind === "message" ? "Tell us what is wrong with this message." : "Tell us what is wrong with this profile.",
      children: [["It's abusive or harmful", 2], ["It's spam", 3], ["Something else", 4]],
      elements: [preview, crumbs],
    }),
    reportNode(2, "ABUSE_KINDS", "How is it abusive?", {
      subheader: "Select all that apply.",
      elements: [reportElement("abuse_kinds", "checkbox", [["harassment", "Harassment", "Insults, bullying or threats"], ["hate", "Hate speech"]], true), crumbs],
      button: { type: "next", target: 5 }, is_multi_select_required: true,
    }),
    reportNode(3, "SPAM_SUBMIT", "Report Summary", { subheader: "Review your report before submitting.", elements: [crumbs], button: submit, report_type: `${kind}_spam` }),
    reportNode(4, "OTHER_TOPIC", "What is it about?", {
      elements: [reportElement("topic", "dropdown", { title: "Topic", options: [{ value: "scam", label: "A scam" }, { value: "other", label: "Something else" }] }, true), crumbs],
      button: { type: "next", target: 5 },
    }),
    reportNode(5, "DETAILS_SUBMIT", "Tell us more", {
      info: "You can leave this empty.",
      elements: [reportElement("details", "free_text", { title: "Anything else we should know?", subtitle: null, placeholder: "Type here", rows: 4, character_limit: 200, pattern: null }, true), crumbs],
      button: submit, report_type: `${kind}_report`,
    }),
    reportNode(REPORT_SUCCESS, "SUCCESS", "Thanks for reporting", {
      subheader: "Our Safety team reviews every report.",
      elements: [
        reportElement("success", "success"), reportElement("block_users", "block_users"), reportElement("ignore_users", "ignore_users"),
        ...(kind === "message" ? [reportElement("delete_message", "delete_message")] : []), reportElement("mute_users", "mute_users"),
      ],
      button: { type: "done", target: null },
    }),
    reportNode(REPORT_FAIL, "FAIL", "Something went wrong", { elements: [reportElement("fail", "fail")], button: { type: "cancel", target: null } }),
  ];
  return {
    name: kind, variant: "3", version: "1.0", language: "en", postback_url: `/api/reporting/${kind}`,
    root_node_id: REPORT_ROOT, success_node_id: REPORT_SUCCESS, fail_node_id: REPORT_FAIL,
    nodes: Object.fromEntries(nodes.map((node) => [String(node.id), node])),
  };
}
/** Why a report's body isn't one the menu allows, or null once it's taken. */
function reportRefused(kind: string, sent: Record<string, any>): string | null {
  const menu = reportMenu(kind)!;
  const nodes = menu.nodes as Record<string, ReportNode>;
  const known = new Set(["version", "variant", "name", "language", "breadcrumbs", "elements", ...(kind === "message" ? ["channel_id", "message_id"] : ["user_id", "reported_user_id"])]);
  for (const field of Object.keys(sent)) if (!known.has(field)) return `Unknown field ${field}.`;
  if (sent.name !== kind || sent.version !== menu.version || sent.variant !== menu.variant || typeof sent.language !== "string") return "The menu's name, version, variant and language must come back.";
  const path = sent.breadcrumbs;
  if (!Array.isArray(path) || !path.length || path.some((id) => !Number.isInteger(id) || !nodes[String(id)])) return "breadcrumbs must be node ids.";
  if (path[0] !== menu.root_node_id) return "breadcrumbs start at the root.";
  for (let at = 1; at < path.length; at++) {
    const from = nodes[String(path[at - 1])]!;
    if (!from.children.some(([, target]) => target === path[at]) && !(from.button?.type === "next" && from.button.target === path[at])) return "breadcrumbs go where the menu doesn't.";
  }
  const last = nodes[String(path[path.length - 1])]!;
  if (!last.report_type || last.button?.type !== "submit") return "breadcrumbs end where the menu doesn't submit.";
  const answers = sent.elements ?? {};
  if (typeof answers !== "object" || Array.isArray(answers)) return "elements is a map.";
  const allowed = new Map<string, ReportElement>();
  for (const id of path) for (const element of nodes[String(id)]!.elements) if (element.should_submit_data) allowed.set(element.name, element);
  for (const [name, value] of Object.entries<any>(answers)) {
    const element = allowed.get(name);
    if (!element) return `elements has ${name}, which the menu doesn't take.`;
    if (!Array.isArray(value) || value.some((one) => typeof one !== "string")) return `${name} is a list of strings.`;
    const data = element.data as any;
    if (element.type === "checkbox" && value.some((one) => !data.some((choice: string[]) => choice[0] === one))) return `${name} has an unknown choice.`;
    if (element.type === "dropdown" && (value.length !== 1 || !data.options.some((option: any) => option.value === value[0]))) return `${name} is one of its options.`;
    if (element.type === "free_text" && (value.length !== 1 || value[0]!.length > data.character_limit)) return `${name} is one text within its limit.`;
  }
  for (const id of path) {
    const node = nodes[String(id)]!;
    for (const element of node.elements) {
      if (element.type === "dropdown" && !answers[element.name]) return `${element.name} is needed.`;
      if (element.type === "checkbox" && node.is_multi_select_required && !answers[element.name]?.length) return `${element.name} needs a choice.`;
    }
  }
  const snowflake = (value: unknown) => typeof value === "string" && /^\d+$/.test(value);
  if (kind === "message") {
    if (!snowflake(sent.channel_id) || !snowflake(sent.message_id)) return "channel_id and message_id are snowflakes.";
    const found = messages.get(sent.channel_id)?.find((one) => one.id === sent.message_id);
    if (!found) return "Unknown message.";
    if (found.author.id === ALICE) return "You can't report your own message.";
  } else {
    // Discord's own check: "1 validation error for UserProfileReportSubmission user_id none is not an allowed value".
    if (sent.user_id == null) return "Validation error: 1 validation error for UserProfileReportSubmission\nuser_id\n  none is not an allowed value (type=type_error.none.not_allowed)";
    if (sent.reported_user_id !== undefined && sent.reported_user_id !== sent.user_id) return "reported_user_id and user_id name the same person.";
    if (!snowflake(sent.user_id) || !Object.values(users).some((one) => one.id === sent.user_id)) return "Unknown user.";
    if (sent.user_id === ALICE) return "You can't report yourself.";
  }
  reportsTaken.push({ ...sent });
  return null;
}


// --- Connections and authorized apps -------------------------------------------
// GET /users/@me/connections lists Alice's Steam account (with details) and
// her GitHub one, whose access was revoked; PATCH
// /users/@me/connections/{type}/{id} changes `visibility`,
// `metadata_visibility`, `show_activity` and `friend_sync` and answers with
// the connection, DELETE unlinks it, each telling the window with
// USER_CONNECTIONS_UPDATE. GET /connections/{type}/authorize answers with an
// example.org page for the services Discord adds, 400 for others, and for
// Bluesky and Mastodon without a `handle`. POST
// /users/@me/connections/domain/{domain} refuses with a proof until POST
// /_control/domain-proved. POST /integrations/{id}/join takes Steam's 5501. GET /oauth2/tokens lists one app she authorized, which DELETE
// /oauth2/tokens/{id} revokes. GET /_control/linked-state says what's left.
const startingConnections = () => [
  { type: "steam", id: "76561198000000001", name: "alice", verified: true, visibility: 1, metadata: { game_count: "12" }, metadata_visibility: 0, show_activity: true, friend_sync: false, two_way_link: false, revoked: false, integrations: [{ id: "5501", type: "twitch", account: { id: "9", name: "streamer" }, guild: { id: "1290000000000000042", name: "Streamer's Server", icon: null } }] },
  { type: "github", id: "4242", name: "alice-gh", verified: true, visibility: 0, metadata_visibility: 0, show_activity: false, friend_sync: false, two_way_link: false, revoked: true, integrations: [] },
];
let connections: any[] = startingConnections();
let domainProved = false;
let oauthTokens = [
  { id: "1300000000000000000", scopes: ["identify", "guilds"], application: { id: "1290000000000000000", name: "Statbot", icon: "abcdef", description: "Server statistics.", bot_public: true, flags: 0 } },
];

// --- Family Center ---
// GET /family-center/@me gives Alice's links and the last 7 days. She starts
// as a parent: linked with Bob, whose week it is, and waiting for Carol. POST
// /_control/family-state?as=teen makes her a teen Dave asked to link with,
// ?as=none an account Discord answers 403, and ?as=parent starts over; GET
// says her links by status. GET /family-center/@me/link-code gives a teen's
// code, for 10 minutes. POST /users/@me/linked-users takes Erin's id with
// FAMILY_CODE; PATCH there accepts (2), ends (3) or declines (4) the link
// with `linked_user_id`, and DELETE takes it away. Each sends USER_UPDATE.
const FAMILY_CODE = "fake-family-code";
type FamilyLink = { link_type: number; link_status: number; other: string; at: number };
type FamilySide = "parent" | "teen" | "none";
let familySide: FamilySide = "parent";
const startingFamily = (side: FamilySide): FamilyLink[] => {
  if (side === "none") return [];
  if (side === "teen") return [{ link_type: 1, link_status: 1, other: users.dave.id, at: Date.now() }];
  return [
    { link_type: 2, link_status: 2, other: users.bob.id, at: Date.now() },
    { link_type: 2, link_status: 1, other: users.carol.id, at: Date.now() },
  ];
};
let familyLinks: FamilyLink[] | null = null;
const familyNow = () => (familyLinks ??= startingFamily(familySide));
const wireFamily = () =>
  familyNow().map((link) => ({
    created_at: iso(link.at),
    updated_at: iso(link.at),
    link_status: link.link_status,
    link_type: link.link_type,
    requestor_id: link.link_type === 2 ? ALICE : link.other,
    user_id: link.other,
  }));

function familyWeek() {
  const teen = familyNow().find((link) => link.link_type === 2 && link.link_status === 2);
  const start = snowflake(Date.now() - 7 * 24 * 60 * 60 * 1000);
  if (!teen) return { range_start_id: start, actions: [], users: [], guilds: [], totals: {} };
  const action = (display_type: number, entity_id: string, increment: number) =>
    ({ event_id: snowflake(Date.now(), increment), user_id: teen.other, entity_id, display_type });
  return {
    teen_user_id: teen.other,
    range_start_id: start,
    actions: [
      action(1, strangers.erin!.id, 1),
      action(3, users.dave.id, 2),
      action(3, strangers.erin!.id, 3),
      // A group DM, which nothing here names.
      action(3, "1400000000000000999", 4),
      action(4, GUILD, 5),
    ],
    users: [wireUser(users.dave), wireUser(strangers.erin!)],
    guilds: [{ id: GUILD, name: "Test Server", icon: null }],
    totals: { 1: 1, 2: 0, 3: 12, 4: 1, 6: 95 },
  };
}

async function familyCenter(req: Request, method: string, path: string): Promise<Response | null> {
  const links = path === "/users/@me/linked-users";
  if (!links && !path.startsWith("/family-center/")) return null;
  if (familySide === "none") return json({ message: "Missing Access", code: 50001 }, 403);
  const people = () => familyNow().map((link) => wireUser(userById.get(link.other)!));
  if (method === "GET" && path === "/family-center/@me") {
    return json({ linked_users: wireFamily(), teen_audit_log: familyWeek(), users: people() });
  }
  if (method === "GET" && path === "/family-center/@me/link-code") {
    if (familySide !== "teen") return json({ message: "Missing Access", code: 50001 }, 403);
    return json({ link_code: FAMILY_CODE, expires_at: Date.now() + 10 * 60 * 1000 });
  }
  if (!links) return null;
  if (method === "GET") return json({ linked_users: wireFamily(), users: people() });
  const sent = (await req.json().catch(() => ({}))) as Record<string, unknown>;
  const changed = () => dispatch("USER_UPDATE", { ...wireUser(users.alice), linked_users: wireFamily() });
  if (method === "POST") {
    if (sent.code !== FAMILY_CODE) return fieldError("code", "INVALID_CODE", "Invalid code.");
    if (sent.recipient_id !== strangers.erin!.id) return json({ message: "Unknown User", code: 10013 }, 404);
    familyNow().push({ link_type: 2, link_status: 1, other: strangers.erin!.id, at: Date.now() });
    changed();
    return json({ linked_users: wireFamily(), users: people() });
  }
  const link = familyNow().find((one) => one.other === sent.linked_user_id);
  if (!link) return json({ message: "Unknown User", code: 10013 }, 404);
  if (method === "PATCH") {
    if (![2, 3, 4].includes(Number(sent.link_status))) return fieldError("link_status", "BASE_TYPE_CHOICES", "Invalid status.");
    // Only who was asked accepts.
    if (sent.link_status === 2 && (link.link_type !== 1 || link.link_status !== 1)) return json({ message: "Missing Access", code: 50001 }, 403);
    link.link_status = Number(sent.link_status);
    link.at = Date.now();
  } else if (method === "DELETE") {
    familyLinks = familyNow().filter((one) => one !== link);
  } else return null;
  changed();
  return json(wireFamily());
}

const CONNECTABLE = new Set(["amazon-music", "battlenet", "bluesky", "bungie", "crunchyroll", "ebay", "epicgames", "facebook", "github", "leagueoflegends", "letterboxd", "mastodon", "paypal", "playstation", "reddit", "riotgames", "roblox", "spotify", "steam", "tiktok", "twitch", "twitter", "xbox", "youtube"]);

function accountLinks(req: Request, method: string, path: string): Promise<Response | null> | Response | null {
  if (method === "GET" && path === "/users/@me/connections") return json(connections);
  let found: RegExpMatchArray | null;
  const changed = () => dispatch("USER_CONNECTIONS_UPDATE", { user_id: ALICE });
  if (method === "POST" && (found = path.match(/^\/users\/@me\/connections\/domain\/([^/]+)$/))) {
    const domain = decodeURIComponent(found[1]!);
    if (!domainProved) return json({ message: "Unable to validate domain.", code: 50187, proof: "dh=fakeproof" }, 400);
    const linked = { type: "domain", id: domain, name: domain, verified: true, visibility: 1, metadata_visibility: 0, show_activity: false, friend_sync: false, two_way_link: false, revoked: false, integrations: [] };
    connections.push(linked);
    changed();
    return json(linked);
  }
  if (method === "POST" && (found = path.match(/^\/integrations\/(\d+)\/join$/))) {
    return found[1] === "5501" ? empty() : json({ message: "Unknown Integration", code: 10005 }, 404);
  }
  if ((found = path.match(/^\/users\/@me\/connections\/([\w-]+)\/([^/]+)$/)) && (method === "PATCH" || method === "DELETE")) {
    const [, type, id] = found;
    const connection = connections.find((one) => one.type === type && one.id === id);
    if (!connection) return json({ message: "Unknown Connection", code: 10017 }, 404);
    if (method === "DELETE") {
      connections = connections.filter((one) => one !== connection);
      changed();
      return empty();
    }
    return (async () => {
      const sent: any = await req.json().catch(() => ({}));
      for (const field of ["visibility", "metadata_visibility"] as const) {
        if (field in sent) connection[field] = Number(sent[field]) === 1 ? 1 : 0;
      }
      for (const field of ["show_activity", "friend_sync"] as const) {
        if (field in sent) connection[field] = Boolean(sent[field]);
      }
      changed();
      return json(connection);
    })();
  }
  if (method === "GET" && (found = path.match(/^\/connections\/([\w-]+)\/authorize$/))) {
    if (!CONNECTABLE.has(found[1]!)) return json({ message: "Invalid connection type", code: 50035 }, 400);
    const handle = new URL(req.url).searchParams.get("handle");
    if (["bluesky", "mastodon"].includes(found[1]!)) {
      if (!handle) return fieldError("handle", "BASE_TYPE_REQUIRED", "This field is required");
      return json({ url: `https://example.org/connect/${found[1]}?handle=${handle}` });
    }
    return json({ url: `https://example.org/connect/${found[1]}` });
  }
  if (method === "GET" && path === "/oauth2/tokens") return json(oauthTokens);
  if (method === "DELETE" && (found = path.match(/^\/oauth2\/tokens\/(\d+)$/))) {
    if (!oauthTokens.some((token) => token.id === found![1])) return json({ message: "Unknown OAuth2 token", code: 10012 }, 404);
    oauthTokens = oauthTokens.filter((token) => token.id !== found![1]);
    return empty();
  }
  return null;
}

// --- Server Boosts and gifts ---------------------------------------------------
// GET /users/@me/guilds/premium/subscription-slots lists Alice's three
// boosts: one on "Server" that can move, one unused, and one on "Server"
// still on its cooldown. PUT /guilds/{id}/premium/subscriptions with
// `user_premium_guild_subscription_slot_ids` puts them on a server she is
// in, from wherever they were, and starts their 7-day cooldown; one on
// cooldown is refused. POST .../subscription-slots/{id}/cancel and /uncancel
// cancel one and keep it again. GET /guilds/{id}/premium/subscriptions and
// /powerups list the server's boosts and what they're spent on. GET
// /users/@me/entitlements/gifts lists the
// gifts she bought, two months of Nitro and a year of it, and GET
// /users/@me/entitlements/gift-codes the links made for them, one to begin
// with; POST makes another while she has a gift of that kind without one,
// and DELETE .../gift-codes/{code} revokes one. GET /_control/boost-state
// and /_control/gift-state say what's left.
const BOOST_COOLDOWN = 7 * 86_400_000;
const NITRO_SKU = "521847234246082599";
const NITRO_MONTHLY = "511651880837840896";
const NITRO_YEARLY = "511651885459963904";
type BoostSlot = { id: string; subscription_id: string; canceled: boolean; cooldown_ends_at: string | null; premium_guild_subscription: Record<string, unknown> | null };
let appliedBoosts = 0;
function appliedBoost(guild: string) {
  appliedBoosts += 1;
  return { id: `15100000000000000${String(appliedBoosts).padStart(2, "0")}`, guild_id: guild, user_id: ALICE, ended: false, pause_ends_at: null };
}
// The subscription at "Billing" below pays for them.
const boostSlots: BoostSlot[] = [
  { id: "1500000000000000001", subscription_id: "1670000000000000001", canceled: false, cooldown_ends_at: null, premium_guild_subscription: appliedBoost(GUILD) },
  { id: "1500000000000000002", subscription_id: "1670000000000000001", canceled: false, cooldown_ends_at: null, premium_guild_subscription: null },
  { id: "1500000000000000003", subscription_id: "1670000000000000001", canceled: false, cooldown_ends_at: new Date(Date.now() + BOOST_COOLDOWN).toISOString(), premium_guild_subscription: appliedBoost(GUILD) },
];
// Each boost of "Server", by turns of those in it, a day apart, and what
// they're spent on: a level at 2 boosts and a perk at 3.
const boostId = (at: number, index: number) => String((BigInt(at - 1_420_070_400_000) << 22n) + BigInt(index));
const guildBoosts = Array.from({ length: 40 }, (_, index) => {
  const user = [users.bob, users.carol, users.alice][index % 3]!;
  const at = Date.now() - (index + 1) * DAY;
  const ended = index >= 31;
  const ends = ended ? new Date(at + DAY / 2) : index === 0 ? new Date(Date.now() + 2 * DAY) : null;
  return { id: boostId(at, index), guild_id: GUILD, user_id: user.id, user, ended, pause_ends_at: null, ...(ends && { ends_at: ends.toISOString() }) };
});
const powerup = (id: string, category_type: string, boost_price: number, days?: number) => ({
  id, type: 13, sku_id: `9${id}`, guild_id: GUILD, deleted: false,
  ends_at: days === undefined ? null : new Date(Date.now() + days * DAY).toISOString(),
  sku: { id: `9${id}`, product_line: 13, powerup_metadata: { boost_price, purchase_limit: 1, category_type } },
});
const powerups = [powerup("1530000000000000001", "level", 2), powerup("1530000000000000002", "perk", 3, 5)];
const giftable = (id: string, plan: string, interval: number) => ({
  id, type: 6, sku_id: NITRO_SKU, application_id: "521842831262875670", user_id: ALICE, deleted: false, consumed: false,
  starts_at: null, ends_at: null, promotion_id: null, gift_code_flags: 0,
  subscription_plan: { id: plan, name: interval === 1 ? "Nitro Monthly" : "Nitro Yearly", interval, interval_count: 1, sku_id: NITRO_SKU },
});
const giftables = [giftable("1520000000000000001", NITRO_MONTHLY, 1), giftable("1520000000000000002", NITRO_MONTHLY, 1), giftable("1520000000000000003", NITRO_YEARLY, 2)];
let madeGiftCodes = 0;
function giftCode(plan: string) {
  madeGiftCodes += 1;
  return {
    code: `AliceGiftLink${String(madeGiftCodes).padStart(4, "0")}`, sku_id: NITRO_SKU, application_id: "521842831262875670",
    subscription_plan_id: plan, uses: 0, max_uses: 1, redeemed: false, flags: 0,
    expires_at: new Date(Date.now() + 48 * 3_600_000).toISOString(),
  };
}
let giftCodes = [giftCode(NITRO_MONTHLY)];

function inventory(req: Request, method: string, path: string): Promise<Response | null> | Response | null {
  let found: RegExpMatchArray | null;
  if (method === "GET" && path === "/users/@me/guilds/premium/subscription-slots") return json(boostSlots);
  if (method === "POST" && (found = path.match(/^\/users\/@me\/guilds\/premium\/subscription-slots\/(\d+)\/(cancel|uncancel)$/))) {
    const slot = boostSlots.find((one) => one.id === found![1]);
    if (!slot) return notFound("Unknown Premium Guild Subscription Slot", 10000);
    slot.canceled = found[2] === "cancel";
    return json(slot);
  }
  // The server's boosts: 31 that last, Bob's one that ends soon, and older
  // ones that ended, which only `include_ended` lists.
  if (method === "GET" && path === `/guilds/${GUILD}/premium/subscriptions`) {
    const ended = new URL(req.url).searchParams.get("include_ended") === "true";
    return json(guildBoosts.filter((boost) => ended || !boost.ended));
  }
  if (method === "GET" && path === `/guilds/${GUILD}/powerups`) return json(powerups);
  if (method === "PUT" && (found = path.match(/^\/guilds\/(\d+)\/premium\/subscriptions$/))) {
    const guild = found[1]!;
    if (guild !== GUILD && !fillers.some((filler) => filler.id === guild)) return notFound("Unknown Guild", 10004);
    return (async () => {
      const sent: any = await req.json().catch(() => ({}));
      const ids: string[] = Array.isArray(sent.user_premium_guild_subscription_slot_ids) ? sent.user_premium_guild_subscription_slot_ids.map(String) : [];
      const slots = ids.map((id) => boostSlots.find((one) => one.id === id));
      if (!ids.length || slots.some((slot) => !slot)) return json({ message: "Invalid Form Body", code: 50035 }, 400);
      if (slots.some((slot) => slot!.cooldown_ends_at && Date.parse(slot!.cooldown_ends_at) > Date.now())) {
        return json({ message: "This Boost is on cooldown", code: 50035 }, 400);
      }
      const applied = slots.map((slot) => {
        slot!.premium_guild_subscription = appliedBoost(guild);
        slot!.cooldown_ends_at = new Date(Date.now() + BOOST_COOLDOWN).toISOString();
        return slot!.premium_guild_subscription;
      });
      return json(applied);
    })();
  }
  if (method === "GET" && path === "/users/@me/entitlements/gifts") return json(giftables);
  if (path === "/users/@me/entitlements/gift-codes" && method === "GET") return json(giftCodes);
  if (path === "/users/@me/entitlements/gift-codes" && method === "POST") {
    return (async () => {
      const sent: any = await req.json().catch(() => ({}));
      const plan = String(sent.subscription_plan_id ?? "");
      const copies = giftables.filter((one) => one.sku_id === String(sent.sku_id) && one.subscription_plan.id === plan).length;
      const links = giftCodes.filter((one) => one.subscription_plan_id === plan).length;
      if (links >= copies) return json({ message: "You have no gift of that kind left to give.", code: 50035 }, 400);
      const made = giftCode(plan);
      giftCodes.push(made);
      dispatch("GIFT_CODE_CREATE", made);
      return json(made);
    })();
  }
  if (method === "DELETE" && (found = path.match(/^\/users\/@me\/entitlements\/gift-codes\/([\w-]+)$/))) {
    if (!giftCodes.some((one) => one.code === found![1])) return notFound("Unknown Gift Code", 10038);
    giftCodes = giftCodes.filter((one) => one.code !== found![1]);
    return empty();
  }
  return null;
}

// --- Billing ----------------------------------------------------------------
// Alice's subscriptions, payment methods and payments, as Discord's settings
// read and change them. She starts with a Server Boost subscription and one
// payment, and may subscribe to Nitro Basic or Nitro by the month or year.
// Each preview is in euros, 22% of tax included. An order is taken only with
// a purchase token, a saved method and the total expected; the same load_id
// again answers as before and charges nothing. POST /_control/billing?mode=
// makes the orders after it fail: `lost` charges and answers 503, `down`
// answers 503 and does nothing, `declined` refuses the card, `bank` asks for
// the bank's page, `dearer` raises every price by one euro, `no-method`
// leaves her no saved method; none brings it all back to normal. GET
// /_control/billing-orders lists each POST, PATCH and DELETE of a
// subscription or method as sent, with whether it `charged`.
let billingMode = "";
const billingOrders: Record<string, unknown>[] = [];
const billingAnswers = new Map<string, { status: number; body: unknown }>();
let billingSources: Record<string, any>[] | null = null;
/** Her methods: the Shop's, with when the card ends. */
function sourcesOfBilling() {
  billingSources ??= paymentSources.map((source: any) =>
    source.last_4 ? { ...source, expires_month: 12, expires_year: 2030 } : { ...source });
  return billingMode === "no-method" ? [] : billingSources;
}
const BASIC_SKU = "978380684370378762";
const BILLING_PLANS = [
  { id: "978380692553465866", name: "Nitro Basic Monthly", sku_id: BASIC_SKU, interval: 1, amount: 299 },
  { id: "1024422698568122368", name: "Nitro Basic Yearly", sku_id: BASIC_SKU, interval: 2, amount: 2999 },
  { id: NITRO_MONTHLY, name: "Nitro Monthly", sku_id: NITRO_SKU, interval: 1, amount: 999 },
  { id: NITRO_YEARLY, name: "Nitro Yearly", sku_id: NITRO_SKU, interval: 2, amount: 9999 },
];
const BOOST_PLAN = { id: "590665532894740483", interval: 1, amount: 499 };
type BillingItem = { id: string; plan_id: string; quantity: number };
type BillingSubscription = Record<string, unknown> & { id: string; type: number; status: number; items: BillingItem[] };
const billingDay = (days: number) => new Date(Date.now() + days * 86_400_000).toISOString();
const billingSubscription = (id: string, type: number, source: string, items: BillingItem[], days: number): BillingSubscription => ({
  id, type, status: 1, currency: "eur", payment_gateway: 1, payment_source_id: source, items,
  created_at: billingDay(0), current_period_start: billingDay(0), current_period_end: billingDay(days), trial_id: null, canceled_at: null,
});
const billingSubscriptions: BillingSubscription[] = [
  billingSubscription("1670000000000000001", 2, "1610000000000000001", [{ id: "1671000000000000001", plan_id: BOOST_PLAN.id, quantity: 1 }], 20),
];
const billingPayments: Record<string, unknown>[] = [
  { id: "1680000000000000001", amount: 499, tax: 90, tax_inclusive: true, currency: "eur", amount_refunded: 0, status: 1,
    description: "Server Boost", created_at: "2026-11-12T10:00:00.000000+00:00", flags: 0 },
];
const billingPlan = (id: string) => [...BILLING_PLANS, BOOST_PLAN].find((plan) => plan.id === id);
/** What a period of `items` costs; null for a plan there isn't. */
function billingInvoice(items: { plan_id: string; quantity?: number }[]) {
  let total = 0;
  let days = 30;
  for (const item of items) {
    const plan = billingPlan(String(item.plan_id));
    if (!plan) return null;
    total += (plan.amount + (billingMode === "dearer" ? 100 : 0)) * (item.quantity ?? 1);
    if (plan.interval === 2) days = 365;
  }
  return {
    id: "1690000000000000001", status: 1, currency: "eur", tax_inclusive: true, total, subtotal: total, tax: Math.round(total - total / 1.22),
    items: items.map((item) => ({ quantity: item.quantity ?? 1, subscription_plan_id: item.plan_id, unit_price: { currency: "eur", amount: billingPlan(item.plan_id)!.amount, exponent: 2 } })),
    subscription_period_start: billingDay(0), subscription_period_end: billingDay(days),
  };
}

function billingRoutes(req: Request, method: string, path: string, url: URL): Promise<Response | null> | Response | null {
  let found: RegExpMatchArray | null;
  if (method === "GET" && (found = path.match(/^\/store\/published-listings\/skus\/(\d+)\/subscription-plans$/))) {
    return json(BILLING_PLANS.filter((plan) => plan.sku_id === found![1]).map(({ amount, ...plan }) => ({
      ...plan, interval_count: 1, tax_inclusive: true,
      prices: { "0": { country_prices: { country_code: "IT", prices: [{ amount: amount + (billingMode === "dearer" ? 100 : 0), currency: "eur", exponent: 2 }] }, payment_source_prices: {} } },
    })));
  }
  if (!path.startsWith("/users/@me/billing/")) return null;
  const rest = path.slice("/users/@me/billing/".length);
  if (method === "GET" && rest === "payment-sources") return json(sourcesOfBilling());
  if (method === "GET" && rest === "payments") {
    const before = url.searchParams.get("before");
    return json([...billingPayments].reverse()
      .filter((payment) => !before || BigInt(String(payment.id)) < BigInt(before))
      .slice(0, Number(url.searchParams.get("limit") ?? 50)));
  }
  if (method === "GET" && rest === "subscriptions") return json(billingSubscriptions);
  if ((found = rest.match(/^payment-sources\/(\d+)$/))) {
    const sources = sourcesOfBilling();
    const source = sources.find((each) => each.id === found![1]);
    if (!source) return notFound("Unknown Payment Source", 10070);
    if (method === "GET") {
      return json({ ...source, billing_address: { name: "Alice Example", line_1: "Via Esempio 1", line_2: null, city: "Roma", state: "RM", postal_code: "00100", country: "IT" } });
    }
    if (method === "DELETE") {
      billingOrders.push({ method, path: rest, charged: false });
      sources.splice(sources.indexOf(source), 1);
      return empty();
    }
    if (method === "PATCH") {
      return (async () => {
        const sent: any = await req.json().catch(() => ({}));
        billingOrders.push({ method, path: rest, ...sent, charged: false });
        if (sent.default) for (const each of sources) each.default = each === source;
        return json(source);
      })();
    }
    return null;
  }
  if (!(found = rest.match(/^subscriptions(?:\/(\d+))?(\/preview)?$/))) return null;
  const [, id, preview] = found;
  const own = billingSubscriptions.find((each) => each.id === id);
  if (id && !own) return notFound("Unknown Subscription", 10074);
  if (method === "GET") return preview && own ? json(billingInvoice(own.items)) : null;
  if (method !== (id ? "PATCH" : "POST")) return null;
  return (async () => {
    const sent: any = await req.json().catch(() => ({}));
    const refused = (message: string, more = {}) => ({ status: 400, body: { message, code: 50035, ...more } });
    if (preview) {
      if (!sourcesOfBilling().some((source) => source.id === sent.payment_source_id)) return json(refused("Invalid Payment Source").body, 400);
      const invoice = billingInvoice(sent.items ?? own?.items ?? []);
      return invoice ? json(invoice) : json(refused("Unknown Subscription Plan").body, 400);
    }
    if (own && sent.status === 3) {
      billingOrders.push({ method, path: rest, ...sent, charged: false });
      if (billingMode === "down") return json({ message: "Service Unavailable" }, 503);
      own.status = 3;
      own.canceled_at = billingDay(0);
      return json(own);
    }
    const loadId = String(sent.load_id ?? "");
    const repeat = billingAnswers.get(loadId);
    if (repeat) {
      billingOrders.push({ method, path: rest, ...sent, charged: false });
      return json(repeat.body, repeat.status);
    }
    const items: BillingItem[] = (sent.items ?? own?.items ?? []).map((item: any, at: number) => ({
      id: item.id ?? `16710000000000001${String(billingOrders.length * 10 + at).padStart(2, "0")}`, plan_id: String(item.plan_id), quantity: item.quantity ?? 1,
    }));
    const invoice = billingInvoice(items);
    const resumes = own && sent.status === 1;
    let charged = false;
    const answer = ((): { status: number; body: unknown } => {
      if (billingMode === "down") return { status: 503, body: { message: "Service Unavailable" } };
      if (!sent.purchase_token || !loadId || !invoice) return refused("Invalid Form Body");
      if (!sourcesOfBilling().some((source) => source.id === sent.payment_source_id)) return refused("Invalid Payment Source");
      const expected = resumes ? sent.expected_renewal_price : sent.expected_invoice_price;
      if (expected?.amount !== invoice.total || expected?.currency !== invoice.currency) return refused("The price changed");
      if (billingMode === "declined") return refused("Your card was declined");
      if (billingMode === "bank") return refused("Authentication required", { code: 100057, payment_id: "1680000000000009999", adyen_redirect_url: "https://bank.example/3ds" });
      let changed = own;
      if (changed) {
        changed.items = items;
        if (resumes) Object.assign(changed, { status: 1, canceled_at: null });
      } else {
        const days = billingPlan(items[0]!.plan_id)!.interval === 2 ? 365 : 30;
        changed = billingSubscription(`16700000000000001${String(billingSubscriptions.length).padStart(2, "0")}`, 1, sent.payment_source_id, items, days);
        billingSubscriptions.push(changed);
      }
      if (!resumes) {
        charged = true;
        billingPayments.push({ id: `16800000000000001${String(billingPayments.length).padStart(2, "0")}`, amount: invoice.total, tax: invoice.tax, tax_inclusive: true,
          currency: "eur", amount_refunded: 0, status: 1, description: "Nitro", created_at: billingDay(0), flags: 0 });
      }
      return { status: 200, body: changed };
    })();
    billingOrders.push({ method, path: rest, ...sent, charged });
    if (billingMode !== "down") billingAnswers.set(loadId, answer);
    return billingMode === "lost" ? json({ message: "Service Unavailable" }, 503) : json(answer.body, answer.status);
  })();
}

// --- Shop -------------------------------------------------------------------
// The Shop sells three things for Alice, in the "Ghostly" category that GET
// /collectibles-categories/v2 lists after the frames and effects: Ghost, a
// decoration at 5.99 EUR (4.49 with Nitro) or 1200 Orbs; Bonsai, a nameplate
// at 4.99 EUR; and Haunted, a bundle of both at 8.99 EUR. Lantern, a
// decoration at 2.99 EUR, is one whose payment Alice's bank must confirm:
// buying it answers 400 with a `payment_id`, as a payment awaiting 3-D
// Secure does. Alice owns Wisp, a decoration (GET
// /users/@me/collectibles-purchases), has 1500 Orbs (GET
// /users/@me/virtual-currency/balance) and two saved payment methods, a
// Visa ending in 4242 (her default) and PayPal (GET
// /users/@me/billing/payment-sources). GET
// /store/published-listings/skus/{sku} is Dicey's store as its premium
// buttons offer it: Dice Pack (1650000000000000001, durable, 1.99 EUR),
// bought through the same purchase as the Shop's, and Dicey Plus (...002,
// a subscription, which can't be). GET /store/skus/{sku}/purchase
// previews a purchase through a method: its subtotal, 22% tax on top and
// the total, in euros. POST /store/skus/{sku}/purchase buys it when its
// expected_amount and expected_currency are the preview's total and it
// carries a purchase_token and a load_id; a second POST with the same
// load_id answers as the first and charges nothing more, as Discord's
// deduplication does. A gift (`gift`, `gift_info_options.recipient_id`)
// answers with a gift_code and Alice owns nothing new. POST
// /virtual-currency/skus/{sku}/redeem claims one with Orbs, once per
// checkout_session_id, refused without enough. GET
// /users/@me/valid-collectibles-gift-recipient says Bob may be given
// anything Carol may not. GET /_control/shop-purchases lists each purchase
// and claim as sent, with `charged` false for a repeat, and
// /_control/shop-previews each preview's query.
// POST /_control/shop-large makes the Shop sell a large catalogue instead, as
// the real one is: 12 categories of 20 products each, 96 decorations, 60
// nameplates, 48 profile effects (half of three layers, the rest of
// two), 12 frames and 24 bundles with art of their own, some with a Nitro
// price or an Orbs price, some for Nitro members only, and the last category
// for Orbs alone. ?off brings back the few products above, which it starts
// with. Each picture has an address of its own and is drawn by its SKU when
// asked for, always the same: stills as PNG, moving ones (/animated, a
// bundle's fg_animated, an effect's layers) as APNG at 12 frames a second.
// Discord's bundles have a WebM (fg_video) instead, which this has none of.
// ?times=N sells N times as many categories (6 is about what the real one
// has) and ?frames=N gives each moving picture N times its frames, as many
// real ones have. Each picture takes ?delay=MS (50 unless given), so the order they load in
// can be seen. GET /_control/shop-pictures lists each one asked for since,
// oldest first: its path, SKU and kind, whether it moves, and `at` and
// `done`, when it was asked for and ready to send, in milliseconds since the
// switch (`done` null until then). A POST to it, or to shop-large, empties
// the list. BACKCORD keeps the catalog it read on disk, so switch before it
// connects, or press the Shop's Refresh.
const SHOP_GHOST = "1600000000000000011";
const SHOP_BONSAI = "1600000000000000012";
const SHOP_HAUNTED = "1600000000000000013";
const SHOP_LANTERN = "1600000000000000014";
const SHOP_WISP = "1600000000000000010";
const shopPrices = (euros: number, orbs?: number, nitro?: number) => {
  const tier = (amount: number, withOrbs: boolean) => ({
    country_prices: {
      country_code: "IT",
      prices: [
        { currency: "eur", amount, exponent: 2 },
        ...(withOrbs && orbs ? [{ currency: "discord_orb", amount: orbs, exponent: 0 }] : []),
      ],
    },
    payment_source_prices: {},
  });
  return { "0": tier(euros, true), ...(nitro ? { "2": tier(nitro, false) } : {}) };
};
const shopDecoration = (sku: string, name: string, euros: number, orbs?: number, nitro?: number) => ({
  sku_id: sku, store_listing_id: "3", type: 0, name, summary: `A ${name.toLowerCase()} around your avatar`,
  premium_type: 0, items: [{ type: 0, sku_id: sku, asset: `a_${name.toLowerCase()}`, label: name }],
  prices: shopPrices(euros, orbs, nitro),
});
const shopBonsai = () => ({
  sku_id: SHOP_BONSAI, store_listing_id: "3", type: 2, name: "Bonsai", summary: "A bonsai behind your name",
  premium_type: 0, items: [{ type: 2, sku_id: SHOP_BONSAI, asset: "nameplates/bonsai/", palette: "forest", label: "Bonsai" }],
  prices: shopPrices(499),
});
const shopProducts = () => [
  shopDecoration(SHOP_GHOST, "Ghost", 599, 1200, 449),
  shopBonsai(),
  {
    sku_id: SHOP_HAUNTED, store_listing_id: "3", type: 1000, name: "Haunted", summary: "Ghost and Bonsai",
    premium_type: 0, items: [], bundled_products: [shopDecoration(SHOP_GHOST, "Ghost", 599), shopBonsai()],
    prices: shopPrices(899),
  },
  shopDecoration(SHOP_LANTERN, "Lantern", 299),
];
const shopCategory = () => ({ sku_id: "54", store_listing_id: "55", name: "Ghostly", summary: "Spooky things", products: shopProducts() });
let orbBalance = 1500;
const shopOwned = new Set<string>([SHOP_WISP]);
const paymentSources = [
  { id: "1610000000000000001", type: 1, invalid: false, flags: 0, brand: "visa", last_4: "4242", expires_month: 12, expires_year: 2030, country: "IT", payment_gateway: 1, default: true, billing_address: { name: "Alice", line_1: "Via Roma 1", line_2: null, city: "Roma", state: "", country: "IT", postal_code: "00100" } },
  { id: "1610000000000000002", type: 2, invalid: false, flags: 0, email: "alice@example.com", country: "IT", payment_gateway: 2, default: false, billing_address: { name: "Alice", line_1: "Via Roma 1", line_2: null, city: "Roma", state: "", country: "IT", postal_code: "00100" } },
];
const shopPurchases: Record<string, unknown>[] = [];
const shopPreviews: string[] = [];
const shopAnswers = new Map<string, { status: number; body: unknown }>();
let shopGifts = 0;
/** Every product sold now; `origin` is where the large catalogue's pictures are. */
const shopSold = (origin = "") => [...shopProducts(), ...largeProducts(origin)];
function shopProduct(sku: string) {
  return shopSold().find((product) => product.sku_id === sku);
}

type ShopKind = "decoration" | "nameplate" | "effect" | "frame" | "bundle";
const LARGE_KIND_TYPES: Record<ShopKind, number> = { decoration: 0, effect: 1, nameplate: 2, frame: 3, bundle: 1000 };
/** Each category's products in order, by their kinds' first letters. */
const LARGE_ORDER = [..."dnedbdnednfdendbdned"].map((letter) =>
  (Object.keys(LARGE_KIND_TYPES) as ShopKind[]).find((kind) => kind.startsWith(letter))!);
/** Each category's name, and its nameplates' palette. */
const LARGE_THEMES = [
  ["Harbor", "cobalt"], ["Orchard", "clover"], ["Ember", "crimson"], ["Glacier", "sky"], ["Lagoon", "teal"], ["Thicket", "forest"],
  ["Carnival", "bubble_gum"], ["Twilight", "violet"], ["Bramble", "berry"], ["Sunflower", "lemon"], ["Marble", "white"], ["Midnight", "black"],
] as const;
const LARGE_NAMES = [
  "Halo", "Breeze", "Shower", "Wreath", "Set", "Garland", "Trail", "Flurry", "Crown", "Banner",
  "Border", "Ribbon", "Cascade", "Horizon", "Orbit", "Collection", "Charm", "Ripple", "Spiral", "Loop",
];
/** The pictures of each kind, by the end of their path: width, height and
 *  frames, a still's being one. */
const LARGE_PICTURES: Record<ShopKind, Record<string, [number, number, number]>> = {
  decoration: { static: [288, 288, 1], animated: [288, 288, 24] },
  nameplate: { static: [448, 84, 1], animated: [448, 84, 24] },
  effect: {
    thumbnail: [450, 880, 1], reduced: [450, 880, 1], still: [450, 880, 1],
    intro: [450, 880, 24], loop: [450, 880, 36], sparks: [450, 880, 24],
  },
  frame: { "1/static": [460, 110, 1], "2/static": [460, 200, 1] },
  bundle: { fg_static: [512, 256, 1], fg_animated: [512, 256, 24] },
};
const LARGE_FRAMES_A_SECOND = 12;
/** The large catalogue while it's sold: each picture's delay, and since when. */
let shopLarge: { delay: number; since: number; times: number; frames: number } | null = null;
/** Its pictures drawn so far, by path and frames: drawing one takes longer
 *  than any download. */
const largeDrawn = new Map<string, Promise<Uint8Array>>();
function largeDrawnFile(path: string, picture: LargePicture): Promise<Uint8Array> {
  const key = picture.frames + path;
  let drawn = largeDrawn.get(key);
  if (!drawn) largeDrawn.set(key, (drawn = largePictureFile(picture)));
  return drawn;
}
let shopPictures: { path: string; sku: string; kind: ShopKind; moving: boolean; at: number; done: number | null; bytes: number }[] = [];

type LargeProduct = {
  sku_id: string; type: number; name: string; prices: ReturnType<typeof shopPrices>; items: Record<string, unknown>[];
  [field: string]: unknown;
};
const largeSku = (category: number, index: number) => `1660000000000${String(category * 100 + index).padStart(6, "0")}`;
/** What a SKU of the large catalogue is; nothing for any other. */
function largeKind(sku: string): ShopKind | undefined {
  const found = sku.match(/^1660000000000(\d{4})(\d\d)$/);
  return found && Number(found[1]) < LARGE_THEMES.length * (shopLarge?.times ?? 1) ? LARGE_ORDER[Number(found[2])] : undefined;
}

function largeProduct(category: number, index: number, origin: string): LargeProduct {
  const [theme, palette] = LARGE_THEMES[category % LARGE_THEMES.length]!;
  const kind = LARGE_ORDER[index]!;
  const sku = largeSku(category, index);
  const name = `${theme} ${LARGE_NAMES[index]}`;
  const type = LARGE_KIND_TYPES[kind];
  const euros = 299 + ((category * 7 + index * 3) % 10) * 100;
  const orbs = index % 4 === 0 || category === LARGE_THEMES.length - 1 ? euros * 2 : undefined;
  const layer = (picture: string, loop: boolean, start: number, loopDelay: number, zIndex: number) => ({
    src: `${origin}/assets/profile_effects/${sku}/${picture}.png`, loop, width: 450, height: 880,
    // It shows for as long as its frames take.
    duration: (largeFrames(LARGE_PICTURES.effect[picture]![2]) * 1000) / LARGE_FRAMES_A_SECOND,
    start, loopDelay, position: { x: 0, y: 0 }, zIndex, randomizedSources: [],
  });
  const items: Record<ShopKind, () => Record<string, unknown>[]> = {
    decoration: () => [{ type, sku_id: sku, asset: `a_${sku}`, label: name }],
    nameplate: () => [{ type, sku_id: sku, asset: `nameplates/${sku}/`, palette, label: name }],
    effect: () => [{
      type, sku_id: sku, title: name, description: name, accessibilityLabel: name, animationType: 1,
      thumbnailPreviewSrc: `${origin}/assets/profile_effects/${sku}/thumbnail.png`,
      reducedMotionSrc: `${origin}/assets/profile_effects/${sku}/reduced.png`,
      staticFrameSrc: `${origin}/assets/profile_effects/${sku}/still.png`,
      effects: [
        layer("intro", false, 0, 0, 101),
        layer("loop", true, 1500, (category % 3) * 500, 102),
        ...((category + index) % 2 ? [layer("sparks", true, 2500, 1500, 100)] : []),
      ],
    }],
    frame: () => [{
      type, sku_id: sku, label: name, inner_width: 1200, overflow_top: 304, overflow_bottom: 212, overflow_horizontal: 56,
      layers: [
        { id: "1", type: "staple", order: "front", anchor: "top" },
        { id: "2", type: "border", order: "back", anchor: "center" },
      ],
    }],
    bundle: () => [],
  };
  // A bundle gives the decoration and the nameplate listed last before it.
  const bundled = kind === "bundle"
    ? (["decoration", "nameplate"] as const).map((part) => largeProduct(category, LARGE_ORDER.lastIndexOf(part, index), origin))
    : [];
  const art = `${origin}/media/v1/collectibles-shop/bundle-${sku}`;
  return {
    sku_id: sku, store_listing_id: `2${sku.slice(1)}`, type, name, summary: `${name}, a ${kind} from the ${theme} collection`,
    premium_type: index === LARGE_ORDER.length - 1 ? 2 : 0, items: items[kind](),
    ...(kind === "bundle"
      ? { bundled_products: bundled, preview_assets: { fg_static: `${art}/fg_static`, fg_animated: `${art}/fg_animated` } }
      : {}),
    prices: shopPrices(euros, orbs, index % 3 === 0 ? euros - 100 : undefined),
  };
}
const largeCategories = (origin: string) => Array.from({ length: LARGE_THEMES.length * (shopLarge?.times ?? 1) }, (_, category) => ({ category, theme: LARGE_THEMES[category % LARGE_THEMES.length]![0] })).map(({ theme, category }) => ({
  sku_id: largeSku(category, 99), store_listing_id: `2${largeSku(category, 99).slice(1)}`, name: theme,
  summary: `Everything ${theme.toLowerCase()}`, is_orbs_exclusive: category === LARGE_THEMES.length - 1,
  // One leaves the shop, though not soon.
  unpublished_at: category === 2 ? "2099-01-01T00:00:00+00:00" : null,
  products: LARGE_ORDER.map((_, index) => largeProduct(category, index, origin)),
}));
const largeProducts = (origin: string) => (shopLarge ? largeCategories(origin).flatMap((category) => category.products) : []);

type LargePicture = { sku: string; kind: ShopKind; part: string; width: number; height: number; frames: number };
/** How many frames a moving picture of the large catalogue has. */
const largeFrames = (frames: number) => Math.round(frames * (shopLarge?.frames ?? 1));

/** The large catalogue's picture at a path, if it's one. */
function largePicture(path: string): LargePicture | null {
  const found = path.match(/^\/(?:media\/v1\/collectibles-shop\/(?:bundle-)?|assets\/profile_effects\/)(\d+)\/([\w/]+)(?:\.png)?$/);
  const kind = found ? largeKind(found[1]!) : undefined;
  const size = kind && LARGE_PICTURES[kind][found![2]!];
  return size ? { sku: found![1]!, kind: kind!, part: found![2]!, width: size[0], height: size[1], frames: size[2] > 1 ? largeFrames(size[2]) : 1 } : null;
}

/** One frame of a picture as PNG's rows, `time` of the way through its loop,
 *  where its last frame leads back to its first. The SKU picks its colours and
 *  where its shapes are; a fine grain makes it weigh what drawn art does. */
function largeFrame({ sku, kind, part, width, height }: LargePicture, time: number): Uint8Array {
  const stride = width * 4 + 1;
  const rows = new Uint8Array(stride * height);
  // An effect's layers and a frame's differ; a still is its loop's first frame.
  const seed = crc32(new TextEncoder().encode(kind === "effect" || kind === "frame" ? sku + part : sku));
  const random = (index: number) => ((Math.imul(seed ^ (index * 0x9e3779b1), 0x85ebca6b) >>> 12) & 0xffff) / 0x10000;
  const hue = (Number(sku.slice(-6)) * 137.508) % 360;
  const color = (turn: number, light: number) => [0, 8, 4].map((channel) => {
    const k = (channel + ((hue + turn) % 360) / 30) % 12;
    return 255 * (light - 0.7 * Math.min(light, 1 - light) * Math.max(-1, Math.min(k - 3, 9 - k, 1)));
  });
  const paint = (x: number, y: number, rgb: number[], alpha: number) => {
    const at = y * stride + 1 + x * 4;
    const grain = Math.imul((x * 73856093) ^ (y * 19349663) ^ seed, 0x85ebca6b) >>> 29;
    for (let channel = 0; channel < 3; channel++) rows[at + channel] = Math.max(0, rgb[channel]! - grain);
    rows[at + 3] = alpha;
  };
  const blob = (cx: number, cy: number, rx: number, ry: number, rgb: number[]) => {
    for (let y = Math.max(0, Math.ceil(cy - ry)); y <= Math.min(height - 1, cy + ry); y++) {
      for (let x = Math.max(0, Math.ceil(cx - rx)); x <= Math.min(width - 1, cx + rx); x++) {
        if (((x - cx) / rx) ** 2 + ((y - cy) / ry) ** 2 <= 1) paint(x, y, rgb, 255);
      }
    }
  };
  const fill = (rgb: number[], alpha: (x: number, y: number) => number) => {
    for (let y = 0; y < height; y++) {
      for (let x = 0; x < width; x++) {
        const shown = alpha(x, y);
        if (shown > 0) paint(x, y, rgb, shown);
      }
    }
  };
  // Shapes that drift one way and come in again at the other side.
  const drift = (count: number, down: boolean, size: number) => {
    for (let index = 0; index < count; index++) {
      const along = ((random(index) + time) % 1) * ((down ? height : width) + size * 2) - size;
      const across = random(index + 100) * (down ? width : height) + Math.sin((time + random(index)) * 2 * Math.PI) * size;
      const radius = size * (0.4 + 0.6 * random(index + 200));
      const [x, y] = down ? [across, along] : [along, across];
      blob(x, y, radius, radius * 0.7, color(random(index + 300) * 60, 0.6 + 0.2 * random(index + 400)));
    }
  };
  if (kind === "decoration") {
    const ring = (at: number, radius: number, rgb: number[]) =>
      blob(width / 2 + Math.cos(at * 2 * Math.PI) * 124, height / 2 + Math.sin(at * 2 * Math.PI) * 124, radius, radius, rgb);
    for (let index = 0; index < 40; index++) ring(index / 40, 9 + 7 * random(index), color(random(index + 100) * 50, 0.5));
    const beads = 3 + (seed % 5);
    for (let index = 0; index < beads; index++) ring(index / beads + time, index ? 13 : 19, color(180, 0.75));
  } else if (kind === "nameplate") {
    fill(color(0, 0.4), (x) => Math.round((255 * x) / width));
    drift(10, false, 18);
  } else if (kind === "bundle") {
    fill(color(0, 0.3), () => 255);
    drift(24, false, 34);
  } else if (kind === "effect") {
    drift(part === "sparks" ? 25 : 60, true, part === "sparks" ? 10 : 22);
  } else if (part === "1/static") {
    fill(color(0, 0.5), (_, y) => (y > 70 && y < 90 ? 255 : 0));
    blob(width / 2, 60, 40 + 60 * random(1), 40, color(40, 0.6));
  } else {
    fill(color(0, 0.5), (x) => (x < 14 || x >= width - 14 ? 255 : 0));
  }
  return rows;
}

/** A picture's file, its frames packed one by one off the server's thread. */
async function largePictureFile(picture: LargePicture): Promise<Uint8Array> {
  const packed: Uint8Array[] = [];
  for (let frame = 0; frame < picture.frames; frame++) {
    packed.push(await deflated(largeFrame(picture, frame / picture.frames), { level: 1 }));
  }
  return picture.frames > 1
    ? apngOf(picture.width, picture.height, packed, LARGE_FRAMES_A_SECOND)
    : pngOf(picture.width, picture.height, packed[0]!);
}
/** Dicey's store, as its premium buttons offer it: a pack of dice bought
 * once, and a monthly subscription. */
const APP_SKUS = [
  { id: "1650000000000000001", type: 2, name: "Dice Pack", summary: "Twenty more dice for every roll.", amount: 199 },
  { id: "1650000000000000002", type: 5, name: "Dicey Plus", summary: "Every die, every month.", amount: 499 },
];
function shopInvoice(sku: string) {
  const app = APP_SKUS.find((each) => each.id === sku && each.type !== 5);
  if (app) {
    const tax = Math.round(app.amount * 0.22);
    return { subtotal: app.amount, tax, total: app.amount + tax, currency: "eur", tax_inclusive: false };
  }
  const product = shopProduct(sku);
  if (!product) return null;
  const subtotal = product.prices["0"].country_prices.prices[0]!.amount;
  const tax = Math.round(subtotal * 0.22);
  return { subtotal, tax, total: subtotal + tax, currency: "eur", tax_inclusive: false };
}
function shopOwnedProducts(origin: string) {
  const wisp = shopDecoration(SHOP_WISP, "Wisp", 399);
  const bought = shopSold(origin).filter((product) => shopOwned.has(product.sku_id));
  return [wisp, ...bought].map((product) => ({ ...product, purchase_type: 1, purchased_at: new Date().toISOString(), expires_at: null }));
}

function shop(req: Request, method: string, path: string, url: URL): Promise<Response | null> | Response | null {
  let found: RegExpMatchArray | null;
  if (method === "GET" && path === "/users/@me/collectibles-purchases") return json(shopOwnedProducts(url.origin));
  if (method === "GET" && path === "/users/@me/virtual-currency/balance") return json({ balance: orbBalance });
  if (method === "GET" && path === "/users/@me/billing/payment-sources") return json(paymentSources);
  if (method === "GET" && (found = path.match(/^\/store\/published-listings\/skus\/(\d+)$/))) {
    const app = APP_SKUS.find((each) => each.id === found![1]);
    if (!app) return notFound("Unknown SKU", 10013);
    return json({
      id: `17${app.id.slice(2)}`, summary: app.summary,
      sku: { id: app.id, type: app.type, name: app.name, application_id: "1450000000000000001",
             application: { id: "1450000000000000001", name: "Dicey", icon: null },
             price: { amount: app.amount, currency: "eur" } },
    });
  }
  if (method === "GET" && path === "/users/@me/valid-collectibles-gift-recipient") {
    return json({ valid: url.searchParams.get("recipient_id") === "1400000000000000002" });
  }
  if ((found = path.match(/^\/store\/skus\/(\d+)\/purchase$/))) {
    const sku = found[1]!;
    const invoice = shopInvoice(sku);
    if (!invoice) return notFound("Unknown SKU", 10013);
    if (method === "GET") {
      shopPreviews.push(url.search);
      if (!paymentSources.some((source) => source.id === url.searchParams.get("payment_source_id"))) {
        return json({ message: "Unknown Payment Source", code: 10070 }, 404);
      }
      return json({ ...invoice, invoice_items: [{ sku_id: sku, quantity: 1, amount: invoice.subtotal }] });
    }
    if (method !== "POST") return null;
    return (async () => {
      const sent: any = await req.json().catch(() => ({}));
      const loadId = String(sent.load_id ?? "");
      const repeat = shopAnswers.get(loadId);
      shopPurchases.push({ sku, ...sent, charged: !repeat });
      if (repeat) return json(repeat.body, repeat.status);
      const answer = ((): { status: number; body: unknown } => {
        if (!sent.purchase_token || !loadId) return { status: 400, body: { message: "Invalid Form Body", code: 50035 } };
        if (!paymentSources.some((source) => source.id === String(sent.payment_source_id))) {
          return { status: 400, body: { message: "Invalid Payment Source", code: 50035 } };
        }
        if (sent.expected_amount !== invoice.total || sent.expected_currency !== invoice.currency) {
          return { status: 400, body: { message: "The price of this item changed", code: 50035 } };
        }
        if (sku === SHOP_LANTERN) {
          return { status: 400, body: { message: "Authentication required", code: 100027, payment_id: "1620000000000000001" } };
        }
        if (sent.gift) {
          shopGifts += 1;
          return { status: 200, body: { entitlements: [], gift_code: `ShopGift${String(shopGifts).padStart(4, "0")}` } };
        }
        if (shopOwned.has(sku)) return { status: 400, body: { message: "You already own this item", code: 50035 } };
        shopOwned.add(sku);
        return { status: 200, body: { entitlements: [{ id: `163000000000000000${shopOwned.size}`, sku_id: sku, user_id: ALICE, type: 1 }] } };
      })();
      shopAnswers.set(loadId, answer);
      return json(answer.body, answer.status);
    })();
  }
  if (method === "POST" && (found = path.match(/^\/virtual-currency\/skus\/(\d+)\/redeem$/))) {
    const sku = found[1]!;
    return (async () => {
      const sent: any = await req.json().catch(() => ({}));
      const session = String(sent.checkout_session_id ?? "");
      const key = `orbs:${session}`;
      const repeat = shopAnswers.get(key);
      shopPurchases.push({ sku, ...sent, orbs: true, charged: !repeat });
      if (repeat) return json(repeat.body, repeat.status);
      const product = shopProduct(sku);
      const orbs = product?.prices["0"].country_prices.prices.find((price) => price.currency === "discord_orb")?.amount;
      const answer = !session || orbs === undefined
        ? { status: 400, body: { message: "This item can't be claimed with Orbs", code: 50035 } }
        : orbBalance < orbs
          ? { status: 400, body: { message: "Not enough Orbs", code: 50035 } }
          : (() => {
            orbBalance -= orbs;
            shopOwned.add(sku);
            return { status: 200, body: [{ id: "1640000000000000001", sku_id: sku, user_id: ALICE, type: 13 }] };
          })();
      shopAnswers.set(key, answer);
      return json(answer.body, answer.status);
    })();
  }
  return null;
}

// --- Quests -------------------------------------------------------------------
// GET /quests/@me lists three quests, as Discord's Quest Home does: a video
// to watch (WATCH_VIDEO, 30 s), a game to play (PLAY_ON_DESKTOP, 15 min, the
// application QUEST_GAME), and one already completed whose reward is a code.
// POST /quests/{id}/enroll accepts one; /heartbeat counts the seconds since
// the last beat, two minutes at most, as Discord does, only from a client
// whose User-Agent says Electron (401 otherwise) and only for its game's
// application (BACKCORD's, which say Firefox, get the 401); /video-progress takes how far the video was watched, never
// past its target; /claim-reward claims a completed one's reward, once (a
// second claim gets Discord's 403 with code 260010);
// GET /quests/{id}/reward-code gives its code once claimed;
// /dismissible-content/{n}/dismiss hides it. Each change dispatches
// QUESTS_USER_STATUS_UPDATE. GET /quests/@me/claimed lists the claimed.
// One more quest (QUEST_EXCLUDED, an Xbox one) is in `excluded_quests`, and
// GET /quests/{id} gives any of them's config alone, as Discord's does.
// GET /_control/quest-state says each quest's status and the heartbeats and
// video progress received.
const QUEST_GAME = "1600000000000000077";
const QUEST_VIDEO = "1610000000000000001";
const QUEST_PLAY = "1610000000000000002";
const QUEST_DONE = "1610000000000000003";
const QUEST_EXCLUDED = "1610000000000000004";
type QuestStatus = {
  user_id: string; quest_id: string; enrolled_at: string | null; completed_at: string | null; claimed_at: string | null;
  last_stream_heartbeat_at: string | null; dismissed_quest_content: number;
  progress: Record<string, { event_name: string; value: number; updated_at: string; completed_at: string | null; heartbeat: { last_beat_at: string; expires_at: string | null } | null }>;
};
const questsHeard = { heartbeats: [] as unknown[], progress: [] as unknown[], claims: [] as unknown[] };
function questConfig(id: string, name: string, task: string, target: number, reward: Record<string, unknown>) {
  const tasks: Record<string, unknown> = {
    [task]: {
      type: task, target,
      ...(task === "WATCH_VIDEO" ? { assets: { video: { url: "video.mp4", width: 1280, height: 720, thumbnail: "poster.jpg" } }, messages: { video_title: "The trailer" } } : {}),
      ...(task === "PLAY_ON_DESKTOP" ? { applications: [{ id: QUEST_GAME }] } : {}),
    },
  };
  return {
    id, config_version: 2,
    starts_at: new Date(Date.now() - 86_400_000).toISOString(),
    expires_at: new Date(Date.now() + 7 * 86_400_000).toISOString(),
    features: [], application: { id: QUEST_GAME, name: "Space Game", link: "https://example.com/space" },
    assets: { hero: "hero.jpg", game_tile: "tile.jpg", logotype: "logo.png" },
    colors: { primary: "#5865F2", secondary: "#000000" },
    messages: { quest_name: name, game_title: "Space Game", game_publisher: "Studio" },
    task_config_v2: { type: 1, join_operator: "or", tasks },
    rewards_config: { assignment_method: 1, rewards: [reward], rewards_expire_at: new Date(Date.now() + 30 * 86_400_000).toISOString(), platforms: [0] },
    cta_config: { link: "https://example.com/space", button_label: "Play Space Game" },
  };
}
const quests = [
  { id: QUEST_VIDEO, preview: false, config: questConfig(QUEST_VIDEO, "Watch the Space Game trailer", "WATCH_VIDEO", 30, { type: 4, sku_id: "1620000000000000001", orb_quantity: 700, messages: { name: "700 Orbs", name_with_article: "700 Orbs" } }), user_status: null as QuestStatus | null, targeted_content: [] },
  { id: QUEST_PLAY, preview: false, config: questConfig(QUEST_PLAY, "Play Space Game", "PLAY_ON_DESKTOP", 900, { type: 3, sku_id: "1620000000000000002", asset: "decoration.png", messages: { name: "Space Helmet", name_with_article: "a Space Helmet" } }), user_status: null as QuestStatus | null, targeted_content: [] },
  { id: QUEST_DONE, preview: false, config: questConfig(QUEST_DONE, "Space Game launch", "PLAY_ON_DESKTOP", 900, { type: 1, sku_id: "1620000000000000003", messages: { name: "Space Pack", name_with_article: "a Space Pack", redemption_instructions_by_platform: { "0": "Redeem it in the game's store." } }, redemption_link: "https://example.com/redeem" }), user_status: null as QuestStatus | null, targeted_content: [] },
];
const excludedQuest = questConfig(QUEST_EXCLUDED, "Space Game on Xbox", "PLAY_ON_XBOX", 900, { type: 4, sku_id: "1620000000000000004", orb_quantity: 500, messages: { name: "500 Orbs", name_with_article: "500 Orbs" } });
const lastBeat = new Map<string, number>();
function questStatus(id: string, enrolled: string): QuestStatus {
  return { user_id: ALICE, quest_id: id, enrolled_at: enrolled, completed_at: null, claimed_at: null, last_stream_heartbeat_at: null, dismissed_quest_content: 0, progress: {} };
}
{
  const done = quests[2]!;
  const at = new Date(Date.now() - 3_600_000).toISOString();
  done.user_status = { ...questStatus(QUEST_DONE, at), completed_at: at };
  done.user_status.progress.PLAY_ON_DESKTOP = { event_name: "PLAY_ON_DESKTOP", value: 900, updated_at: at, completed_at: at, heartbeat: null };
}
/** Adds `by` to a task's progress, to its target, completing the quest there. */
function questProgress(quest: (typeof quests)[number], task: string, value: number) {
  const status = quest.user_status!;
  const target = (quest.config.task_config_v2.tasks as any)[task].target as number;
  const now = new Date().toISOString();
  const known = status.progress[task] ?? { event_name: task, value: 0, updated_at: now, completed_at: null, heartbeat: null };
  known.value = Math.min(target, Math.max(known.value, value));
  known.updated_at = now;
  if (known.value >= target && !known.completed_at) {
    known.completed_at = now;
    status.completed_at = now;
  }
  status.progress[task] = known;
  dispatch("QUESTS_USER_STATUS_UPDATE", { user_status: status });
  return status;
}
function questRoutes(req: Request, method: string, path: string): Promise<Response | null> | Response | null {
  let found: RegExpMatchArray | null;
  if (method === "GET" && path === "/quests/@me") {
    return json({ quests, excluded_quests: [{ id: QUEST_EXCLUDED, replacement_id: null }], quest_enrollment_blocked_until: null });
  }
  if (method === "GET" && (found = path.match(/^\/quests\/(\d+)$/))) {
    const config = quests.find((one) => one.id === found![1])?.config ?? (found[1] === QUEST_EXCLUDED ? excludedQuest : null);
    return config ? json(config) : notFound("Unknown Quest", 10200);
  }
  if (method === "GET" && path === "/quests/@me/claimed") {
    return json({
      quests: quests.filter((quest) => quest.user_status?.claimed_at).map((quest) => ({
        id: quest.id,
        config: { id: quest.id, messages: quest.config.messages, assets: quest.config.assets, rewards: quest.config.rewards_config.rewards.map((reward: any) => ({ type: reward.type, sku_id: reward.sku_id, name: reward.messages.name, name_with_article: reward.messages.name_with_article, orb_quantity: reward.orb_quantity })) },
        user_status: quest.user_status,
      })),
    });
  }
  if (!(found = path.match(/^\/quests\/(\d+)\/(enroll|heartbeat|video-progress|claim-reward|reward-code|dismissible-content\/(\d+)\/dismiss)$/))) return null;
  const quest = quests.find((one) => one.id === found![1]);
  if (!quest) return notFound("Unknown Quest", 10200);
  const action = found[2]!;
  if (method === "GET" && action === "reward-code") {
    if (!quest.user_status?.claimed_at) return json({ message: "Reward not claimed", code: 50035 }, 400);
    return json({ user_id: ALICE, quest_id: quest.id, code: "SPACE-PACK-1234", platform: 0, claimed_at: quest.user_status.claimed_at, tier: null });
  }
  if (method !== "POST") return null;
  return (async () => {
    const sent: any = await req.json().catch(() => ({}));
    const now = new Date().toISOString();
    if (action === "enroll") {
      if (typeof sent.location !== "number") return json({ message: "Invalid Form Body", code: 50035 }, 400);
      quest.user_status ??= questStatus(quest.id, now);
      quest.user_status.enrolled_at ??= now;
      dispatch("QUESTS_USER_STATUS_UPDATE", { user_status: quest.user_status });
      return json(quest.user_status);
    }
    if (action.startsWith("dismissible-content/")) {
      quest.user_status ??= { ...questStatus(quest.id, now), enrolled_at: null };
      quest.user_status.dismissed_quest_content |= 1 << Number(found![3]);
      return json(quest.user_status);
    }
    if (!quest.user_status?.enrolled_at) return json({ message: "Quest not enrolled", code: 50035 }, 400);
    if (action === "heartbeat") {
      // Only Discord's desktop app's are taken, as Discord's own API does.
      if (!(req.headers.get("user-agent") ?? "").includes("Electron")) return json({ message: "401: Unauthorized", code: 0 }, 401);
      questsHeard.heartbeats.push({ quest: quest.id, ...sent });
      const tasks = quest.config.task_config_v2.tasks as any;
      const task = sent.stream_key ? "STREAM_ON_DESKTOP" : "PLAY_ON_DESKTOP";
      if (!tasks[task] || (!sent.stream_key && sent.application_id !== QUEST_GAME)) return json({ message: "Invalid Form Body", code: 50035 }, 400);
      const last = lastBeat.get(quest.id);
      const seconds = last === undefined ? 0 : Math.min(120, Math.floor((Date.now() - last) / 1000));
      if (sent.terminal) lastBeat.delete(quest.id); else lastBeat.set(quest.id, Date.now());
      const value = (quest.user_status.progress[task]?.value ?? 0) + seconds;
      return json(questProgress(quest, task, value));
    }
    if (action === "video-progress") {
      questsHeard.progress.push({ quest: quest.id, ...sent });
      if (typeof sent.timestamp !== "number") return json({ message: "Invalid Form Body", code: 50035 }, 400);
      return json(questProgress(quest, "WATCH_VIDEO", Math.floor(sent.timestamp)));
    }
    if (action === "claim-reward") {
      questsHeard.claims.push({ quest: quest.id, ...sent });
      if (!quest.user_status.completed_at) return json({ message: "Quest not completed", code: 50035 }, 400);
      if (typeof sent.platform !== "number") return json({ message: "Invalid Form Body", code: 50035 }, 400);
      // Claimed once only, as Discord refuses a second claim.
      if (quest.user_status.claimed_at) return json({ message: "User has already claimed a reward for the given quest", code: 260010 }, 403);
      quest.user_status.claimed_at = now;
      dispatch("QUESTS_USER_STATUS_UPDATE", { user_status: quest.user_status });
      return json({ claimed_at: quest.user_status.claimed_at, items: [], entitlement_expiration_metadata: {}, errors: [] });
    }
    return null;
  })();
}

// --- Stages -------------------------------------------------------------------
// "Town Hall", a stage channel, joins "Server" after POST /_control/stage,
// with CHANNEL_CREATE, so the rest of the fixture stays as it is. Joining it
// puts Alice in its audience (`suppress`), as Discord does. POST
// /stage-instances starts a stage there with a topic, which PATCH and DELETE
// /stage-instances/{channel} change and end, each with STAGE_INSTANCE_CREATE,
// _UPDATE or _DELETE, and only as its moderator (Manage Channels, Mute
// Members and Move Members). PATCH /guilds/{id}/voice-states/@me raises or
// lowers her hand (`request_to_speak_timestamp`), moves her to the audience,
// or with Mute Members to the speakers; PATCH /guilds/{id}/voice-states/{user}
// invites someone in the audience to speak (not suppressed, with a request's
// time, until they say yes) or moves a speaker to the audience, with Mute
// Members. Each goes out as VOICE_STATE_UPDATE. POST /_control/stage-audience
// with {"user": "<id>", "hand": true} puts someone in Town Hall's audience,
// their hand up or not; POST /_control/stage-invite invites Alice to speak,
// as a moderator would. GET /_control/stage-changes lists each voice state
// PATCH, oldest first, with its user (@me for her own) and body. A start's
// `send_start_notification` (telling @everyone) needs Mention @everyone too;
// GET /_control/stage-starts lists each start's body. A start may name a
// scheduled event of Town Hall (`guild_scheduled_event_id`), one Alice made
// ("madeEvents"): it goes active with it, and completes as the stage is
// deleted. A stage event started or ended by its own PATCH makes the stage,
// its name the topic, over one already live, or deletes it. As on Discord,
// one request does both.
const TOWN_HALL = "1400000000000000107";
let stageMade = false;
const stageInstances = new Map<string, { id: string; guild_id: string; channel_id: string; topic: string; privacy_level: number; invite_code: null; discoverable_disabled: boolean; guild_scheduled_event_id: string | null }>();
const stageChanges: { user: string; body: unknown }[] = [];
const stageStarts: unknown[] = [];
let stageIds = 0;

/** Whether Alice moderates Town Hall: Manage Channels, Mute Members and Move Members. */
function aliceModerates(): boolean {
  return aliceMay(4) && aliceMay(22) && aliceMay(24);
}

/** Puts a stage live on Town Hall with `topic`, of the event `event` or none,
 *  over one already there. */
function startStage(topic: string, event: any, privacy = 2) {
  const stage = {
    id: String(1400000000000000800n + BigInt(++stageIds)), guild_id: GUILD, channel_id: TOWN_HALL, topic,
    privacy_level: privacy, invite_code: null, discoverable_disabled: false,
    guild_scheduled_event_id: event ? String(event.id) : null,
  };
  if (event) event.entity_id = stage.id;
  stageInstances.set(TOWN_HALL, stage);
  dispatch("STAGE_INSTANCE_CREATE", stage);
  return stage;
}

/** Ends the stage live on `channel`, if there is one. */
function endStage(channel: string) {
  const stage = stageInstances.get(channel);
  if (!stage) return;
  stageInstances.delete(channel);
  dispatch("STAGE_INSTANCE_DELETE", stage);
}

/** Answers the stage's requests, or null for any other. */
async function stages(req: Request, method: string, path: string): Promise<Response | null> {
  let m: RegExpMatchArray | null;
  const body = async (): Promise<any> => req.json().catch(() => ({}));
  if (method === "POST" && path === "/stage-instances") {
    const sent = await body();
    if (sent.channel_id !== TOWN_HALL || !stageMade) return notFound("Unknown Channel", 10003);
    if (!aliceModerates()) return json({ message: "Missing Permissions", code: 50013 }, 403);
    if (sent.send_start_notification === true && !aliceMay(17)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    const topic = String(sent.topic ?? "");
    if (topic.length < 1 || topic.length > 120) return fieldError("topic", "BASE_TYPE_BAD_LENGTH", "Must be between 1 and 120 in length.");
    if (stageInstances.has(TOWN_HALL)) return json({ message: "Stage already has an instance", code: 150006 }, 400);
    const named = sent.guild_scheduled_event_id;
    const event = named ? madeEvents.get(String(named)) : null;
    if (named && (event?.status !== 1 || event.channel_id !== TOWN_HALL)) return notFound("Unknown Guild Scheduled Event", 10070);
    stageStarts.push(sent);
    const stage = startStage(topic, event, Number(sent.privacy_level ?? 2));
    if (event) {
      event.status = 2;
      dispatch("GUILD_SCHEDULED_EVENT_UPDATE", madeEvent(event));
    }
    return json(stage);
  }
  if ((m = path.match(/^\/stage-instances\/(\d+)$/))) {
    const stage = stageInstances.get(m[1]!);
    if (!stage) return notFound("Unknown Stage Instance", 10067);
    if (method === "GET") return json(stage);
    if (!aliceModerates()) return json({ message: "Missing Permissions", code: 50013 }, 403);
    if (method === "PATCH") {
      const sent = await body();
      if ("topic" in sent) {
        const topic = String(sent.topic);
        if (topic.length < 1 || topic.length > 120) return fieldError("topic", "BASE_TYPE_BAD_LENGTH", "Must be between 1 and 120 in length.");
        stage.topic = topic;
      }
      dispatch("STAGE_INSTANCE_UPDATE", stage);
      return json(stage);
    }
    if (method === "DELETE") {
      endStage(m[1]!);
      const event = stage.guild_scheduled_event_id ? madeEvents.get(stage.guild_scheduled_event_id) : null;
      if (event?.status === 2) {
        event.status = 3;
        madeEvents.delete(event.id);
        dispatch("GUILD_SCHEDULED_EVENT_UPDATE", madeEvent(event));
      }
      return empty();
    }
  }
  if (method === "PATCH" && (m = path.match(/^\/guilds\/(\d+)\/voice-states\/(@me|\d+)$/))) {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    const sent = await body();
    const own = m[2] === "@me";
    const user = own ? ALICE : m[2]!;
    const state = voice.get(user);
    if (!state || state.channel !== TOWN_HALL || sent.channel_id !== TOWN_HALL) return fieldError("channel_id", "INVALID_CHANNEL", "Not in that stage.");
    stageChanges.push({ user: own ? "@me" : user, body: sent });
    if (own) {
      if (sent.suppress === false && !aliceMay(22)) return json({ message: "Missing Permissions", code: 50013 }, 403);
      if (typeof sent.suppress === "boolean") state.suppress = sent.suppress;
      if (sent.suppress === true) state.request = null;
      if ("request_to_speak_timestamp" in sent) {
        if (sent.request_to_speak_timestamp !== null && !aliceMay(32)) return json({ message: "Missing Permissions", code: 50013 }, 403);
        state.request = sent.request_to_speak_timestamp;
      }
    } else {
      if (!aliceMay(22)) return json({ message: "Missing Permissions", code: 50013 }, 403);
      // A user invited to speak stays asked until they say yes.
      state.suppress = !!sent.suppress;
      state.request = sent.suppress ? null : new Date().toISOString();
    }
    announce(user);
    return empty();
  }
  return null;
}

// --- Remote login ---------------------------------------------------------
// Linking by QR code: the client sends its RSA public key, proves it can read
// a nonce encrypted to it, and gets a code to show. Scanning sends who
// scanned, and confirming a ticket that the API trades for the login, both
// encrypted to the key.

const REMOTE_AUTH_TIMEOUT_MS = 120_000;
const remoteLogins = new Set<Socket>();
// How many times Alice signed out with POST /auth/logout.
let logouts = 0;
/** Whether joining by an invite asks for a captcha first, and answers that
 *  the server has a verification form. */
let inviteCaptcha = false;
let inviteForm = false;
const TICKET_CAPTCHA = {
  captcha_key: ["captcha-required"],
  captcha_service: "hcaptcha",
  captcha_sitekey: "fake-sitekey",
  captcha_rqdata: "fake-rqdata",
  captcha_rqtoken: "fake-rqtoken",
  captcha_session_id: "fake-session",
};
const SECOND_TICKET_CAPTCHA = {
  ...TICKET_CAPTCHA,
  captcha_rqdata: "second-rqdata",
  captcha_rqtoken: "second-rqtoken",
  captcha_session_id: "second-session",
};
// The captchas a QR login's ticket trade must answer, in order, as Discord
// asks them of a device it doesn't trust (POST /_control/qr-captcha). As
// Discord: a solution a trade brings is checked before its ticket, and a
// ticket answered with a captcha is spent (20042 on a second try), so the
// solution goes with the next code's ticket.
let ticketCaptchas: { challenge: typeof TICKET_CAPTCHA; solution: string }[] = [];
// Whether the ticket traded once the captchas are answered is rejected.
let rejectTicket = false;
const tickets = new Map<string, { key: CryptoKey }>();
// Each ticket trade, with what it carried: GET /_control/qr-exchanges.
const qrExchanges: {
  ticket: string;
  origin: string | null;
  referer: string | null;
  fingerprint: string | null;
  captcha: string | null;
}[] = [];

function invalidRemoteTicket() {
  return json({ message: "Invalid remote authentication ticket", code: 20042 }, 404);
}

async function seal(key: CryptoKey, data: Uint8Array | string): Promise<string> {
  const bytes = typeof data === "string" ? new TextEncoder().encode(data) : data;
  return Buffer.from(await crypto.subtle.encrypt({ name: "RSA-OAEP" }, key, bytes)).toString("base64");
}

async function remoteAuthMessage(ws: Socket, text: string) {
  const login = ws.data.remoteAuth!;
  const message = JSON.parse(text);
  switch (message.op) {
    case "heartbeat":
      ws.send(JSON.stringify({ op: "heartbeat_ack" }));
      break;
    case "init":
      login.spki = Buffer.from(String(message.encoded_public_key), "base64");
      login.key = await crypto.subtle.importKey(
        "spki",
        login.spki,
        { name: "RSA-OAEP", hash: "SHA-256" },
        false,
        ["encrypt"],
      );
      login.nonce = crypto.getRandomValues(new Uint8Array(32));
      ws.send(JSON.stringify({ op: "nonce_proof", encrypted_nonce: await seal(login.key, login.nonce) }));
      break;
    case "nonce_proof": {
      const expected = Buffer.from(await crypto.subtle.digest("SHA-256", login.nonce!)).toString("base64url");
      if (message.proof !== expected) {
        ws.close(4003, "Invalid nonce proof");
        return;
      }
      // As Discord's: the SHA-256 of the key handed over, which the client
      // checks to know the code is for its key.
      login.fingerprint = Buffer.from(await crypto.subtle.digest("SHA-256", login.spki!)).toString("base64url");
      ws.send(JSON.stringify({ op: "pending_remote_init", fingerprint: login.fingerprint }));
      break;
    }
  }
}

/** Does `step` to every remote login showing a code, and says how many there were. */
async function eachRemoteLogin(step: (ws: Socket, key: CryptoKey) => Promise<void> | void): Promise<Response> {
  const showing = [...remoteLogins].filter((ws) => ws.data.remoteAuth?.fingerprint && ws.data.remoteAuth.key);
  for (const ws of showing) await step(ws, ws.data.remoteAuth!.key!);
  return new Response(`${showing.length} codes\n`);
}

function gatewayMessage(ws: Socket, text: string) {
  let payload: { op?: number; d?: any };
  try {
    payload = JSON.parse(text);
  } catch {
    console.error("gateway: not JSON:", text.slice(0, 200));
    return;
  }
  const d = payload.d ?? {};
  // Bot Accounts: Discord closes a bot's gateway for a command only a
  // person's client sends, and for members asked of several servers at once.
  if (ws.data.bot && (![1, 3, 4, 6, 8, 31].includes(payload.op ?? -1) || (payload.op === 8 && typeof d.guild_id !== "string"))) {
    botSeen.amiss.push(payload.op ?? -1);
    ws.close(4001, "Unknown opcode.");
    return;
  }
  switch (payload.op) {
    case 1: // Heartbeat
      send(ws, 11, null);
      break;
    case 2: // Identify
      if (isBotToken(d.token)) {
        const { token: _, ...sent } = d;
        botSeen.identifies.push(sent);
        if (typeof d.intents !== "number") {
          ws.close(4013, "Invalid intent(s).");
          return;
        }
        if (d.intents & BOT_PRIVILEGED & ~botIntents(d.token)) {
          botSeen.refused++;
          ws.close(4014, "Disallowed intent(s).");
          return;
        }
        ws.data.identified = true;
        ws.data.bot = true;
        sessionCounts.identifies++;
        const servers = [...(leftServer ? [] : [guild()]), ...fillers];
        send(ws, 0, {
          v: 9,
          user: { ...wireUser(users.alice), bot: true, verified: true, mfa_enabled: false, flags: 0, email: null },
          guilds: servers.map((server) => ({ id: server.id, unavailable: true })),
          session_id: ws.data.session,
          resume_gateway_url: `${ws.data.origin.replace(/^http/, "ws")}`,
          shard: [0, 1],
          application: { id: "1290000000000000999", flags: 0 },
        }, "READY");
        for (const server of servers) {
          const here = server.id === GUILD;
          send(ws, 0, {
            ...server,
            joined_at: "2024-01-01T00:00:00+00:00",
            large: false,
            unavailable: false,
            members: here ? Object.values(users).filter((user) => !removed.has(user.id)).map((user) => member(user)) : [member(users.alice)],
            voice_states: here
              ? [...voice].filter(([, state]) => state.guild === GUILD).map(([userId, state]) => {
                  const { guild_id: _, ...wire } = wireVoiceState(userId, state);
                  return wire;
                })
              : [],
            presences: [],
          }, "GUILD_CREATE");
        }
        break;
      }
      if (d.token !== apiToken) {
        console.error("gateway: identify with an unexpected token; closing");
        ws.close(4004, "Authentication failed.");
        return;
      }
      ws.data.identified = true;
      sessionCounts.identifies++;
      {
        const payload: any = ready(ws);
        if (refreshingTo) {
          apiToken = refreshingTo;
          refreshingTo = null;
          payload.auth_token = apiToken;
        }
        const kinds = withClientState(payload, d.client_state);
        kinds.bytes = JSON.stringify(payload).length;
        readyKinds.push(kinds);
        send(ws, 0, payload, "READY");
      }
      send(ws, 0, readySupplemental(), "READY_SUPPLEMENTAL");
      // Calls going on, as BACKCORD's capabilities ask.
      for (const channel of calls.keys()) send(ws, 0, wireCall(channel), "CALL_CREATE");
      break;
    case 6: {
      // Resume: replay what the session missed, then RESUMED.
      // The new WebSocket can send RESUME before Bun dispatches the old
      // connection's close callback. Sessions outlive their transport, so
      // allow the handoff directly from that connection as well as parked.
      const previous = [...sockets].find(other => other !== ws && other.data.identified && other.data.session === d.session_id);
      const session = parked.get(d.session_id) ?? (previous ? { sequence: previous.data.sequence, missed: [] } : undefined);
      if ((d.token !== apiToken && !isBotToken(d.token)) || !session || d.seq !== session.sequence) {
        console.error(`gateway: can't resume ${d.session_id} at ${d.seq} (parked sequence ${session?.sequence}, token matches: ${d.token === apiToken})`);
        send(ws, 9, false);
        return;
      }
      parked.delete(d.session_id);
      if (previous) {
        previous.data.identified = false;
        previous.close(4000, "Session resumed on another connection");
      }
      ws.data.session = d.session_id;
      ws.data.sequence = session.sequence;
      ws.data.identified = true;
      ws.data.bot = isBotToken(d.token);
      sessionCounts.resumes++;
      console.log(`gateway: resumed ${d.session_id}, replaying ${session.missed.length} events`);
      for (const event of session.missed) send(ws, 0, event.data, event.name);
      send(ws, 0, {}, "RESUMED");
      break;
    }
    case 3: // Presence
      alicePresence = d;
      console.log(`gateway: presence ${JSON.stringify(d)}`);
      break;
    case 4: {
      // Voice state: Alice shows in the channel or DM call, and gets its voice server.
      const channel: string | null = d.channel_id ?? null;
      const guild: string | null = d.guild_id ?? null;
      voiceAsks.push({ channel, self_mute: !!d.self_mute, self_deaf: !!d.self_deaf });
      const before = voice.get(ALICE);
      if (before && before.channel !== channel) endStream(streamKey(before.guild, before.channel, ALICE), "user_requested");
      if (channel) {
        voice.set(ALICE, {
          guild,
          channel,
          self_mute: !!d.self_mute,
          self_deaf: !!d.self_deaf,
          session: ws.data.session,
          self_stream: before?.channel === channel && before.self_stream,
          self_video: !!d.self_video,
          // Joining a stage joins its audience; staying keeps where she was.
          ...(channel === TOWN_HALL
            ? before?.channel === channel
              ? { suppress: before.suppress, request: before.request }
              : { suppress: true, request: null }
            : {}),
        });
      } else {
        voice.delete(ALICE);
      }
      moved(ALICE, before, ws.data.origin);
      // Joining from another session, as after a client that never left,
      // moves the voice state to this one, which gets a voice server too.
      // So does asking again once the voice server gave the session up.
      if (channel && (before?.channel !== channel || before.session !== ws.data.session || voiceGone)) {
        voiceGone = false;
        const token = nextMoved ? MOVED_VOICE_TOKEN : VOICE_TOKEN;
        nextMoved = false;
        const server = guild
          ? { guild_id: guild, token }
          : { guild_id: null, channel_id: channel, token: callToken(channel) };
        if (guild) voiceToken = token;
        send(ws, 0, { ...server, endpoint: voiceEndpoint(ws) }, "VOICE_SERVER_UPDATE");
        if (channel === CREATE_ROOM) makeRoom(ws);
      }
      break;
    }
    case 18: {
      // Go Live: only into the voice channel or DM call Alice is in.
      const guild: string | null = d.guild_id ?? null;
      const key = streamKey(guild, d.channel_id, ALICE);
      const state = voice.get(ALICE);
      if (state?.guild !== guild || state?.channel !== d.channel_id || d.type !== (guild ? "guild" : "call")) {
        send(ws, 0, { stream_key: key, unavailable: false, reason: "unauthorized" }, "STREAM_DELETE");
        break;
      }
      // A new stream starts paused until its streamer unpauses it with op 22.
      const stream = { viewers: new Set<string>(), paused: true };
      streams.set(key, stream);
      state.self_stream = true;
      announce(ALICE);
      send(ws, 0, wireStream(key, stream), "STREAM_CREATE");
      send(ws, 0, streamServer(ws, key), "STREAM_SERVER_UPDATE");
      break;
    }
    case 19: // Stop streaming or watching
      if (d.stream_key?.endsWith(`:${ALICE}`)) {
        endStream(d.stream_key, "user_requested");
      } else {
        const stream = streams.get(d.stream_key);
        if (stream?.viewers.delete(ALICE)) send(ws, 0, { stream_key: d.stream_key, unavailable: false, reason: "user_requested" }, "STREAM_DELETE");
      }
      break;
    case 20: {
      // Watch: a running stream in the voice channel Alice is in.
      const key: string = d.stream_key ?? "";
      watchAsks.push({ key, session: ws.data.session });
      if (staleSessions.has(ws.data.session)) {
        send(ws, 0, { stream_key: key, unavailable: true, reason: "unauthorized" }, "STREAM_DELETE");
        break;
      }
      const stream = streams.get(key);
      const { channel } = streamOf(key);
      if (!stream || voice.get(ALICE)?.channel !== channel) {
        send(ws, 0, { stream_key: key, unavailable: true, reason: "unauthorized" }, "STREAM_DELETE");
        break;
      }
      stream.viewers.add(ALICE);
      send(ws, 0, wireStream(key, stream), "STREAM_CREATE");
      send(ws, 0, streamServer(ws, key), "STREAM_SERVER_UPDATE");
      break;
    }
    case 22: {
      const stream = streams.get(d.stream_key);
      if (stream) {
        stream.paused = !!d.paused;
        dispatch("STREAM_UPDATE", wireStream(d.stream_key, stream));
      }
      break;
    }
    case 6: // Resume: not kept, so start over as Discord does.
      send(ws, 9, false);
      break;
    case 8: {
      // Request guild members: a search by name, or these users.
      const asked = world?.byId.get(String([d.guild_id].flat()[0]));
      if (asked) {
        envMembersChunk(asked, d);
        break;
      }
      if (typeof d.query === "string") {
        const query = d.query.toLowerCase();
        const found = Object.values(users)
          .filter((user) => [user.username, user.global_name].some((name) => name.toLowerCase().startsWith(query)))
          .slice(0, d.limit || 100);
        dispatch("GUILD_MEMBERS_CHUNK", {
          guild_id: GUILD,
          members: found.map((user) => member(user)),
          chunk_index: 0,
          chunk_count: 1,
          // Bot Accounts: who is around comes with them when asked for.
          ...(d.presences
            ? { presences: found.filter((user) => presences[user.id] && presences[user.id]!.status !== "offline").map((user) => ({ user: { id: user.id }, ...presences[user.id] })) }
            : {}),
          ...(d.nonce ? { nonce: d.nonce } : {}),
        });
        break;
      }
      const ids: string[] = d.user_ids ?? [];
      const found = ids.map((id) => userById.get(id)).filter((user) => user !== undefined);
      dispatch("GUILD_MEMBERS_CHUNK", {
        guild_id: GUILD,
        members: found.map((user) => member(user)),
        chunk_index: 0,
        chunk_count: 1,
        not_found: ids.filter((id) => !userById.has(id)),
        ...(d.nonce ? { nonce: d.nonce } : {}),
      });
      break;
    }
    case 30: {
      // Get Deleted Entity IDs Not Matching Hash.
      const answer = deletedEntityIds(d);
      if (answer) send(ws, 0, answer, "DELETED_ENTITY_IDS");
      break;
    }
    case 31:
      // Request soundboard sounds: one SOUNDBOARD_SOUNDS for each server.
      for (const id of d.guild_ids ?? []) {
        send(ws, 0, { guild_id: id, soundboard_sounds: id === GUILD ? serverSounds : [] }, "SOUNDBOARD_SOUNDS");
      }
      break;
    case 43: {
      // Request channel info: each of the server's voice channels, with when
      // its session started while someone is in it. Only the web client's own
      // request is answered, so a test notices one that differs from it.
      if (JSON.stringify(d.fields) !== JSON.stringify(["status", "voice_start_time"])) {
        console.warn(`op 43 asked for ${JSON.stringify(d.fields)}, not the web client's fields`);
        break;
      }
      channelInfoRequests.push(d.guild_id);
      const ids = new Set<string>(
        (d.guild_id === GUILD ? guild().channels : [])
          .filter((channel) => channel.type === 2 || channel.type === 13)
          .map((channel) => channel.id),
      );
      for (const [channel, started] of voiceStarted) if (started.guild === d.guild_id) ids.add(channel);
      const wanted = (d.fields ?? []).includes("voice_start_time");
      const statuses = (d.fields ?? []).includes("status");
      send(ws, 0, {
        guild_id: d.guild_id,
        channels: [...ids].map((id) => ({
          id,
          ...(statuses ? { status: voiceStatuses.get(id) ?? null } : {}),
          ...(wanted ? { voice_start_time: voiceStarted.get(id)?.at ?? null } : {}),
        })),
      }, "CHANNEL_INFO");
      break;
    }
    case 37: {
      // Guild subscriptions: messages are sent anyway; a channel's member
      // list is sent when asked for. The list subscribed to before stops,
      // which Discord says with INVALIDATE.
      for (const [guildId, subscription] of Object.entries<any>(d.subscriptions ?? {})) {
        if (subscription.member_updates === true) memberUpdateGuilds.add(guildId);
        // Subscribing with `threads` syncs the server's active threads Alice
        // may see, with her thread members and each one's newest message.
        if (guildId === GUILD && subscription.threads && !ws.data.threadsSynced) {
          ws.data.threadsSynced = true;
          const active = [...threads.values()].filter((thread) => !thread.archived && visibleThread(thread));
          send(ws, 0, {
            guild_id: GUILD,
            threads: active.map((thread) => {
              const { member: _member, ...wire } = wireThread(thread) as Record<string, unknown>;
              return wire;
            }),
            members: active.filter((thread) => thread.members.has(ALICE)).map(wireThreadMember),
            most_recent_messages: active
              .map((thread) => messages.get(thread.id)!.at(-1))
              .filter((message) => message !== undefined)
              .map((message) => ({ ...wireMessage(message, ws.data.origin), guild_id: GUILD })),
          }, "THREAD_LIST_SYNC");
        }
        const channel = Object.keys(subscription.channels ?? {})[0];
        const envServer = world?.byId.get(guildId);
        if ((guildId !== GUILD && !envServer) || channel === undefined) continue;
        listRequests++;
        const id = listId(channel);
        const listing = (ws.data.listings ??= new Map()).get(guildId);
        if (listing !== undefined && listing !== id) {
          const invalidate = { op: "INVALIDATE", range: [0, 99] };
          send(ws, 0, { guild_id: guildId, id: listing, ops: [invalidate] }, "GUILD_MEMBER_LIST_UPDATE");
        }
        ws.data.listings.set(guildId, id);
        send(ws, 0, envServer ? envMemberList(envServer, id) : memberList(id), "GUILD_MEMBER_LIST_UPDATE");
      }
      break;
    }
    default:
      console.error(`gateway: unhandled op ${payload.op}`);
  }
}

/** Where a stream is served: the voice server, which carries no video. */
function streamServer(ws: Socket, key: string) {
  return { stream_key: key, guild_id: null, endpoint: voiceEndpoint(ws), token: `stream-token-${key}` };
}

function endStream(key: string, reason: string) {
  if (!streams.delete(key)) return;
  const user = streamOf(key).user!;
  const state = voice.get(user);
  if (state) {
    state.self_stream = false;
    announce(user);
  }
  dispatch("STREAM_DELETE", { stream_key: key, unavailable: false, reason });
}

/** Whether the bot made Alice's room. */
let roomMade = false;

/** The bot moves Alice from Create Room to her own room, making it the first
 *  time, which puts her call on another voice server. */
function makeRoom(ws: Socket) {
  if (!roomMade) {
    roomMade = true;
    dispatch("CHANNEL_CREATE", guild().channels.find((made) => made.id === ALICES_ROOM));
  }
  voice.get(ALICE)!.channel = ALICES_ROOM;
  announce(ALICE);
  voiceToken = MOVED_VOICE_TOKEN;
  send(ws, 0, { guild_id: GUILD, token: MOVED_VOICE_TOKEN, endpoint: voiceEndpoint(ws) }, "VOICE_SERVER_UPDATE");
}

/** Tells everyone where `user` is in voice now. */
function announce(user: string) {
  const state = voice.get(user)!;
  const wire = wireVoiceState(user, state);
  dispatch("VOICE_STATE_UPDATE", state.guild ? { ...wire, member: memberIn(state.guild, userById.get(user)!) } : wire);
}

/** Tells everyone `user` moved in voice from `before`: leaving a server's
 * channel or a DM call, joining one, or changing their state in it. */
function moved(user: string, before: VoiceState | undefined, origin: string) {
  const now = voice.get(user);
  if (before && (before.guild !== now?.guild || before.channel !== now?.channel)) {
    // Out of voice, as Discord's: the session whose voice state went, no
    // channel.
    const left = now ? "voice-left" : before.session;
    const wire = { ...wireVoiceState(user, undefined, before.guild), session_id: left };
    dispatch("VOICE_STATE_UPDATE", before.guild ? { ...wire, member: memberIn(before.guild, userById.get(user)!) } : wire);
    if (!before.guild) leftCall(before.channel, origin);
  }
  if (!now) return;
  announce(user);
  if (!now.guild && before?.channel !== now.channel) joinedCall(now.channel, user, origin);
}

// --- DM calls -----------------------------------------------------------------
// Calls in DMs and group DMs, by channel id: whom each rings, and its message.
// Bob answers when Alice rings him in their DM; in a group nobody does, and
// the ringing stops after RING_MS. POST /_control/call makes Bob call Alice
// (with ?group, in Weekend plans), and POST /_control/hang-up makes everyone
// but Alice leave DM calls, back to the Lounge if they were there. Joining one connects with the call's channel as
// the voice server's server id. Alice may ring only her friends in a DM, as
// GET /channels/{id}/call says; Dave isn't one until he accepts her request.

type Call = { ringing: Set<string>; message: string; rang: number };
const calls = new Map<string, Call>();
const ANSWER_MS = 3000;
const RING_MS = 30_000;
const callToken = (channel: string) => `call-token-${channel}`;
/** Where people in the Lounge were before a DM call, to return after it. */
const returnTo = new Map<string, VoiceState>();

/** Puts `user` in a DM call, leaving wherever they were. */
function joinCall(user: string, channel: string, origin: string) {
  const before = voice.get(user);
  if (before?.guild) returnTo.set(user, before);
  voice.set(user, { guild: null, channel, self_mute: false, self_deaf: false, session: `voice-${user}` });
  moved(user, before, origin);
}

const ringable = (dm: Private) => dm.type === 3 || dm.recipients.every((user) => relationships.get(user.id) === 1);

function wireCall(channel: string) {
  const call = calls.get(channel)!;
  return {
    channel_id: channel,
    message_id: call.message,
    region: "fake",
    ringing: [...call.ringing],
    voice_states: [...voice]
      .filter(([, state]) => state.guild === null && state.channel === channel)
      .map(([user, state]) => wireVoiceState(user, state)),
    embedded_activities: [],
  };
}

/** `user` joined a DM call: starting it, with its message, or answering it. */
function joinedCall(channel: string, user: string, origin: string) {
  const call = calls.get(channel);
  if (call) {
    call.ringing.delete(user);
    const message = byId.get(call.message);
    message?.call?.participants.add(user);
    dispatch("CALL_UPDATE", wireCall(channel));
    return;
  }
  const message = post(channel, userById.get(user)!, "", Date.now(), { type: 3, call: { participants: new Set([user]) } });
  calls.set(channel, { ringing: new Set(), message: message.id, rang: 0 });
  dispatch("MESSAGE_CREATE", dispatched(message, origin));
  dispatch("CALL_CREATE", wireCall(channel));
}

/** Someone left a DM call; the last to leave ends it. */
function leftCall(channel: string, origin: string) {
  const call = calls.get(channel);
  if (!call) return;
  const inCall = [...voice.values()].some((state) => state.guild === null && state.channel === channel);
  if (inCall) {
    dispatch("CALL_UPDATE", wireCall(channel));
    return;
  }
  calls.delete(channel);
  dispatch("CALL_DELETE", { channel_id: channel });
  const message = byId.get(call.message);
  if (message?.call) {
    message.call.ended = Date.now();
    dispatch("MESSAGE_UPDATE", dispatched(message, origin));
  }
}

/** Rings these people for a DM call; Bob answers in his DM with Alice. */
function ring(channel: string, people: string[], origin: string) {
  const call = calls.get(channel)!;
  for (const user of people) call.ringing.add(user);
  const rang = ++call.rang;
  dispatch("CALL_UPDATE", wireCall(channel));
  // Only the latest ringing of this call stops.
  setTimeout(() => {
    if (calls.get(channel) !== call || call.rang !== rang || !call.ringing.size) return;
    call.ringing.clear();
    dispatch("CALL_UPDATE", wireCall(channel));
  }, RING_MS);
  if (channel === DM_BOB && people.includes(users.bob.id)) {
    setTimeout(() => {
      if (calls.get(channel)?.ringing.has(users.bob.id)) joinCall(users.bob.id, channel, origin);
    }, ANSWER_MS);
  }
}

// --- Voice server -------------------------------------------------------------
// Discord's voice gateway, version 8, and UDP address discovery. The session
// has no DAVE and its audio is dropped, which is enough for BACKCORD to connect.

const VOICE_TOKEN = "fake-voice-token";
/** The token of the server POST /_control/voice-move moves Alice's call to. */
const MOVED_VOICE_TOKEN = "fake-voice-token-moved";
/** The token of a server named for a move that no longer takes her. */
const STALE_VOICE_TOKEN = "fake-voice-token-stale";
/** The token each voice connection identified with, in order, for GET
 *  /_control/voice-identifies. */
const voiceIdentifies: string[] = [];
/** Every voice state the client asked for (op 4), in order, for GET
 *  /_control/voice-asks. */
const voiceAsks: { channel: string | null; self_mute: boolean; self_deaf: boolean }[] = [];
/** Voice connections, open until they close. */
const voiceSockets = new Set<Socket>();
/** The token Alice's voice session holds now: a connection identifying
 *  with the one before is no longer valid, as on Discord. */
let voiceToken = VOICE_TOKEN;
/** Whether POST /_control/voice-drop?code=4006 gave Alice's voice session up,
 *  until she asks for a voice server again. */
let voiceGone = false;
/** Whether the voice server Alice asks for next is the one she's moved to,
 *  after POST /_control/voice-move?named=refused. */
let nextMoved = false;
/** Until when POST /_control/voice-drop?away has the voice server refuse
 *  connections. */
let voiceAway = 0;
/** Whether POST /_control/voice-discovery?off has the voice server ignore
 *  address discovery. */
let discoveryOff = false;
const voiceEndpoint = (ws: Socket) => `${ws.data.origin.replace(/^http/, "ws")}/voice`;
let ssrcs = 100;

/** A stream's own socket, as op 14 answers it with its codec. */
type StreamSocket = { send(text: string): void };

/** What a stream connection sent, by its video SSRC. */
type Received = {
  stream: string;
  key: Buffer;
  mode: string;
  /** The video codec Discord chose for the streamer, and its payload type. */
  codec: string;
  payloadType: number;
  /** The video codecs the streamer offered, most wanted first, and whether
   * it can encode each; and its stream socket, for op 14. */
  offers: { name: string; payloadType: number; encode: boolean }[];
  socket?: StreamSocket;
  announced: unknown;
  packets: number;
  undecryptable: number;
  /** Packets dropped as Discord drops them: without the stream id op 12
   * declared, or with a malformed transport sequence number. */
  unattached: number;
  frames: number;
  keyframes: number;
  width: number;
  height: number;
  /** AV1 RTP payloads checked against their aggregation and OBU structure. */
  av1Packets: number;
  av1ValidPackets: number;
  av1MalformedPackets: number;
  av1Frames: number;
  av1Markers: number;
  av1FragmentedPackets: number;
  av1Obus: number;
  /** RTCP sender reports, and the packet count the last one gave. */
  senderReports: number;
  /** Times the connection resumed with op 7. */
  resumed: number;
  reportedPackets: number;
  /** The stream's sound: Opus packets on its audio SSRC, those that didn't
   * open or weren't Opus, sender reports, and op 5's speaking value. */
  audioPackets: number;
  audioUndecryptable: number;
  audioSenderReports: number;
  speaking: number | null;
  /** The streamer's audio SSRC; video and RTX follow it. */
  ssrc: number;
  rtcpCounter: number;
  /** The video packet the fake reported lost, and the resends that came. */
  nacked: number | null;
  retransmitted: number;
  badRetransmissions: number;
  lastRtxPayloadType: number | null;
};
const received = new Map<number, Received>();
type Av1Validation = { timestamp?: number; fragment?: Buffer };
const av1Validation = new WeakMap<Received, Av1Validation>();

/** What a call connection sent, by its audio SSRC: Opus packets, those that
 *  didn't open, the silent frames among them and those longer than silence,
 *  and op 5's speaking values. */
type CallAudio = {
  token: string; packets: number; undecryptable: number; silent: number; voiced: number; speaking: number[]; resumed: number;
  /** For receiver reports: the highest sequence number, extended, at the last one, and the packets reported lost. */
  highest?: number; reported?: number; lost: number; rtcpCounter: number;
};
/** What /_control/voice-link set: a heartbeat ACK's delay, and the audio lost. */
const voiceLink = { ping: 0, loss: 0 };
/** Address discovery asks the voice server passes over, as if lost on the
 *  way: POST /_control/discovery-drop?count=N sets how many more; GET
 *  reports those lost and answered so far. */
const discovery = { drop: 0, dropped: 0, answered: 0 };
const callAudio = new Map<number, CallAudio>();
/** Each call connection's SSRC by its voice session, for resuming. */
const callSessions = new Map<string, number>();
/** The SSRC of each stream connection Alice identified, by its server,
 *  session and token, for its resume. */
const streamSessions = new Map<string, number>();
/** Each closed call connection's key, by SSRC, for its resume. */
const resumedKeys = new Map<number, Buffer>();
/** Bob's voice in calls: Opus packets from testing/fixtures/voice-tone.ogg. */
function oggPackets(file: Buffer): Buffer[] {
  const packets: Buffer[] = [];
  let partial: Buffer[] = [];
  for (let at = 0; at + 27 <= file.length && file.toString("ascii", at, at + 4) === "OggS"; ) {
    const segments = file[at + 26]!;
    let body = at + 27 + segments;
    for (const size of file.subarray(at + 27, at + 27 + segments)) {
      partial.push(file.subarray(body, body + size));
      body += size;
      if (size < 255) {
        packets.push(Buffer.concat(partial));
        partial = [];
      }
    }
    at = body;
  }
  // The first two are the Opus header and tags.
  return packets.slice(2);
}
const BOB_AUDIO_SSRC = 6000;
/** The same records, by the stream's audio SSRC. */
const receivedAudio = new Map<number, Received>();
/** And by its RTX SSRC. */
const receivedRtx = new Map<number, Received>();
/** Previews streamers uploaded: their size, and whether they were JPEGs. */
const previews: { stream: string; bytes: number; jpeg: boolean }[] = [];
/** The streams whose streamer told friends in the server, in order. */
const streamNotifications: string[] = [];

// --- Watching: Bob's recorded stream --------------------------------------------

type Recorded = { data: Buffer; keyframe: boolean }[];
const fixtures = new URL("./fixtures/", import.meta.url);

/** VP8 frames from an IVF file: a 32-byte header, then sized frames. */
function ivf(file: Buffer): Recorded {
  const frames: Recorded = [];
  for (let at = file.readUInt16LE(6); at + 12 <= file.length; ) {
    const size = file.readUInt32LE(at);
    const data = file.subarray(at + 12, at + 12 + size);
    frames.push({ data, keyframe: (data[0]! & 1) === 0 });
    at += 12 + size;
  }
  return frames;
}

/** H264 access units from an Annex B stream with access unit delimiters,
 *  as lists of NAL units; or H265's, with `hevc`. */
function annexB(file: Buffer, hevc = false): { units: Buffer[]; keyframe: boolean }[] {
  const starts: number[] = [];
  for (let at = 0; at + 3 <= file.length; at++) {
    if (file[at] === 0 && file[at + 1] === 0 && file[at + 2] === 1) starts.push(at + 3);
  }
  const units = starts.map((start, index) => {
    let end = index + 1 < starts.length ? starts[index + 1]! - 3 : file.length;
    if (file[end - 1] === 0) end--;
    return file.subarray(start, end);
  });
  const frames: { units: Buffer[]; keyframe: boolean }[] = [];
  // H264's delimiter is type 9 and its IDR slice 5; H265's delimiter is
  // type 35, and types 16 to 21 start a picture anew.
  const [delimiter, isKey] = hevc
    ? [35, (type: number) => type >= 16 && type <= 21]
    : [9, (type: number) => type === 5];
  for (const unit of units) {
    const type = hevc ? (unit[0]! >> 1) & 0x3f : unit[0]! & 0x1f;
    if (type === delimiter || frames.length === 0) frames.push({ units: [], keyframe: false });
    if (type === delimiter) continue;
    frames.at(-1)!.units.push(unit);
    if (isKey(type)) frames.at(-1)!.keyframe = true;
  }
  return frames.filter((frame) => frame.units.length > 0);
}

/** An AV1 recording's temporal units as OBU elements, each OBU without
 *  its size field, temporal delimiters left out; a unit with a sequence
 *  header (type 1) is a keyframe. */
function obus(file: Buffer): { elements: Buffer[]; keyframe: boolean }[] {
  const frames: { elements: Buffer[]; keyframe: boolean }[] = [];
  for (let at = 0; at < file.length; ) {
    const header = file[at]!;
    const extension = header & 0x04 ? 1 : 0;
    let size = 0;
    let read = at + 1 + extension;
    for (let shift = 0; ; shift += 7) {
      const byte = file[read++]!;
      size += (byte & 0x7f) * 2 ** shift;
      if (!(byte & 0x80)) break;
    }
    const type = (header >> 3) & 0x0f;
    if (type === 2 || frames.length === 0) frames.push({ elements: [], keyframe: false });
    if (type !== 2) {
      const headers = Buffer.from(file.subarray(at, at + 1 + extension));
      headers[0] = header & ~0x02;
      frames.at(-1)!.elements.push(Buffer.concat([headers, file.subarray(read, read + size)]));
      if (type === 1) frames.at(-1)!.keyframe = true;
    }
    at = read + size;
  }
  return frames.filter((frame) => frame.elements.length > 0);
}

const voiceTone = oggPackets(readFileSync(new URL("voice-tone.ogg", fixtures)));

// --- Soundboard ---------------------------------------------------------------

type SoundboardSound = {
  sound_id: string; name: string; volume: number; emoji_id: string | null; emoji_name: string | null;
  guild_id?: string; user_id: string; available: boolean;
};
/** Discord's own sounds, as GET /soundboard-default-sounds gives them. */
const DEFAULT_SOUNDS: SoundboardSound[] = [
  ["1", "quack", "🦆"], ["2", "airhorn", "🔊"], ["3", "cricket", "🦗"],
  ["4", "golf clap", "⛳"], ["5", "sad horn", "🎺"], ["7", "ba dum tss", "🥁"],
].map(([sound_id, name, emoji_name]) => ({
  sound_id: sound_id!, name: name!, volume: 1, emoji_id: null, emoji_name: emoji_name!, user_id: "0", available: true,
}));
const SOUND_LAUGH = "1400000000000000320";
const SOUND_APPLAUSE = "1400000000000000321";
/** "Server"'s sounds: Bob's laugh, with :talk:, and Carol's applause. */
const serverSounds: SoundboardSound[] = [
  { sound_id: SOUND_LAUGH, name: "Bob's laugh", volume: 0.8, emoji_id: EMOJI_TALK, emoji_name: "talk", guild_id: GUILD, user_id: users.bob.id, available: true },
  { sound_id: SOUND_APPLAUSE, name: "Applause", volume: 1, emoji_id: null, emoji_name: "👏", guild_id: GUILD, user_id: users.carol.id, available: true },
];
/** What the CDN serves for a sound: Discord's as MP3, the server's as Ogg. */
const soundFiles = {
  mp3: readFileSync(new URL("soundboard-tone.mp3", fixtures)),
  ogg: readFileSync(new URL("voice-tone.ogg", fixtures)),
};
/** Sounds Alice played, as she sent them. */
const soundboardSends: unknown[] = [];
/** Join sounds Alice asked for: the channel and what she sent. */
const customCallSounds: unknown[] = [];
/** Emoji Alice sent in calls: the channel and what she sent. */
const voiceEffects: unknown[] = [];

/** `user` plays `sound` in the voice channel or DM call they're in, which
 *  everyone there hears of, as Discord does. */
function playSound(user: string, sound: SoundboardSound) {
  const state = voice.get(user);
  if (!state) return false;
  dispatch("VOICE_CHANNEL_EFFECT_SEND", {
    channel_id: state.channel, guild_id: state.guild ?? undefined, user_id: user,
    sound_id: sound.sound_id, sound_volume: sound.volume,
    emoji: sound.emoji_name ? { id: sound.emoji_id, name: sound.emoji_name } : null,
    animation_type: null, animation_id: 0,
  });
  return true;
}

/** Bob says the tone in Alice's call on `ws`, 20 ms a packet, then five
 *  silent frames, marking himself speaking with op 5 first. */
function bobSpeaks(ws: Socket) {
  const key = ws.data.callKey;
  const peer = ws.data.ssrc ? peers.get(ws.data.ssrc) : undefined;
  if (!key || !peer) return false;
  ws.send(JSON.stringify({ op: 5, d: { user_id: users.bob.id, ssrc: BOB_AUDIO_SSRC, speaking: 1 } }));
  const frames = [...voiceTone, ...Array(5).fill(OPUS_SILENCE)];
  let index = 0;
  let counter = 1;
  const sequence = 20_000;
  const timer = setInterval(() => {
    if (index >= frames.length || ws.readyState !== 1) {
      clearInterval(timer);
      return;
    }
    const header = Buffer.alloc(12);
    header[0] = 0x80;
    header[1] = 120 | (index === 0 ? 0x80 : 0);
    header.writeUInt16BE((sequence + index) & 0xffff, 2);
    header.writeUInt32BE(index * 960, 4);
    header.writeUInt32BE(BOB_AUDIO_SSRC, 8);
    // As Discord's SFU does, op 15 stops any stream it wants at 0, sound
    // as well as video.
    const wants: any = callWants.get(ws.data.ssrc!) ?? {};
    if (Number(wants[String(BOB_AUDIO_SSRC)] ?? wants.any ?? 100) > 0) {
      udp.send(sealRtp(Buffer.concat([header, frames[index]!]), key, counter++, 12), peer.port, peer.address);
    }
    index++;
  }, 20);
  return true;
}

/** The calls Bob, Carol and Dave speak in without pause: one timer each. */
const speakerTimers: ReturnType<typeof setInterval>[] = [];

function speakersStart(ws: Socket) {
  const key = ws.data.callKey;
  const peer = ws.data.ssrc ? peers.get(ws.data.ssrc) : undefined;
  if (!key || !peer) return false;
  const speakers = [users.bob, users.carol, users.dave].map((user, n) => ({ user, ssrc: BOB_AUDIO_SSRC + 1000 + n }));
  for (const { user, ssrc } of speakers) {
    ws.send(JSON.stringify({ op: 5, d: { user_id: user.id, ssrc, speaking: 1 } }));
  }
  let index = 0;
  let counter = 1;
  const timer = setInterval(() => {
    if (ws.readyState !== 1) {
      clearInterval(timer);
      return;
    }
    const wants: any = callWants.get(ws.data.ssrc!) ?? {};
    for (const { ssrc } of speakers) {
      const header = Buffer.alloc(12);
      header[0] = 0x80;
      header[1] = 120 | (index === 0 ? 0x80 : 0);
      header.writeUInt16BE((30_000 + index) & 0xffff, 2);
      header.writeUInt32BE((index * 960) >>> 0, 4);
      header.writeUInt32BE(ssrc, 8);
      if (Number(wants[String(ssrc)] ?? wants.any ?? 100) > 0) {
        udp.send(sealRtp(Buffer.concat([header, voiceTone[index % voiceTone.length]!]), key, counter++, 12), peer.port, peer.address);
      }
    }
    index++;
  }, 20);
  speakerTimers.push(timer);
  return true;
}

/** Who can film in calls, by their name in POST /_control/camera: their
 *  audio SSRC, which their video's and RTX's follow. */
const filmers: Record<string, { user: string; ssrc: number }> = {
  bob: { user: users.bob.id, ssrc: BOB_AUDIO_SSRC },
  carol: { user: users.carol.id, ssrc: BOB_AUDIO_SSRC + 10 },
  dave: { user: users.dave.id, ssrc: BOB_AUDIO_SSRC + 20 },
};
/** The video codec each call connection offered to encode, and its payload
 *  type, by its SSRC; a resumed session keeps it. */
const callCodecs = new Map<number, { name: string; payloadType: number }>();
/** What each call connection last asked for with op 15, by its SSRC. */
const callWants = new Map<number, unknown>();
/** Alice's camera in calls, by its video SSRC: what came, as for a stream. */
const callCameras = new Map<number, Received & { stops: number }>();
/** Each camera sent to a call, by the call's SSRC and the camera's video SSRC. */
const cameraWatchers = new Map<string, Watcher & { sending: boolean }>();
/** What calls watching cameras went through; see `repairs`. */
const cameraRepairs = { dropped: 0, reordered: 0, nacks: 0, resent: 0, receiverReports: 0 };
/** A camera recording other than testing/fixtures', for measuring: an H264
 *  Annex B file with access unit delimiters, sent at 30 frames a second. */
const cameraRecording = process.env.FAKE_DISCORD_CAMERA ? annexB(readFileSync(process.env.FAKE_DISCORD_CAMERA)) : undefined;

/** The channel a call connection is for. */
function callChannel(ws: Socket): string | undefined {
  const token = ws.data.voiceToken ?? "";
  return token.startsWith("call-token-") ? token.slice("call-token-".length) : voice.get(ALICE)?.channel;
}

/** Who films in the channel of the call on `ws`. */
function filmingFor(ws: Socket): string[] {
  return Object.keys(filmers).filter((name) => {
    const state = voice.get(filmers[name]!.user);
    return !!state?.self_video && state.channel === callChannel(ws);
  });
}

/** Tells the call on `ws` about `name`'s camera with op 12, as Discord tells
 *  each client of another's, or quietly notes it on a resumed session. */
function offerCamera(ws: Socket, name: string, announce: boolean) {
  (ws.data.cameras ??= new Set()).add(name);
  if (!announce) return;
  const { user, ssrc } = filmers[name]!;
  ws.send(JSON.stringify({
    op: 12,
    d: {
      user_id: user, audio_ssrc: ssrc, video_ssrc: ssrc + 1, rtx_ssrc: ssrc + 2,
      streams: [{ type: "video", rid: "100", ssrc: ssrc + 1, rtx_ssrc: ssrc + 2, active: true, quality: 100 }],
    },
  }));
}

/** `name`'s camera went off: the call on `ws` hears so, and stops getting it. */
function withdrawCamera(ws: Socket, name: string) {
  const { user, ssrc } = filmers[name]!;
  ws.data.cameras?.delete(name);
  stopCamera(ws, ssrc + 1);
  ws.send(JSON.stringify({ op: 12, d: { user_id: user, audio_ssrc: ssrc, video_ssrc: 0, rtx_ssrc: 0, streams: [] } }));
}

function stopCamera(ws: Socket, video: number) {
  const watcher = cameraWatchers.get(`${ws.data.ssrc}:${video}`);
  if (watcher?.sending) {
    clearInterval(watcher.timer);
    watcher.sending = false;
  }
}

/** Sends each camera the call on `ws` asks for with op 15, at any quality,
 *  and stops those it asks for at none. */
function sendCameras(ws: Socket, wants: any) {
  for (const name of ws.data.cameras ?? []) {
    const video = filmers[name]!.ssrc + 1;
    const quality = Number(wants[String(video)] ?? wants.any ?? 0);
    const id = `${ws.data.ssrc}:${video}`;
    let watcher = cameraWatchers.get(id);
    if (quality > 0 && !watcher?.sending) {
      const codec = (callCodecs.get(ws.data.ssrc!)?.name ?? "VP8").toLowerCase();
      watcher ??= { stream: "call", codec, framesSent: 0, soundsSent: 0, keyframeRequests: 0, repairs: cameraRepairs, sending: false };
      cameraWatchers.set(id, watcher);
      watcher.sending = true;
      viewerKeys.set(ws.data.ssrc!, ws.data.callKey!);
      streamTo(ws, ws.data.callKey!, video, watcher, cameraRecording);
    } else if (quality === 0) {
      stopCamera(ws, video);
    }
  }
}

/** Alice announced her camera in a call with op 12, or its end with a zero
 *  video SSRC: what follows on that SSRC is counted as a stream's video is. */
function receiveCallCamera(ws: Socket, d: any) {
  const ssrc = ws.data.ssrc!;
  const video = Number(d.video_ssrc ?? 0);
  if (video === 0) {
    for (const camera of callCameras.values()) if (camera.ssrc === ssrc) camera.stops++;
    return;
  }
  if (callCameras.has(video)) return;
  const codec = callCodecs.get(ssrc) ?? { name: "VP8", payloadType: 105 };
  const record = {
    stream: `call:${ws.data.voiceToken}`, key: ws.data.callKey!, mode: "aead_aes256_gcm_rtpsize",
    announced: d.streams?.[0]?.max_resolution ?? null,
    codec: codec.name, payloadType: codec.payloadType,
    packets: 0, undecryptable: 0, unattached: 0, frames: 0, keyframes: 0, width: 0, height: 0,
    av1Packets: 0, av1ValidPackets: 0, av1MalformedPackets: 0, av1Frames: 0,
    av1Markers: 0, av1FragmentedPackets: 0, av1Obus: 0,
    senderReports: 0, reportedPackets: 0,
    audioPackets: 0, audioUndecryptable: 0, audioSenderReports: 0, speaking: null,
    ssrc, rtcpCounter: 1, nacked: null, retransmitted: 0, badRetransmissions: 0, stops: 0,
    lastRtxPayloadType: null,
  };
  callCameras.set(video, record);
  receivedRtx.set(Number(d.rtx_ssrc ?? video + 1), record);
}

const recordings = {
  vp8: ivf(readFileSync(new URL("stream-vp8.ivf", fixtures))),
  h264: annexB(readFileSync(new URL("stream-h264.h264", fixtures))),
};
/** Bob's recording in H265, for viewers that decode it; an env's video has none. */
const h265Recording = annexB(readFileSync(new URL("stream-h265.h265", fixtures)), true);
/** And in AV1, for viewers that decode that. */
const av1Recording = obus(readFileSync(new URL("stream-av1.obu", fixtures)));
let streamCodec: "vp8" | "h264" | "h265" | "av1" = "vp8";

/** A viewer of Bob's stream and what it was sent. */
type Watcher = {
  stream: string; codec: string; framesSent: number; soundsSent: number; keyframeRequests: number; timer?: Timer;
  /** What it's sent, if not testing/fixtures' recording: an env's video,
   *  at its own frame rate. */
  recording?: typeof recordings & { fps?: number };
  /** What its connection went through; see `repairs`. */
  repairs: typeof repairs;
  /** Sends Bob's packet with this sequence number again, as RTX. */
  resend?: (sequence: number) => void;
};
const watchers = new Map<number, Watcher>();
/** How far each video sent got, by the viewer's SSRC and the video's; and
 *  those whose viewer resumed, which go on from there, as Discord's do. */
const sentVideo = new Map<string, { frame: number; sequence: number; soundSequence: number; rtxSequence: number; counter: number; picture: number; sound: number }>();
const resumedVideo = new Set<string>();
/** Each viewer's transport key, by its SSRC, to read its RTCP. */
const viewerKeys = new Map<number, Buffer>();
/** What viewers' connections went through: a packet lost on the way and
 * one overtaken per stream watched, and what the viewers did about it. */
const repairs = { dropped: 0, reordered: 0, nacks: 0, resent: 0, receiverReports: 0 };
/** Where each voice connection's UDP comes from, by its SSRC. */
const peers = new Map<number, { address: string; port: number }>();
const PLAYOUT_DELAY = Buffer.from([0xbe, 0xde, 0x00, 0x01, 0x52, 0x00, 0x00, 0x00]);
/** 20 ms of Opus silence. */
const OPUS_SILENCE = Buffer.from([0xf8, 0xff, 0xfe]);

/** Seals an RTP packet as "rtpsize" AES-GCM: header and extension preamble in the clear. */
function sealRtp(packet: Buffer, key: Buffer, counter: number, clear = 16): Buffer {
  const nonce = Buffer.alloc(12);
  nonce.writeUInt32BE(counter >>> 0, 0);
  const cipher = createCipheriv("aes-256-gcm", key, nonce);
  cipher.setAAD(packet.subarray(0, clear));
  const sealed = Buffer.concat([cipher.update(packet.subarray(clear)), cipher.final()]);
  return Buffer.concat([packet.subarray(0, clear), sealed, cipher.getAuthTag(), nonce.subarray(0, 4)]);
}

/** Streams the recording to a viewer at 10 frames a second until it
 *  disconnects, or a camera's to a call: `camera`'s frames at 30 a second. */
function streamTo(ws: Socket, key: Buffer, ssrc: number, watcher = watchers.get(ws.data.ssrc!)!, camera?: { units: Buffer[] }[]) {
  const id = `${ws.data.ssrc}:${ssrc}`;
  // Which 100 ms of sound comes next: one each tick at 10 frames a second.
  let { frame, sequence, soundSequence, rtxSequence, counter, picture, sound } =
    (resumedVideo.delete(id) && sentVideo.get(id)) ||
    { frame: 0, sequence: 1000, soundSequence: 7000, rtxSequence: 3000, counter: 1, picture: 0, sound: 0 };
  const packet = (payload: Buffer, marker: boolean, timestamp: number, payloadType: number, from: number, number: number) => {
    const header = Buffer.alloc(12);
    header[0] = 0x90;
    header[1] = (marker ? 0x80 : 0) | payloadType;
    header.writeUInt16BE(number & 0xffff, 2);
    header.writeUInt32BE(timestamp >>> 0, 4);
    header.writeUInt32BE(from, 8);
    return sealRtp(Buffer.concat([header, PLAYOUT_DELAY, payload]), key, counter++);
  };
  // What was sent lately, to resend when the viewer asks.
  const history = new Map<number, { payload: Buffer; marker: boolean; timestamp: number; payloadType: number }>();
  let overtaken: Buffer | undefined;
  const send = (payload: Buffer, marker: boolean, timestamp: number, payloadType: number) => {
    const number = sequence++ & 0xffff;
    history.set(number, { payload, marker, timestamp, payloadType });
    history.delete((number - 1024) & 0xffff);
    const sealed = packet(payload, marker, timestamp, payloadType, ssrc, number);
    // As on the internet: one packet lost on the way, and one overtaken.
    if (number === 1003) return void watcher.repairs.dropped++;
    if (number === 1008) return void (overtaken = sealed);
    toViewer(sealed);
    if (overtaken) {
      toViewer(overtaken);
      overtaken = undefined;
      watcher.repairs.reordered++;
    }
  };
  // RFC 4588: on the RTX SSRC, the original sequence number first.
  watcher.resend = (number) => {
    const sent = history.get(number);
    if (!sent) return;
    const original = Buffer.alloc(2);
    original.writeUInt16BE(number);
    // Each video payload type's RTX is the one after it.
    const rtx = sent.payloadType + 1;
    toViewer(packet(Buffer.concat([original, sent.payload]), sent.marker, sent.timestamp, rtx, ssrc + 1, rtxSequence++));
    watcher.repairs.resent++;
  };
  // A viewer that went away refuses packets until its connection closes.
  const toViewer = (packet: Buffer) => {
    const peer = peers.get(ws.data.ssrc!);
    try {
      if (peer) udp.send(packet, peer.port, peer.address);
    } catch {
      // Nothing to do: the viewer's socket is already gone.
    }
  };
  // testing/fixtures' recording goes at 10 frames a second, as tests
  // expect; a camera at 30, and an env's video at the rate it was made at.
  const fps = camera ? 30 : (watcher.recording?.fps ?? 10);
  watcher.timer = setInterval(() => {
    const timestamp = frame * (90000 / fps);
    const recorded = watcher.recording ?? recordings;
    if (watcher.codec === "vp8") {
      const { data } = recorded.vp8[frame % recorded.vp8.length]!;
      for (let at = 0; at < data.length; at += 1100) {
        const descriptor = Buffer.from([at === 0 ? 0x90 : 0x80, 0x80, 0x80 | (picture >> 8), picture & 0xff]);
        send(Buffer.concat([descriptor, data.subarray(at, at + 1100)]), at + 1100 >= data.length, timestamp, 105);
      }
      picture = (picture + 1) & 0x7fff;
    } else if (watcher.codec === "av1") {
      // AOM's RTP payload format, an OBU element to a packet, or a large
      // one in fragments: W of 1, Z and Y marking fragments, and N on a
      // keyframe's first packet, which starts with its sequence header.
      const { elements, keyframe } = av1Recording[frame % av1Recording.length]!;
      elements.forEach((element, index) => {
        const last = index === elements.length - 1;
        for (let at = 0; at < element.length; at += 1100) {
          const end = at + 1100 >= element.length;
          const header = 0x10 | (at > 0 ? 0x80 : 0) | (end ? 0 : 0x40) | (keyframe && index === 0 && at === 0 ? 0x08 : 0);
          send(Buffer.concat([Buffer.from([header]), element.subarray(at, at + 1100)]), last && end, timestamp, 107);
        }
      });
    } else if (watcher.codec === "h265") {
      // RFC 7798: whole NAL units, or fragmentation units (type 49) with
      // the unit's type in their header.
      const { units } = h265Recording[frame % h265Recording.length]!;
      units.forEach((unit, index) => {
        const last = index === units.length - 1;
        if (unit.length <= 1100) return send(unit, last, timestamp, 103);
        for (let at = 2; at < unit.length; at += 1100) {
          const start = at === 2 ? 0x80 : 0;
          const end = at + 1100 >= unit.length ? 0x40 : 0;
          const header = Buffer.from([(unit[0]! & 0x81) | (49 << 1), unit[1]!, start | end | ((unit[0]! >> 1) & 0x3f)]);
          send(Buffer.concat([header, unit.subarray(at, at + 1100)]), last && end !== 0, timestamp, 103);
        }
      });
    } else {
      const h264 = camera ?? recorded.h264;
      const { units } = h264[frame % h264.length]!;
      units.forEach((unit, index) => {
        const last = index === units.length - 1;
        if (unit.length <= 1100) return send(unit, last, timestamp, 101);
        for (let at = 1; at < unit.length; at += 1100) {
          const start = at === 1 ? 0x80 : 0;
          const end = at + 1100 >= unit.length ? 0x40 : 0;
          const fragment = Buffer.from([(unit[0]! & 0xe0) | 28, start | end | (unit[0]! & 0x1f)]);
          send(Buffer.concat([fragment, unit.subarray(at, at + 1100)]), last && end !== 0, timestamp, 101);
        }
      });
    }
    watcher.framesSent++;
    // Each 100 ms of sound from Bob's audio SSRC, just before his video's:
    // five Opus frames of silence, plain RTP as a call's audio goes, as the
    // frames reach it. A camera has no sound of its own.
    const due = watcher.stream === "call" ? 0 : Math.floor(((frame + 1) * 10) / fps) - sound;
    for (let block = 0; block < due; block++, sound++) {
      for (let index = 0; index < 5; index++) {
        const header = Buffer.alloc(12);
        header[0] = 0x80;
        header[1] = 120;
        header.writeUInt16BE(soundSequence++ & 0xffff, 2);
        header.writeUInt32BE((sound * 5 + index) * 960, 4);
        header.writeUInt32BE(ssrc - 1, 8);
        toViewer(sealRtp(Buffer.concat([header, OPUS_SILENCE]), key, counter++, 12));
        watcher.soundsSent++;
      }
    }
    frame++;
    // Room for what's resent until the next.
    sentVideo.set(id, { frame, sequence, soundSequence, rtxSequence: rtxSequence + 100, counter: counter + 100, picture, sound });
  }, 1000 / fps);
}

/** Opens an "rtpsize" AES-GCM packet: the header is authenticated, the rest encrypted. */
function openRtp(packet: Buffer, key: Buffer, rtcp = false): Buffer | undefined {
  // RTCP keeps its header and sender SSRC in the clear.
  const clear = rtcp ? 8 : 12 + (packet[0]! & 0x0f) * 4 + (packet[0]! & 0x10 ? 4 : 0);
  if (packet.length < clear + 20) return undefined;
  const nonce = Buffer.alloc(12);
  packet.copy(nonce, 0, packet.length - 4);
  const decipher = createDecipheriv("aes-256-gcm", key, nonce);
  decipher.setAAD(packet.subarray(0, clear));
  decipher.setAuthTag(packet.subarray(packet.length - 20, packet.length - 4));
  try {
    return Buffer.concat([packet.subarray(0, clear), decipher.update(packet.subarray(clear, packet.length - 20)), decipher.final()]);
  } catch {
    return undefined;
  }
}

/** A decrypted RTP packet's one-byte extensions by id, and where its payload starts. */
function rtpExtensions(plain: Buffer): { extensions: Map<number, Buffer>; at: number } {
  let at = 12 + (plain[0]! & 0x0f) * 4;
  const extensions = new Map<number, Buffer>();
  if (plain[0]! & 0x10) {
    const end = at + 4 + plain.readUInt16BE(at + 2) * 4;
    // One-byte elements: id and length minus one, then the value; zeros pad.
    for (let element = at + 4; element < end; ) {
      const id = plain[element]! >> 4;
      if (id === 0) {
        element++;
        continue;
      }
      const length = (plain[element]! & 0x0f) + 1;
      extensions.set(id, plain.subarray(element + 1, element + 1 + length));
      element += 1 + length;
    }
    at = end;
  }
  return { extensions, at };
}

/** Sends the streamer a generic NACK (RTCP 205, format 1) for one video packet. */
function nack(stream: Received, sequence: number) {
  const peer = peers.get(stream.ssrc);
  if (!peer) return;
  stream.nacked = sequence;
  const packet = Buffer.alloc(16);
  packet[0] = 0x81;
  packet[1] = 205;
  packet.writeUInt16BE(3, 2);
  packet.writeUInt32BE(1, 4);
  packet.writeUInt32BE(stream.ssrc + 1, 8);
  packet.writeUInt16BE(sequence, 12);
  udp.send(sealRtp(packet, stream.key, stream.rtcpCounter++, 8), peer.port, peer.address);
}

/** Checks a resent packet: the RTX payload type, the NACKed sequence number
 * before the payload, and the repaired stream id in place of the stream id. */
function receiveRtx(stream: Received, packet: Buffer) {
  const plain = openRtp(packet, stream.key);
  const { extensions, at } = plain ? rtpExtensions(plain) : { extensions: new Map<number, Buffer>(), at: 0 };
  stream.lastRtxPayloadType = plain ? (plain[1]! & 0x7f) : null;
  const good =
    plain &&
    (plain[1]! & 0x7f) === stream.payloadType + 1 &&
    extensions.get(12)?.toString() === "100" &&
    !extensions.has(11) &&
    plain.readUInt16BE(at) === stream.nacked;
  if (good) stream.retransmitted++;
  else stream.badRetransmissions++;
}

/** Counts a packet of a stream's sound: Opus, payload type 120. */
function receiveAudio(stream: Received, packet: Buffer) {
  stream.audioPackets++;
  const plain = stream.mode === "aead_aes256_gcm_rtpsize" ? openRtp(packet, stream.key) : undefined;
  if (!plain || (plain[1]! & 0x7f) !== 120) stream.audioUndecryptable++;
}

/** Counts a call's Opus packet, and its silent frames. */
function receiveCallAudio(call: CallAudio, ssrc: number, packet: Buffer) {
  call.packets++;
  const key = [...voiceSockets].find((ws) => ws.data.ssrc === ssrc)?.data.callKey;
  const plain = key ? openRtp(packet, key) : undefined;
  if (!plain || (plain[1]! & 0x7f) !== 120) {
    call.undecryptable++;
    return;
  }
  const opus = plain.subarray(rtpExtensions(plain).at);
  if (opus.equals(OPUS_SILENCE)) call.silent++;
  else if (opus.length > 3) call.voiced++;
  reportCallAudio(call, ssrc, key!, plain.readUInt16BE(2));
}

/** Every 50 packets, a receiver report (RTCP 201) about the call's audio
 * from the server, encrypted as its other RTCP: the packets lost so far,
 * with /_control/voice-link's share of those since the last, and the highest
 * sequence number received, extended. */
function reportCallAudio(call: CallAudio, ssrc: number, key: Buffer, sequence: number) {
  const last = call.highest ?? sequence;
  const highest = last + ((sequence - (last & 0xffff) + 0x10000) % 0x10000);
  call.highest = highest;
  call.reported ??= highest;
  const expected = highest - call.reported;
  if (expected < 50) return;
  const lost = Math.round((expected * voiceLink.loss) / 100);
  call.lost += lost;
  call.reported = highest;
  const peer = peers.get(ssrc);
  if (!peer) return;
  const packet = Buffer.alloc(32);
  packet[0] = 0x81;
  packet[1] = 201;
  packet.writeUInt16BE(7, 2);
  packet.writeUInt32BE(1, 4);
  packet.writeUInt32BE(ssrc, 8);
  packet.writeUInt32BE(((Math.min(255, Math.round((lost * 256) / expected)) << 24) | call.lost) >>> 0, 12);
  packet.writeUInt32BE(highest >>> 0, 16);
  udp.send(sealRtp(packet, key, call.rtcpCounter++, 8), peer.port, peer.address);
}

/** A streamer's video codecs from select protocol or session update, most wanted first. */
function videoOffers(codecs: unknown): Received["offers"] {
  return ((codecs ?? []) as { name: string; type: string; priority: number; payload_type: number; encode?: boolean }[])
    .filter((codec) => codec.type === "video")
    .sort((a, b) => a.priority - b.priority)
    .map((codec) => ({ name: codec.name, payloadType: codec.payload_type, encode: codec.encode !== false }));
}

/** Discord's choice of a streamer's codec: the most wanted it can encode
 * that every viewer decodes, or else its most wanted. A change goes to the
 * streamer as op 14. */
function chooseStreamCodec(record: Received) {
  const stream = streams.get(record.stream);
  const encodable = record.offers.filter((offer) => offer.encode);
  const pick = encodable.find((offer) => [...(stream?.viewers ?? [])]
    .every((id) => stream?.decodes?.get(id)?.includes(offer.name) ?? true)) ?? encodable[0];
  if (!pick || pick.name === record.codec) return;
  record.codec = pick.name;
  record.payloadType = pick.payloadType;
  record.socket?.send(JSON.stringify({ op: 14, d: { video_codec: pick.name } }));
}

/** Counts video packets and validates AV1 RTP aggregation/OBU framing. */
function receiveVideo(packet: Buffer) {
  const ssrc = packet.readUInt32BE(8);
  const stream = received.get(ssrc) ?? callCameras.get(ssrc);
  if (!stream) return;
  stream.packets++;
  const plain = stream.mode === "aead_aes256_gcm_rtpsize" ? openRtp(packet, stream.key) : undefined;
  if (!plain || (plain[1]! & 0x7f) !== stream.payloadType) {
    stream.undecryptable++;
    return;
  }
  const { extensions, at } = rtpExtensions(plain);
  const transportSequence = extensions.get(5);
  if (extensions.get(11)?.toString() !== "100" || (transportSequence && transportSequence.length !== 2)) {
    stream.unattached++;
    return;
  }
  // Report the first packet lost, as a viewer would, to see it resent.
  if (stream.nacked === null) nack(stream, plain.readUInt16BE(2));
  const payload = plain.subarray(at);
  const marker = Boolean(plain[1]! & 0x80);
  if (stream.codec === "AV1") {
    stream.av1Packets++;
    if (marker) stream.av1Markers++;
    const checked = validateAv1Payload(stream, payload, plain.readUInt32BE(4), marker);
    if (checked.valid) {
      stream.av1ValidPackets++;
      stream.av1Obus += checked.completedObus;
      if (payload[0]! & 0xc0) stream.av1FragmentedPackets++;
      if (marker) stream.av1Frames++;
    } else {
      stream.av1MalformedPackets++;
    }
  }
  const size = stream.codec === "H264" ? h264Keyframe(payload)
    : stream.codec === "H265" ? h265Keyframe(payload)
    : stream.codec === "AV1" ? av1Keyframe(payload)
    : vp8Keyframe(payload);
  if (size) {
    stream.keyframes++;
    [stream.width, stream.height] = size;
  }
  if (marker) stream.frames++;
}

/** Reads one unsigned LEB128 value and returns its value and next byte. */
function av1Leb128(bytes: Buffer, at: number): [number, number] | undefined {
  let value = 0;
  let shift = 0;
  for (let index = 0; index < 8 && at < bytes.length; index++, shift += 7) {
    const byte = bytes[at++]!;
    const part = (byte & 0x7f) * 2 ** shift;
    if (value > Number.MAX_SAFE_INTEGER - part) return;
    value += part;
    if (!(byte & 0x80)) return [value, at];
  }
}

/** Parses AV1 RTP aggregation elements, including length-prefixed fragments. */
function av1RtpElements(payload: Buffer): {
  z: boolean; y: boolean; n: boolean; elements: Buffer[];
} | undefined {
  if (payload.length < 2 || (payload[0]! & 0x07)) return;
  const aggregation = payload[0]!;
  const z = Boolean(aggregation & 0x80);
  const y = Boolean(aggregation & 0x40);
  const w = (aggregation >> 4) & 0x03;
  const n = Boolean(aggregation & 0x08);
  if (z && n) return;
  const elements: Buffer[] = [];
  let at = 1;
  if (w === 0) {
    while (at < payload.length) {
      const length = av1Leb128(payload, at);
      if (!length || length[0] === 0 || length[0] > payload.length - length[1]) return;
      const end = length[1] + length[0];
      elements.push(payload.subarray(length[1], end));
      at = end;
    }
  } else {
    for (let index = 0; index < w; index++) {
      let size: number;
      if (index === w - 1) {
        size = payload.length - at;
      } else {
        const length = av1Leb128(payload, at);
        if (!length || length[0] === 0 || length[0] > payload.length - length[1]) return;
        size = length[0];
        at = length[1];
      }
      if (size === 0 || size > payload.length - at) return;
      elements.push(payload.subarray(at, at + size));
      at += size;
    }
    if (at !== payload.length) return;
  }
  return elements.length ? { z, y, n, elements } : undefined;
}

/** Checks an unfragmented AV1 OBU, including header and optional size field. */
function av1ObuValid(obu: Buffer): boolean {
  if (!obu.length) return false;
  const header = obu[0]!;
  const type = (header >> 3) & 0x0f;
  if ((header & 0x81) || type === 0 || type === 2 || type === 8 || (type >= 9 && type <= 14))
    return false;
  let at = 1;
  if (header & 0x04) {
    if (at >= obu.length || (obu[at]! & 0x07)) return false;
    at++;
  }
  if (header & 0x02) {
    const size = av1Leb128(obu, at);
    if (!size || size[0] !== obu.length - size[1]) return false;
  }
  return true;
}

/** Checks OBU fragments across RTP packets and validates temporal-unit markers. */
function validateAv1Payload(
  stream: Received, payload: Buffer, timestamp: number, marker: boolean,
): { valid: boolean; completedObus: number } {
  const parsed = av1RtpElements(payload);
  const previous = av1Validation.get(stream) ?? {};
  let fragment = previous.fragment;
  let invalid = !parsed
    || (parsed.n && parsed.z)
    || (marker && parsed.y)
    || (previous.timestamp !== undefined && previous.timestamp !== timestamp)
    || Boolean(fragment) !== Boolean(parsed?.z)
    || (parsed?.n && previous.timestamp !== undefined);
  let completedObus = 0;
  if (!invalid && parsed) {
    for (let index = 0; index < parsed.elements.length; index++) {
      const first = index === 0;
      const last = index === parsed.elements.length - 1;
      let obu = parsed.elements[index]!;
      const continuing = first && parsed.z;
      if (continuing) {
        obu = Buffer.concat([fragment!, obu]);
        fragment = undefined;
      } else if (first && fragment) {
        invalid = true;
        break;
      }
      if (last && parsed.y) {
        fragment = obu;
        continue;
      }
      if (!av1ObuValid(obu)) {
        invalid = true;
        break;
      }
      completedObus++;
    }
  }
  if (marker && fragment) invalid = true;
  if (invalid) {
    av1Validation.set(stream, {});
    return { valid: false, completedObus: 0 };
  }
  av1Validation.set(stream, marker ? {} : {
    timestamp,
    ...(fragment ? { fragment } : {}),
  });
  return { valid: true, completedObus };
}

/** The size a VP8 keyframe's first packet gives. */
function vp8Keyframe(payload: Buffer): [number, number] | undefined {
  let at = 0;
  const descriptor = payload[at++]!;
  if (descriptor & 0x80) {
    const extended = payload[at++]!;
    if (extended & 0x80) at += payload[at]! & 0x80 ? 2 : 1;
    if (extended & 0x40) at++;
    if (extended & 0x30) at++;
  }
  const frame = payload.subarray(at);
  const start = descriptor & 0x10 && (descriptor & 0x07) === 0;
  if (start && (frame[0]! & 1) === 0 && frame[3] === 0x9d && frame[4] === 0x01 && frame[5] === 0x2a)
    return [frame.readUInt16LE(6) & 0x3fff, frame.readUInt16LE(8) & 0x3fff];
}

/** The size an H265 packet's sequence parameter set (type 33) gives: whole,
 * or in an aggregation packet (type 48). */
function h265Keyframe(payload: Buffer): [number, number] | undefined {
  const type = (payload[0]! >> 1) & 0x3f;
  if (type === 33) return h265SpsSize(payload);
  if (type !== 48) return undefined;
  for (let at = 2; at + 2 <= payload.length; at += 2 + payload.readUInt16BE(at)) {
    const unit = payload.subarray(at + 2, at + 2 + payload.readUInt16BE(at));
    if (((unit[0]! >> 1) & 0x3f) === 33) return h265SpsSize(unit);
  }
}

/** Reads the picture size from an H265 SPS (H.265 7.3.2.2.1), less its
 * conformance window: 4:2:0 encoders code 1080 lines as 1088 and crop 8. */
function h265SpsSize(nal: Buffer): [number, number] | undefined {
  const bytes: number[] = [];
  for (let i = 2; i < nal.length; i++) {
    if (bytes.length >= 2 && nal[i] === 3 && bytes.at(-1) === 0 && bytes.at(-2) === 0) continue;
    bytes.push(nal[i]!);
  }
  let bit = 0;
  const read = (count: number) => {
    let value = 0;
    for (let i = 0; i < count; i++, bit++) value = value * 2 + ((bytes[bit >> 3]! >> (7 - (bit & 7))) & 1);
    return value;
  };
  const golomb = () => {
    let zeros = 0;
    while (read(1) === 0 && zeros < 32) zeros++;
    return 2 ** zeros - 1 + read(zeros);
  };
  read(4); // sps_video_parameter_set_id
  const subLayers = read(3); // sps_max_sub_layers_minus1
  read(1);
  // profile_tier_level: profile, compatibility flags, constraints, level.
  read(8); read(32); read(48); read(8);
  const present: [boolean, boolean][] = [];
  for (let i = 0; i < subLayers; i++) present.push([read(1) === 1, read(1) === 1]);
  if (subLayers > 0) for (let i = subLayers; i < 8; i++) read(2);
  for (const [profile, level] of present) {
    if (profile) { read(8); read(32); read(48); }
    if (level) read(8);
  }
  golomb(); // sps_seq_parameter_set_id
  const chroma = golomb();
  if (chroma === 3) read(1);
  let width = golomb();
  let height = golomb();
  if (read(1)) {
    const [x, y] = chroma === 1 ? [2, 2] : chroma === 2 ? [2, 1] : [1, 1];
    width -= x * (golomb() + golomb());
    height -= y * (golomb() + golomb());
  }
  return [width, height];
}

/** The size an AV1 keyframe's first packet gives: N set in its aggregation
 * header, then the sequence header as its first OBU element, after its
 * length unless it's the packet's only element (W of 1). */
function av1Keyframe(payload: Buffer): [number, number] | undefined {
  const header = payload[0]!;
  if (!(header & 0x08) || header & 0x80) return undefined;
  let at = 1;
  if (((header >> 4) & 3) !== 1) while (payload[at++]! & 0x80);
  const obu = payload[at]!;
  if (((obu >> 3) & 0x0f) !== 1) return undefined;
  return av1SequenceSize(payload.subarray(at + (obu & 0x04 ? 2 : 1)));
}

/** Reads the largest frame size from an AV1 sequence header (AV1 5.5),
 * which an encoder sets to the stream's size. */
function av1SequenceSize(bytes: Buffer): [number, number] | undefined {
  let bit = 0;
  const read = (count: number) => {
    let value = 0;
    for (let i = 0; i < count; i++, bit++) value = value * 2 + ((bytes[bit >> 3]! >> (7 - (bit & 7))) & 1);
    return value;
  };
  read(3); // seq_profile
  read(1); // still_picture
  if (read(1)) {
    read(5); // reduced_still_picture_header: seq_level_idx[0]
  } else {
    let decoderModel = false;
    let bufferDelayLength = 0;
    if (read(1)) { // timing_info_present_flag
      read(32); read(32); // num_units_in_display_tick, time_scale
      if (read(1)) { // equal_picture_interval: num_ticks_per_picture_minus_1 as uvlc
        let zeros = 0;
        while (!read(1) && zeros < 32) zeros++;
        read(zeros);
      }
      decoderModel = read(1) === 1;
      if (decoderModel) {
        bufferDelayLength = read(5) + 1;
        read(32); read(5); read(5);
      }
    }
    const initialDisplayDelay = read(1) === 1;
    const points = read(5) + 1;
    for (let i = 0; i < points; i++) {
      read(12); // operating_point_idc
      if (read(5) > 7) read(1); // seq_level_idx, seq_tier
      if (decoderModel && read(1)) read(2 * bufferDelayLength + 1);
      if (initialDisplayDelay && read(1)) read(4);
    }
  }
  const widthBits = read(4) + 1;
  const heightBits = read(4) + 1;
  return [read(widthBits) + 1, read(heightBits) + 1];
}

/** The size an H264 packet's sequence parameter set gives: whole, or first in a STAP-A. */
function h264Keyframe(payload: Buffer): [number, number] | undefined {
  const type = payload[0]! & 0x1f;
  if (type === 7) return spsSize(payload);
  if (type === 24 && (payload[3]! & 0x1f) === 7) return spsSize(payload.subarray(3, 3 + payload.readUInt16BE(1)));
}

/** Reads the picture size from an SPS (H.264 7.3.2.1.1), as baseline encoders write it. */
function spsSize(nal: Buffer): [number, number] | undefined {
  // Undo emulation prevention: 0 0 3 stands for 0 0.
  const bytes: number[] = [];
  for (let i = 1; i < nal.length; i++) {
    if (i >= 3 && nal[i] === 3 && nal[i - 1] === 0 && nal[i - 2] === 0) continue;
    bytes.push(nal[i]!);
  }
  let bit = 0;
  const read = (count: number) => {
    let value = 0;
    for (let i = 0; i < count; i++, bit++) value = (value << 1) | ((bytes[bit >> 3]! >> (7 - (bit & 7))) & 1);
    return value;
  };
  const golomb = () => {
    let zeros = 0;
    while (read(1) === 0 && zeros < 32) zeros++;
    return (1 << zeros) - 1 + read(zeros);
  };
  const profile = read(8);
  read(16); // constraint flags and level
  golomb(); // seq_parameter_set_id
  if ([100, 110, 122, 244, 44, 83, 86, 118, 128].includes(profile)) return undefined;
  golomb(); // log2_max_frame_num_minus4
  const order = golomb();
  if (order === 0) golomb();
  else if (order === 1) return undefined;
  golomb(); // max_num_ref_frames
  read(1);
  const width = golomb() + 1;
  const height = golomb() + 1;
  const frameOnly = read(1);
  if (!frameOnly) read(1);
  read(1); // direct_8x8_inference_flag
  const crop = read(1) ? [golomb(), golomb(), golomb(), golomb()] : [0, 0, 0, 0];
  return [width * 16 - 2 * (crop[0]! + crop[1]!), (2 - frameOnly) * height * 16 - 2 * (crop[2]! + crop[3]!)];
}

const udpHost = args["udp-host"] ?? args.host;
const udp = await Bun.udpSocket({
  hostname: udpHost,
  socket: {
    error(socketOrError, error) {
      // Bun can report an ICMP error after a viewer closes its UDP port.
      // Bun 1.4.4 passes the error as the only argument.
      const failure = (error ?? socketOrError) as Error & { code?: string; syscall?: string };
      if (failure.code !== "ECONNREFUSED" || failure.syscall !== "recv") throw failure;
    },
    data(socket, data, port, address) {
      // IP discovery: type 1, length 70, SSRC, then the answer fills in the address.
      if (discoveryOff && data.length === 74 && data.readUInt16BE(0) === 1) return;
      if (data.length !== 74 || data.readUInt16BE(0) !== 1) {
        if (data.length > 12 && (data[0]! & 0xc0) === 0x80 && !(data[1]! >= 192 && data[1]! <= 223)) {
          const ssrc = data.readUInt32BE(8);
          const sound = receivedAudio.get(ssrc);
          const resent = receivedRtx.get(ssrc);
          const call = callAudio.get(ssrc);
          if (call) receiveCallAudio(call, ssrc, data);
          else if (sound) receiveAudio(sound, data);
          else if (resent) receiveRtx(resent, data);
          else receiveVideo(data);
        }
        // A streamer's RTCP sender report, from its video or audio SSRC.
        if (data.length >= 8 && data[1] === 200) {
          const sender = data.readUInt32BE(4);
          const stream = received.get(sender) ?? callCameras.get(sender) ?? receivedAudio.get(sender);
          const report = stream && openRtp(data, stream.key, true);
          if (stream && report && report.length >= 28) {
            if (received.has(sender) || callCameras.has(sender)) {
              stream.senderReports++;
              stream.reportedPackets = report.readUInt32BE(20);
            } else {
              stream.audioSenderReports++;
            }
          }
        }
        // RTCP feedback with a picture loss indication, from a viewer's SSRC.
        // A call's names the camera after the sender, encrypted.
        const watcherOf = () => {
          const sender = data.readUInt32BE(4);
          const key = viewerKeys.get(sender);
          const plain = !watchers.has(sender) && key ? openRtp(data, key, true) : undefined;
          return watchers.get(sender) ?? (plain && plain.length >= 12 ? cameraWatchers.get(`${sender}:${plain.readUInt32BE(8)}`) : undefined);
        };
        if (data.length >= 8 && data[1] === 206 && (data[0]! & 0x1f) === 1) {
          const watcher = watcherOf();
          if (watcher) watcher.keyframeRequests++;
        }
        // A viewer's generic NACK: the packets it asks for again.
        const asking = data.length >= 8 && data[1] === 205 && (data[0]! & 0x1f) === 1 ? watcherOf() : undefined;
        const viewer = asking && viewerKeys.get(data.readUInt32BE(4));
        const nack = asking && viewer && openRtp(data, viewer, true);
        if (asking && nack) {
          asking.repairs.nacks++;
          for (let at = 12; at + 4 <= nack.length; at += 4) {
            const first = nack.readUInt16BE(at);
            const mask = nack.readUInt16BE(at + 2);
            asking.resend?.(first);
            for (let bit = 0; bit < 16; bit++) if (mask & (1 << bit)) asking.resend?.((first + bit + 1) & 0xffff);
          }
        }
        const reporting = data.length >= 8 && data[1] === 201 ? watchers.get(data.readUInt32BE(4)) : undefined;
        if (reporting) reporting.repairs.receiverReports++;
        return;
      }
      if (discovery.drop > 0) {
        discovery.drop--;
        discovery.dropped++;
        return;
      }
      discovery.answered++;
      peers.set(data.readUInt32BE(4), { address, port });
      const answer = Buffer.alloc(74);
      answer.writeUInt16BE(2, 0);
      answer.writeUInt16BE(70, 2);
      answer.writeUInt32BE(data.readUInt32BE(4), 4);
      answer.write(address, 8, "ascii");
      answer.writeUInt16BE(port, 72);
      socket.send(answer, port, address);
    },
  },
});

/** How many times a connection to a call ("call") or to a stream (its key)
 *  came up, opened or resumed, for GET /_control/voice-open. */
const cameUpTimes = new Map<string, number>();
function cameUp(ws: Socket) {
  const what = ws.data.stream ?? "call";
  cameUpTimes.set(what, (cameUpTimes.get(what) ?? 0) + 1);
}

function voiceMessage(ws: Socket, text: string) {
  let payload: { op?: number; d?: any };
  try {
    payload = JSON.parse(text);
  } catch {
    return;
  }
  const d = payload.d ?? {};
  const reply = (op: number, data: unknown) => ws.send(JSON.stringify({ op, d: data }));
  switch (payload.op) {
    case 0: // Identify
      if (d.token === STALE_VOICE_TOKEN) {
        ws.close(4006, "Session is no longer valid.");
        return;
      }
      if (d.token !== VOICE_TOKEN && d.token !== MOVED_VOICE_TOKEN && !String(d.token).startsWith("stream-token-") && !String(d.token).startsWith("call-token-")) {
        ws.close(4004, "Authentication failed.");
        return;
      }
      // A DM call identifies with its channel for the server.
      if (String(d.token).startsWith("call-token-") && d.server_id !== String(d.token).slice("call-token-".length)) {
        ws.close(4006, "Session is no longer valid.");
        return;
      }
      if (d.token === VOICE_TOKEN && voiceToken !== VOICE_TOKEN) {
        ws.close(4006, "Session is no longer valid.");
        return;
      }
      ws.data.ssrc = ssrcs += 3;
      ws.data.voiceToken = String(d.token);
      voiceIdentifies.push(String(d.token));
      if (d.token === MOVED_VOICE_TOKEN) {
        for (const old of voiceSockets) if (old.data.voiceToken === VOICE_TOKEN) old.close(4014, "Disconnected.");
      }
      if (String(d.token).startsWith("stream-token-")) {
        ws.data.stream = String(d.token).slice("stream-token-".length);
        streamSessions.set(`${d.server_id}:${d.session_id}:${d.token}`, ws.data.ssrc);
      } else callSessions.set(String(d.session_id), ws.data.ssrc);
      reply(2, {
        ssrc: ws.data.ssrc,
        ip: udpHost,
        port: udp.port,
        modes: ["aead_aes256_gcm_rtpsize", "aead_xchacha20_poly1305_rtpsize"],
        ...(d.video
          ? { streams: [{ type: "video", rid: "100", ssrc: ws.data.ssrc + 1, rtx_ssrc: ws.data.ssrc + 2, active: false, quality: 100 }] }
          : {}),
      });
      break;
    case 1: {
      // Select protocol
      const key = Buffer.from(crypto.getRandomValues(new Uint8Array(32)));
      // A streamer gets the video codec it offered to encode, by priority.
      const offered = ((d.codecs ?? []) as { name: string; type: string; priority: number; payload_type: number; encode?: boolean }[])
        .filter((codec) => codec.type === "video" && codec.encode !== false)
        .sort((a, b) => a.priority - b.priority)[0];
      if (ws.data.stream && ws.data.ssrc) {
        const record: Received = {
          stream: ws.data.stream, key, mode: d.data?.mode, announced: null,
          codec: offered?.name ?? "VP8", payloadType: offered?.payload_type ?? 105,
          offers: videoOffers(d.codecs), socket: ws,
          packets: 0, undecryptable: 0, unattached: 0, frames: 0, keyframes: 0, width: 0, height: 0,
          av1Packets: 0, av1ValidPackets: 0, av1MalformedPackets: 0, av1Frames: 0,
          av1Markers: 0, av1FragmentedPackets: 0, av1Obus: 0,
          senderReports: 0, reportedPackets: 0, resumed: 0,
          audioPackets: 0, audioUndecryptable: 0, audioSenderReports: 0, speaking: null,
          ssrc: ws.data.ssrc, rtcpCounter: 1, nacked: null, retransmitted: 0, badRetransmissions: 0,
          lastRtxPayloadType: null,
        };
        received.set(ws.data.ssrc + 1, record);
        receivedAudio.set(ws.data.ssrc, record);
        receivedRtx.set(ws.data.ssrc + 2, record);
      }
      if (!ws.data.stream && ws.data.ssrc) {
        ws.data.callKey = key;
        callCodecs.set(ws.data.ssrc, { name: offered?.name ?? "VP8", payloadType: offered?.payload_type ?? 105 });
        callAudio.set(ws.data.ssrc, { token: ws.data.voiceToken ?? "", packets: 0, undecryptable: 0, silent: 0, voiced: 0, speaking: [], resumed: 0, lost: 0, rtcpCounter: 1 << 20 });
      }
      const watching = ws.data.stream && !ws.data.stream.endsWith(`:${ALICE}`);
      // Discord sends a viewer H265 or AV1 only when its client decodes
      // it, and H264 instead, as it chooses for every viewer of a stream.
      const decodesIt = ((d.codecs ?? []) as { name: string; decode?: boolean }[])
        .some((codec) => codec.name.toLowerCase() === streamCodec && codec.decode !== false);
      const watched = (streamCodec === "h265" || streamCodec === "av1") && !decodesIt ? "h264" : streamCodec;
      const codec = watching ? watched : (offered?.name ?? "VP8").toLowerCase();
      reply(4, { mode: d.data?.mode, secret_key: [...key], dave_protocol_version: 0, audio_codec: "opus", video_codec: codec.toUpperCase() });
      if (watching && ws.data.ssrc) {
        // The streamer's SSRCs, as Discord announces another client's video.
        const bob = 5000;
        reply(12, {
          user_id: streamOf(ws.data.stream!).user, audio_ssrc: bob, video_ssrc: bob + 1, rtx_ssrc: bob + 2,
          streams: [{ type: "video", rid: "100", ssrc: bob + 1, rtx_ssrc: bob + 2, active: true, quality: 100 }],
        });
        watchers.set(ws.data.ssrc, {
          stream: ws.data.stream!, codec, framesSent: 0, soundsSent: 0, keyframeRequests: 0, repairs,
          recording: world?.recordings.get(ws.data.stream!),
        });
        viewerKeys.set(ws.data.ssrc, key);
        ws.data.waiting = { key, ssrc: bob + 1 };
      }
      if (ws.data.callKey) for (const name of filmingFor(ws)) offerCamera(ws, name, true);
      cameUp(ws);
      break;
    }
    case 15: { // Media sink wants: Discord forwards video only to those who ask.
      const waiting = ws.data.waiting;
      if (waiting && Number(d.any) > 0) {
        ws.data.waiting = undefined;
        streamTo(ws, waiting.key, waiting.ssrc);
      }
      if (ws.data.callKey && ws.data.ssrc) {
        callWants.set(ws.data.ssrc, d);
        sendCameras(ws, d);
      }
      break;
    }
    case 5: { // Speaking: a stream's sound is marked as soundshare.
      const stream = ws.data.ssrc ? receivedAudio.get(ws.data.ssrc) : undefined;
      if (stream) stream.speaking = Number(d.speaking);
      const call = ws.data.ssrc ? callAudio.get(ws.data.ssrc) : undefined;
      if (call) call.speaking.push(Number(d.speaking));
      break;
    }
    case 7: { // Resume: the session carries on, with its SSRC and key.
      const streamSsrc = streamSessions.get(`${d.server_id}:${d.session_id}:${d.token}`);
      const streaming = streamSsrc === undefined ? undefined : received.get(streamSsrc + 1);
      if (streamSsrc !== undefined && streaming) {
        // A stream Alice sends carries on too.
        ws.data.ssrc = streamSsrc;
        ws.data.voiceToken = String(d.token);
        ws.data.stream = streaming.stream;
        streaming.socket = ws;
        streaming.resumed++;
        reply(9, null);
        cameUp(ws);
        // A stream she watches goes on once she asks for its video again.
        if (watchers.has(streamSsrc)) {
          resumedVideo.add(`${streamSsrc}:5001`);
          ws.data.waiting = { key: streaming.key, ssrc: 5001 };
        }
        break;
      }
      const ssrc = callSessions.get(String(d.session_id));
      const old = ssrc ? [...voiceSockets].find((other) => other !== ws && other.data.ssrc === ssrc) : undefined;
      const call = ssrc ? callAudio.get(ssrc) : undefined;
      if (!ssrc || !call || String(d.token) !== call.token) {
        ws.close(4006, "Session is no longer valid.");
        return;
      }
      ws.data.ssrc = ssrc;
      ws.data.voiceToken = call.token;
      ws.data.callKey = old?.data.callKey ?? [...voiceSockets].find((other) => other.data.callKey && other.data.ssrc === ssrc)?.data.callKey ?? resumedKeys.get(ssrc);
      call.resumed++;
      reply(9, null);
      cameUp(ws);
      // The session still has the cameras on, sent again once asked for.
      for (const name of filmingFor(ws)) {
        resumedVideo.add(`${ssrc}:${filmers[name]!.ssrc + 1}`);
        offerCamera(ws, name, false);
      }
      break;
    }
    case 14: { // Session update: the codecs a streamer offers now
      const record = ws.data.stream && ws.data.ssrc ? received.get(ws.data.ssrc + 1) : undefined;
      if (record) {
        record.offers = videoOffers(d.codecs);
        chooseStreamCodec(record);
      }
      break;
    }
    case 12: { // Video attributes
      const stream = received.get(d.video_ssrc);
      if (stream) stream.announced = d.streams?.[0]?.max_resolution ?? null;
      if (ws.data.callKey && ws.data.ssrc) receiveCallCamera(ws, d);
      break;
    }
    case 3: // Heartbeat
      if (voiceLink.ping) setTimeout(() => reply(6, d), voiceLink.ping);
      else reply(6, d);
      break;
    default: // Speaking and client details need no answer.
      break;
  }
}

// --- HTTP -------------------------------------------------------------------

const json = (body: unknown, status = 200) => Response.json(body, { status });
/** Each gift redemption, oldest first, for GET /_control/gift-redeems. */
const giftRedeems: Record<string, unknown>[] = [];
/** The code of Bob's gift of Nitro to Alice. */
const GIFT_CODE = "2CG6SV9QtRxerJTgCYNDnU7M";
/** A gift of Nitro that needs a payment source to redeem. */
const PAID_GIFT_CODE = "AbCdEfGhIjKlMnOp";
const empty = () => new Response(null, { status: 204 });
const notFound = (message = "404: Not Found", code = 0) => json({ message, code }, 404);

// --- Interactions ---
/** Each body Alice sent to POST /interactions, oldest first, for
 *  GET /_control/interactions. */
const interactionsSent: Record<string, unknown>[] = [];
/** The ids of the forms Status Bot opened, which a submit names. */
const formsOpened = new Set<string>();
const EPHEMERAL = 1 << 6;
/** An answer still being made: the app's "is thinking…". */
const LOADING = 1 << 7;

/** Status Bot's answer to Alice's interaction `id`, through the gateway, as
 *  Discord passes on an app's: see the header. `files` are the files sent
 *  with a command, by their index. */
function answerInteraction(body: any, id: string, origin: string, files: Map<string, Blob>) {
  const nonce = body.nonce;
  if (body.type === 4) {
    answerAutocomplete(body);
    return;
  }
  dispatch("INTERACTION_CREATE", { id, nonce });
  if (body.type === 2) {
    answerCommand(body, id, origin, files);
    return;
  }
  if (body.type === 5) {
    dispatch("INTERACTION_SUCCESS", { id, nonce });
    // A file upload's values name the attachments sent with it, by index.
    const named = new Map<string, string>((body.data?.attachments ?? []).map((file: any) => [file.id, file.filename]));
    const entered = (body.data?.components ?? [])
      .map((row: any) => row.component ?? row.components?.[0])
      .filter((field: any) => field && field.type !== 10)
      .map((field: any) => field.type === 19
        ? (field.values ?? []).map((index: number) => named.get(String(index)) ?? "?").join(", ")
        : String(field.value ?? (field.values ?? []).join(", ")));
    // Only Alice sees it: sent to her session alone, without the server, and
    // never in the channel's history.
    const reply: Message = {
      id: nextId(Date.now()), channel: body.channel_id, author: statusBot,
      content: `Noted: ${entered.join("; ")}`, type: 0, files: [], reactions: [], flags: EPHEMERAL,
    };
    dispatch("MESSAGE_CREATE", wireMessage(reply, origin));
    return;
  }
  switch (body.data?.custom_id) {
    case "fail":
      dispatch("INTERACTION_FAILURE", { id, nonce, reason_code: 1 });
      return;
    case "slow":
      return;
    case "survey": {
      const form = nextId(Date.now());
      formsOpened.add(form);
      dispatch("INTERACTION_MODAL_CREATE", {
        id: form, nonce, channel_id: body.channel_id, custom_id: "deploy-survey", title: "How did the deploy go?",
        application: { id: statusBot.id, name: "Status Bot", icon: null },
        components: [
          { type: 10, id: 1, content: "## Deploy **v2.4**\nTell us how it went. Answers go to the *release team* only." },
          {
            type: 18, id: 2, label: "Rating", description: "How smooth was it?",
            component: { type: 21, id: 3, custom_id: "rating", options: [
              { label: "Smooth", value: "smooth", description: "Nothing to report" },
              { label: "Bumpy", value: "bumpy", default: true },
              { label: "Broken", value: "broken" },
            ] },
          },
          {
            type: 18, id: 4, label: "What broke", description: "Pick any that apply",
            component: { type: 22, id: 5, custom_id: "areas", required: false, min_values: 0, max_values: 2, options: [
              { label: "Chat", value: "chat" }, { label: "Calls", value: "calls" }, { label: "Bots", value: "bots" },
            ] },
          },
          { type: 18, id: 6, label: "Screenshots", description: "Up to two", component: { type: 19, id: 7, custom_id: "shots", max_values: 2 } },
          { type: 18, id: 8, label: "Follow up with me", component: { type: 23, id: 9, custom_id: "follow", default: true } },
        ],
      });
      return;
    }
    case "form": {
      const form = nextId(Date.now());
      formsOpened.add(form);
      dispatch("INTERACTION_MODAL_CREATE", {
        id: form, nonce, channel_id: body.channel_id, custom_id: "deploy-notes", title: "Deploy notes",
        application: { id: statusBot.id, name: "Status Bot", icon: null },
        components: [
          { type: 10, id: 1, content: "Tell the team what changed." },
          { type: 18, id: 2, label: "Summary", component: { type: 4, id: 3, custom_id: "summary", style: 1, required: true } },
          {
            type: 18, id: 4, label: "Environment",
            component: { type: 3, id: 5, custom_id: "environment", options: [{ label: "Staging", value: "staging" }, { label: "Production", value: "production", default: true }] },
          },
        ],
      });
      return;
    }
    default: {
      dispatch("INTERACTION_SUCCESS", { id, nonce });
      const message = byId.get(body.message_id);
      if (!message) return;
      const picked = body.data?.values?.length ? ` for ${body.data.values.join(", ")}` : "";
      message.content = `${message.content.split("\n")[0]}\n-# Approved by Alice${picked}`;
      message.edited = Date.now();
      dispatch("MESSAGE_UPDATE", dispatched(message, origin));
    }
  }
}

// --- Commands ---
/** Each command index Alice fetched, by its resource (`guilds/{id}`,
 *  `channels/{id}` or `users/@me`), oldest first, for
 *  GET /_control/command-index-fetches. */
const commandIndexFetches: string[] = [];
/** The ids of Status Bot's commands, by name, for the interactions they
 *  start. */
const STATUS_COMMANDS = {
  ping: "1400000000000000700", echo: "1400000000000000701", pick: "1400000000000000702",
  find: "1400000000000000703", upload: "1400000000000000704", admin: "1400000000000000705",
  config: "1400000000000000706", quote: "1400000000000000707", wave: "1400000000000000708",
} as const;
/** Notes, an app Alice installed for herself, and its one command. */
const NOTES_APP = "1400000000000000710";
const NOTE_COMMAND = "1400000000000000711";
/** DISBOARD, which /_control/disboard adds to "Server", and its /bump. */
const DISBOARD_APP = "302050872383242240";
const DISBOARD_BUMP = "947088344167366698";
let disboardInstalled = false;
/** When "Server" was last bumped, in Unix ms. */
let lastBump: number | null = null;
// The server's index's version, which /_control/commands-changed moves on.
let serverCommandsVersion = 1400000000000000720n;
const COMMANDS_VERSION = "1400000000000000720";

/** A command as an index lists it, the server's or Alice's own. */
function indexCommand(id: string, application: string, type: number, name: string, description: string, extra: Record<string, unknown> = {}) {
  return {
    id, type, application_id: application, version: COMMANDS_VERSION, name, name_default: name,
    description, description_default: description, default_member_permissions: null, nsfw: false,
    integration_types: [0], contexts: null, ...extra,
  };
}

/** "Server"'s command index: Status Bot's, as GET /guilds/{id}/application-command-index
 *  gives it. Its commands are off in #ideas. */
function serverCommandIndex() {
  const app = statusBot.id;
  const option = (type: number, name: string, description: string, extra: Record<string, unknown> = {}) => ({ type, name, description, ...extra });
  const index: { applications: Record<string, unknown>[]; application_commands: Record<string, unknown>[]; version: string } = {
    applications: [{
      id: app, name: "Status Bot", description: "Posts deploys.", icon: null, bot_id: app, flags: "0",
      bot: { id: app, username: statusBot.username, global_name: statusBot.global_name, avatar: null, discriminator: "0", bot: true },
      permissions: indexPermissions(commandPermissions.get(`${app}:${app}`), { channels: { [FORUM]: false } }),
    }],
    application_commands: [
      indexCommand(STATUS_COMMANDS.ping, app, 1, "ping", "Checks that Status Bot is up."),
      indexCommand(STATUS_COMMANDS.echo, app, 1, "echo", "Says it back.", { options: [
        option(3, "text", "What to say", { required: true }),
        option(4, "times", "How many times", { min_value: 1, max_value: 5 }),
      ] }),
      indexCommand(STATUS_COMMANDS.pick, app, 1, "pick", "Picks a colour.", { options: [
        option(3, "colour", "Which colour", { required: true, choices: [
          { name: "Red", value: "red" }, { name: "Green", value: "green" }, { name: "Blue", value: "blue" },
        ] }),
      ] }),
      indexCommand(STATUS_COMMANDS.find, app, 1, "find", "Finds a deploy.", { options: [
        option(3, "query", "What to look for", { required: true, autocomplete: true }),
      ] }),
      indexCommand(STATUS_COMMANDS.upload, app, 1, "upload", "Attaches a build log.", { options: [
        option(11, "file", "The log", { required: true }),
      ] }),
      // Administrators only, which Alice isn't.
      indexCommand(STATUS_COMMANDS.admin, app, 1, "admin", "Changes Status Bot's setup.", { default_member_permissions: "8" }),
      indexCommand(STATUS_COMMANDS.config, app, 1, "config", "Status Bot's settings.", { options: [
        option(1, "set", "Changes a setting", { options: [
          option(3, "key", "Which setting", { required: true }), option(3, "value", "Its new value", { required: true }),
        ] }),
        option(1, "get", "Shows a setting", { options: [option(3, "key", "Which setting", { required: true })] }),
      ] }),
      indexCommand(STATUS_COMMANDS.quote, app, 3, "Quote", ""),
      indexCommand(STATUS_COMMANDS.wave, app, 2, "Wave", ""),
    ],
    version: String(serverCommandsVersion),
  };
  for (const command of index.application_commands) {
    const own = commandPermissions.get(`${command.application_id}:${command.id}`);
    if (own) command.permissions = indexPermissions(own, {});
  }
  if (disboardInstalled) {
    index.applications.push({
      id: DISBOARD_APP, name: "DISBOARD", description: "The public server list.", icon: null, bot_id: DISBOARD_APP, flags: "0",
      bot: { id: DISBOARD_APP, username: "DISBOARD", global_name: null, avatar: null, discriminator: "0", bot: true },
      permissions: {},
    });
    index.application_commands.push(indexCommand(DISBOARD_BUMP, DISBOARD_APP, 1, "bump", "Pushes your server to the top of all your server's tags and the front page"));
  }
  return index;
}

/** Overrides as an index gives them for Alice: her own, her roles' and the channels'. */
function indexPermissions(list: { id: string; type: number; permission: boolean }[] | undefined, fallback: Record<string, unknown>) {
  if (!list) return fallback;
  const roles: Record<string, boolean> = {};
  const channels: Record<string, boolean> = {};
  let user: boolean | undefined;
  for (const entry of list) {
    if (entry.type === 1) roles[entry.id] = entry.permission;
    else if (entry.type === 3) channels[entry.id] = entry.permission;
    else if (entry.id === ALICE) user = entry.permission;
  }
  return { ...(user === undefined ? {} : { user }), roles, channels };
}

/** Alice's own command index, GET /users/@me/application-command-index:
 *  Notes, installed for her, whose /note works anywhere. */
function ownCommandIndex() {
  return {
    applications: [{ id: NOTES_APP, name: "Notes", description: "Keeps notes.", icon: null, bot_id: NOTES_APP, flags: "0" }],
    application_commands: [
      indexCommand(NOTE_COMMAND, NOTES_APP, 1, "note", "Keeps a note.", {
        integration_types: [1], contexts: [0, 1, 2],
        options: [{ type: 3, name: "text", description: "The note", required: true }],
      }),
    ],
    version: COMMANDS_VERSION,
  };
}

/** A command index Alice asked for, or null for a path that isn't one: a
 *  server's (Status Bot's in "Server", none elsewhere), a DM's or group
 *  DM's (none: no bot is in one), or her own. */
function commandIndexRoute(method: string, path: string): Response | null {
  const m = path.match(/^\/(guilds\/\d+|channels\/\d+|users\/@me)\/application-command-index$/);
  if (method !== "GET" || !m) return null;
  const resource = m[1]!;
  commandIndexFetches.push(resource);
  const none = { applications: [], application_commands: [], version: "0" };
  if (resource === "users/@me") return json(ownCommandIndex());
  const [kind, id] = resource.split("/") as [string, string];
  if (kind === "guilds") return json(id === GUILD ? serverCommandIndex() : none);
  // Only a DM or group DM has one; Discord refuses a server's channel.
  if (!privates.has(id)) return json({ message: "Invalid Form Body", code: 50035 }, 400);
  return json(none);
}

/** The file indexes an interaction's data names: its attachment options'
 *  values and its file uploads' values. */
function fileIndexes(data: any): unknown[] {
  const options = (list: any[] | undefined): unknown[] =>
    (list ?? []).flatMap((option) => option.type === 11 ? [option.value] : options(option.options));
  const uploads = (data?.components ?? [])
    .map((row: any) => row.component ?? row.components?.[0])
    .filter((field: any) => field?.type === 19)
    .flatMap((field: any) => field.values ?? []);
  return [...options(data?.options), ...uploads];
}

/** The value of option `name` among `options`, looking into a subcommand. */
function optionValue(options: any[] | undefined, name: string): unknown {
  for (const option of options ?? []) {
    if (option.name === name && option.value !== undefined) return option.value;
    const nested = optionValue(option.options, name);
    if (nested !== undefined) return nested;
  }
  return undefined;
}

/** Status Bot's answer to Alice's command, by its name: see the header. */
function answerCommand(body: any, id: string, origin: string, files: Map<string, Blob>) {
  const nonce = body.nonce;
  const name: string = body.data?.name ?? "";
  const options = body.data?.options ?? [];
  // The answer names the command with its subcommand group and subcommand
  // (option types 2 and 1), as Discord's does.
  let used = name;
  for (let level = options; level?.[0]?.type === 1 || level?.[0]?.type === 2; level = level[0].options) {
    used += ` ${level[0].name}`;
  }
  const reply = (content: string, flags = 0): Message => {
    const message: Message = {
      id: nextId(Date.now()), channel: body.channel_id, author: statusBot, content, type: 20,
      files: [], reactions: [], flags, interaction: { id, name: used, application: statusBot.id },
    };
    // An ephemeral answer goes to Alice's session alone, never in history.
    if (!(flags & EPHEMERAL)) {
      messages.get(message.channel)?.push(message);
      byId.set(message.id, message);
    }
    return message;
  };
  const kind: number = body.data?.type ?? 1;
  if (body.application_id === DISBOARD_APP) {
    answerBump(body, id, origin);
    return;
  }
  if (kind !== 1) {
    answerMenuCommand(body, id, origin, reply);
    return;
  }
  switch (name) {
    case "echo": {
      // Deferred: "is thinking…" first, then the answer.
      dispatch("INTERACTION_SUCCESS", { id, nonce });
      const message = reply("", LOADING);
      dispatch("MESSAGE_CREATE", dispatched(message, origin));
      setTimeout(() => {
        const text = String(optionValue(options, "text") ?? "");
        const times = Number(optionValue(options, "times") ?? 1);
        message.content = Array(times).fill(text).join(" ");
        message.flags = 0;
        message.edited = Date.now();
        dispatch("MESSAGE_UPDATE", dispatched(message, origin));
      }, 1000);
      return;
    }
    case "upload": {
      const index = String(optionValue(options, "file") ?? "");
      const attachment = (body.data?.attachments ?? []).find((file: any) => file.id === index);
      const file = files.get(index);
      if (!attachment || !file) {
        dispatch("INTERACTION_FAILURE", { id, nonce, reason_code: 1 });
        return;
      }
      dispatch("INTERACTION_SUCCESS", { id, nonce });
      dispatch("MESSAGE_CREATE", dispatched(reply(`Got ${attachment.filename} (${file.size} bytes)`), origin));
      return;
    }
    case "secret": {
      dispatch("INTERACTION_SUCCESS", { id, nonce });
      dispatch("MESSAGE_CREATE", wireMessage(reply("Only you can see this one.", EPHEMERAL), origin));
      return;
    }
    case "ping":
      dispatch("INTERACTION_SUCCESS", { id, nonce });
      dispatch("MESSAGE_CREATE", dispatched(reply("Pong!"), origin));
      return;
    default:
      dispatch("INTERACTION_SUCCESS", { id, nonce });
      dispatch("MESSAGE_CREATE", dispatched(reply(`Ran /${name}.`), origin));
  }
}

/** DISBOARD's answer to Alice's /bump: done, or, within two hours of the
 *  last, an ephemeral "Please wait"; see the header. */
function answerBump(body: any, id: string, origin: string) {
  dispatch("INTERACTION_SUCCESS", { id, nonce: body.nonce });
  const now = Date.now();
  const left = lastBump === null ? 0 : lastBump + 2 * 60 * 60 * 1000 - now;
  const early = left > 0;
  if (!early) lastBump = now;
  const description = early
    ? `<@${ALICE}>, Please wait another ${Math.ceil(left / 60_000)} minutes until the server can be bumped`
    : "Bump done! :thumbsup:\nCheck it out [on DISBOARD](https://disboard.org/).";
  const message: Message = {
    id: nextId(now), channel: body.channel_id, author: disboardBot, content: "", type: 20,
    files: [], reactions: [], flags: early ? EPHEMERAL : 0,
    embeds: () => [{ type: "rich", color: 2406327, description }],
    interaction: { id, name: "bump", application: DISBOARD_APP },
  };
  if (early) {
    dispatch("MESSAGE_CREATE", wireMessage(message, origin));
    return;
  }
  messages.get(message.channel)?.push(message);
  byId.set(message.id, message);
  dispatch("MESSAGE_CREATE", dispatched(message, origin));
}

/** Status Bot's answer to Alice's message command Quote or user command
 *  Wave, a type 23 message: see the header. `reply` makes its message. */
function answerMenuCommand(body: any, id: string, origin: string, reply: (content: string) => Message) {
  const nonce = body.nonce;
  const kind: number = body.data.type;
  const target: string | undefined = body.data.target_id;
  // A context-menu command has its target and no options: an empty list,
  // as Discord's client sends it.
  const quoted = kind === 3 && target ? byId.get(target) : undefined;
  const person = kind === 2 && target ? Object.values(users).find((user) => user.id === target) : undefined;
  if (!Array.isArray(body.data.options) || body.data.options.length > 0 || (kind === 3 && quoted?.channel !== body.channel_id) || (kind === 2 && !person)) {
    dispatch("INTERACTION_FAILURE", { id, nonce, reason_code: 1 });
    return;
  }
  dispatch("INTERACTION_SUCCESS", { id, nonce });
  const message = quoted
    ? reply(`> ${quoted.content}\n— <@${quoted.author.id}>`)
    : reply(`👋 <@${target}>`);
  message.type = 23;
  message.interaction = { ...message.interaction!, type: kind, ...(quoted ? { targetMessage: quoted.id } : { targetUser: target }) };
  if (quoted) message.reply = quoted.id;
  dispatch("MESSAGE_CREATE", dispatched(message, origin));
}

/** Status Bot's choices for the option Alice is typing, which start with
 *  what she typed; "sl" answers a second late. */
function answerAutocomplete(body: any) {
  const focused = (function find(options: any[] | undefined): any {
    for (const option of options ?? []) {
      if (option.focused) return option;
      const nested = find(option.options);
      if (nested) return nested;
    }
  })(body.data?.options);
  const typed = String(focused?.value ?? "").toLowerCase();
  const choices = ["staging", "production", "status", "slack"]
    .filter((choice) => choice.startsWith(typed))
    .map((choice) => ({ name: choice, value: choice }));
  setTimeout(() => dispatch("APPLICATION_COMMAND_AUTOCOMPLETE_RESPONSE", { nonce: body.nonce, choices }), typed === "sl" ? 1000 : 0);
}

/** The invites Alice made, oldest first, for GET /_control/invites. */
const invites: Record<string, unknown>[] = [];
/** Each join by an invite, oldest first, for GET /_control/invite-joins. */
const inviteJoins: Record<string, unknown>[] = [];
/** Each authorization of an application, oldest first, for
 *  GET /_control/oauth-authorizations. */
const oauthAuthorizations: Record<string, unknown>[] = [];
/** The application authorizing from a link adds, Alien App. */
const OAUTH_APP = "157730590492196864";
/** Each change of Alice's interest in the scheduled event, oldest first,
 *  for GET /_control/event-interest. */
const eventInterest: Record<string, unknown>[] = [];
/** The scheduled event in "Server"'s Lounge, and whether Alice is
 *  interested in it. */
const SCHEDULED_EVENT = "1400000000000000901";
let eventInterested = false;

/** The scheduled event, as READY and GET /guilds/{id}/scheduled-events/{id}
 *  give it, without the count of the interested only the GET adds. */
function scheduledEvent() {
  return {
    id: SCHEDULED_EVENT,
    guild_id: GUILD,
    channel_id: LOUNGE,
    creator_id: users.bob.id ?? null,
    creator: wireUser(users.bob),
    name: "Alien meetup",
    description: "Aliens only!",
    scheduled_start_time: iso(Date.now() + DAY),
    scheduled_end_time: iso(Date.now() + DAY + 3_600_000),
    privacy_level: 2,
    status: 1,
    entity_type: 2,
    entity_id: null,
    entity_metadata: null,
    image: null,
    recurrence_rule: null,
    guild_scheduled_event_exceptions: [],
  };
}

/** Alice's subscription to the event, for the whole series. */
function eventSubscription(response = 1) {
  return { guild_scheduled_event_id: SCHEDULED_EVENT, guild_scheduled_event_exception_id: null, user_id: ALICE, response };
}

/** The events Alice made in "Server", by id, each with how many are
 *  interested (`count`) and whether she is (`alice`); and each POST, PATCH
 *  and DELETE on them, oldest first, for GET /_control/event-writes. */
const madeEvents = new Map<string, any>();
/** Alice's answers for single occurrences of recurring events, by
 *  "{event}:{occurrence}", each its response, 0 or 1. */
const occurrenceAnswers = new Map<string, number>();
const eventWrites: Record<string, unknown>[] = [];

/** "Server"'s applications to join: Frank's, waiting to be reviewed. */
const FRANK = "1400000000000000006";
const joinRequests: any[] = [
  {
    id: "1400000000000000950", join_request_id: "1400000000000000950", guild_id: GUILD, user_id: FRANK,
    created_at: "2026-11-30T09:00:00.000Z", application_status: "SUBMITTED", rejection_reason: null, actioned_at: null,
    form_responses: [
      { field_type: "TEXT_INPUT", label: "Why do you want to join?", response: "To meet people", required: true },
      { field_type: "MULTIPLE_CHOICE", label: "How did you find us?", choices: ["A friend", "Search"], response: 1, required: true },
      { field_type: "TERMS", label: "Read and agree to the server rules", values: ["Be kind"], response: true, required: true },
    ],
  },
];

/** Whether a `recurrence_rule` is one Discord takes: none, or weekly or
 * every other week on one weekday, monthly on one weekday's place in the
 * month, yearly on one date, or daily, on every day, the weekdays or the
 * weekend. Weekdays go 0 Monday to 6 Sunday. */
function recurrenceValid(rule: any): boolean {
  if (rule === undefined || rule === null) return true;
  if (typeof rule.start !== "string") return false;
  const days = JSON.stringify(rule.by_weekday ?? null);
  switch (rule.frequency) {
    case 2: return [1, 2].includes(rule.interval) && /^\[[0-6]\]$/.test(days);
    case 1: return rule.interval === 1 && rule.by_n_weekday?.length === 1 && rule.by_n_weekday[0].n >= 1 && rule.by_n_weekday[0].n <= 5;
    case 0: return rule.interval === 1 && rule.by_month?.length === 1 && rule.by_month_day?.length === 1;
    case 3: return rule.interval === 1 && ["null", "[0,1,2,3,4]", "[5,6]"].includes(days);
    default: return false;
  }
}

/** A made event as Discord gives it, counted when asked. */
function madeEvent(event: any, counted = false) {
  const { count, alice, ...wire } = event;
  return counted ? { ...wire, user_count: count } : wire;
}

/** The servers Alice made, oldest first, for GET /_control/servers-made:
 *  each body POST /guilds or POST /guilds/templates/{code} took, with the
 *  template's code and the new server's id. */
const serversMade: Record<string, unknown>[] = [];
/** The one server template the fake knows, Discord's "Friends & Family". */
const TEMPLATE_CODE = "hgM48av5Q69A";
function guildTemplate() {
  return {
    code: TEMPLATE_CODE, name: "Friends & Family", description: "Hang out with your friends and family.",
    usage_count: 1234, creator_id: users.bob.id ?? null, creator: wireUser(users.bob),
    created_at: iso(Date.now() - 30 * DAY), updated_at: iso(Date.now() - DAY), source_guild_id: "1400000000000000990",
    serialized_source_guild: {
      name: "Friends & Family", description: null, region: null, verification_level: 0,
      default_message_notifications: 0, explicit_content_filter: 0, preferred_locale: "en-US",
      afk_channel_id: null, afk_timeout: 300, system_channel_id: 2, system_channel_flags: 0,
      roles: [{ id: 0, name: "@everyone", permissions: "104324673", color: 0, hoist: false, mentionable: false }],
      channels: [
        { id: 1, type: 4, name: "Text Channels", position: 0, parent_id: null, permission_overwrites: [] },
        { id: 2, type: 0, name: "general", position: 0, parent_id: 1, permission_overwrites: [] },
        { id: 3, type: 0, name: "plans", position: 1, parent_id: 1, permission_overwrites: [] },
        { id: 4, type: 4, name: "Voice Channels", position: 1, parent_id: null, permission_overwrites: [] },
        { id: 5, type: 2, name: "Lounge", position: 0, parent_id: 4, permission_overwrites: [] },
      ],
    },
    is_dirty: null,
  };
}

/** Makes a server for Alice from template-shaped channels, sends its
 *  GUILD_CREATE, and answers with the guild. */
function makeServer(name: string, icon: string | null, channels: any[], record: Record<string, unknown>) {
  const id = nextId(Date.now());
  const ids = new Map<number, string>();
  const made = channels.map((channel: any, at: number) => {
    const real = nextId(Date.now());
    ids.set(channel.id ?? -1 - at, real);
    return { ...channel, real };
  });
  const wired = made.map((channel: any) => ({
    id: channel.real, type: channel.type, name: channel.name, position: channel.position ?? 0,
    parent_id: channel.parent_id == null ? null : ids.get(channel.parent_id) ?? null,
    permission_overwrites: [], nsfw: false, topic: null, last_message_id: null,
    ...(channel.type === 2 ? { bitrate: 64000, user_limit: 0, rtc_region: null } : {}),
  }));
  const guild = {
    id,
    properties: {
      id, name, owner_id: ALICE, icon: icon ? `icon${id}` : null, banner: null, splash: null, description: null,
      features: [], preferred_locale: "en-US", verification_level: 0, default_message_notifications: 0,
      explicit_content_filter: 0, mfa_level: 0, nsfw_level: 0, premium_tier: 0,
      system_channel_id: wired.find((channel: any) => channel.type === 0)?.id ?? null, afk_channel_id: null, afk_timeout: 300,
    },
    channels: wired,
    roles: [{ id, name: "@everyone", permissions: "2248473465835073", position: 0, color: 0, hoist: false, managed: false, mentionable: false, flags: 0 }],
    emojis: [], stickers: [], threads: [], stage_instances: [], guild_scheduled_events: [], activity_instances: [],
    member_count: 1, joined_at: new Date().toISOString(), large: false, lazy: true, premium_subscription_count: 0,
    data_mode: "full", version: 1, members: [member(users.alice)], voice_states: [], presences: [],
  };
  serversMade.push({ ...record, id });
  dispatch("GUILD_CREATE", guild);
  return { id, name, icon: guild.properties.icon, owner_id: ALICE, channels: wired, roles: guild.roles };
}

/** The voice regions GET /guilds/{id}/regions lists, as Discord does. */
const VOICE_REGIONS = [
  { id: "rotterdam", name: "Rotterdam", optimal: true, deprecated: false, custom: false },
  { id: "milan", name: "Milan", optimal: false, deprecated: false, custom: false },
  { id: "europe", name: "Europe", optimal: false, deprecated: true, custom: false },
];

/** The channels Discord's default template gives a server made from nothing. */
const DEFAULT_CHANNELS = [
  { id: 1, type: 4, name: "Text Channels", position: 0 },
  { id: 2, type: 0, name: "general", position: 0, parent_id: 1 },
  { id: 3, type: 4, name: "Voice Channels", position: 1 },
  { id: 4, type: 2, name: "General", position: 0, parent_id: 3 },
];

/** Files uploaded for a message that isn't sent yet, by uploaded filename. */
const uploads = new Map<string, { filename: string; data?: Uint8Array }>();
let uploadCount = 0;

// GIFs for the picker, as Discord's /gifs endpoints give them from its
// provider: testing/fixtures/gifs' pictures, each found by the terms it has.
// Searching "nothing" finds none. The provider's pages are Klipy's; the
// pictures come from the fake, as /_gifs/NAME.webp.
const gifCatalog: { name: string; terms: string[]; width: number; height: number }[] = [
  { name: "cat", terms: ["cat", "happy", "cute"], width: 220, height: 124 },
  { name: "dog", terms: ["dog", "happy", "cute"], width: 220, height: 220 },
  { name: "dance", terms: ["dance", "party", "happy"], width: 220, height: 293 },
  { name: "wave", terms: ["wave", "hello", "hi"], width: 220, height: 165 },
  { name: "party", terms: ["party", "dance", "celebrate"], width: 220, height: 124 },
  { name: "wow", terms: ["wow", "surprised", "omg"], width: 220, height: 220 },
  { name: "sad", terms: ["sad", "cry"], width: 220, height: 165 },
  { name: "laugh", terms: ["laugh", "lol", "happy"], width: 220, height: 293 },
  { name: "thumbs", terms: ["thumbs up", "yes", "ok"], width: 220, height: 124 },
  { name: "spin", terms: ["spin", "dance", "wow"], width: 220, height: 220 },
];
/** The trending terms the picker's home shows, each as a category. */
const gifCategories = ["happy", "dance", "wow", "sad", "cute", "party"];
/** What POST /gifs/select reported, for GET /_control/gif-selects. */
const gifSelects: { id: string; q: string }[] = [];

function wireGif(gif: (typeof gifCatalog)[number], origin: string) {
  const index = gifCatalog.indexOf(gif);
  return {
    id: String(9100 + index), title: "", url: `https://klipy.com/gifs/${gif.name}-${9100 + index}`,
    src: `${origin}/_gifs/${gif.name}.webp`, gif_src: `${origin}/_gifs/${gif.name}.webp`,
    preview: `${origin}/_gifs/${gif.name}.webp`, width: gif.width, height: gif.height,
  };
}

function gifsFor(query: string) {
  const q = query.trim().toLowerCase();
  if (!q || q === "nothing") return [];
  return gifCatalog.filter((gif) => gif.name.startsWith(q) || gif.terms.some((term) => term.startsWith(q)));
}

// Alice's second settings, FrecencyUserSettings: her favourite GIFs, two
// added on another client: one by its page, whose picture is a .gif, and one
// by a direct link to its file, an animated WebP, and her favourite sounds.
// PATCH replaces them.
function protoNumber(field: number, value: number): Uint8Array {
  const out = [field << 3];
  for (; ; value >>= 7) {
    if (value < 0x80) { out.push(value); break; }
    out.push(value & 0x7f | 0x80);
  }
  return new Uint8Array(out);
}
function favoriteGifs(origin: string): string {
  const entry = (url: string, src: string, width: number, height: number, order: number) => {
    const gif = new Uint8Array([...protoNumber(1, 1), ...protoBytes(2, text(src)),
      ...protoNumber(3, width), ...protoNumber(4, height), ...protoNumber(5, order)]);
    return protoBytes(1, new Uint8Array([...protoBytes(1, text(url)), ...protoBytes(2, gif)]));
  };
  const gifs = envFavorites
    ? new Uint8Array(envFavorites.flatMap((gif, i) => [
      ...entry(gif.url, `${origin}/_favorites/${i}.${gif.extension}`, gif.media.width!, gif.media.height!, envFavorites.length - i),
    ]))
    : new Uint8Array([
      ...entry("https://klipy.com/gifs/hello-9000", `${origin}/_gifs/hello.gif`, 220, 165, 1),
      ...entry(linkedGif("wave", "webp"), `${origin}/_gifs/wave.webp`, 220, 165, 2),
    ]);
  return Buffer.from(new Uint8Array([...protoBytes(2, gifs), ...emojisUsed(), ...placesUsed(), ...favoriteSounds(), ...playedSounds()])).toString("base64");
}

// Alice's favorite_emojis and emoji_frecency, as every client of hers keeps
// them, a custom emoji by its id and a Unicode one by its Discord name: her
// favourites are :talk: and the skull and crossbones, and she uses the
// crying-laughing face most, today, then a medium-dark thumbs up, and reacts
// with fire and :100:, which is a Unicode emoji's name, not an id.
function emojisUsed(): Uint8Array {
  const varint = (value: bigint) => {
    const out: number[] = [];
    for (; value >= 0x80n; value >>= 7n) out.push(Number(value & 0x7fn) | 0x80);
    out.push(Number(value));
    return out;
  };
  const used = (name: string, total: number, ago: number[]) => {
    const recent = ago.flatMap((ms) => varint(BigInt(Date.now() - ms)));
    const item = new Uint8Array([...protoNumber(1, total), ...protoBytes(2, new Uint8Array(recent))]);
    return protoBytes(1, new Uint8Array([...protoBytes(1, text(name)), ...protoBytes(2, item)]));
  };
  return new Uint8Array([
    ...protoBytes(5, new Uint8Array([...protoBytes(1, text(EMOJI_TALK)), ...protoBytes(1, text("skull_crossbones"))])),
    ...protoBytes(6, new Uint8Array([
      ...used("joy", 9, [3_600_000, 600_000]),
      ...used("thumbsup_tone4", 4, [2 * 86_400_000]),
    ])),
    ...protoBytes(13, new Uint8Array([
      ...used("fire", 5, [600_000]),
      ...used("100", 2, [86_400_000]),
    ])),
  ]);
}

// Alice's favourite sounds, favorite_soundboard_sounds: the applause, then
// the airhorn, in the order the picker shows them.
function favoriteSounds(): Uint8Array {
  const ids = [SOUND_APPLAUSE, "2"];
  const packed = new Uint8Array(ids.length * 8);
  ids.forEach((id, i) => new DataView(packed.buffer).setBigUint64(i * 8, BigInt(id), true));
  return protoBytes(8, new Uint8Array([...protoBytes(1, packed), ...protoBytes(2, packed)]));
}

// Alice's played_sound_frecency, by each sound's id: the quack played most
// lately, and the applause once a while ago.
function playedSounds(): Uint8Array {
  const varint = (value: bigint) => {
    const out: number[] = [];
    for (; value >= 0x80n; value >>= 7n) out.push(Number(value & 0x7fn) | 0x80);
    out.push(Number(value));
    return out;
  };
  const day = 86_400_000;
  const sound = (id: string, total: number, ago: number[]) => {
    const recent = ago.flatMap((ms) => varint(BigInt(Date.now() - ms)));
    const item = new Uint8Array([...protoNumber(1, total), ...protoBytes(2, new Uint8Array(recent))]);
    return protoBytes(1, new Uint8Array([...protoBytes(1, text(id)), ...protoBytes(2, item)]));
  };
  return protoBytes(11, new Uint8Array([...sound("1", 6, [600_000, 3_600_000]), ...sound(SOUND_APPLAUSE, 1, [40 * day])]));
}

// Alice's guild_and_channel_frecency, which ranks where the Forward To
// dialog lists places: Weekend plans used most, today, and #general a few
// days ago.
function placesUsed(): Uint8Array {
  const varint = (value: bigint) => {
    const out: number[] = [];
    for (; value >= 0x80n; value >>= 7n) out.push(Number(value & 0x7fn) | 0x80);
    out.push(Number(value));
    return out;
  };
  const day = 86_400_000;
  const place = (id: string, total: number, ago: number[]) => {
    const key = new Uint8Array(8);
    new DataView(key.buffer).setBigUint64(0, BigInt(id), true);
    const recent = ago.flatMap((ms) => varint(BigInt(Date.now() - ms)));
    const item = new Uint8Array([...protoNumber(1, total), ...protoBytes(2, new Uint8Array(recent))]);
    return protoBytes(1, new Uint8Array([(1 << 3) | 1, ...key, ...protoBytes(2, item)]));
  };
  return protoBytes(12, new Uint8Array([
    ...place(WEEKEND, 12, [3 * day, 2 * 3_600_000, 600_000]),
    ...place(GENERAL, 3, [4 * day, 3 * day]),
  ]));
}

// An env's favourite GIFs, each a Tenor page by its file's name, served
// from /_favorites/N.gif; sent, one carries a gifv embed of its picture.
// The picker shows the highest order first, so the env's first gets it.
const envFavorites = env?.env.favoriteGifs?.map((path, i) => {
  const name = path.split("/").pop()!.replace(/\.[^.]+$/, "").toLowerCase().replace(/[^a-z0-9]+/g, "-");
  return {
    url: `https://tenor.com/view/${name}-gif-${9200 + i}`,
    extension: path.split(".").pop()!.toLowerCase(),
    media: readMedia(env.dir, path),
  };
});

/** A direct link to a GIF provider's file, as a favourite may be kept by. */
function linkedGif(name: string, extension: string): string {
  return `https://static.klipy.com/ii/${name}.${extension}`;
}

// A direct link to a picture that moves unfurls into an image embed: the
// picture as its thumbnail, through the media proxy, flagged IS_ANIMATED.
function linkedGifEmbed(content: string, origin: string) {
  const m = content.trim().match(/^https:\/\/static\.klipy\.com\/ii\/([a-z]+)\.(webp|gif)$/);
  const gif = m && [...gifCatalog, { name: "hello", width: 220, height: 165 }].find((gif) => gif.name === m[1]);
  if (!m || !gif) return null;
  const link = linkedGif(gif.name, m[2]!);
  return {
    type: "image", url: link,
    thumbnail: {
      url: link, proxy_url: `${origin}/external/klipy/https/static.klipy.com/ii/${gif.name}.${m[2]}`,
      width: gif.width, height: gif.height, content_type: `image/${m[2]}`, flags: 1 << 5,
    },
  };
}
let frecencySettings: string | null = null;

/** A protobuf's top-level fields, each its number and its bytes as written. */
function writtenFields(bytes: Uint8Array): { number: number; bytes: Uint8Array }[] {
  const fields: { number: number; bytes: Uint8Array }[] = [];
  let at = 0;
  const varint = () => {
    let value = 0n;
    for (let shift = 0n; ; shift += 7n) {
      const byte = bytes[at++]!;
      value |= BigInt(byte & 0x7f) << shift;
      if (byte < 0x80) return value;
    }
  };
  while (at < bytes.length) {
    const start = at;
    const tag = Number(varint());
    switch (tag & 7) {
      case 0: varint(); break;
      case 1: at += 8; break;
      // The length first: `at += …` would read `at` before it moved past it.
      case 2: { const length = Number(varint()); at += length; break; }
      case 5: at += 4; break;
      default: throw new Error(`wire type ${tag & 7}`);
    }
    fields.push({ number: tag >> 3, bytes: bytes.slice(start, at) });
  }
  return fields;
}

/** `kept` with each top-level field `patch` has replaced by the patch's. */
function mergeProto(kept: string, patch: string): string {
  const patched = writtenFields(Buffer.from(patch, "base64"));
  const replaced = new Set(patched.map((field) => field.number));
  const merged = [...writtenFields(Buffer.from(kept, "base64")).filter((field) => !replaced.has(field.number)), ...patched];
  return Buffer.concat(merged.map((field) => field.bytes)).toString("base64");
}

const DETECTABLE_GAMES = [{ id: "123456789012345680", name: "Detected Fixture",
  description: "Discard this unrelated catalogue metadata when caching",
  executables: [
    { os: "linux", name: "backcord_detected_game", is_launcher: false },
    { os: "darwin", name: "backcord_detected_game", is_launcher: false },
    { os: "win32", name: "backcord_detected_game.exe", is_launcher: false }
  ], third_party_skus: [] }];

// --- Signing in and account recovery -----------------------------------------
// See the header: these routes take no login.
const SUSPENDED_TOKEN = "suspended-token";
const SUSPENDED_VIOLATION = "1400000000000000000";
const LOGIN_PHONE = "+393331234567";
const signIns: { path: string; body: Record<string, unknown> }[] = [];
/** The usernames a new account can't have. */
const TAKEN_USERNAMES = new Set(["alice", "sam", "taken"]);
// The two-factor password reset's ticket, its texted code, whether the
// code went out, and the wrong codes in a row.
const RESET_TICKET = "reset-ticket";
const RESET_SMS_CODE = "135790";
let resetTexted = false;
/** mfa@example.com's sign-in had its code texted (POST /auth/mfa/sms/send). */
let loginTexted = false;
let resetMisses = 0;
const authorizedLogins = new Set<string>();

function suspendedHub() {
  const reviewed = signIns.some((sent) => sent.path === "/safety-hub/suspended/request-review");
  return {
    account_standing: { state: 500 },
    is_dsa_eligible: true,
    is_appeal_eligible: true,
    username: users.alice.username,
    appeal_eligibility: [2],
    classifications: [{
      id: SUSPENDED_VIOLATION,
      classification_type: 3030,
      description: "Spam",
      explainer_link: null,
      actions: [{ id: "1", action_type: 8, descriptions: ["Account suspended"] }],
      max_expiration_time: "2099-01-01T00:00:00+00:00",
      flagged_content: [],
      is_coppa: false,
      is_spam: false,
      appeal_ingestion_type: 2,
      ...(reviewed ? { appeal_status: { status: 1 } } : {}),
    }],
    guild_classifications: [],
  };
}

/** The sign-in and recovery routes, which take no login, or null. */
async function signInRoutes(req: Request, method: string, path: string): Promise<Response | null> {
  if (req.headers.get("authorization")) return null;
  if (method === "GET" && path === "/experiments") return json({ fingerprint: "fake-fingerprint" });
  const body: any = method === "GET" ? {} : await req.json().catch(() => ({}));
  const note = (as = path) => signIns.push({ path: as, body });
  const invalid = (field: string, words: string) => fieldError(field, "INVALID", words);
  const password = (sent: any) => typeof sent === "string" && sent.length >= 8 && sent.length <= 72;
  if (method === "POST" && path === "/auth/login") {
    note();
    const login = String(body.login);
    if (body.password !== "password") return invalid("login", "Login or password is invalid.");
    if (login === "newplace@example.com" && !authorizedLogins.has(login)) {
      return json({ message: "Invalid Form Body", code: 50035, errors: { login: { _errors: [{ code: "ACCOUNT_LOGIN_VERIFICATION_EMAIL", message: "New login location detected, please check your e-mail." }] } } }, 400);
    }
    if (login === LOGIN_PHONE && !authorizedLogins.has(login)) {
      textedPhones.add(login);
      return json({ message: "Phone verification required", code: 70007 }, 400);
    }
    if (login === "suspended@example.com") {
      return json({ message: "Your account has been suspended", code: 40002, user_id: ALICE, suspended_user_token: SUSPENDED_TOKEN }, 403);
    }
    if ((login === "disabled@example.com" || login === "deleted@example.com") && body.undelete !== true) {
      const scheduled = login === "deleted@example.com";
      return json({ message: scheduled ? "This account is scheduled for deletion." : "This account is disabled.", code: scheduled ? 20011 : 20013 }, 400);
    }
    if (login === "mfa@example.com") {
      return json({ user_id: ALICE, mfa: true, totp: true, sms: true, backup: true, webauthn: passkeyOptions("bG9naW4", [PASSKEY_ID]), ticket: "login-ticket", login_instance_id: "instance" });
    }
    return json({ user_id: ALICE, token: TOKEN, user_settings: { locale: "en-US", theme: "dark" } });
  }
  if (method === "POST" && path === "/unique-username/username-attempt-unauthed") {
    note();
    return json({ taken: TAKEN_USERNAMES.has(String(body.username).toLowerCase()) });
  }
  if (method === "POST" && path === "/auth/register") {
    note();
    const errors: Record<string, unknown> = {};
    const wrong = (field: string, code: string, message: string) => {
      errors[field] = { _errors: [{ code, message }] };
    };
    const email = String(body.email ?? "");
    if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email)) wrong("email", "EMAIL_TYPE_INVALID_EMAIL", "Not a well formed email address.");
    else if (email === "alice@example.com") wrong("email", "EMAIL_ALREADY_REGISTERED", "Email is already registered.");
    if (TAKEN_USERNAMES.has(String(body.username).toLowerCase())) wrong("username", "USERNAME_ALREADY_TAKEN", "Username is unavailable. Try adding numbers, letters, underscores _ , or periods.");
    if (!password(body.password)) wrong("password", "BASE_TYPE_BAD_LENGTH", "Must be between 8 and 72 in length.");
    const born = Date.parse(String(body.date_of_birth));
    if (Number.isNaN(born)) wrong("date_of_birth", "DATE_OF_BIRTH_INVALID", "Not a valid date.");
    else if (Date.now() - born < 13 * 365.25 * 24 * 3600 * 1000) wrong("date_of_birth", "DATE_OF_BIRTH_IS_UNDERAGE", "You need to be 13 or older in order to use Discord.");
    if (body.consent !== true) wrong("consent", "CONSENT_REQUIRED", "You must agree to Discord's Terms of Service and Privacy Policy.");
    if (Object.keys(errors).length) return json({ message: "Invalid Form Body", code: 50035, errors }, 400);
    const solved = req.headers.get("x-captcha-key") === "solved"
      && req.headers.get("x-captcha-rqtoken") === TICKET_CAPTCHA.captcha_rqtoken
      && req.headers.get("x-captcha-session-id") === TICKET_CAPTCHA.captcha_session_id;
    if (!solved) return json(TICKET_CAPTCHA, 400);
    return json({ token: TOKEN });
  }
  if (method === "POST" && path === "/auth/mfa/totp") {
    note();
    if (body.ticket !== "login-ticket" || body.code !== "123456") return json({ message: "Invalid two-factor code", code: 60008 }, 400);
    return json({ token: TOKEN, user_settings: { locale: "en-US", theme: "dark" } });
  }
  if (method === "POST" && path === "/auth/mfa/sms") {
    note();
    if (body.ticket !== "login-ticket" || !loginTexted || String(body.code) !== RESET_SMS_CODE) return json({ message: "Invalid two-factor code", code: 60008 }, 400);
    return json({ token: TOKEN, user_settings: { locale: "en-US", theme: "dark" } });
  }
  if (method === "POST" && path === "/auth/mfa/webauthn") {
    note();
    if (body.ticket !== "login-ticket" || !passkeyAnswers(body.code, "bG9naW4")) return json({ message: "Invalid two-factor code", code: 60008 }, 400);
    return json({ token: TOKEN, user_settings: { locale: "en-US", theme: "dark" } });
  }
  if (method === "POST" && path === "/auth/passwordless/start") {
    note();
    return json({ ticket: "passkey-ticket", challenge: passkeyOptions("cGFzc2tleQ", []) });
  }
  if (method === "POST" && path === "/auth/conditional/finish") {
    note();
    if (req.headers.get("x-fingerprint") !== "fake-fingerprint") return json({ message: "Invalid fingerprint", code: 50035 }, 400);
    if (body.ticket !== "passkey-ticket" || !passkeyAnswers(body.credential, "cGFzc2tleQ")) return json({ message: "Invalid passkey", code: 60008 }, 400);
    return json({ user_id: ALICE, token: TOKEN, user_settings: { locale: "en-US", theme: "dark" } });
  }
  if (method === "POST" && path === "/phone-verifications/verify") {
    note();
    if (!textedPhones.has(String(body.phone)) || String(body.code) !== PHONE_CODE) return invalid("code", "Invalid verification code.");
    const token = `phone-token-${phoneTokens.size + 1}`;
    phoneTokens.set(token, String(body.phone));
    return json({ token });
  }
  if (method === "POST" && path === "/phone-verifications/resend") {
    note();
    textedPhones.add(String(body.phone));
    return empty();
  }
  if (method === "POST" && path === "/auth/authorize-ip") {
    note();
    const phone = phoneTokens.get(String(body.token));
    if (body.token !== "ip-token" && !phone) return invalid("token", "Invalid verification token.");
    authorizedLogins.add(phone ?? "newplace@example.com");
    return empty();
  }
  if (method === "POST" && path === "/auth/forgot") {
    note();
    const login = String(body.login);
    if (login === LOGIN_PHONE) {
      textedPhones.add(login);
      return json({ message: "Phone verification required", code: 70007 }, 400);
    }
    if (login === "once@example.com") return json({ method: "one_time_login" });
    return empty();
  }
  if (method === "POST" && path === "/auth/reset") {
    note();
    const twoFactor = body.token === "mfa-reset-token";
    if (body.token !== "reset-token" && !twoFactor && !phoneTokens.has(String(body.token))) return invalid("token", "Invalid or expired token.");
    if (!password(body.password)) return invalid("password", "Must be between 8 and 72 in length.");
    if (!twoFactor) return json({ token: TOKEN, user_id: ALICE });
    if (body.ticket === undefined) {
      const webauthn = passkeyOptions("ZmFrZQ", [PASSKEY_ID]);
      return json({ user_id: ALICE, mfa: true, ticket: RESET_TICKET, totp: true, sms: true, backup: true, webauthn });
    }
    if (body.ticket !== RESET_TICKET) return invalid("ticket", "Invalid two-factor auth ticket");
    if (resetMisses >= 3) return json({ message: "You are being rate limited.", retry_after: 120, global: false }, 429);
    const code = String(body.code);
    const right = body.method === "totp" ? code === "123456" : body.method === "backup" ? code === "12345678" : body.method === "sms" ? resetTexted && code === RESET_SMS_CODE : body.method === "webauthn" ? passkeyAnswers(code, "ZmFrZQ") : false;
    if (!right) {
      resetMisses++;
      return json({ message: "Invalid two-factor code", code: 60008 }, 400);
    }
    resetMisses = 0;
    return json({ token: TOKEN, user_id: ALICE });
  }
  if (method === "POST" && path === "/auth/mfa/sms/send") {
    note();
    if (body.ticket === "login-ticket") loginTexted = true;
    else if (body.ticket === RESET_TICKET) resetTexted = true;
    else return invalid("ticket", "Invalid two-factor auth ticket");
    return json({ phone: "+*******4567" });
  }
  if (method === "POST" && path === "/auth/one-time-login") {
    note();
    if (body.ticket !== "once-token") return invalid("ticket", "Invalid or expired login link.");
    return json({ token: TOKEN });
  }
  if (method === "POST" && path === "/auth/revert") {
    note();
    if (body.token !== "revert-token") return invalid("token", "Invalid or expired token.");
    if (!password(body.password)) return invalid("password", "Must be between 8 and 72 in length.");
    return json({ email: "alice@example.com" });
  }
  if (method === "POST" && path === "/reporting/review") {
    note();
    if (body.token !== "review-token") return invalid("token", "Invalid or expired token.");
    return json({});
  }
  if (method === "POST" && path === "/safety-hub/suspended/@me") {
    note();
    if (body.token !== SUSPENDED_TOKEN) return json({ message: "Missing Access", code: 50001 }, 403);
    return json(suspendedHub());
  }
  let review: RegExpMatchArray | null;
  if (method === "PUT" && (review = path.match(/^\/safety-hub\/suspended\/request-review\/(\d+)$/))) {
    if (body.token !== SUSPENDED_TOKEN) return json({ message: "Missing Access", code: 50001 }, 403);
    if (review[1] !== SUSPENDED_VIOLATION) return json({ message: "Unknown classification", code: 10000 }, 404);
    const signal = Number(body.signal);
    if (!Number.isInteger(signal) || signal < 0 || signal > 3) return fieldError("signal", "BASE_TYPE_CHOICES", "Value must be one of {0, 1, 2, 3}.");
    if (String(body.user_input ?? "").length > 1000) return fieldError("user_input", "BASE_TYPE_MAX_LENGTH", "Must be 1000 or fewer in length.");
    note("/safety-hub/suspended/request-review");
    return json({ appeal_id: "1" });
  }
  return null;
}

async function api(req: Request, path: string, origin: string): Promise<Response> {
  // A Rich Presence application and its images. Games leave out their name
  // and name images by key, which the client turns into the application's
  // name and image ids before the presence goes to the gateway.
  if (req.method === "GET" && path === "/oauth2/applications/123456789012345678/rpc") {
    return json({ id: "123456789012345678", name: "Fixture Game", rpc_origins: ["https://fixture.example"] });
  }
  // An RPC client's AUTHENTICATE: what the token Alice gave the fixture
  // game lets it do, asked with that token instead of hers.
  if (req.method === "GET" && path === "/oauth2/@me") {
    if (req.headers.get("authorization") !== "Bearer fake-rpc-token") return json({ message: "401: Unauthorized", code: 0 }, 401);
    return json({
      application: { id: "123456789012345678", name: "Fixture Game", icon: null, description: "" },
      scopes: ["rpc", "identify"],
      expires: "2030-01-01T00:00:00.000000+00:00",
      user: wireUser(users.alice),
    });
  }
  // Factorio, as Bob plays it, talks to RPC too.
  if (req.method === "GET" && path === `/oauth2/applications/${FACTORIO}/rpc`) {
    return json({ id: FACTORIO, name: "Factorio", rpc_origins: [] });
  }
  // Get Activity Secret: joining Bob's Factorio, for a Rich Presence invite
  // named in the query.
  if (req.method === "GET" && path === `/users/${users.bob.id}/sessions/bob-session/activities/${FACTORIO}/1`) {
    const query = new URL(req.url).searchParams;
    if (!query.get("channel_id") || !query.get("message_id")) return json({ message: "Unknown Activity", code: 10_000 }, 404);
    return json({ secret: "bob-join-secret" });
  }
  if (req.method === "GET" && path === "/oauth2/applications/123456789012345678/assets") {
    return json([{ id: "123456789012345679", name: "game_cover", type: 1 }]);
  }
  // Images given by address: the media proxy's path for each.
  if (req.method === "POST" && path === "/applications/123456789012345678/external-assets") {
    const body: any = await req.json().catch(() => ({}));
    const urls: string[] = Array.isArray(body.urls) ? body.urls : [];
    return json(urls.map(url => ({ url, external_asset_path: `external/fixture/${url.replace("://", "/")}` })));
  }
  // A confirmed remote login's ticket, traded for the login without one.
  if (req.method === "POST" && path === "/users/@me/remote-auth/login") {
    const body: any = await req.json().catch(() => ({}));
    const id = String(body.ticket);
    qrExchanges.push({
      ticket: id,
      origin: req.headers.get("origin"),
      referer: req.headers.get("referer"),
      fingerprint: req.headers.get("x-fingerprint"),
      captcha: req.headers.get("x-captcha-key"),
    });
    // The captcha first, whichever ticket it comes with.
    const next = ticketCaptchas[0];
    if (next
      && req.headers.get("x-captcha-key") === next.solution
      && req.headers.get("x-captcha-rqtoken") === next.challenge.captcha_rqtoken
      && req.headers.get("x-captcha-session-id") === next.challenge.captcha_session_id) {
      ticketCaptchas.shift();
    }
    const ticket = tickets.get(id);
    if (!ticket) return invalidRemoteTicket();
    // Spent, whatever comes of it.
    tickets.delete(id);
    if (ticketCaptchas[0]) return json(ticketCaptchas[0].challenge, 400);
    if (rejectTicket) {
      rejectTicket = false;
      return invalidRemoteTicket();
    }
    return json({ encrypted_token: await seal(ticket.key, TOKEN) });
  }
  const signedIn = await signInRoutes(req, req.method, path);
  if (signedIn) return signedIn;
  // Bot Accounts: a bot's requests, which Discord answers as Alice's here,
  // kept with what they carried of a person's client.
  const botAuthorization = (req.headers.get("authorization") ?? "").match(/^Bot (.+)$/);
  if (botAuthorization && isBotToken(botAuthorization[1])) {
    botSeen.requests.push({
      method: req.method,
      path,
      client: ["x-super-properties", "x-discord-locale", "x-discord-timezone", "cookie", "sec-ch-ua", "x-fingerprint"]
        .filter((name) => req.headers.has(name)),
      agent: req.headers.get("user-agent") ?? "",
    });
    // A server's members, a page after a user, as a bot lists them.
    const listed = path.match(/^\/guilds\/(\d+)\/members$/);
    if (req.method === "GET" && listed) {
      const query = new URL(req.url).searchParams;
      const after = BigInt(query.get("after") ?? "0");
      return json(Object.values(users)
        .filter((user) => !removed.has(user.id) && BigInt(user.id) > after)
        .sort((a, b) => (BigInt(a.id) < BigInt(b.id) ? -1 : 1))
        .slice(0, Number(query.get("limit") ?? 1))
        .map((user) => member(user)));
    }
    if (req.method === "GET" && path === "/applications/@me") {
      const has = botIntents(botAuthorization[1]!);
      // The "limited" flags of a bot in under 100 servers.
      const flags = (has & (1 << 8) ? 1 << 13 : 0) | (has & (1 << 1) ? 1 << 15 : 0) | (has & (1 << 15) ? 1 << 19 : 0);
      return json({ id: "1290000000000000999", name: "Alice", flags, bot: { ...wireUser(users.alice), bot: true } });
    }
  } else if (req.headers.get("authorization") !== apiToken) {
    return json({ message: "401: Unauthorized", code: 0 }, 401);
  }
  const url = new URL(req.url);
  const method = req.method;
  let m: RegExpMatchArray | null;

  if (needsMfa(method, path)) {
    const held = heldForMfa(req);
    if (held) return held;
  }
  const security = await accountSecurity(req, method, path);
  if (security) return security;
  const links = await accountLinks(req, method, path);
  if (links) return links;
  const family = await familyCenter(req, method, path);
  if (family) return family;
  const bought = await inventory(req, method, path);
  if (bought) return bought;
  const billed = await billingRoutes(req, method, path, url);
  if (billed) return billed;
  const shopped = await shop(req, method, path, url);
  if (shopped) return shopped;
  const quested = await questRoutes(req, method, path);
  if (quested) return quested;
  const staged = await stages(req, method, path);
  if (staged) return staged;
  if (method === "POST" && path === "/mfa/finish") {
    const body: any = await req.json().catch(() => ({}));
    const [type, data] = [String(body.mfa_type), String(body.data ?? "")];
    mfa.tried.push({ mfa_type: type, data });
    if (!mfa.tickets.has(String(body.ticket))) return json({ message: "Invalid two-factor auth ticket", code: 60006 }, 400);
    const right = type === "password" ? data === "password" : type === "backup" ? data === "12345678" : type === "webauthn" ? passkeyAnswers(data, "c3Vkbw") : data === mfa.code;
    if (!mfa.methods.includes(type) || !right) return json({ message: "Invalid two-factor code", code: 60008 }, 400);
    mfa.tickets.delete(String(body.ticket));
    const token = `mfa-token-${mfa.tried.length}`;
    mfa.tokens.add(token);
    return json({ token });
  }
  if (method === "POST" && path === "/auth/mfa/sms/send") {
    return json({ phone: "******1234" });
  }

  // "Server"'s profile in Server Settings; see "Server Settings" above.
  if ((m = path.match(/^\/guilds\/(\d+)\/profile$/))) {
    if (m[1] === PRIVATE_GUILD && method === "GET") return json({ message: "Missing Access", code: 50001 }, 403);
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    if (method === "GET") return json(guildProfile());
    if (method === "PATCH") {
      if (!aliceMay(5)) return json({ message: "Missing Permissions", code: 50013 }, 403);
      const body: any = await req.json().catch(() => ({}));
      const invalid = (field: string, code: string, message: string) =>
        json({ message: "Invalid Form Body", code: 50035, errors: { [field]: { _errors: [{ code, message }] } } }, 400);
      if ("name" in body && (typeof body.name !== "string" || body.name.trim().length < 2 || body.name.length > 100)) {
        return invalid("name", "BASE_TYPE_BAD_LENGTH", "Must be between 2 and 100 in length.");
      }
      if (typeof body.description === "string" && body.description.length > 300) {
        return invalid("description", "BASE_TYPE_MAX_LENGTH", "Must be 300 or fewer in length.");
      }
      let icon: string | null | undefined;
      if ("icon" in body) {
        const kept = body.icon === null ? { hash: null } : keepPicture(body.icon);
        if ("error" in kept) return invalid("icon", "IMAGE_INVALID", kept.error);
        icon = kept.hash;
      }
      // Server Tag's fields take GUILD_TAGS; a tag is 2 to 4 letters or
      // numbers, its badge one Discord still offers, its colours #rrggbb,
      // or null for the badge's own.
      const tagFields = ["tag", "badge", "badge_color_primary", "badge_color_secondary"];
      if (tagFields.some((field) => field in body)) {
        if (!serverSettings.features.includes("GUILD_TAGS")) return json({ message: "Missing Access", code: 50001 }, 403);
        if (body.tag !== null && "tag" in body && !/^[\p{L}\p{N}]{2,4}$/u.test(String(body.tag))) {
          return invalid("tag", "BASE_TYPE_BAD_LENGTH", "Must be between 2 and 4 in length.");
        }
        if ("badge" in body && !(Number.isInteger(body.badge) && (body.badge <= 9 || (body.badge >= 21 && body.badge <= 40)))) {
          return invalid("badge", "BASE_TYPE_CHOICES", "Value must be one of the badges.");
        }
        for (const field of ["badge_color_primary", "badge_color_secondary"]) {
          if (body[field] != null && !/^#[0-9a-f]{6}$/i.test(String(body[field]))) {
            return invalid(field, "COLOR_INVALID", "Not a hex colour.");
          }
        }
      }
      if ("tag" in body) {
        serverSettings.tag = body.tag;
        if (body.tag === null) serverSettings.badge_hash = null;
      }
      if (Number.isInteger(body.badge)) serverSettings.badge = body.badge;
      if ("badge_color_primary" in body) serverSettings.badge_color_primary = body.badge_color_primary;
      if ("badge_color_secondary" in body) serverSettings.badge_color_secondary = body.badge_color_secondary;
      if (serverSettings.tag !== null && tagFields.some((field) => field in body)) {
        // Discord draws the badge again in its colours.
        serverSettings.badge_hash = `tag${serverSettings.badge}${(serverSettings.badge_color_primary ?? "#own").slice(1)}`;
      }
      if (typeof body.name === "string") serverSettings.name = body.name.trim();
      if ("description" in body) serverSettings.description = body.description || null;
      if ("brand_color_primary" in body) serverSettings.brand_color_primary = body.brand_color_primary;
      if (Array.isArray(body.traits)) serverSettings.traits = body.traits;
      if (Number.isInteger(body.visibility)) serverSettings.visibility = body.visibility;
      if (icon !== undefined) serverSettings.icon = icon;
      const { properties } = guild();
      dispatch("GUILD_UPDATE", { ...properties, roles: serverRoles, emojis: guild().emojis });
      return json(guildProfile());
    }
  }

  // "Server"'s Custom Invite Link; see "Server Settings" above.
  if ((m = path.match(/^\/guilds\/(\d+)\/vanity-url$/))) {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    if (!aliceMay(5)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    const has = serverSettings.features.includes("VANITY_URL");
    if (method === "GET") {
      if (!has) return json({ message: "Missing Access", code: 50001 }, 403);
      return json({ code: serverSettings.vanity_url_code, uses: serverSettings.vanity_uses });
    }
    if (method === "PATCH") {
      const body: any = await req.json().catch(() => ({}));
      const code = body.code ?? null;
      // Without the feature a link may only come off.
      if (!has && code !== null) return json({ message: "Missing Access", code: 50001 }, 403);
      if (code !== null && !/^[A-Za-z0-9-]{2,25}$/.test(String(code))) {
        return json({ message: "Invalid Form Body", code: 50035, errors: { code: { _errors: [{ code: "BASE_TYPE_BAD_LENGTH", message: "Must be between 2 and 25 in length." }] } } }, 400);
      }
      // "server" is "Server"'s own invite's code, so taken.
      if (code === "server") return json({ message: "Invite code is either invalid or taken.", code: 50020 }, 400);
      serverSettings.vanity_url_code = code;
      serverSettings.vanity_uses = 0;
      const { properties } = guild();
      dispatch("GUILD_UPDATE", { ...properties, roles: serverRoles, emojis: guild().emojis });
      return json({ code, uses: 0 });
    }
  }

  // A server's preview, as the card of one of its emoji shows it: the
  // partial guild object with all its partial fields, counts included; see
  // "The server has two custom emoji" above.
  if (method === "GET" && (m = path.match(/^\/guilds\/(\d+)\/preview$/))) {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    const { properties } = guild();
    return json({
      id: GUILD,
      name: properties.name,
      icon: properties.icon,
      description: properties.description,
      splash: properties.splash,
      discovery_splash: null,
      features: properties.features,
      emojis: guild().emojis,
      stickers: guild().stickers,
      approximate_member_count: Object.keys(users).length,
      approximate_presence_count: onlineCount(),
    });
  }

  // A role's Linked Roles requirements; see "Server"'s roles above.
  if ((m = path.match(/^\/guilds\/(\d+)\/roles\/(\d+)\/connections\/configuration$/))) {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    const role = serverRoles.find((known) => known.id === m![2]);
    if (!role) return notFound("Unknown Role", 10011);
    if (!aliceMay(28)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    if (method === "GET") return json(roleConnections.get(role.id) ?? []);
    if (method === "PUT") {
      if (role.position >= rank(ALICE) || role.id === GUILD || role.managed) {
        return json({ message: "Missing Permissions", code: 50013 }, 403);
      }
      const body: any = await req.json().catch(() => null);
      if (!Array.isArray(body) || !body.every(Array.isArray)) {
        return json({ message: "Invalid Form Body", code: 50035 }, 400);
      }
      roleConnections.set(role.id, body);
      return json(body);
    }
  }

  // "Server"'s roles; see "Server"'s roles above.
  if ((m = path.match(/^\/guilds\/(\d+)\/roles(?:\/(\d+|member-counts))?(?:\/(members|member-ids))?$/))) {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    const [which, part] = [m[2], m[3]];
    const refused = () => json({ message: "Missing Permissions", code: 50013 }, 403);
    const invalid = (field: string, code: string, message: string) =>
      json({ message: "Invalid Form Body", code: 50035, errors: { [field]: { _errors: [{ code, message }] } } }, 400);
    const holders = (role: string) => [...memberRoles].filter(([, roles]) => roles.includes(role)).map(([user]) => user);
    if (method === "GET" && which === "member-counts") {
      return json(Object.fromEntries(serverRoles.filter((role) => role.id !== GUILD).map((role) => [role.id, holders(role.id).length])));
    }
    if (method === "GET" && which === undefined) return json(serverRoles);
    if (!aliceMay(28)) return refused();
    // Below her highest role, as Discord asks of anyone but the owner.
    const below = (role: { position: number }) => role.position < rank(ALICE);
    const held = serverPermissions(ALICE);
    const grants = (permissions: unknown) => {
      const wanted = BigInt(String(permissions ?? "0"));
      return (wanted & ~held) === 0n;
    };
    const updated = (role: (typeof serverRoles)[number]) => dispatch("GUILD_ROLE_UPDATE", { guild_id: GUILD, role });
    if (method === "POST" && which === undefined) {
      const body: any = await req.json().catch(() => ({}));
      if (!grants(body.permissions)) return refused();
      madeRoles += 1;
      const role = serverRole(snowflake(Date.now(), madeRoles), String(body.name ?? "new role").slice(0, 100), 0, 1, Number(body.color) || 0);
      role.permissions = String(body.permissions ?? "0");
      for (const known of serverRoles) {
        if (known.id !== GUILD) {
          known.position += 1;
          updated(known);
        }
      }
      serverRoles.push(role);
      dispatch("GUILD_ROLE_CREATE", { guild_id: GUILD, role });
      return json(role);
    }
    if (method === "PATCH" && which === undefined) {
      const body: any = await req.json().catch(() => []);
      if (!Array.isArray(body)) return invalid("_", "BASE_TYPE_ARRAY", "Must be an array.");
      const moves = body.map((move: any) => ({ role: serverRoles.find((known) => known.id === String(move.id)), position: Number(move.position) }));
      // Roles above hers may be listed, as Discord's client lists every
      // role, so long as they stay where they are.
      const refusedMove = ({ role, position }: { role?: (typeof serverRoles)[number]; position: number }) =>
        !role || role.id === GUILD || (role.position !== position && (!below(role) || !below({ position })));
      if (moves.some(refusedMove)) return refused();
      changeMembers(() => {
        for (const { role, position } of moves) {
          role!.position = position;
          updated(role!);
        }
      });
      return json(serverRoles);
    }
    const role = serverRoles.find((known) => known.id === which);
    if (!role) return notFound("Unknown Role", 10011);
    // Anyone who manages roles sees who holds one, a higher one too.
    if (method === "GET" && part === "member-ids") return json(holders(role.id).slice(0, 100));
    if (!below(role)) return refused();
    if (method === "PATCH" && part === "members") {
      const body: any = await req.json().catch(() => ({}));
      const ids: string[] = Array.isArray(body.member_ids) ? body.member_ids.map(String) : [];
      if (role.id === GUILD || role.managed) return refused();
      const added: Record<string, unknown> = {};
      changeMembers(() => {
        for (const id of ids) {
          const user = userById.get(id);
          if (!user || removed.has(id)) continue;
          memberRoles.set(id, [...(memberRoles.get(id) ?? []).filter((known) => known !== role.id), role.id]);
          memberUpdated(user);
          added[id] = member(user);
        }
      });
      return json(added);
    }
    if (method === "PATCH" && part === undefined) {
      const body: any = await req.json().catch(() => ({}));
      if ("name" in body && (typeof body.name !== "string" || body.name.trim() === "" || body.name.length > 100)) {
        return invalid("name", "BASE_TYPE_BAD_LENGTH", "Must be between 1 and 100 in length.");
      }
      if ("permissions" in body && !grants(body.permissions)) return refused();
      let icon: string | null | undefined;
      if ("icon" in body) {
        if (body.icon !== null && serverSettings.premium_tier < 2 && !serverSettings.features.includes("ROLE_ICONS")) {
          return invalid("icon", "GUILD_FEATURE_REQUIRED", "This server needs boost level 2 for that.");
        }
        const kept = body.icon === null ? { hash: null } : keepPicture(body.icon);
        if ("error" in kept) return invalid("icon", "IMAGE_INVALID", kept.error);
        icon = kept.hash;
      }
      changeMembers(() => {
        if (typeof body.name === "string") role.name = body.name.trim();
        if ("permissions" in body) role.permissions = String(body.permissions);
        if ("color" in body) role.color = Number(body.color) || 0;
        role.colors = body.colors ?? { primary_color: role.color, secondary_color: null, tertiary_color: null };
        if ("hoist" in body) role.hoist = !!body.hoist;
        if ("mentionable" in body) role.mentionable = !!body.mentionable;
        if (icon !== undefined) role.icon = icon;
        if ("unicode_emoji" in body) role.unicode_emoji = body.unicode_emoji || null;
      });
      updated(role);
      return json(role);
    }
    if (method === "DELETE" && part === undefined) {
      if (role.id === GUILD || role.managed) return refused();
      changeMembers(() => {
        serverRoles.splice(serverRoles.indexOf(role), 1);
        for (const [user, roles] of memberRoles) {
          if (roles.includes(role.id)) {
            memberRoles.set(user, roles.filter((known) => known !== role.id));
            memberUpdated(userById.get(user)!);
          }
        }
      });
      dispatch("GUILD_ROLE_DELETE", { guild_id: GUILD, role_id: role.id });
      return empty();
    }
  }

  // Members in Server Settings: POST /guilds/{id}/members-search finds
// "Server"'s members by `and_query.usernames` (a prefix of the username,
// global name or nickname) and `and_query.user_id`, in Discord's `sort`,
// `limit` at a time `after` a member's join time and id, with how each
// joined, as any of Manage Server, Kick, Ban, Timeout, Manage Roles and
// Manage Nicknames allows. POST /_control/members with `{"count": n}`
// adds n members who joined by invite, 0 taking them away again, and
// `{"indexing": true}` has the next search answer 202 while Discord
// "indexes" the server. Its filters, as the page sends them: `role_ids`
// (all of them), `guild_joined_at` and `user_id` ranges, `join_source_type`,
// and `or_query.safety_signals`' timeouts.
  // Webhooks, as Integrations manages them with Manage Webhooks: the
  // server's list, one made in a text or voice channel with a name of 1 to 80
  // characters, renamed or moved to another, and deleted; each change sends
  // WEBHOOKS_UPDATE and logs Discord's audit action.
  if (path === `/guilds/${GUILD}/webhooks` && method === "GET") {
    if (!aliceMay(29)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    return json(webhooks);
  }
  if ((m = path.match(/^\/channels\/(\d+)\/webhooks$/)) && method === "GET") {
    if (!aliceMay(29)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    if (!guildChannels().some((channel) => channel.id === m![1])) return notFound("Unknown Channel", 10003);
    return json(webhooks.filter((hook) => hook.channel_id === m![1]));
  }
  if (((m = path.match(/^\/channels\/(\d+)\/webhooks$/)) && method === "POST") || ((m = path.match(/^\/webhooks\/(\d+)$/)) && (method === "PATCH" || method === "DELETE"))) {
    if (!aliceMay(29)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    const body: any = method === "DELETE" ? {} : await req.json().catch(() => ({}));
    const textChannel = (id: unknown) => guildChannels().some((channel) => channel.id === id && (channel.type === 0 || channel.type === 2));
    const named = (name: unknown) => typeof name === "string" && name.trim().length >= 1 && name.trim().length <= 80;
    if (method === "POST") {
      if (!textChannel(m[1])) return notFound("Unknown Channel", 10003);
      if (!named(body.name)) return json({ message: "Invalid Form Body", code: 50035 }, 400);
      const id = nextId(Date.now());
      const token = `token${id}`;
      const hook = { id, type: 1, guild_id: GUILD, channel_id: m[1], name: body.name.trim(), avatar: null, application_id: null, token, url: `https://discord.com/api/webhooks/${id}/${token}`, user: wireUser(users.alice) };
      webhooks.push(hook);
      dispatch("WEBHOOKS_UPDATE", { guild_id: GUILD, channel_id: m[1] });
      logAudit(50, id);
      return json(hook);
    }
    const at = webhooks.findIndex((hook) => hook.id === m![1]);
    if (at < 0) return notFound("Unknown Webhook", 10015);
    const hook = webhooks[at]!;
    if (method === "DELETE") {
      webhooks.splice(at, 1);
      dispatch("WEBHOOKS_UPDATE", { guild_id: GUILD, channel_id: hook.channel_id });
      logAudit(52, hook.id);
      return empty();
    }
    if (("name" in body && !named(body.name)) || ("channel_id" in body && !textChannel(body.channel_id))) {
      return json({ message: "Invalid Form Body", code: 50035 }, 400);
    }
    if ("name" in body) hook.name = body.name.trim();
    if ("channel_id" in body) hook.channel_id = body.channel_id;
    // A new avatar comes as a data URI, null taking it away.
    if ("avatar" in body) hook.avatar = body.avatar ? `webhook${hook.id}` : null;
    dispatch("WEBHOOKS_UPDATE", { guild_id: GUILD, channel_id: hook.channel_id });
    logAudit(51, hook.id);
    return json(hook);
  }
  // Bots and Apps, with Manage Server: GET /guilds/{id}/integrations lists
  // "Server"'s, and DELETE /guilds/{id}/integrations/{id} removes one with
  // its webhooks, sending GUILD_INTEGRATIONS_UPDATE and INTEGRATION_DELETE.
  // Its bot stays a member here.
  if ((m = path.match(/^\/guilds\/(\d+)\/integrations(?:\/(\d+))?$/)) && (method === "GET" || method === "DELETE")) {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    if (!aliceMay(5)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    const listed = serverIntegrations();
    if (method === "GET" && !m[2]) return json(listed);
    const at = listed.findIndex((integration) => integration.id === m![2]);
    if (method !== "DELETE" || at < 0) return notFound("Unknown Integration", 10005);
    const [gone] = listed.splice(at, 1);
    const app = gone.application?.id;
    for (let i = webhooks.length - 1; i >= 0; i--) if (app && webhooks[i].application_id === app) webhooks.splice(i, 1);
    dispatch("GUILD_INTEGRATIONS_UPDATE", { guild_id: GUILD });
    dispatch("INTEGRATION_DELETE", { id: gone.id, guild_id: GUILD, application_id: app ?? null });
    logAudit(82, gone.id);
    return empty();
  }
  // Command Permissions: an app's commands' overrides, listed for Manage Server and
  // replaced one entry at a time with Manage Server and Manage Roles.
  if ((m = path.match(/^\/applications\/(\d+)\/guilds\/(\d+)\/commands\/(?:permissions|(\d+)\/permissions)$/)) && (method === "GET" || method === "PUT")) {
    const [, app, guildId, command] = m;
    if (guildId !== GUILD) return notFound("Unknown Guild", 10004);
    if (app !== statusBot.id && !(app === DISBOARD_APP && disboardInstalled)) return notFound("Unknown Application", 10002);
    if (!aliceMay(5) || (method === "PUT" && !aliceMay(28))) return json({ message: "Missing Permissions", code: 50013 }, 403);
    const entry = (id: string) => ({ id, application_id: app, guild_id: GUILD, permissions: commandPermissions.get(`${app}:${id}`) ?? [] });
    if (method === "GET") {
      const known = [...commandPermissions.keys()].filter((key) => key.startsWith(`${app}:`)).map((key) => key.slice(app!.length + 1));
      if (command) return json(entry(command));
      return json(known.map(entry));
    }
    const body: any = await req.json().catch(() => ({}));
    const list: any[] | undefined = body.permissions;
    const valid = Array.isArray(list) && list.length <= 100 && list.every((p) =>
      typeof p?.id === "string" && /^\d+$/.test(p.id) && [1, 2, 3].includes(p.type) && typeof p.permission === "boolean");
    if (!valid || !command) return json({ message: "Invalid Form Body", code: 50035 }, 400);
    if (command !== app && !Object.values(STATUS_COMMANDS).includes(command as any) && command !== DISBOARD_BUMP) return notFound("Unknown application command", 10063);
    commandPermissionWrites.push({ app: app!, command, body });
    const kept = list!.map((p) => ({ id: p.id, type: p.type, permission: p.permission }));
    if (kept.length) commandPermissions.set(`${app}:${command}`, kept);
    else commandPermissions.delete(`${app}:${command}`);
    serverCommandsVersion += 1n;
    dispatch("APPLICATION_COMMAND_PERMISSIONS_UPDATE", entry(command));
    dispatch("GUILD_APPLICATION_COMMAND_INDEX_UPDATE", { guild_id: GUILD, version: String(serverCommandsVersion) });
    return json(entry(command));
  }
  // Prune Members: GET /guilds/{id}/prune?days=&include_roles= counts the
  // members holding no role but those included, as if none had been seen
  // lately, but Alice and the owner, and POST kicks them, sending
  // GUILD_MEMBER_REMOVE; both take Kick Members and Manage Server.
  if ((m = path.match(/^\/guilds\/(\d+)\/prune$/)) && (method === "GET" || method === "POST")) {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    if (!aliceMay(1) || !aliceMay(5)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    const body: any = method === "POST" ? await req.json().catch(() => ({})) : {};
    const days = Number(method === "POST" ? body.days : url.searchParams.get("days")) || 7;
    if (days < 1 || days > 30) return json({ message: "Invalid Form Body", code: 50035 }, 400);
    const included: string[] = method === "POST" ? (body.include_roles ?? []).map(String) : url.searchParams.getAll("include_roles");
    const owner = guild().owner_id;
    const inactive = searchable()
      .map(({ user }) => user)
      .filter((user) => user.id !== ALICE && user.id !== owner)
      .filter((user) => (memberRoles.get(user.id) ?? []).every((role) => included.includes(role)));
    if (method === "POST") {
      changeMembers(() => {
        for (const user of inactive) {
          removed.add(user.id);
          dispatch("GUILD_MEMBER_REMOVE", { guild_id: GUILD, user: wireUser(user) });
        }
      });
      logAudit(21, null);
    }
    return json({ pruned: inactive.length });
  }
  // Members' bulk ban: POST /guilds/{id}/bulk-ban bans each of `user_ids`
  // as PUT .../bans/{user} does, with Ban Members and Manage Server, and
  // answers with `banned_users` and `failed_users`; banning none is 500000.
  if ((m = path.match(/^\/guilds\/(\d+)\/bulk-ban$/)) && method === "POST") {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    if (!aliceMay(2) || !aliceMay(5)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    const body: any = await req.json().catch(() => ({}));
    const banned: string[] = [];
    const failed: string[] = [];
    for (const id of (body.user_ids ?? []).map(String)) {
      // One already banned fails, as Discord's does.
      if (bans.has(id)) {
        failed.push(id);
        continue;
      }
      const one = `/guilds/${GUILD}/bans/${id}`;
      const answer = await api(
        new Request(`http://fake${one}`, {
          method: "PUT",
          headers: req.headers,
          body: JSON.stringify({ delete_message_seconds: body.delete_message_seconds ?? 0 }),
        }),
        one,
        origin,
      );
      (answer.ok ? banned : failed).push(id);
    }
    if (banned.length === 0) return json({ message: "Failed to ban users", code: 500000 }, 400);
    return json({ banned_users: banned, failed_users: failed });
  }
  if ((m = path.match(/^\/guilds\/(\d+)\/members-search$/)) && method === "POST") {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    if (![1, 2, 5, 27, 28, 40].some((bit) => aliceMay(bit))) {
      return json({ message: "Missing Permissions", code: 50013 }, 403);
    }
    if (membersIndexing) {
      membersIndexing = false;
      return json({ message: "Index not yet available. Try this again later", code: 110000, documents_indexed: 0, retry_after: 0.2 }, 202);
    }
    const body: any = await req.json().catch(() => ({}));
    const and = body.and_query ?? {};
    const names: string[] = (and.usernames?.or_query ?? []).map((name: string) => name.toLowerCase());
    const ids: string[] = and.user_id?.or_query ?? [];
    const found = searchable().filter(({ user }) => {
      const named = [user.username, user.global_name, memberNicks.get(user.id)]
        .some((name) => name && names.some((prefix) => name.toLowerCase().startsWith(prefix)));
      // Both, as `and_query` has it, each any of its terms.
      return (names.length === 0 || named) && (ids.length === 0 || ids.includes(user.id));
    }).filter(({ user, joined, source }) => {
      const roles: string[] = and.role_ids?.and_query ?? [];
      const held = memberRoles.get(user.id) ?? [];
      const joinedSince = and.guild_joined_at?.range?.gte;
      const idSince = and.user_id?.range?.gte;
      const methods: number[] = and.join_source_type?.or_query ?? [];
      const timedOut = body.or_query?.safety_signals?.communication_disabled_until?.range?.gte;
      const until = timeouts.get(user.id);
      return roles.every((role) => held.includes(role)) &&
        (joinedSince === undefined || joined >= Number(joinedSince)) &&
        (idSince === undefined || BigInt(user.id) >= BigInt(idSince)) &&
        (methods.length === 0 || methods.includes(source[0])) &&
        (timedOut === undefined || (until !== undefined && Date.parse(until) >= Number(timedOut)));
    });
    const sort = Number(body.sort) || 1;
    const order = (a: { user: User; joined: number }, b: { user: User; joined: number }) => {
      const byId = BigInt(a.user.id) < BigInt(b.user.id) ? -1 : BigInt(a.user.id) > BigInt(b.user.id) ? 1 : 0;
      const byJoin = a.joined - b.joined || byId;
      return sort === 2 ? byJoin : sort === 3 ? -byId : sort === 4 ? byId : -byJoin;
    };
    found.sort(order);
    const after = body.after
      ? { user: { id: String(body.after.user_id) } as User, joined: Number(body.after.guild_joined_at) }
      : null;
    const limit = Math.min(Math.max(Number(body.limit) || 25, 1), 1000);
    const page = found.filter((one) => !after || order(one, after) > 0).slice(0, limit);
    return json({
      guild_id: GUILD,
      members: page.map(({ user, joined, source }) => ({
        member: {
          ...member(user),
          joined_at: iso(joined),
          unusual_dm_activity_until: user.id === users.carol.id ? iso(Date.now() - 3_600_000) : null,
        },
        join_source_type: source[0],
        source_invite_code: source[1],
        inviter_id: null,
        integration_type: null,
      })),
      page_result_count: page.length,
      total_result_count: found.length,
    });
  }

  // Invites in Server Settings: GET /guilds/{id}/invites lists "Server"'s
  // invites, Bob's and Carol's and those Alice made, and DELETE
  // /invites/{code} revokes one, sending INVITE_DELETE, both with Manage
  // Server. PUT /guilds/{id}/incident-actions pauses invites and DMs until
  // a time, or resumes them, sending GUILD_UPDATE with `incidents_data`.
  if ((m = path.match(/^\/guilds\/(\d+)\/invites$/)) && method === "GET") {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    if (!aliceMay(5)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    return json(serverInvites());
  }
  // A channel's, as Invites in its settings lists them, with Manage
  // Channels: those made to it.
  if ((m = path.match(/^\/channels\/(\d+)\/invites$/)) && method === "GET") {
    if (!guildChannels().some((channel) => channel.id === m![1])) return notFound("Unknown Channel", 10003);
    if (!aliceMay(4)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    return json(serverInvites().filter((invite: any) => invite.channel.id === m![1]));
  }
  if ((m = path.match(/^\/invites\/([\w-]+)$/)) && method === "DELETE") {
    const code = m[1]!;
    const listed = serverInvites().find((invite: any) => invite.code === code) as any;
    if (!listed) return notFound("Unknown Invite", 10006);
    if (!aliceMay(5)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    revokedInvites.add(code);
    logAudit(42, null, { changes: [{ key: "code", old_value: code }] });
    dispatch("INVITE_DELETE", { channel_id: listed.channel.id, guild_id: GUILD, code });
    return json(listed);
  }
  if ((m = path.match(/^\/guilds\/(\d+)\/incident-actions$/)) && method === "PUT") {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    if (!aliceMay(5)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    const body: any = await req.json().catch(() => ({}));
    const until = (value: unknown) => (typeof value === "string" && !Number.isNaN(Date.parse(value)) ? value : null);
    serverSettings.invites_disabled_until = until(body.invites_disabled_until);
    serverSettings.dms_disabled_until = until(body.dms_disabled_until);
    const { properties } = guild();
    dispatch("GUILD_UPDATE", { ...properties, roles: serverRoles, emojis: guild().emojis });
    return json(incidents() ?? {});
  }

  // Discord's default sticker packs, which its client offers beside a
  // server's own; the CDN serves their stickers like any other.
  if (method === "GET" && path === "/sticker-packs") return json(STICKER_PACKS);

  // Emoji and Stickers in Server Settings. GET /guilds/{id}/emojis lists
  // "Server"'s emoji with who uploaded each; POST adds one from `{name,
  // image}`, a data URI under 256 KB; PATCH renames one and DELETE removes
  // it, each sending GUILD_EMOJIS_UPDATE. Stickers likewise at
  // /guilds/{id}/stickers, a new one as multipart form data with `name`,
  // `tags`, `description` and `file`, a PNG, APNG or GIF under 512 KB,
  // sending GUILD_STICKERS_UPDATE. Create Expressions, which Alice's Crew
  // has, adds them and changes one's own; Manage Expressions any. Each
  // kind of emoji has 50 slots, more by boost level, as premium_features
  // says; stickers 5, 15, 30 or 60.
  if ((m = path.match(/^\/guilds\/(\d+)\/(emojis|stickers)(?:\/(\d+))?$/))) {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    const manage = aliceMay(30);
    const create = manage || aliceMay(43);
    // Listing takes no permission, as any member may list a server's emoji and
    // stickers; adding and changing them do. Who uploaded each comes only to
    // those who may.
    if (!create && method !== "GET") return json({ message: "Missing Permissions", code: 50013 }, 403);
    const emojis = m[2] === "emojis";
    const id = m[3];
    const invalid = (field: string, code: string, message: string) =>
      json({ message: "Invalid Form Body", code: 50035, errors: { [field]: { _errors: [{ code, message }] } } }, 400);
    const known: { id: string; user: string }[] = emojis ? expressions.emojis : expressions.stickers;
    const found = id ? known.find((item) => item.id === id) : undefined;
    if (id && !found) return notFound(emojis ? "Unknown Emoji" : "Unknown Sticker", emojis ? 10014 : 10060);
    if (found && !manage && found.user !== ALICE) return json({ message: "Missing Permissions", code: 50013 }, 403);
    const changed = () => {
      if (emojis) dispatch("GUILD_EMOJIS_UPDATE", { guild_id: GUILD, emojis: expressions.emojis.map((emoji) => wireEmoji(emoji)) });
      else dispatch("GUILD_STICKERS_UPDATE", { guild_id: GUILD, stickers: expressions.stickers.map((sticker) => wireSticker(sticker)) });
    };
    const nameOk = (name: unknown, low: number, high: number) =>
      typeof name === "string" && name.length >= low && name.length <= high;
    if (method === "GET" && !id) {
      return json(emojis
        ? expressions.emojis.map((emoji) => wireEmoji(emoji, create))
        : expressions.stickers.map((sticker) => wireSticker(sticker, create)));
    }
    if (method === "DELETE" && found) {
      if (emojis) expressions.emojis = expressions.emojis.filter((emoji) => emoji.id !== id);
      else expressions.stickers = expressions.stickers.filter((sticker) => sticker.id !== id);
      expressions.pictures.delete(id!);
      logAudit(emojis ? 62 : 92, id!);
      changed();
      return new Response(null, { status: 204 });
    }
    if (method === "PATCH" && found) {
      const body: any = await req.json().catch(() => ({}));
      if (emojis) {
        const emoji = found as ServerEmoji;
        if ("name" in body) {
          if (!nameOk(body.name, 2, 32) || !/^\w+$/.test(body.name)) return invalid("name", "BASE_TYPE_BAD_LENGTH", "Must be between 2 and 32 in length.");
          emoji.name = body.name;
        }
        logAudit(61, emoji.id);
        changed();
        return json(wireEmoji(emoji, true));
      }
      const sticker = found as ServerSticker;
      if ("name" in body) {
        if (!nameOk(body.name, 2, 30)) return invalid("name", "BASE_TYPE_BAD_LENGTH", "Must be between 2 and 30 in length.");
        sticker.name = body.name;
      }
      if ("tags" in body) sticker.tags = String(body.tags);
      if ("description" in body) {
        const description = body.description ?? "";
        if (description !== "" && !nameOk(description, 2, 100)) return invalid("description", "BASE_TYPE_BAD_LENGTH", "Must be between 2 and 100 in length.");
        sticker.description = description;
      }
      logAudit(91, sticker.id);
      changed();
      return json(wireSticker(sticker, true));
    }
    if (method === "POST" && !id && emojis) {
      const body: any = await req.json().catch(() => ({}));
      if (!nameOk(body.name, 2, 32) || !/^\w+$/.test(body.name)) return invalid("name", "BASE_TYPE_BAD_LENGTH", "Must be between 2 and 32 in length.");
      const image = typeof body.image === "string" && body.image.match(/^data:(image\/(?:png|jpeg|gif|webp));base64,(.+)$/);
      if (!image) return invalid("image", "IMAGE_INVALID", "Invalid image data");
      const data = Uint8Array.from(Buffer.from(image[2]!, "base64"));
      if (data.length > 256 * 1024) return json({ message: "File cannot be larger than 256.0 kb.", code: 50045 }, 400);
      const animated = image[1] === "image/gif";
      if (expressions.emojis.filter((emoji) => emoji.animated === animated).length >= emojiSlots()) {
        return animated
          ? json({ message: `Maximum number of animated emojis reached (${emojiSlots()})`, code: 30018 }, 400)
          : json({ message: `Maximum number of emojis reached (${emojiSlots()})`, code: 30008 }, 400);
      }
      const emoji = { id: snowflake(Date.now(), 3000 + (expressions.made++ % 1000)), name: body.name, animated, user: ALICE };
      expressions.emojis.push(emoji);
      expressions.pictures.set(emoji.id, { type: image[1]!, data });
      logAudit(60, emoji.id, { changes: [{ key: "name", new_value: emoji.name }] });
      changed();
      return json(wireEmoji(emoji, true), 201);
    }
    if (method === "POST" && !id) {
      const form = await req.formData().catch(() => null);
      const file = form?.get("file");
      if (!form || !(file instanceof Blob)) return invalid("file", "BASE_TYPE_REQUIRED", "This field is required");
      const field = (key: string) => String(form.get(key) ?? "");
      const name = field("name");
      const description = field("description");
      if (!nameOk(name, 2, 30)) return invalid("name", "BASE_TYPE_BAD_LENGTH", "Must be between 2 and 30 in length.");
      if (description !== "" && !nameOk(description, 2, 100)) return invalid("description", "BASE_TYPE_BAD_LENGTH", "Must be between 2 and 100 in length.");
      if (field("tags") === "") return invalid("tags", "BASE_TYPE_REQUIRED", "This field is required");
      const data = new Uint8Array(await file.arrayBuffer());
      if (data.length > 512 * 1024) return json({ message: "File cannot be larger than 512.0 kb.", code: 50045 }, 400);
      const head = Buffer.from(data.subarray(0, Math.min(data.length, 4096)));
      const png = head.subarray(0, 4).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47]));
      const format = head.toString("ascii", 0, 4) === "GIF8" ? 4 : png ? (head.includes("acTL") ? 2 : 1) : 0;
      if (format === 0) return json({ message: "Invalid Asset", code: 50046 }, 400);
      if (expressions.stickers.length >= stickerSlots()) {
        return json({ message: `Maximum number of stickers reached (${stickerSlots()})`, code: 30039 }, 400);
      }
      const sticker = {
        id: snowflake(Date.now(), 3500 + (expressions.made++ % 500)), name, tags: field("tags"), description,
        format_type: format, user: ALICE,
      };
      expressions.stickers.push(sticker);
      expressions.pictures.set(sticker.id, { type: format === 4 ? "image/gif" : "image/png", data });
      logAudit(90, sticker.id, { changes: [{ key: "name", new_value: name }] });
      changed();
      return json(wireSticker(sticker, true), 201);
    }
    return json({ message: "405: Method Not Allowed", code: 0 }, 405);
  }

  // Delete Server and Transfer Ownership, as only the owner may. POST
  // /guilds/{id}/delete deletes "Server": Alice is out of it, as she is
  // after leaving it, with GUILD_DELETE, until /_control/rejoin. PATCH
  // /guilds/{id} with `owner_id` gives it to a member, with GUILD_UPDATE:
  // with Alice's 2FA on, Discord has her confirm it (60003); off, `code`
  // must be the one PUT /guilds/{id}/pincode emailed, always "424242",
  // else 50035.
  if (method === "POST" && (m = path.match(/^\/guilds\/(\d+)\/delete$/))) {
    if (m[1] !== GUILD || leftServer) return notFound("Unknown Guild", 10004);
    if (serverSettings.owner !== ALICE) return json({ message: "Missing Permissions", code: 50013 }, 403);
    if (serverSettings.alice_mfa) {
      const held = heldForMfa(req);
      if (held) return held;
    }
    leftServer = true;
    dispatch("GUILD_DELETE", { id: GUILD });
    return new Response(null, { status: 204 });
  }
  if (method === "PUT" && (m = path.match(/^\/guilds\/(\d+)\/pincode$/))) {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    if (serverSettings.owner !== ALICE) return json({ message: "Missing Permissions", code: 50013 }, 403);
    serverSettings.pincode = "424242";
    return new Response(null, { status: 204 });
  }
  if (method === "PATCH" && (m = path.match(/^\/guilds\/(\d+)$/)) && m[1] === GUILD) {
    const body: any = await req.clone().json().catch(() => ({}));
    if ("owner_id" in body) {
      if (serverSettings.owner !== ALICE) return json({ message: "Missing Permissions", code: 50013 }, 403);
      const owner = String(body.owner_id);
      const member = Object.values(users).find((user) => user.id === owner);
      if (!member || owner === ALICE || removed.has(owner)) return notFound("Unknown Member", 10007);
      if (serverSettings.alice_mfa) {
        const held = heldForMfa(req);
        if (held) return held;
      } else if (body.code === null || body.code === undefined || body.code !== serverSettings.pincode) {
        return json({
          message: "Invalid Form Body", code: 50035,
          errors: { code: { _errors: [{ code: "INVALID_PINCODE", message: "Invalid verification code." }] } },
        }, 400);
      }
      serverSettings.owner = owner;
      serverSettings.pincode = null;
      logAudit(1, GUILD, { changes: [{ key: "owner_id", old_value: ALICE, new_value: owner }] });
      const { properties } = guild();
      dispatch("GUILD_UPDATE", { ...properties, roles: serverRoles, emojis: guild().emojis });
      return json({ ...properties, roles: serverRoles, emojis: guild().emojis });
    }
  }

  // "Server"'s widget, as Engagement's Server Widget sets it with Manage
  // Server: `{enabled, channel_id}`, a text channel or null.
  if (path === `/guilds/${GUILD}/widget` && (method === "GET" || method === "PATCH")) {
    if (!aliceMay(5)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    if (method === "PATCH") {
      const body: any = await req.json().catch(() => ({}));
      const widget = communityPages.widget;
      if ("channel_id" in body) {
        if (body.channel_id !== null && !guildChannels().some((known) => known.id === body.channel_id && known.type === 0)) {
          return json({ message: "Invalid Form Body", code: 50035 }, 400);
        }
        widget.channel_id = body.channel_id;
      }
      if ("enabled" in body) widget.enabled = !!body.enabled;
      logAudit(1, GUILD, { changes: [{ key: "widget_enabled", new_value: widget.enabled }] });
    }
    return json(communityPages.widget);
  }
  // Server Template, with Manage Server: the server's one template, made
  // with `{name, description}` (1 to 100 and up to 120 characters), its
  // title and description changed, brought up to the server (which clears
  // `is_dirty`; /_control/template-dirty sets it) and deleted.
  if (path === `/guilds/${GUILD}/templates` && (method === "GET" || method === "POST")) {
    if (!aliceMay(5)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    if (method === "POST") {
      const body: any = await req.json().catch(() => ({}));
      const name = typeof body.name === "string" ? body.name.trim() : "";
      if (name.length < 1 || name.length > 100 || (body.description ?? "").length > 120) {
        return json({ message: "Invalid Form Body", code: 50035 }, 400);
      }
      if (communityPages.templates.length > 0) return json({ message: "A server can only have a single template.", code: 30031 }, 400);
      const now = new Date().toISOString();
      const template = {
        code: `tmpl${nextId(Date.now()).slice(-6)}`, name, description: body.description ?? null, usage_count: 0,
        creator_id: ALICE, creator: wireUser(users.alice), created_at: now, updated_at: now,
        source_guild_id: GUILD, serialized_source_guild: { name: serverSettings.name, channels: guildChannels() }, is_dirty: null,
      };
      communityPages.templates.push(template);
      return json(template);
    }
    return json(communityPages.templates);
  }
  if ((m = path.match(new RegExp(`^/guilds/${GUILD}/templates/(\\w+)$`))) && ["PUT", "PATCH", "DELETE"].includes(method)) {
    if (!aliceMay(5)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    const at = communityPages.templates.findIndex((template) => template.code === m![1]);
    if (at < 0) return notFound("Unknown Guild Template", 10057);
    const template = communityPages.templates[at]!;
    if (method === "DELETE") {
      communityPages.templates.splice(at, 1);
      return json(template);
    }
    if (method === "PUT") {
      Object.assign(template, { updated_at: new Date().toISOString(), is_dirty: null, serialized_source_guild: { name: serverSettings.name, channels: guildChannels() } });
    } else {
      const body: any = await req.json().catch(() => ({}));
      if ("name" in body) {
        const name = String(body.name ?? "").trim();
        if (name.length < 1 || name.length > 100) return json({ message: "Invalid Form Body", code: 50035 }, 400);
        template.name = name;
      }
      if ("description" in body) template.description = body.description;
    }
    return json(template);
  }
  // Its form for new members: GET, or 10068 without one, and PATCH
  // `{enabled, form_fields}` with Manage Server: up to 5 fields, its rules
  // (`TERMS`) 1 to 16 of up to 300 characters. It turns
  // MEMBER_VERIFICATION_GATE_ENABLED on or off and sends GUILD_UPDATE.
  if (path === `/guilds/${GUILD}/member-verification` && (method === "GET" || method === "PATCH")) {
    if (method === "PATCH") {
      if (!aliceMay(5)) return json({ message: "Missing Permissions", code: 50013 }, 403);
      const body: any = await req.json().catch(() => ({}));
      const fields: any[] = Array.isArray(body.form_fields) ? body.form_fields : communityPages.memberForm?.form_fields ?? [];
      const valid = fields.length <= 5 && fields.every((field) => field.field_type !== "TERMS" ||
        (Array.isArray(field.values) && field.values.length >= 1 && field.values.length <= 16 &&
          field.values.every((rule: any) => typeof rule === "string" && rule.length >= 1 && rule.length <= 300)));
      if (!valid) return json({ message: "Invalid Form Body", code: 50035 }, 400);
      communityPages.memberForm = { version: new Date().toISOString(), description: null, form_fields: fields };
      if ("enabled" in body) {
        const gate = "MEMBER_VERIFICATION_GATE_ENABLED";
        serverSettings.features = [...serverSettings.features.filter((feature) => feature !== gate), ...(body.enabled ? [gate] : [])];
        const { properties } = guild();
        dispatch("GUILD_UPDATE", { ...properties, roles: serverRoles, emojis: guild().emojis });
      }
    }
    if (!communityPages.memberForm) return notFound("Unknown Guild Member Verification Form", 10068);
    return json(communityPages.memberForm);
  }
  // A Community server's Welcome Screen: GET with Manage Server while it's
  // off, PATCH `{enabled, description, welcome_channels}` (up to 5, each a
  // text channel with a description), which turns WELCOME_SCREEN_ENABLED
  // on or off and sends GUILD_UPDATE.
  if (path === `/guilds/${GUILD}/welcome-screen` && (method === "GET" || method === "PATCH")) {
    const enabled = serverSettings.features.includes("WELCOME_SCREEN_ENABLED");
    if (!enabled && !aliceMay(5)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    if (method === "PATCH") {
      if (!aliceMay(5)) return json({ message: "Missing Permissions", code: 50013 }, 403);
      if (!serverSettings.features.includes("COMMUNITY")) return json({ message: "Missing Access", code: 50001 }, 403);
      const body: any = await req.json().catch(() => ({}));
      const channels: any[] = Array.isArray(body.welcome_channels) ? body.welcome_channels : communityPages.welcome.welcome_channels;
      const valid = channels.length <= 5 && channels.every((channel) =>
        guildChannels().some((known) => known.id === channel.channel_id) && typeof channel.description === "string" && channel.description.trim().length > 0);
      if (!valid || (body.description ?? "").length > 140) return json({ message: "Invalid Form Body", code: 50035 }, 400);
      communityPages.welcome = { description: body.description ?? communityPages.welcome.description, welcome_channels: channels };
      if (typeof body.enabled === "boolean") {
        serverSettings.features = [...serverSettings.features.filter((f) => f !== "WELCOME_SCREEN_ENABLED"), ...(body.enabled ? ["WELCOME_SCREEN_ENABLED"] : [])];
        const { properties } = guild();
        dispatch("GUILD_UPDATE", { ...properties, roles: serverRoles, emojis: guild().emojis });
      }
    }
    return json(communityPages.welcome);
  }
  // Onboarding: GET, for anyone in the server once it's on, with Alice's
  // answers (none); PUT, with Manage Server in a Community server, takes it
  // whole, `{prompts, default_channel_ids, enabled, mode}`, giving new
  // questions and answers the ids sent; on, it needs a default channel.
  if (path === `/guilds/${GUILD}/onboarding` && (method === "GET" || method === "PUT")) {
    if (method === "PUT") {
      if (!aliceMay(5)) return json({ message: "Missing Permissions", code: 50013 }, 403);
      if (!serverSettings.features.includes("COMMUNITY")) return json({ message: "Missing Access", code: 50001 }, 403);
      const body: any = await req.json().catch(() => ({}));
      const onboarding = { ...communityPages.onboarding, ...body };
      const textChannel = (id: unknown) => guildChannels().some((known) => known.id === id);
      const prompts: any[] = onboarding.prompts ?? [];
      const valid = onboarding.default_channel_ids.every(textChannel) &&
        prompts.every((prompt) => typeof prompt.title === "string" && prompt.title.trim() && Array.isArray(prompt.options) && prompt.options.length > 0 &&
          prompt.options.every((option: any) => typeof option.title === "string" && option.title.trim() && (option.channel_ids ?? []).every(textChannel)));
      if (!valid) return json({ message: "Invalid Form Body", code: 50035 }, 400);
      if (onboarding.enabled && onboarding.default_channel_ids.length === 0) {
        return json({ message: "Invalid Form Body", code: 50035, errors: { default_channel_ids: { _errors: [{ code: "ONBOARDING_REQUIREMENTS", message: "Onboarding needs a default channel." }] } } }, 400);
      }
      // Discord sends each answer's emoji back as an emoji object.
      onboarding.prompts = prompts.map((prompt) => ({
        ...prompt,
        options: prompt.options.map(({ emoji_id, emoji_name, emoji_animated, ...option }: any) => ({
          ...option, emoji: { id: emoji_id ?? null, name: emoji_name ?? null, animated: !!emoji_animated },
        })),
      }));
      communityPages.onboarding = { prompts: onboarding.prompts, default_channel_ids: onboarding.default_channel_ids, enabled: !!onboarding.enabled, mode: onboarding.mode ?? 0 };
      logAudit(167, null);
      const { properties } = guild();
      dispatch("GUILD_UPDATE", { ...properties, roles: serverRoles, emojis: guild().emojis });
    } else if (!communityPages.onboarding.enabled && !aliceMay(5)) {
      return json({ message: "Missing Access", code: 50001 }, 403);
    }
    return json({ guild_id: GUILD, ...communityPages.onboarding, below_requirements: false, responses: [], onboarding_prompts_seen: {}, onboarding_responses_seen: {} });
  }
  // The Server Guide: none (204) until /_control/server-guide sets one,
  // and Alice's progress through its tasks, all to do.
  if (method === "GET" && path === `/guilds/${GUILD}/new-member-welcome`) {
    return communityPages.guide ? json(communityPages.guide) : empty();
  }
  if (method === "GET" && path === `/guilds/${GUILD}/new-member-actions`) {
    return communityPages.guide ? json({ guild_id: GUILD, user_id: ALICE, channel_actions: communityPages.guideDone }) : empty();
  }
  // Alice did one of its tasks.
  if (method === "POST" && (m = path.match(/^\/guilds\/(\d+)\/new-member-action\/(\d+)$/)) && m[1] === GUILD) {
    const task = communityPages.guide?.new_member_actions.some((action: any) => action.channel_id === m![2]);
    if (!task) return notFound("Unknown Channel", 10003);
    communityPages.guideDone[m[2]!] = { completed: true };
    return json({ guild_id: GUILD, user_id: ALICE, channel_actions: communityPages.guideDone });
  }

  // "Server" itself: Engagement and Boost Perks in Server Settings. A
  // banner needs boost level 2 or BANNER, a GIF one level 3 or
  // ANIMATED_BANNER, and an invite background level 1 or INVITE_SPLASH;
  // the refusals' wording is the fake's.
  if ((m = path.match(/^\/guilds\/(\d+)$/)) && (method === "GET" || method === "PATCH")) {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    if (method === "PATCH") {
      if (!aliceMay(5)) return json({ message: "Missing Permissions", code: 50013 }, 403);
      const body: any = await req.json().catch(() => ({}));
      const invalid = (field: string, code: string, message: string) =>
        json({ message: "Invalid Form Body", code: 50035, errors: { [field]: { _errors: [{ code, message }] } } }, 400);
      const tier = serverSettings.premium_tier;
      const has = (feature: string) => serverSettings.features.includes(feature);
      const channel = (id: unknown, type: number) =>
        id === null || guildChannels().some((known: any) => known.id === id && known.type === type);
      const changes: Partial<typeof serverSettings> = {};
      if ("system_channel_id" in body) {
        if (!channel(body.system_channel_id, 0)) return invalid("system_channel_id", "CHANNEL_TYPE_INVALID", "Invalid channel type");
        changes.system_channel_id = body.system_channel_id;
      }
      if ("afk_channel_id" in body) {
        if (!channel(body.afk_channel_id, 2)) return invalid("afk_channel_id", "CHANNEL_TYPE_INVALID", "Invalid channel type");
        changes.afk_channel_id = body.afk_channel_id;
      }
      if ("afk_timeout" in body) {
        if (![60, 300, 900, 1800, 3600].includes(body.afk_timeout)) {
          return invalid("afk_timeout", "BASE_TYPE_CHOICES", "Value must be one of {60, 300, 900, 1800, 3600}.");
        }
        changes.afk_timeout = body.afk_timeout;
      }
      if ("system_channel_flags" in body) changes.system_channel_flags = Number(body.system_channel_flags) || 0;
      if ("default_message_notifications" in body) {
        if (![0, 1].includes(body.default_message_notifications)) {
          return invalid("default_message_notifications", "BASE_TYPE_CHOICES", "Value must be one of {0, 1}.");
        }
        changes.default_message_notifications = body.default_message_notifications;
      }
      if ("premium_progress_bar_enabled" in body) changes.premium_progress_bar_enabled = !!body.premium_progress_bar_enabled;
      // Official Messages' colour: a number up to 0xffffff, or null.
      if ("official_message_color" in body) {
        const color = body.official_message_color;
        if (color !== null && (!Number.isInteger(color) || color < 0 || color > 0xffffff)) {
          return invalid("official_message_color", "NUMBER_TYPE_MAX", "Value must be a color.");
        }
        changes.official_message_color = color;
      }
      // Access's Age-Restricted Server: 0 to 3.
      if ("owner_configured_content_level" in body) {
        if (![0, 1, 2, 3].includes(body.owner_configured_content_level)) {
          return invalid("owner_configured_content_level", "BASE_TYPE_CHOICES", "Value must be one of {0, 1, 2, 3}.");
        }
        changes.owner_configured_content_level = body.owner_configured_content_level;
      }
      // Activity Alerts: their text channel, and `features`, of which only
      // RAID_ALERTS_DISABLED may change here; alerts take a channel.
      if ("safety_alerts_channel_id" in body) {
        if (!channel(body.safety_alerts_channel_id, 0)) {
          return invalid("safety_alerts_channel_id", "CHANNEL_TYPE_INVALID", "Invalid channel type");
        }
        changes.safety_alerts_channel_id = body.safety_alerts_channel_id;
      }
      // Community's: its channels, where "1" makes one, as Discord does;
      // its language; and COMMUNITY on or off, which takes Administrator.
      for (const [field, name] of [["rules_channel_id", "rules"], ["public_updates_channel_id", "moderator-only"]] as const) {
        if (!(field in body)) continue;
        let id = body[field];
        if (id === "1") {
          id = nextId(Date.now());
          const made = guildChannel(id, name, 0, 9, null);
          messages.set(id, []);
          madeChannels.set(id, made);
          dispatch("CHANNEL_CREATE", made);
        } else if (!channel(id, 0)) {
          return invalid(field, "CHANNEL_TYPE_INVALID", "Invalid channel type");
        }
        changes[field] = id;
      }
      if (typeof body.preferred_locale === "string") changes.preferred_locale = body.preferred_locale;
      if (Array.isArray(body.features)) {
        const off = body.features.includes("RAID_ALERTS_DISABLED");
        const alertsTo = changes.safety_alerts_channel_id ?? serverSettings.safety_alerts_channel_id;
        const wanted = body.features.includes("COMMUNITY");
        // Activity Alerts' refusal is for Safety Setup's switch, not for
        // turning Community on or off.
        if (!off && wanted === has("COMMUNITY") && alertsTo === null) {
          return invalid("features", "GUILD_SAFETY_ALERTS_CHANNEL_REQUIRED", "Select a channel to turn on Activity Alerts.");
        }
        if (wanted !== has("COMMUNITY")) {
          if (!aliceMay(3)) return json({ message: "Missing Permissions", code: 50013 }, 403);
          const level = body.verification_level ?? serverSettings.verification_level;
          const filter = body.explicit_content_filter ?? serverSettings.explicit_content_filter;
          const rules = changes.rules_channel_id ?? serverSettings.rules_channel_id;
          const updates = changes.public_updates_channel_id ?? serverSettings.public_updates_channel_id;
          if (wanted && (level < 1 || filter !== 2 || rules === null || updates === null)) {
            return invalid("features", "GUILD_COMMUNITY_REQUIREMENTS", "This server doesn't meet Community's requirements.");
          }
        }
        changes.features = [
          ...serverSettings.features.filter((feature) => feature !== "RAID_ALERTS_DISABLED" && feature !== "COMMUNITY"),
          ...(off ? ["RAID_ALERTS_DISABLED"] : []),
          ...(wanted ? ["COMMUNITY"] : []),
        ];
      }
      // Safety Setup's; a Community server can't go below its lowest.
      const community = has("COMMUNITY");
      if ("verification_level" in body) {
        const level = body.verification_level;
        if (![0, 1, 2, 3, 4].includes(level) || (community && level === 0)) {
          return invalid("verification_level", "BASE_TYPE_CHOICES", "Value must be one of {1, 2, 3, 4}.");
        }
        changes.verification_level = level;
      }
      if ("explicit_content_filter" in body) {
        const level = body.explicit_content_filter;
        if (![0, 1, 2].includes(level) || (community && level !== 2)) {
          return invalid("explicit_content_filter", "BASE_TYPE_CHOICES", "Value must be one of {2}.");
        }
        changes.explicit_content_filter = level;
      }
      for (const [field, level, feature] of [["banner", 2, "BANNER"], ["splash", 1, "INVITE_SPLASH"]] as const) {
        if (!(field in body)) continue;
        if (body[field] === null) {
          changes[field] = null;
          continue;
        }
        if (tier < level && !has(feature)) {
          return invalid(field, "GUILD_FEATURE_REQUIRED", `This server needs boost level ${level} for that.`);
        }
        const kept = keepPicture(body[field]);
        if ("error" in kept) return invalid(field, "IMAGE_INVALID", kept.error);
        if (kept.hash.startsWith("a_") && (field === "splash" || (tier < 3 && !has("ANIMATED_BANNER")))) {
          return invalid(field, "GUILD_FEATURE_REQUIRED", "This server needs boost level 3 for that.");
        }
        changes[field] = kept.hash;
      }
      const logged = Object.entries(changes)
        .filter(([key, value]) => (serverSettings as any)[key] !== value)
        .map(([key, value]) => ({
          key: key === "banner" || key === "splash" ? `${key}_hash` : key,
          old_value: (serverSettings as any)[key],
          new_value: value,
        }));
      if (logged.length > 0) logAudit(1, GUILD, { changes: logged });
      Object.assign(serverSettings, changes);
      const { properties } = guild();
      dispatch("GUILD_UPDATE", { ...properties, roles: serverRoles, emojis: guild().emojis });
    }
    const { properties } = guild();
    return json({ ...properties, roles: serverRoles, emojis: guild().emojis, stickers: [] });
  }

  // A live stream's preview, from its streamer: a JPEG as a data URI.
  if (method === "POST" && (m = path.match(/^\/streams\/([^/]+)\/preview$/))) {
    const stream = decodeURIComponent(m[1]!);
    if (!stream.endsWith(`:${ALICE}`)) return json({ message: "Missing Access", code: 50001 }, 403);
    const body: any = await req.json();
    const prefix = "data:image/jpeg;base64,";
    const thumbnail = String(body.thumbnail ?? "");
    const jpeg = thumbnail.startsWith(prefix) ? Buffer.from(thumbnail.slice(prefix.length), "base64") : Buffer.alloc(0);
    previews.push({ stream, bytes: jpeg.length, jpeg: jpeg[0] === 0xff && jpeg[1] === 0xd8 });
    return new Response(null, { status: 204 });
  }

  // A live stream told to the streamer's friends in its server, as "Notify
  // my friends in the server" does: only the streamer, only in a server.
  if (method === "POST" && (m = path.match(/^\/streams\/([^/]+)\/notify$/))) {
    const stream = decodeURIComponent(m[1]!);
    if (!stream.endsWith(`:${ALICE}`)) return json({ message: "Missing Access", code: 50001 }, 403);
    if (!stream.startsWith("guild:")) return json({ message: "Invalid Form Body", code: 50035 }, 400);
    streamNotifications.push(stream);
    return new Response(null, { status: 204 });
  }

  if (method === "GET" && path === "/soundboard-default-sounds") return json(DEFAULT_SOUNDS);

  // Withdrawing this account's own application, as Membership In Review's
  // Withdraw does: Discord forgets it.
  if (method === "DELETE" && path === `/guilds/${GUILD}/requests/@me`) return empty();
  // Member Applications: GET /guilds/{id}/requests?status=SUBMITTED (or
  // APPROVED, REJECTED) lists "Server"'s applications to join with that
  // status, newest first, as {guild_join_requests, total, limit}: Frank's,
  // waiting, with his answers. PATCH .../requests/id/{id} {action} approves
  // or rejects a waiting one, sending GUILD_JOIN_REQUEST_UPDATE. Each takes
  // Kick Members.
  if ((m = path.match(/^\/guilds\/(\d+)\/requests(?:\/id\/(\d+))?$/)) && m[1] === GUILD) {
    if (!aliceMay(1)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    if (method === "GET" && !m[2]) {
      const status = url.searchParams.get("status") ?? "SUBMITTED";
      const listed = joinRequests.filter((request) => request.application_status === status);
      return json({ guild_join_requests: listed.map((request) => ({ ...request, user: wireUser(userById.get(FRANK)!) })), total: listed.length, limit: 100 });
    }
    const found = joinRequests.find((request) => request.id === m![2]);
    if (method === "PATCH" && found) {
      const body: any = await req.json().catch(() => ({}));
      if (!["APPROVED", "REJECTED"].includes(body.action) || found.application_status !== "SUBMITTED") {
        return json({ message: "Invalid Form Body", code: 50035, errors: { action: { _errors: [{ code: "BASE_TYPE_CHOICES", message: "Value must be one of {'APPROVED', 'REJECTED'}." }] } } }, 400);
      }
      found.application_status = body.action;
      found.actioned_at = String((BigInt(Date.now()) - 1420070400000n) << 22n);
      found.actioned_by_user = wireUser(userById.get(ALICE)!);
      if (body.action === "REJECTED") found.rejection_reason = body.rejection_reason ?? null;
      const wired = { ...found, user: wireUser(userById.get(FRANK)!) };
      dispatch("GUILD_JOIN_REQUEST_UPDATE", { guild_id: GUILD, request: wired, status: body.action });
      return json(wired);
    }
    if (m[2]) return notFound("Unknown Guild Member Verification Form", 10068);
  }

  // Soundboard in Server Settings: GET /guilds/{id}/soundboard-sounds lists
  // "Server"'s with who added each; POST adds one from `sound`, an MP3 or
  // Ogg data URI of at most 512 KiB, named 2 to 32 characters, with Create
  // Expressions; PATCH changes the name, volume and emoji of one Alice
  // added, or anyone's with Manage Expressions, and DELETE deletes it, each
  // sending GUILD_SOUNDBOARD_SOUND_CREATE, _UPDATE or _DELETE.
  // GET /guilds/{id}/top-soundboard-sounds: "Server"'s most played sounds,
  // the applause first, as {items: [{sound_id, sound_rank}]}.
  if (method === "GET" && (m = path.match(/^\/guilds\/(\d+)\/top-soundboard-sounds$/))) {
    if (m[1] !== GUILD) return json({ items: [] });
    return json({ items: [{ sound_id: SOUND_LAUGH, sound_rank: 2 }, { sound_id: SOUND_APPLAUSE, sound_rank: 1 }] });
  }

  if ((m = path.match(/^\/guilds\/(\d+)\/soundboard-sounds(?:\/(\d+))?$/)) && m[1] === GUILD) {
    const wire = (sound: SoundboardSound) => ({ ...sound, user: wireUser(Object.values(users).find((user) => user.id === sound.user_id) ?? users.bob) });
    if (method === "GET" && !m[2]) return json({ items: serverSounds.map(wire) });
    const invalid = (field: string, message: string) =>
      json({ message: "Invalid Form Body", code: 50035, errors: { [field]: { _errors: [{ code: "BASE_TYPE_BAD_LENGTH", message }] } } }, 400);
    const body: any = method === "DELETE" ? {} : await req.json().catch(() => ({}));
    if ("name" in body && (typeof body.name !== "string" || body.name.length < 2 || body.name.length > 32)) {
      return invalid("name", "Must be between 2 and 32 in length.");
    }
    if ("volume" in body && (typeof body.volume !== "number" || body.volume < 0 || body.volume > 1)) {
      return invalid("volume", "Must be between 0 and 1.");
    }
    if (method === "POST" && !m[2]) {
      if (!aliceMay(43) && !aliceMay(30)) return json({ message: "Missing Permissions", code: 50013 }, 403);
      const sound = String(body.sound ?? "");
      const kind = sound.match(/^data:audio\/(mpeg|ogg);base64,(.+)$/);
      if (!kind || Buffer.from(kind[2]!, "base64").length > 512 * 1024) return invalid("sound", "Invalid sound file.");
      if (typeof body.name !== "string") return invalid("name", "This field is required");
      const added: SoundboardSound = {
        sound_id: nextId(Date.now()), name: body.name, volume: body.volume ?? 1, emoji_id: null,
        emoji_name: body.emoji_name ?? null, guild_id: GUILD, user_id: ALICE, available: true,
      };
      serverSounds.push(added);
      dispatch("GUILD_SOUNDBOARD_SOUND_CREATE", added);
      return json(wire(added));
    }
    const found = serverSounds.find((sound) => sound.sound_id === m![2]);
    if (!found) return notFound("Unknown Sound", 10097);
    if (!aliceMay(30) && !(found.user_id === ALICE && aliceMay(43))) return json({ message: "Missing Permissions", code: 50013 }, 403);
    if (method === "DELETE") {
      serverSounds.splice(serverSounds.indexOf(found), 1);
      dispatch("GUILD_SOUNDBOARD_SOUND_DELETE", { sound_id: found.sound_id, guild_id: GUILD });
      return empty();
    }
    if (method === "PATCH") {
      for (const key of ["name", "volume", "emoji_id", "emoji_name"] as const) {
        if (key in body) (found as any)[key] = body[key];
      }
      dispatch("GUILD_SOUNDBOARD_SOUND_UPDATE", found);
      return json(wire(found));
    }
  }

  // Playing a sound: only in the call Alice is in, neither deafened nor
  // muted by the server; a server's sound only in its own channels, unless
  // she has Nitro and may use other servers' sounds there.
  if (method === "POST" && (m = path.match(/^\/channels\/(\d+)\/send-soundboard-sound$/))) {
    const body: any = await req.json();
    soundboardSends.push({ channel: m[1], ...body });
    const state = voice.get(ALICE);
    if (state?.channel !== m[1] || state.self_deaf || state.deaf || state.mute) {
      return json({ message: "Missing Permissions", code: 50013 }, 403);
    }
    const own = DEFAULT_SOUNDS.find((sound) => sound.sound_id === body.sound_id && body.source_guild_id === undefined);
    const server = serverSounds.find((sound) => sound.sound_id === body.sound_id && sound.guild_id === body.source_guild_id);
    if (!own && !server) return notFound("Unknown Sound", 10097);
    if (server && server.guild_id !== state.guild && !nitro) return json({ message: "Missing Permissions", code: 50013 }, 403);
    const channel = state.guild ? guild().channels.find((found: any) => found.id === m![1]) : undefined;
    const needed = (1n << 21n) | (1n << 42n);
    if (channel && (alicePermissionsIn(channel) & needed) !== needed) return json({ message: "Missing Permissions", code: 50013 }, 403);
    playSound(ALICE, (own ?? server)!);
    return new Response(null, { status: 204 });
  }

  // An emoji sent in the call Alice is in, which takes her there, not
  // deafened or server muted; everyone in it hears of it.
  if (method === "POST" && (m = path.match(/^\/channels\/(\d+)\/voice-channel-effects$/))) {
    const body: any = await req.json();
    voiceEffects.push({ channel: m[1], ...body });
    const state = voice.get(ALICE);
    if (state?.channel !== m[1] || state.self_deaf || state.deaf || state.mute) {
      return json({ message: "Missing Permissions", code: 50013 }, 403);
    }
    if (!body.emoji_name && !body.emoji_id) return json({ message: "Invalid Form Body", code: 50035 }, 400);
    dispatch("VOICE_CHANNEL_EFFECT_SEND", {
      channel_id: state.channel, guild_id: state.guild ?? undefined, user_id: ALICE,
      emoji: { id: body.emoji_id ?? null, name: body.emoji_name ?? null },
      animation_type: body.animation_type ?? 1, animation_id: body.animation_id ?? 0,
    });
    return new Response(null, { status: 204 });
  }

  // A voice channel's status: Set Voice Channel Status there, and Manage
  // Channels too from outside it; empty or null clears it.
  if (method === "PUT" && (m = path.match(/^\/channels\/(\d+)\/voice-status$/))) {
    const body: any = await req.json();
    voiceStatusSets.push({ channel: m[1], status: body.status });
    const channel = guild().channels.find((found: any) => found.id === m![1] && (found.type === 2 || found.type === 13));
    if (!channel) return notFound("Unknown Channel", 10003);
    const status = typeof body.status === "string" ? body.status : "";
    if ([...status].length > 500) return json({ message: "Invalid Form Body", code: 50035 }, 400);
    const held = alicePermissionsIn(channel);
    const here = voice.get(ALICE)?.channel === m[1];
    if ((held & (1n << 48n)) === 0n || (!here && (held & (1n << 4n)) === 0n)) {
      return json({ message: "Missing Permissions", code: 50013 }, 403);
    }
    if (status) voiceStatuses.set(m[1], status);
    else voiceStatuses.delete(m[1]);
    dispatch("VOICE_CHANNEL_STATUS_UPDATE", { id: m[1], guild_id: GUILD, status: status || null });
    return new Response(null, { status: 204 });
  }

  // A join sound: Alice's, from her settings, played to the call she has
  // just joined, which needs Nitro and isn't a stage's.
  if (method === "POST" && (m = path.match(/^\/channels\/(\d+)\/custom-call-sounds$/))) {
    const body: any = await req.json();
    customCallSounds.push({ channel: m[1], ...body });
    const state = voice.get(ALICE);
    if (state?.channel !== m[1] || !nitro) return json({ message: "Missing Permissions", code: 50013 }, 403);
    const [id, from] = joinSound(state.guild ?? null) ?? [];
    const sound = [...DEFAULT_SOUNDS, ...serverSounds]
      .find((found) => found.sound_id === id && BigInt(found.guild_id ?? 0) === from);
    if (sound) {
      dispatch("VOICE_CHANNEL_EFFECT_SEND", {
        channel_id: state.channel, guild_id: state.guild ?? undefined, user_id: ALICE,
        sound_id: sound.sound_id, sound_volume: sound.volume,
        emoji: sound.emoji_name ? { id: sound.emoji_id, name: sound.emoji_name } : null,
        animation_type: body.animation_type, animation_id: body.animation_id,
      });
    }
    return new Response(null, { status: 204 });
  }

  // The shop's product for a profile frame, whose layers Discord's client
  // lays around a profile card.
  const brassFrame = () => ({
    sku_id: PROFILE_FRAME, store_listing_id: "2", type: 3, name: "Brass", summary: "A brass frame",
    items: [{
      type: 3, sku_id: PROFILE_FRAME, label: "A brass frame", inner_width: 1200,
      overflow_top: 304, overflow_bottom: 212, overflow_horizontal: 56,
      layers: [
        { id: "1", type: "staple", order: "front", anchor: "top" },
        { id: "2", type: "border", order: "back", anchor: "center" },
      ],
    }],
  });
  if (method === "GET" && path === `/collectibles-products/${PROFILE_FRAME}`) {
    return json(brassFrame());
  }
  // A profile effect's product: an intro that plays once, and a loop.
  const effectProduct = (sku: string) => {
    const layer = (name: string) => `${url.origin}/assets/profile_effects/${sku}/${name}.png`;
    return {
      sku_id: sku, store_listing_id: "1", type: 1, name: "Petals", summary: "Falling petals", premium_type: 2,
      items: [
        { type: 1, sku_id: sku, title: "Petals", description: "Falling petals", accessibilityLabel: "Falling petals",
          animationType: 1, thumbnailPreviewSrc: layer("thumbnail"), reducedMotionSrc: layer("reduced"),
          staticFrameSrc: layer("still"),
          effects: [
            { src: layer("intro"), loop: false, height: 880, width: 450, duration: 2000, start: 0, loopDelay: 0,
              position: { x: 0, y: 0 }, zIndex: 101, randomizedSources: [] },
            { src: layer("loop"), loop: true, height: 880, width: 450, duration: 3000, start: 1500, loopDelay: 1000,
              position: { x: 0, y: 20 }, zIndex: 102, randomizedSources: [] },
          ] },
      ],
    };
  };
  // The shop's catalog: every category it has sold, each with its
  // products, the brass frame and the profile effects among them.
  if (method === "GET" && path === "/collectibles-categories/v2") {
    if (shopLarge) return json({ categories: largeCategories(url.origin), collections: [] });
    return json({
      categories: [
        { sku_id: "50", store_listing_id: "51", name: "Frames", products: [brassFrame()] },
        { sku_id: "52", store_listing_id: "53", name: "Effects", products: [...profileEffects].map(effectProduct) },
        shopCategory(),
      ],
      collections: [],
    });
  }
  if (method === "GET" && (m = path.match(/^\/wishlists\/(\d+)$/))) {
    if (m[1] === CAROL_WISHLIST) return json({ message: "Missing Access", code: 50001 }, 403);
    if (m[1] !== BOB_WISHLIST) return notFound("Unknown Wishlist", 10000);
    const listed: any[] = shopLarge
      ? largeProducts(url.origin).slice(0, 31)
      : [
          shopDecoration(SHOP_GHOST, "Ghost", 599), shopBonsai(), effectProduct(PROFILE_EFFECT), brassFrame(),
          shopProducts().find((product) => product.sku_id === SHOP_HAUNTED), shopDecoration(SHOP_WISP, "Wisp", 299),
        ];
    return json({
      id: m[1], user_id: users.bob.id,
      wishlist_items: [
        ...listed.map(wishlistItem),
        ...(shopLarge ? [] : [{ sku_id: "1680000000000000001", sku_product_line: 1, sku_name: "Nitro", is_owned: false }]),
      ],
    });
  }
  if (method === "GET" && (m = path.match(/^\/collectibles-products\/(\d+)$/))) {
    const sku = m[1]!;
    const large = largeProducts(url.origin).find((product) => product.sku_id === sku);
    if (large) return json(large);
    if (!profileEffects.has(sku)) return notFound("Unknown Collectibles Product", 10000);
    return json(effectProduct(sku));
  }

  if (method === "GET" && (m = path.match(/^\/users\/(\d+|@me)\/profile$/))) {
    const id = m[1] === "@me" ? ALICE : m[1]!;
    const user = userById.get(id) ?? (id === statusBot.id ? statusBot : undefined);
    if (!user) return notFound("Unknown User", 10013);
    return json(wireProfile(user, url.searchParams.get("guild_id"), origin));
  }

  // Her last avatars: listed, one taken off, one worn again by PATCH
  // /users/@me with its `avatar_id`.
  if (method === "GET" && path === "/users/@me/avatars") return json({ avatars: recentAvatars });
  if (method === "DELETE" && (m = path.match(/^\/users\/@me\/avatars\/(\d+)$/))) {
    const id = m[1]!;
    if (!recentAvatars.some((avatar) => avatar.id === id)) return notFound("Unknown Avatar", 10013);
    recentAvatars = recentAvatars.filter((avatar) => avatar.id !== id);
    return empty();
  }
  // Her board: replaced whole, each list once and no longer than Discord
  // takes; and the games suggested for it.
  if (method === "PUT" && path === "/users/@me/widgets") {
    const body: any = await req.json().catch(() => ({}));
    const most: Record<string, number> = { favorite_games: 1, current_games: 5, played_games: 20, want_to_play_games: 20, application: 1 };
    const widgets: any[] = Array.isArray(body.widgets) ? body.widgets : [];
    const kinds = widgets.map((widget) => widget?.data?.type);
    if (
      !Array.isArray(body.widgets) || new Set(kinds).size !== kinds.length ||
      widgets.some((widget) => !(widget?.data?.type in most) || (widget.data.games ?? []).length > most[widget.data.type]!)
    ) return json({ message: "Invalid Form Body", code: 50035 }, 400);
    aliceBoard = widgets.map((widget, at) => ({ updated_at: new Date().toISOString(), ...widget, id: widget.id ?? String(9100 + at) }));
    return json(aliceBoard);
  }
  if (method === "GET" && path === "/users/@me/widgets/suggested-games") {
    return json({ suggested_games: [MENTION_GAMES[1]!.id], suggested_wishlist_games: [MENTION_GAMES[0]!.id, MENTION_GAMES[1]!.id] });
  }
  // The people Discord suggests as friends, and one dismissed.
  if (method === "GET" && path === "/friend-suggestions") {
    return json(suggestedFriends.map((name) => ({
      suggested_user: wireUser(strangers[name]!), mutual_friends_count: 2,
      reasons: [{ type: 1, platform_type: "contacts", name: "Frankie" }],
    })));
  }
  if (method === "DELETE" && (m = path.match(/^\/friend-suggestions\/(\d+)$/))) {
    const id = m[1]!;
    if (!suggestedFriends.some((name) => strangers[name]!.id === id)) return notFound("Unknown Friend Suggestion", 10013);
    suggestedFriends = suggestedFriends.filter((name) => strangers[name]!.id !== id);
    dispatch("FRIEND_SUGGESTION_DELETE", { suggested_user_id: id });
    return empty();
  }

  // Alice's own badges, every one Discord has, as the profile editor's
  // Badges window and the badge directory's View Your Badges ask for them:
  // her Nitro with its tiers, owned, and a Quest badge she can still unlock.
  if (method === "GET" && path === "/users/@me/badges") {
    const tier = (key: string, name: string, milestone: string, owned: boolean) => ({
      key,
      name,
      owned,
      milestone_text: milestone,
      simple_icon_raster_url: origin + `/badge-icons/${key}.png`,
    });
    return json({
      badges: [
        {
          badge_id: 1,
          name: "Nitro",
          description: "Subscribe to Nitro to unlock this badge.",
          info_label: "Subscriber since 11/19/26",
          owned: true,
          hidden: false,
          is_earnable: true,
          obtained_at: "2026-11-19T00:00:00+00:00",
          simple_icon_raster_url: origin + "/badge-icons/starter.png",
          current_tier: "starter",
          tiers: [
            tier("starter", "Starter", "", true),
            tier("bronze", "Bronze", "1 month", false),
            tier("silver", "Silver", "3 months", false),
            tier("gold", "Gold", "6 months", false),
            tier("platinum", "Platinum", "1 year", false),
            tier("diamond", "Diamond", "2 years", false),
            tier("emerald", "Emerald", "3 years", false),
            tier("ruby", "Ruby", "5 years", false),
            tier("opal", "Opal", "6+ years", false),
          ],
        },
        { badge_id: 22, name: "Discord Staff", owned: false, hidden: false, is_earnable: false },
        {
          badge_id: 40,
          name: "Quest",
          description: "Complete a Quest to unlock this badge.",
          owned: false,
          hidden: false,
          is_earnable: true,
          simple_icon_raster_url: origin + "/badge-icons/7d9a.png",
        },
      ],
    });
  }

  // Someone's badges, as the client asks for them to fill a badge's
  // tooltip (Bob has played for 1,816 hours, "Eisern") and the badge
  // directory a clicked badge opens: each with whether they own it, when
  // they unlocked it, and the tiers of one that levels up.
  if (method === "GET" && (m = path.match(/^\/users\/(\d+)\/badges$/))) {
    if (!userById.get(m[1]!)) return notFound("Unknown User", 10013);
    badgeReads += 1;
    return json({
      badges:
        m[1] === users.bob.id
          ? [
              {
                badge_id: 9,
                name: "HypeSquad Bravery",
                description: "Join a HypeSquad house to unlock this badge.",
                owned: true,
                obtained_at: "2024-09-01T00:00:00+00:00",
                simple_icon_raster_url: origin + "/badge-icons/8a88d63823d8a71cd5e390baa45efa02.png",
              },
              { badge_id: 22, name: "Discord Staff", owned: false, is_earnable: false },
              {
                badge_id: 12,
                name: "Active Developer",
                description: "Have an active app with a recently used command to unlock this badge.",
                owned: true,
                obtained_at: "2025-03-01T00:00:00+00:00",
                simple_icon_raster_url: origin + "/badge-icons/6bdc42827a38498929a4920da12695d9.png",
              },
              {
                badge_id: 20,
                name: "Spielzeit",
                info_label: "1.816 Stunden gespielt",
                owned: true,
                simple_icon_url: origin + IRONCLAD_ICON,
                complex_icon_static_url: origin + "/assets/content/d7a2df844cda56877b016e667f2fecead85a65c68a1487d4b2f94300d9d20f71.svg",
                current_tier: "ironclad",
                tiers: [
                  { key: "casual", name: "Locker", owned: true, milestone_text: "10 Stunden", complex_icon_static_url: origin + "/assets/content/1f9d42f34184814a137e40b0de83e2cac0ae44d83531777b9369d2e2a6ddfeb3.svg" },
                  { key: "ironclad", name: "Eisern", owned: true, milestone_text: "1.000 Stunden", simple_icon_url: origin + IRONCLAD_ICON, complex_icon_static_url: origin + "/assets/content/d7a2df844cda56877b016e667f2fecead85a65c68a1487d4b2f94300d9d20f71.svg" },
                  { key: "legendary", name: "Legendär", owned: false, milestone_text: "5.000 Stunden" },
                ],
              },
            ]
          : [],
    });
  }

  // Opening a DM finds the one Alice has with them, or starts one; with
  // several people, it makes a group.
  if (method === "POST" && path === "/users/@me/channels") {
    const body: any = await req.json();
    if ((body.recipients?.length ?? 0) > 1) {
      const people = (body.recipients as unknown[]).map((id) => userById.get(String(id)));
      if (people.some((user) => !user) || people.length > 9) return json({ message: "Invalid Recipient(s)", code: 50033 }, 400);
      const id = snowflake(Date.now(), 78);
      const channel: Private = { type: 3, recipients: people as User[], owner: ALICE };
      privates.set(id, channel);
      messages.set(id, []);
      dispatch("CHANNEL_CREATE", wirePrivate(id, channel, "objects"));
      return json(wirePrivate(id, channel, "objects"));
    }
    const user = userById.get(String(body.recipients?.[0]));
    if (!user || (body.recipients?.length ?? 0) !== 1) return json({ message: "Invalid Recipient(s)", code: 50033 }, 400);
    const known = [...privates].find(([, channel]) => channel.type === 1 && channel.recipients[0] === user);
    if (known) return json(wirePrivate(known[0], known[1], "objects"));
    const id = snowflake(Date.now(), 77);
    const channel: Private = { type: 1, recipients: [user] };
    privates.set(id, channel);
    messages.set(id, []);
    dispatch("CHANNEL_CREATE", wirePrivate(id, channel, "objects"));
    return json(wirePrivate(id, channel, "objects"));
  }

  if (method === "GET" && path === "/users/@me") {
    return json(aliceAccount(world?.email ?? "alice@example.org"));
  }

  if ((m = path.match(/^\/channels\/(\d+)\/messages$/))) {
    const list = messages.get(m[1]!);
    if (!list) return notFound("Unknown Channel", 10003);
    if (method === "GET") {
      const limit = Math.min(100, Math.max(1, Number(url.searchParams.get("limit") ?? 50)));
      const before = url.searchParams.get("before");
      const after = url.searchParams.get("after");
      const around = url.searchParams.get("around");
      let page = list;
      if (around) {
        // Half before the snowflake and half from it on, whether or not a
        // message has it.
        const older = list.filter((message) => BigInt(message.id) < BigInt(around));
        const newer = list.filter((message) => BigInt(message.id) >= BigInt(around));
        page = [...older.slice(-Math.floor(limit / 2)), ...newer.slice(0, Math.ceil(limit / 2))];
      }
      if (before) page = page.filter((message) => BigInt(message.id) < BigInt(before));
      if (after) page = page.filter((message) => BigInt(message.id) > BigInt(after)).slice(0, limit);
      page = page.slice(-limit).reverse();
      historyRequests.push(url.search);
      return json(page.map((message) => wireMessage(message, origin)));
    }
    if (method === "POST") {
      const body: any = await req.json();
      if (!privates.has(m[1]!) && !aliceMay(11)) return json({ message: "Missing Permissions", code: 50013 }, 403);
      const thread = threads.get(m[1]!);
      if (thread?.locked) return json({ message: "Thread is locked", code: 50083 }, 400);
      if (body.enforce_nonce && body.nonce) {
        const made = list.find((message) => message.author.id === ALICE && message.nonce === String(body.nonce)
          && Date.now() - timeOf(message.id) < NONCE_KEPT_MS);
        if (made) return json(wireMessage(made, origin));
      }
      if (thread) {
        joinThread(thread);
        // Writing opens an archived thread again.
        if (thread.archived) {
          thread.archived = false;
          thread.archiveChanged = Date.now();
          dispatch("THREAD_UPDATE", wireThread(thread));
        }
      }
      // A forward carries a copy of the original, and nothing of its own.
      if (body.message_reference?.type === 1) {
        const ref = body.message_reference;
        if (body.content || body.attachments?.length) {
          return json({ message: "Forward messages cannot have additional content", code: 160011 }, 400);
        }
        const original = byId.get(ref.message_id);
        if (!original || original.channel !== ref.channel_id) return notFound("Unknown Message", 10008);
        forwards.push({ target: m[1]!, context: req.headers.get("X-Context-Properties") ?? "" });
        const forward = post(m[1]!, users.alice, "", Date.now(), {
          nonce: body.nonce ? String(body.nonce) : undefined,
          forward: original.id,
        });
        readStates.set(m[1]!, { last: forward.id, mentions: 0 });
        dispatch("MESSAGE_CREATE", dispatched(forward, origin));
        return json(wireMessage(forward, origin));
      }
      // A poll, as Discord takes it: a question, one to ten answers, and
      // how many hours it takes votes, up to 32 days'.
      let poll: Poll | undefined;
      if (body.poll) {
        const asked = body.poll;
        const answers: any[] = asked.answers ?? [];
        const question = asked.question?.text ?? "";
        const hours = Number(asked.duration ?? 24);
        if (!question || question.length > 300 || answers.length < 1 || answers.length > 10
            || answers.some((answer) => !answer.poll_media?.text || answer.poll_media.text.length > 55)
            || !(hours >= 1 && hours <= 768) || body.content) {
          return json({ message: "Invalid Form Body", code: 50035 }, 400);
        }
        poll = {
          question,
          answers: answers.map((answer, index) => ({
            id: index + 1,
            text: answer.poll_media.text,
            ...(answer.poll_media.emoji ? { emoji: { id: answer.poll_media.emoji.id ?? null, name: answer.poll_media.emoji.name ?? "" } } : {}),
          })),
          expiry: Date.now() + hours * 3_600_000,
          multiselect: !!asked.allow_multiselect,
          votes: new Map(),
          finalized: false,
        };
        polls.push(asked);
      }
      // A sticker, as Discord's client sends one: a message of the stickers
      // alone, one to three of them.
      let stickers: { id: string; name: string; format_type: number }[] | undefined;
      if (body.sticker_ids) {
        const ids: string[] = Array.isArray(body.sticker_ids) ? body.sticker_ids.map(String) : [];
        if (ids.length < 1 || ids.length > 3 || body.content) {
          return json({ message: "Invalid Form Body", code: 50035 }, 400);
        }
        stickers = [];
        for (const id of ids) {
          const sticker = stickerById(id);
          if (!sticker) return notFound("Unknown Sticker", 10060);
          stickers.push(sticker);
        }
      }
      // A Rich Presence invite (type 1) or ask to join (type 5): the game's
      // application and party, from this account's gateway session.
      let activity: Message["activity"];
      if (body.activity) {
        const kind = Number(body.activity.type);
        // A listen along invite (type 3) names no application, only the
        // party of the sender's Spotify, `spotify:USER`.
        const listen = kind === 3;
        if (![1, 3, 5].includes(kind) || typeof body.activity.session_id !== "string"
            || (listen ? body.application_id !== undefined || body.activity.party_id !== `spotify:${users.alice.id}`
              : typeof body.application_id !== "string") || body.content) {
          return json({ message: "Invalid Form Body", code: 50035 }, 400);
        }
        activity = { type: kind, application: body.application_id, party: body.activity.party_id ?? undefined };
      }
      const reply = body.message_reference?.message_id;
      // As Discord: a reply to a message that's gone fails, unless the
      // reference says not to (fail_if_not_exists false), when it goes
      // as a plain message.
      if (reply && !byId.has(reply) && body.message_reference?.fail_if_not_exists !== false) {
        return json({
          message: "Invalid Form Body",
          code: 50035,
          errors: { message_reference: { _errors: [{ code: "REPLIES_UNKNOWN_MESSAGE", message: "Unknown message" }] } },
        }, 400);
      }
      // A voice message, IS_VOICE_MESSAGE: its recording alone, named as
      // Discord's apps name it, with how long it plays and its waveform.
      const voiceMessage = (Number(body.flags ?? 0) & (1 << 13)) !== 0;
      const recording = body.attachments?.[0];
      if (voiceMessage && (body.attachments?.length !== 1 || body.content
        || recording?.filename !== "voice-message.ogg" || typeof recording?.duration_secs !== "number"
        || typeof recording?.waveform !== "string")) {
        return json({ message: "Invalid Form Body", code: 50035 }, 400);
      }
      const attached = takeUploads(body.attachments, m[1]!);
      if (!attached) return json({ message: "Invalid Form Body", code: 50035 }, 400);
      if (voiceMessage) {
        attached[0]!.voice = { seconds: recording.duration_secs, waveform: Buffer.from(recording.waveform, "base64") };
      }
      const message = post(m[1]!, users.alice, body.content ?? "", Date.now(), {
        nonce: body.nonce ? String(body.nonce) : undefined,
        reply: reply && byId.has(reply) ? reply : undefined,
        files: attached,
        stickers,
        poll,
        activity,
        ...(voiceMessage ? { flags: 1 << 13 } : {}),
        // Send TTS Messages, or a DM.
        ...(body.tts === true && (privates.has(m[1]!) || aliceMay(12)) ? { tts: true } : {}),
      });
      if (message.tts) spokenAloud.push(message.content);
      // An env's favourite GIF comes with its embed, so a recording doesn't
      // show its link for the moment before the embed would come.
      const favorite = envFavorites?.findIndex((gif) => gif.url === message.content.trim()) ?? -1;
      if (favorite >= 0) {
        const gif = envFavorites![favorite]!;
        message.embeds = () => [{
          type: "gifv", url: gif.url, provider: { name: "Tenor", url: "https://tenor.co" },
          thumbnail: {
            url: gif.url, proxy_url: `${origin}/_favorites/${favorite}.${gif.extension}`,
            width: gif.media.width, height: gif.media.height, content_type: gif.media.contentType,
          },
        }];
      }
      readStates.set(m[1]!, { last: message.id, mentions: 0 });
      dispatch("MESSAGE_CREATE", dispatched(message, origin));
      // A GIF the picker sent gets its embed a moment later, as Discord's
      // embeds come: the provider's picture, without a video here.
      const sentGif = gifCatalog.find((gif) => wireGif(gif, origin).url === message.content.trim());
      const linked = linkedGifEmbed(message.content, origin);
      if (linked) {
        setTimeout(() => {
          message.embeds = () => [linked];
          dispatch("MESSAGE_UPDATE", previewUpdate(message, origin));
        }, 300);
      } else if (sentGif) {
        setTimeout(() => {
          const wired = wireGif(sentGif, origin);
          message.embeds = () => [{
            type: "gifv", url: wired.url, provider: { name: "Klipy", url: "https://klipy.com" },
            thumbnail: { url: `https://static.klipy.com/${sentGif.name}.webp`, proxy_url: wired.src, width: sentGif.width, height: sentGif.height, content_type: "image/webp" },
          }];
          dispatch("MESSAGE_UPDATE", previewUpdate(message, origin));
        }, 300);
      }
      return json(wireMessage(message, origin));
    }
  }

  if ((m = path.match(/^\/channels\/(\d+)\/messages\/(\d+)$/))) {
    const message = byId.get(m[2]!);
    if (!message || message.channel !== m[1]) return notFound("Unknown Message", 10008);
    // Calls' notices and threads' first messages stay; others' messages
    // go only for those who may manage messages, never in a DM.
    if (method === "DELETE" && (message.type === 3 || message.type === 21)) {
      return json({ message: "Cannot execute action on a system message", code: 50021 }, 400);
    }
    // A PATCH of its flags alone removes its embeds: its author's or a
    // moderator's to make.
    const patch: any = method === "PATCH" ? await req.clone().json().catch(() => ({})) : {};
    const flagsOnly = method === "PATCH" && Object.keys(patch).length === 1 && "flags" in patch;
    const others = (method === "DELETE" || flagsOnly) && !privates.has(message.channel) && aliceMay(13);
    if (message.author.id !== ALICE && !others) {
      return method === "PATCH"
        ? json({ message: "Cannot edit a message authored by another user", code: 50005 }, 403)
        : json({ message: "Missing Permissions", code: 50013 }, 403);
    }
    if (flagsOnly) {
      // Only SUPPRESS_EMBEDS may change.
      message.flags = ((message.flags ?? 0) & ~4) | (Number(patch.flags) & 4);
      flagEdits.push(`${message.id} ${message.flags}`);
      dispatch("MESSAGE_UPDATE", dispatched(message, origin));
      return json(wireMessage(message, origin));
    }
    if (method === "PATCH") {
      const body: any = await req.json();
      const content = body.content ?? message.content;
      let files = message.files;
      // `attachments` lists the files to keep, by id, and files uploaded
      // for it, by uploaded_filename, which go after them; any other id is
      // refused.
      if (Array.isArray(body.attachments)) {
        const uploaded = body.attachments.filter((file: any) => typeof file?.uploaded_filename === "string");
        const keep = body.attachments
          .filter((file: any) => typeof file?.uploaded_filename !== "string")
          .map((file: any) => String(file?.id));
        if (keep.some((id: string) => !message.files.some((file) => file.id === id))) {
          return json({ message: "Invalid Form Body", code: 50035 }, 400);
        }
        if (keep.length + uploaded.length > 10) {
          return json({ message: "Invalid Form Body", code: 50035 }, 400);
        }
        files = message.files.filter((file) => keep.includes(file.id));
        if (!content && files.length === 0 && uploaded.length === 0) {
          return json({ message: "Cannot send an empty message", code: 50006 }, 400);
        }
        const added = takeUploads(uploaded, message.channel);
        if (!added) return json({ message: "Invalid Form Body", code: 50035 }, 400);
        files = [...files, ...added];
        for (const file of added) editUploads.push(`${message.id} ${file.filename}`);
      }
      // Nothing changes on a refusal.
      if (!content && files.length === 0) {
        return json({ message: "Cannot send an empty message", code: 50006 }, 400);
      }
      message.content = content;
      message.files = files;
      message.edited = Date.now();
      dispatch("MESSAGE_UPDATE", dispatched(message, origin));
      return json(wireMessage(message, origin));
    }
    if (method === "DELETE") {
      const list = messages.get(message.channel)!;
      list.splice(list.indexOf(message), 1);
      byId.delete(message.id);
      dispatch("MESSAGE_DELETE", { id: message.id, channel_id: message.channel, ...guildOf(message.channel) });
      return empty();
    }
  }

  // A moderator removing every reaction, or every one of an emoji.
  if (method === "DELETE" && (m = path.match(/^\/channels\/(\d+)\/messages\/(\d+)\/reactions(?:\/([^/]+))?$/))) {
    const message = byId.get(m[2]!);
    if (!message || message.channel !== m[1]) return notFound("Unknown Message", 10008);
    if (privates.has(message.channel) || !aliceMay(13)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    const where = { channel_id: message.channel, message_id: message.id, ...guildOf(message.channel) };
    if (m[3]) {
      const [name, id = null] = decodeURIComponent(m[3]).split(":");
      const reaction = message.reactions.find((r) => r.name === name && r.id === id);
      if (!reaction) return notFound("Unknown Emoji", 10014);
      message.reactions.splice(message.reactions.indexOf(reaction), 1);
      reactionClears.push(`${message.id} ${name}`);
      dispatch("MESSAGE_REACTION_REMOVE_EMOJI", { ...where, emoji: { id, name } });
    } else {
      message.reactions = [];
      reactionClears.push(`${message.id} all`);
      dispatch("MESSAGE_REACTION_REMOVE_ALL", where);
    }
    return empty();
  }

  // A moderator removing someone's reaction: /{emoji}/{type}/{user}.
  if (method === "DELETE" && (m = path.match(/^\/channels\/(\d+)\/messages\/(\d+)\/reactions\/([^/]+)\/[01]\/(\d+)$/))) {
    const message = byId.get(m[2]!);
    if (!message || message.channel !== m[1]) return notFound("Unknown Message", 10008);
    const [name, id = null] = decodeURIComponent(m[3]!).split(":");
    const reaction = message.reactions.find((r) => r.name === name && r.id === id);
    const user = m[4]!;
    if (!reaction?.users.delete(user)) return empty();
    if (reaction.users.size === 0) message.reactions.splice(message.reactions.indexOf(reaction), 1);
    reactorRemovals.push(`${message.id} ${name} ${user}`);
    dispatch("MESSAGE_REACTION_REMOVE", {
      user_id: user, channel_id: message.channel, message_id: message.id, ...guildOf(message.channel),
      emoji: { id, name }, burst: false, type: 0,
    });
    return empty();
  }

  // Who reacted with an emoji, as Discord pages them: by user id, from
  // after ?after, up to ?limit (25 unless it says, 100 at most). Burst
  // reactions (?type=1) are none here.
  if (method === "GET" && (m = path.match(/^\/channels\/(\d+)\/messages\/(\d+)\/reactions\/([^/]+)$/))) {
    const message = byId.get(m[2]!);
    if (!message || message.channel !== m[1]) return notFound("Unknown Message", 10008);
    const [name, id = null] = decodeURIComponent(m[3]!).split(":");
    const reaction = message.reactions.find((r) => r.name === name && r.id === id);
    if (!reaction) return notFound("Unknown Emoji", 10014);
    reactorPages.push(`${m[2]} ${decodeURIComponent(m[3]!)} ${url.search}`);
    if (url.searchParams.get("type") === "1") return json([]);
    const limit = Math.min(100, Math.max(1, Number(url.searchParams.get("limit") ?? 25)));
    const after = BigInt(url.searchParams.get("after") ?? 0);
    const page = [...reaction.users]
      .map((user) => userById.get(user)!)
      .filter((user) => BigInt(user.id) > after)
      .sort((a, b) => (BigInt(a.id) < BigInt(b.id) ? -1 : 1))
      .slice(0, limit);
    return json(page.map(wireUser));
  }

  // Alice's super reaction (Nitro): PUT .../@me?type=1, taken back by
  // DELETE .../{emoji}/1/@me. Each is listed by GET /_control/burst-reactions.
  if ((m = path.match(/^\/channels\/(\d+)\/messages\/(\d+)\/reactions\/([^/]+)(?:\/1)?\/@me$/)) &&
      (url.searchParams.get("type") === "1" || path.endsWith("/1/@me"))) {
    const message = byId.get(m[2]!);
    if (!message || message.channel !== m[1]) return notFound("Unknown Message", 10008);
    const [name, id = null] = decodeURIComponent(m[3]!).split(":");
    let reaction = message.reactions.find((r) => r.name === name && r.id === id);
    const add = method === "PUT";
    if (!add && method !== "DELETE") return notFound();
    if (!nitro) return json({ message: "Super Reactions need Nitro", code: 50035 }, 400);
    if (add && !reaction) message.reactions.push((reaction = { name: name!, id, users: new Set() }));
    const burst = (reaction.burst ??= new Set());
    if (!reaction || burst.has(ALICE) === add) return empty();
    if (add) burst.add(ALICE);
    else burst.delete(ALICE);
    if (reaction.users.size === 0 && burst.size === 0) message.reactions.splice(message.reactions.indexOf(reaction), 1);
    burstReactions.push(`${add ? "add" : "remove"} ${message.id} ${decodeURIComponent(m[3]!)}`);
    dispatch(add ? "MESSAGE_REACTION_ADD" : "MESSAGE_REACTION_REMOVE", {
      user_id: ALICE,
      channel_id: message.channel,
      message_id: message.id,
      ...guildOf(message.channel),
      emoji: { id, name },
      burst: true,
      type: 1,
      ...(add ? { burst_colors: BURST_COLORS, message_author_id: message.author.id } : {}),
    });
    return empty();
  }

  if ((m = path.match(/^\/channels\/(\d+)\/messages\/(\d+)\/reactions\/([^/]+)\/@me$/))) {
    const message = byId.get(m[2]!);
    if (!message || message.channel !== m[1]) return notFound("Unknown Message", 10008);
    const [name, id = null] = decodeURIComponent(m[3]!).split(":");
    let reaction = message.reactions.find((r) => r.name === name && r.id === id);
    const add = method === "PUT";
    if (!add && method !== "DELETE") return notFound();
    if (add && !reaction) message.reactions.push((reaction = { name: name!, id, users: new Set() }));
    if (!reaction || reaction.users.has(ALICE) === add) return empty();
    if (add) reaction.users.add(ALICE);
    else reaction.users.delete(ALICE);
    if (reaction.users.size === 0) message.reactions.splice(message.reactions.indexOf(reaction), 1);
    dispatch(add ? "MESSAGE_REACTION_ADD" : "MESSAGE_REACTION_REMOVE", {
      user_id: ALICE,
      channel_id: message.channel,
      message_id: message.id,
      ...guildOf(message.channel),
      emoji: { id, name },
      burst: false,
      type: 0,
      ...(add && !privates.has(message.channel) ? { member: memberIn(guildOf(message.channel).guild_id, users.alice) } : {}),
      ...(add ? { message_author_id: message.author.id } : {}),
    });
    return empty();
  }

  // Alice's vote, in place of her earlier one; none takes it back.
  if (method === "PUT" && (m = path.match(/^\/channels\/(\d+)\/polls\/(\d+)\/answers\/@me$/))) {
    const message = byId.get(m[2]!);
    if (!message || message.channel !== m[1]) return notFound("Unknown Message", 10008);
    const poll = message.poll;
    if (!poll) return json({ message: "Invalid Form Body", code: 50035 }, 400);
    if (poll.finalized || poll.expiry <= Date.now()) return json({ message: "Poll voting blocked", code: 520000 }, 400);
    const body: any = await req.json();
    const chosen: number[] = (body.answer_ids ?? []).map(Number);
    if (!Array.isArray(body.answer_ids) || (chosen.length > 1 && !poll.multiselect)
        || chosen.some((id) => !poll.answers.some((answer) => answer.id === id))) {
      return json({ message: "Invalid Form Body", code: 50035 }, 400);
    }
    for (const answer of poll.answers) {
      const voters = poll.votes.get(answer.id) ?? new Set<string>();
      poll.votes.set(answer.id, voters);
      const add = chosen.includes(answer.id);
      if (voters.has(ALICE) === add) continue;
      if (add) voters.add(ALICE);
      else voters.delete(ALICE);
      dispatch(add ? "MESSAGE_POLL_VOTE_ADD" : "MESSAGE_POLL_VOTE_REMOVE", {
        user_id: ALICE,
        channel_id: message.channel,
        message_id: message.id,
        ...guildOf(message.channel),
        answer_id: answer.id,
      });
    }
    pollVotes.push(`${message.id} ${chosen.join(",")}`);
    return empty();
  }

  if (method === "POST" && (m = path.match(/^\/channels\/(\d+)\/polls\/(\d+)\/expire$/))) {
    const message = byId.get(m[2]!);
    if (!message || message.channel !== m[1] || !message.poll) return notFound("Unknown Message", 10008);
    if (message.author.id !== ALICE) return json({ message: "Missing Permissions", code: 50013 }, 403);
    if (!message.poll.finalized) endPoll(message, origin);
    return json(wireMessage(message, origin));
  }

  // Who voted for an answer, as Discord pages them: by user id, from after
  // ?after, up to ?limit (25 unless it says, 100 at most).
  if (method === "GET" && (m = path.match(/^\/channels\/(\d+)\/polls\/(\d+)\/answers\/(\d+)$/))) {
    const message = byId.get(m[2]!);
    if (!message || message.channel !== m[1] || !message.poll) return notFound("Unknown Message", 10008);
    const limit = Math.min(100, Math.max(1, Number(url.searchParams.get("limit") ?? 25)));
    const after = BigInt(url.searchParams.get("after") ?? 0);
    const users = [...(message.poll.votes.get(Number(m[3])) ?? [])]
      .map((user) => userById.get(user)!)
      .filter((user) => BigInt(user.id) > after)
      .sort((a, b) => (BigInt(a.id) < BigInt(b.id) ? -1 : 1))
      .slice(0, limit);
    return json({ users: users.map(wireUser) });
  }

  if (method === "POST" && (m = path.match(/^\/channels\/(\d+)\/typing$/))) {
    if (!messages.has(m[1]!)) return notFound("Unknown Channel", 10003);
    typed.push(m[1]!);
    return empty();
  }

  if (method === "POST" && (m = path.match(/^\/channels\/(\d+)\/messages\/(\d+)\/ack$/))) {
    if (!messages.has(m[1]!)) return notFound("Unknown Channel", 10003);
    const body: any = await req.json().catch(() => ({}));
    // Mark Unread: the read message goes back, with the mentions after it.
    if (body.manual === true) {
      const mentions = Number(body.mention_count ?? 0);
      readStates.set(m[1]!, { last: m[2]!, mentions });
      manualAcks.push({ channel_id: m[1]!, message_id: m[2]!, mention_count: mentions });
      dispatch("MESSAGE_ACK", { channel_id: m[1], message_id: m[2], version: 1, manual: true, mention_count: mentions });
      return json({ token: null });
    }
    readStates.set(m[1]!, { last: m[2]!, mentions: 0 });
    acks.push([m[1]!]);
    dispatch("MESSAGE_ACK", { channel_id: m[1], message_id: m[2], version: 1, mention_count: 0 });
    return json({ token: null });
  }

  if (method === "POST" && path === "/read-states/ack-bulk") {
    const body: any = await req.json();
    const reads: any[] = body.read_states;
    if (!Array.isArray(reads) || reads.length === 0 || reads.length > 100
        || reads.some((read) => typeof read.channel_id !== "string" || typeof read.message_id !== "string")) {
      return json({ message: "Invalid Form Body", code: 50035 }, 400);
    }
    for (const read of reads) {
      if (!messages.has(read.channel_id)) continue;
      readStates.set(read.channel_id, { last: read.message_id, mentions: 0 });
      dispatch("MESSAGE_ACK", { channel_id: read.channel_id, message_id: read.message_id, version: 1, mention_count: 0 });
    }
    acks.push(reads.map((read) => read.channel_id));
    return empty();
  }

  // Adding someone to a group DM.
  if (method === "PUT" && (m = path.match(/^\/channels\/(\d+)\/recipients\/(\d+)$/))) {
    const channel = privates.get(m[1]!);
    const user = userById.get(m[2]!);
    if (channel?.type !== 3) return notFound("Unknown Channel", 10003);
    if (!user) return notFound("Unknown User", 10013);
    if (channel.recipients.length >= 9) return json({ message: "Maximum number of recipients reached (10)", code: 30014 }, 400);
    if (!channel.recipients.includes(user)) {
      channel.recipients.push(user);
      dispatch("CHANNEL_RECIPIENT_ADD", { channel_id: m[1]!, user: wireUser(user) });
      const notice = post(m[1]!, users.alice, "", Date.now(), { type: 1, recipient: user });
      dispatch("MESSAGE_CREATE", dispatched(notice, origin));
    }
    return new Response(null, { status: 204 });
  }

  // Its owner removing someone from a group DM.
  if (method === "DELETE" && (m = path.match(/^\/channels\/(\d+)\/recipients\/(\d+)$/))) {
    const channel = privates.get(m[1]!);
    const user = channel?.recipients.find((known) => known.id === m![2]);
    if (channel?.type !== 3) return notFound("Unknown Channel", 10003);
    if (channel.owner !== ALICE) return json({ message: "Missing Permissions", code: 50013 }, 403);
    if (!user) return notFound("Unknown User", 10013);
    channel.recipients = channel.recipients.filter((known) => known !== user);
    dispatch("CHANNEL_RECIPIENT_REMOVE", { channel_id: m[1]!, user: wireUser(user) });
    const notice = post(m[1]!, users.alice, "", Date.now(), { type: 2, recipient: user });
    dispatch("MESSAGE_CREATE", dispatched(notice, origin));
    return new Response(null, { status: 204 });
  }

  // Its owner giving a group DM to another of its people, or renaming it.
  if (method === "PATCH" && (m = path.match(/^\/channels\/(\d+)$/)) && privates.get(m[1]!)?.type === 3) {
    const id = m[1]!;
    const channel = privates.get(id)!;
    const body: any = await req.json().catch(() => ({}));
    if ("owner" in body) {
      if (channel.owner !== ALICE) return json({ message: "Missing Permissions", code: 50013 }, 403);
      if (!channel.recipients.some((known) => known.id === String(body.owner))) {
        return json({ message: "Invalid Form Body", code: 50035 }, 400);
      }
      channel.owner = String(body.owner);
    }
    if ("name" in body) channel.name = body.name ?? undefined;
    const wire = wirePrivate(id, channel, "objects");
    dispatch("CHANNEL_UPDATE", wire);
    if ("name" in body) {
      const notice = post(id, users.alice, channel.name ?? "", Date.now(), { type: 4 });
      dispatch("MESSAGE_CREATE", dispatched(notice, origin));
    }
    return json(wire);
  }

  // Publishing an announcement channel's message flags it CROSSPOSTED, as
  // Discord does; following one makes a webhook in the channel chosen.
  if (method === "POST" && (m = path.match(/^\/channels\/(\d+)\/messages\/(\d+)\/crosspost$/))) {
    const message = byId.get(m[2]!);
    if (!message || message.channel !== m[1]) return notFound("Unknown Message", 10008);
    if (guildChannels().find((channel) => channel.id === m![1])?.type !== 5) {
      return json({ message: "Cannot execute action on this channel type", code: 50024 }, 400);
    }
    if (((message.flags ?? 0) & 1) !== 0) return json({ message: "This message has already been crossposted.", code: 40033 }, 400);
    if (message.author.id !== ALICE && !aliceMay(13)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    message.flags = (message.flags ?? 0) | 1;
    crossposts.push(message.id);
    dispatch("MESSAGE_UPDATE", dispatched(message, origin));
    return json(wireMessage(message, origin));
  }
  if (method === "POST" && (m = path.match(/^\/channels\/(\d+)\/followers$/))) {
    const body: any = await req.json().catch(() => ({}));
    const known = guildChannels();
    if (known.find((channel) => channel.id === m![1])?.type !== 5) {
      return json({ message: "Cannot execute action on this channel type", code: 50024 }, 400);
    }
    const into = known.find((channel) => channel.id === String(body.webhook_channel_id));
    if (!into || into.type !== 0) return json({ message: "Invalid Form Body", code: 50035 }, 400);
    if (!aliceMay(29)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    followed.push({ channel: m[1]!, webhook_channel_id: into.id });
    // Discord makes a followed channel's webhook (type 2) in the channel
    // chosen, which Integrations' Channels Followed lists.
    const source = known.find((channel) => channel.id === m![1])!;
    const id = nextId(Date.now());
    webhooks.push({
      id, type: 2, guild_id: GUILD, channel_id: into.id, name: `${serverSettings.name} #${source.name}`, avatar: null,
      application_id: null, user: wireUser(users.alice),
      source_guild: { id: GUILD, name: serverSettings.name, icon: null }, source_channel: { id: source.id, name: source.name },
    });
    dispatch("WEBHOOKS_UPDATE", { guild_id: GUILD, channel_id: into.id });
    return json({ channel_id: m[1], webhook_id: id });
  }

  if ((m = path.match(/^\/channels\/(\d+)\/messages\/pins\/(\d+)$/)) && (method === "PUT" || method === "DELETE")) {
    const message = byId.get(m[2]!);
    if (!message || message.channel !== m[1]) return notFound("Unknown Message", 10008);
    if (!privates.has(message.channel) && !aliceMay(51)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    const list = pins.get(message.channel) ?? [];
    const others = list.filter((pin) => pin.message !== message);
    if (method === "PUT" && others.length === list.length) {
      pins.set(message.channel, [{ message, at: Date.now() }, ...others]);
      dispatch("MESSAGE_CREATE", dispatched(post(message.channel, users.alice, "", Date.now(), { type: 6, pinned: message.id }), origin));
    } else if (method === "DELETE") {
      pins.set(message.channel, others);
    }
    dispatch("MESSAGE_UPDATE", dispatched(message, origin));
    const latest = pins.get(message.channel)?.[0];
    dispatch("CHANNEL_PINS_UPDATE", {
      channel_id: message.channel,
      last_pin_timestamp: latest ? iso(latest.at) : null,
      ...guildOf(message.channel),
    });
    return empty();
  }

  // Alice's recent mentions, as the inbox's Mentions asks for them.
  if (method === "GET" && path === "/users/@me/mentions") {
    const params = url.searchParams;
    mentionQueries.push(url.search.replace(/^\?/, ""));
    const everyone = params.get("everyone") !== "false";
    const roles = params.get("roles") !== "false";
    const guild = params.get("guild_id");
    const limit = Math.min(Number(params.get("limit") ?? 25) || 25, 100);
    const since = Date.now() - 7 * 24 * 3600 * 1000;
    const found = [...byId.values()]
      .filter((message) => message.author.id !== ALICE && !mentionsDeleted.has(message.id))
      .filter((message) => timeOf(message.id) > since)
      .filter((message) => !guild || guildOf(message.channel).guild_id === guild)
      .map((message) => ({ ...wireMessage(message, origin), ...guildOf(message.channel) }))
      .filter((wire: any) =>
        wire.mentions.some((user: any) => user.id === ALICE) ||
        (everyone && wire.mention_everyone) ||
        (roles && wire.mention_roles.includes(CREW)))
      .sort((a: any, b: any) => (BigInt(b.id) > BigInt(a.id) ? 1 : -1))
      .slice(0, limit);
    return json(found);
  }
  if (method === "GET" && path === "/users/@me/notification-center/items") {
    const limit = Math.min(Number(url.searchParams.get("limit") ?? 25) || 25, 100);
    const items = notificationItems.slice(0, limit);
    return json({ limit, items, cursor: items.at(-1)?.id ?? null, has_more: false });
  }
  if (method === "POST" && (m = path.match(/^\/users\/@me\/notification-center\/items\/(\d+)\/ack$/))) {
    const item = notificationItems.find((item) => item.id === m![1]);
    if (!item) return notFound("Unknown Item", 0);
    item.acked = true;
    return empty();
  }
  if (method === "DELETE" && (m = path.match(/^\/users\/@me\/notification-center\/items\/(\d+)$/))) {
    const body: any = await req.json().catch(() => ({}));
    const at = notificationItems.findIndex((item) => item.id === m![1]);
    if (at < 0 || body?.item_type !== "regular") return notFound("Unknown Item", 0);
    notificationItems.splice(at, 1);
    return empty();
  }
  if (method === "DELETE" && (m = path.match(/^\/users\/@me\/mentions\/(\d+)$/))) {
    mentionsDeleted.add(m[1]!);
    dispatch("RECENT_MENTION_DELETE", { message_id: m[1] });
    return empty();
  }

  if (method === "GET" && path === "/users/@me/saved-messages") {
    // Discord's `results`: each save's message, or none once it's gone.
    const results = saved.map((save) => {
      const message = byId.get(save.message_id);
      return {
        message: message ? wireMessage(message, origin) : null,
        save_data: { ...save, saved_at: iso(save.at), at: undefined },
      };
    });
    return json({ results });
  }

  if ((m = path.match(/^\/users\/@me\/saved-messages\/(\d+)\/(\d+)$/)) && (method === "PUT" || method === "DELETE")) {
    const [channel, id] = [m[1]!, m[2]!];
    const at = saved.findIndex((save) => save.channel_id === channel && save.message_id === id);
    if (method === "PUT") {
      const message = byId.get(id);
      if (!message || message.channel !== channel) return notFound("Unknown Message", 10008);
      const body = (await req.json().catch(() => ({}))) ?? {};
      const save = {
        channel_id: channel,
        message_id: id,
        guild_id: guildOf(channel).guild_id ?? null,
        at: Date.now(),
        author_summary: "",
        channel_summary: "",
        message_summary: "",
        notes: "",
        due_at: body.due_at ?? null,
      };
      if (at >= 0) saved.splice(at, 1);
      saved.unshift(save);
      const saveData = { ...save, saved_at: iso(save.at), at: undefined };
      dispatch("SAVED_MESSAGE_CREATE", { message: wireMessage(message, origin), save_data: saveData });
      return json({ message: wireMessage(message, origin), save_data: saveData });
    }
    if (at < 0) return notFound("Unknown Saved Message", 10008);
    saved.splice(at, 1);
    dispatch("SAVED_MESSAGE_DELETE", { channel_id: channel, message_id: id });
    return empty();
  }

  if (method === "GET" && (m = path.match(/^\/channels\/(\d+)\/messages\/pins$/))) {
    if (!messages.has(m[1]!)) return notFound("Unknown Channel", 10003);
    const items = (pins.get(m[1]!) ?? []).map((pin) => ({ pinned_at: iso(pin.at), message: wireMessage(pin.message, origin) }));
    return json({ items, has_more: false });
  }

  if (method === "GET" && (m = path.match(/^\/channels\/(\d+)\/messages\/search$/))) {
    const list = messages.get(m[1]!);
    if (!list || !privates.has(m[1]!)) return notFound("Unknown Channel", 10003);
    searches.push(url.search.slice(1));
    if (!indexed.has(m[1]!)) {
      indexed.add(m[1]!);
      return stillIndexing();
    }
    return searchPage(url, list.filter(searchFilter(url)).reverse(), (message) => wireMessage(message, origin));
  }

  // Starting a thread from a message: a public one, or an announcement
  // thread in an announcement channel, with the message's id. Its first
  // message points back at the message, which gains it, and its channel
  // hears of it if the message wasn't among its ten newest.
  if (method === "POST" && (m = path.match(/^\/channels\/(\d+)\/messages\/(\d+)\/threads$/))) {
    const parent = m[1]!;
    const id = m[2]!;
    if (!messages.has(parent) || privates.has(parent) || threads.has(parent)) return notFound("Unknown Channel", 10003);
    const original = byId.get(id);
    if (!original || original.channel !== parent) return notFound("Unknown Message", 10008);
    const body: any = await req.json();
    threadCreates.push({ channel: parent, message: id, ...body });
    const invalid = threadNameError(body.name);
    if (invalid) return invalid;
    if (threads.has(id)) return json({ message: "A thread has already been created for this message", code: 160004 }, 400);
    const now = Date.now();
    const thread = makeThread(id, body.name.trim(), users.alice, now, [ALICE], { parent, autoArchive: body.auto_archive_duration ?? 4320 });
    post(thread.id, users.alice, "", now, { type: 21, starter: id });
    announceThread(thread);
    dispatch("MESSAGE_UPDATE", dispatched(original, origin));
    if (!messages.get(parent)!.slice(-10).includes(original)) noticeThread(thread, origin);
    return json(wireThread(thread), 201);
  }

  // Posting in #ideas, as Discord's client does with use_nested_fields:
  // a title, at most five of its tags, the moderated one only for those
  // who manage threads (not Alice), one when the forum requires it, and a
  // first message of text, uploaded files or both, whose id is the post's.
  // THREAD_CREATE and THREAD_MEMBERS_UPDATE come, then the message; the
  // answer is the post with its message.
  if (method === "POST" && path === `/channels/${FORUM}/threads`) {
    const body: any = await req.json();
    threadCreates.push({ channel: FORUM, ...body });
    const invalid = threadNameError(body.name);
    if (invalid) return invalid;
    const tags: string[] = body.applied_tags ?? [];
    const known = FORUM_TAGS.filter((tag) => !tag.moderated).map((tag) => tag.id);
    if (tags.length > 5 || tags.some((tag) => !known.includes(tag))) {
      return json({ message: "Invalid Form Body", code: 50035, errors: { applied_tags: { _errors: [{ code: "INVALID_TAG", message: "Invalid tag" }] } } }, 400);
    }
    if (forumRequiresTag && tags.length === 0) {
      return json({ message: "A tag is required to create a forum post in this channel", code: 40067 }, 400);
    }
    const content = String(body.message?.content ?? "");
    if (!content.trim() && !body.message?.attachments?.length) {
      return json({ message: "Cannot send an empty message", code: 50006 }, 400);
    }
    const now = Date.now();
    const id = nextId(now);
    const files = takeUploads(body.message?.attachments, id);
    if (!files) return json({ message: "Invalid Form Body", code: 50035 }, 400);
    const thread = makePost(body.name.trim(), users.alice, now, content, {
      tags, autoArchive: body.auto_archive_duration ?? 4320,
    }, id);
    const first = byId.get(thread.id)!;
    first.files.push(...files);
    announceThread(thread);
    dispatch("MESSAGE_CREATE", dispatched(first, origin));
    return json({ ...(wireThread(thread) as Record<string, unknown>), message: wireMessage(first, origin) }, 201);
  }

  // Starting a thread without a message: public or private in a text
  // channel, as `type` says. A public one's channel hears of it.
  if (method === "POST" && (m = path.match(/^\/channels\/(\d+)\/threads$/))) {
    const parent = m[1]!;
    if (!messages.has(parent) || privates.has(parent) || threads.has(parent)) return notFound("Unknown Channel", 10003);
    const body: any = await req.json();
    threadCreates.push({ channel: parent, ...body });
    const invalid = threadNameError(body.name);
    if (invalid) return invalid;
    if (body.type !== 11 && body.type !== 12) {
      return json({ message: "Invalid Form Body", code: 50035, errors: { type: { _errors: [{ code: "BASE_TYPE_CHOICES", message: "Value must be one of {11, 12}." }] } } }, 400);
    }
    const now = Date.now();
    const thread = makeThread(nextId(now), body.name.trim(), users.alice, now, [ALICE], { parent, type: body.type, autoArchive: body.auto_archive_duration ?? 4320 });
    announceThread(thread);
    if (thread.type !== 12) noticeThread(thread, origin);
    return json(wireThread(thread), 201);
  }

  // A channel's threads that Alice may see, as Discord's client lists them:
  // `archived` picks a kind, `name` finds them by the words of their names,
  // the newest message first, `limit` from the `offset`th. The first search
  // of each channel answers 202, as Discord's does while it indexes it.
  // Alice's notifications in a thread she's in: `flags` (all but
  // HAS_INTERACTED), `muted` and `mute_config`, answered with her thread
  // member and THREAD_MEMBER_UPDATE, as Discord does.
  if (method === "PATCH" && (m = path.match(/^\/channels\/(\d+)\/thread-members\/@me\/settings$/))) {
    const thread = threads.get(m[1]!);
    if (!thread || !visibleThread(thread)) return notFound("Unknown Channel", 10003);
    if (!thread.members.has(ALICE)) return notFound("Unknown Member", 10007);
    const body: any = await req.json().catch(() => ({}));
    threadSettings.push({ thread: thread.id, ...body });
    if (typeof body.flags === "number") thread.aliceFlags = ((thread.aliceFlags ?? 1) & 1) | (body.flags & ~1);
    if (typeof body.muted === "boolean") thread.aliceMuted = body.muted;
    if ("mute_config" in body) thread.aliceMuteConfig = body.mute_config;
    const own = wireThreadMember(thread);
    dispatch("THREAD_MEMBER_UPDATE", { ...own, guild_id: GUILD });
    return json(own);
  }
  if ((m = path.match(/^\/channels\/(\d+)\/thread-members\/@me$/)) && ["POST", "PUT", "DELETE"].includes(method)) {
    const thread = threads.get(m[1]!);
    if (!thread || !visibleThread(thread)) return notFound("Unknown Channel", 10003);
    if (thread.archived) return json({ message: "Thread is archived", code: 50083 }, 400);
    threadMemberRequests.push(`${method} ${url.searchParams.get("location")}`);
    if (method === "DELETE") leaveThread(thread);
    else joinThread(thread);
    return empty();
  }
  if (method === "GET" && (m = path.match(/^\/channels\/(\d+)\/threads\/search$/))) {
    const parent = m[1]!;
    if (!messages.has(parent) || privates.has(parent) || threads.has(parent)) return notFound("Unknown Channel", 10003);
    threadSearches.push(url.search.slice(1));
    if (!indexed.has(`threads:${parent}`)) {
      indexed.add(`threads:${parent}`);
      return json({ message: "Index not yet available. Try again later", code: 110000, documents_indexed: 0, retry_after: 0 }, 202);
    }
    const archived = url.searchParams.get("archived");
    const words = (url.searchParams.get("name") ?? "").toLowerCase().split(/\s+/).filter(Boolean);
    const limit = Math.min(25, Math.max(1, Number(url.searchParams.get("limit") ?? 25)));
    const offset = Number(url.searchParams.get("offset") ?? 0);
    const found = [...threads.values()]
      .filter((thread) => thread.parent === parent && visibleThread(thread))
      .filter((thread) => archived === null || thread.archived === (archived === "true"))
      .filter((thread) => words.every((word) => thread.name.toLowerCase().includes(word)))
      .sort((a, b) => (threadActivity(b) > threadActivity(a) ? 1 : -1));
    const page = found.slice(offset, offset + limit);
    return json({
      threads: page.map((thread) => {
        const { member: _member, ...wire } = wireThread(thread) as Record<string, unknown>;
        return wire;
      }),
      members: page.filter((thread) => thread.members.has(ALICE)).map(wireThreadMember),
      has_more: offset + limit < found.length,
      total_results: found.length,
      // A forum post's first message, which has its id.
      first_messages: page
        .map((thread) => messages.get(thread.id)!.find((message) => message.id === thread.id))
        .filter((message) => message !== undefined)
        .map((message) => ({ ...wireMessage(message, origin), guild_id: GUILD })),
      most_recent_messages: page
        .map((thread) => messages.get(thread.id)!.at(-1))
        .filter((message) => message !== undefined)
        .map((message) => ({ ...wireMessage(message, origin), guild_id: GUILD })),
    });
  }

  // A forum's posts' first and newest messages, and who started them, as
  // Discord's client asks for its cards: at most ten.
  if (method === "POST" && (m = path.match(/^\/channels\/(\d+)\/post-data$/))) {
    const forum = m[1]!;
    if (forum !== FORUM) return notFound("Unknown Channel", 10003);
    const body = await req.json() as { thread_ids?: unknown };
    const ids = Array.isArray(body.thread_ids) ? body.thread_ids.filter((id): id is string => typeof id === "string") : [];
    if (!ids.length || ids.length > 10) {
      return json({ message: "Invalid Form Body", code: 50035, errors: { thread_ids: { _errors: [{ code: "BASE_TYPE_BAD_LENGTH", message: "Must be between 1 and 10 in length." }] } } }, 400);
    }
    postDataRequests.push(ids);
    const answer: Record<string, unknown> = {};
    for (const id of ids) {
      const thread = threads.get(id);
      if (!thread || thread.parent !== forum || !visibleThread(thread)) continue;
      const list = messages.get(id)!;
      const first = list.find((message) => message.id === id);
      const wire = (message: Message | undefined) => (message ? { ...wireMessage(message, origin), guild_id: GUILD } : null);
      answer[id] = { first_message: wire(first), most_recent_message: wire(list.at(-1)), owner: { ...member(thread.owner), guild_id: GUILD } };
    }
    return json({ threads: answer });
  }

  // A server's messages, in the channels `channel_id` names or in all of
  // them, found by their text; the first search of each server answers 202,
  // as Discord's does while it indexes it.
  if (method === "GET" && (m = path.match(/^\/guilds\/(\d+)\/messages\/search$/))) {
    const guild = m[1]!;
    const channels = [...messages.keys()].filter((id) => !privates.has(id) && guildOf(id).guild_id === guild);
    if (!channels.length) return notFound("Unknown Guild", 10004);
    const asked = url.searchParams.getAll("channel_id");
    if (asked.some((id) => !channels.includes(id))) return notFound("Unknown Channel", 10003);
    searches.push(url.search.slice(1));
    if (!indexed.has(guild)) {
      indexed.add(guild);
      return stillIndexing();
    }
    const found = (asked.length ? asked : channels)
      .flatMap((id) => messages.get(id)!)
      .filter((message) => message.type === 0 || message.type === 19)
      .filter(searchFilter(url))
      .sort((a, b) => (BigInt(b.id) > BigInt(a.id) ? 1 : -1));
    return searchPage(url, found, (message) => ({ ...wireMessage(message, origin), guild_id: guild }));
  }

  // Each message request's latest message, for the requests list: 1 to 25
  // channel_ids, repeated. A channel that isn't a request is left out.
  if (method === "GET" && path === "/users/@me/message-requests/supplemental-data") {
    const asked = url.searchParams.getAll("channel_ids");
    if (asked.length < 1 || asked.length > 25) return json({ message: "Invalid Form Body", code: 50035 }, 400);
    return json(
      asked.flatMap((id) => {
        const last = privates.get(id)?.request ? messages.get(id)?.at(-1) : undefined;
        return last ? [{ channel_id: id, message_preview: wireMessage(last, origin) }] : [];
      }),
    );
  }

  // Accepting a message request makes it a DM; ignoring it closes the DM.
  if ((m = path.match(/^\/channels\/(\d+)\/recipients\/@me$/))) {
    const id = m[1]!;
    const channel = privates.get(id);
    if (!channel?.request) return notFound("Unknown Channel", 10003);
    if (method === "PUT") {
      const body: any = await req.json();
      if (body.consent_status !== 2) return json({ message: "Invalid Form Body", code: 50035 }, 400);
      channel.request = false;
      channel.spam = false;
      const wire = wirePrivate(id, channel, "objects");
      dispatch("CHANNEL_UPDATE", wire);
      return json(wire);
    }
    if (method === "DELETE") {
      privates.delete(id);
      const wire = { ...wirePrivate(id, channel, "objects"), is_message_request: false };
      const last = messages.get(id)!.at(-1)!.id;
      readStates.set(id, { last, mentions: 0 });
      dispatch("CHANNEL_UPDATE", wire);
      dispatch("MESSAGE_ACK", { channel_id: id, message_id: last, version: 1, mention_count: 0 });
      dispatch("CHANNEL_DELETE", wire);
      return json(wire);
    }
  }

  if (method === "POST" && (m = path.match(/^\/channels\/(\d+)\/typing$/))) {
    return messages.has(m[1]!) ? empty() : notFound("Unknown Channel", 10003);
  }

  // Signing out ends the session; the fake counts them.
  if (method === "POST" && path === "/auth/logout") {
    logouts++;
    return empty();
  }

  // Alice's settings: BACKCORD changes the status, the custom status, the
  // soundboard's volume or the join sounds, which every session hears of.
  // Each top-level field sent replaces hers whole, as on Discord.
  if (method === "GET" && path === "/content-inventory/users/@me") {
    feedFetches.push(url.searchParams.get("refresh_token"));
    return json({
      request_id: "fake-feed",
      refresh_token: "fake-feed-token",
      wait_ms_until_next_fetch: 300_000,
      entries: env ? [] : feedEntries(url.origin).map((content) => ({ content })),
    });
  }
  if (method === "GET" && path === "/users/@me/settings-proto/1") {
    settingsReads++;
    return json({ settings });
  }
  if (method === "PATCH" && path === "/users/@me/settings-proto/1") {
    const body: any = await req.json().catch(() => ({}));
    if (typeof body.settings !== "string") return json({ message: "Invalid Form Body", code: 50035 }, 400);
    settings = mergeSettings(settings, body.settings);
    dispatch("USER_SETTINGS_PROTO_UPDATE", { settings: { type: 1, proto: body.settings }, partial: true });
    return json({ settings });
  }

  // The second settings: favourite GIFs and sounds.
  if (method === "GET" && path === "/users/@me/settings-proto/2") {
    return json({ settings: frecencySettings ??= favoriteGifs(origin) });
  }
  if (method === "PATCH" && path === "/users/@me/settings-proto/2") {
    const body: any = await req.json().catch(() => ({}));
    if (typeof body.settings !== "string") return json({ message: "Invalid Form Body", code: 50035 }, 400);
    // Each field the PATCH carries takes the place of the one kept; the rest
    // stay, as a save of the favourite emoji leaves the GIFs.
    frecencySettings = mergeProto(frecencySettings ??= favoriteGifs(origin), body.settings);
    dispatch("USER_SETTINGS_PROTO_UPDATE", { settings: { type: 2, proto: body.settings }, partial: true });
    return json({ settings: frecencySettings });
  }

  // The GIF picker's searches.
  if (method === "GET" && path === "/gifs/trending") {
    return json({
      // An env's own favourites stand behind the terms, for demos.
      categories: gifCategories.map((name, i) => {
        const favorite = envFavorites?.length ? i % envFavorites.length : -1;
        const src = favorite < 0
          ? wireGif(gifsFor(name)[0]!, origin).src
          : `${origin}/_favorites/${favorite}.${envFavorites![favorite]!.extension}`;
        return { name, src };
      }),
      gifs: [envFavorites?.length
        ? {
          ...wireGif(gifCatalog[5]!, origin),
          src: `${origin}/_favorites/${envFavorites.length - 1}.${envFavorites.at(-1)!.extension}`,
        }
        : wireGif(gifCatalog[5]!, origin)],
    });
  }
  if (method === "GET" && path === "/gifs/trending-gifs") {
    return json(gifCatalog.map((gif) => wireGif(gif, origin)));
  }
  if (method === "GET" && path === "/gifs/search") {
    return json(gifsFor(url.searchParams.get("q") ?? "").map((gif) => wireGif(gif, origin)));
  }
  if (method === "GET" && path === "/gifs/suggest") {
    const q = (url.searchParams.get("q") ?? "").toLowerCase();
    const limit = Number(url.searchParams.get("limit") ?? 20);
    const terms = [...new Set(gifCatalog.flatMap((gif) => gif.terms))];
    return json(terms.filter((term) => term !== q).slice(0, limit));
  }
  if (method === "POST" && path === "/gifs/select") {
    const body: any = await req.json().catch(() => ({}));
    gifSelects.push({ id: String(body.id), q: String(body.q ?? "") });
    return new Response(null, { status: 204 });
  }

  // Friend requests: sending one, or accepting one, from where Discord's
  // client does it, which it says in X-Context-Properties.
  const where = () => {
    try {
      return JSON.parse(atob(req.headers.get("x-context-properties") ?? "")).location as string | undefined;
    } catch {
      return undefined;
    }
  };
  const befriend = (user: User, type: number) => {
    relationships.set(user.id, type);
    dispatch("RELATIONSHIP_ADD", {
      id: user.id, type, user: wireUser(user), nickname: null, since: new Date().toISOString(), should_notify: type === 3,
    });
  };
  // Sends Alice's request, or accepts theirs; Dave accepts hers a moment later.
  const request = (user: User) => {
    const before = relationships.get(user.id);
    if (before === 1 || before === 4) return;
    befriend(user, before === 3 ? 1 : 4);
    if (before !== 3 && user.id === users.dave.id) {
      setTimeout(() => relationships.get(user.id) === 4 && befriend(user, 1), FRIEND_ACCEPT_MS);
    }
  };
  // Applications' public objects, as the client asks for activities' icons.
  if (method === "GET" && path === "/applications/public") {
    return json(url.searchParams.getAll("application_ids").flatMap((id) => applications[id] ?? []));
  }
  if (method === "POST" && path === "/users/@me/relationships") {
    if (where() !== "Add Friend") return json({ message: "Invalid Form Body", code: 50035 }, 400);
    const body: any = await req.json().catch(() => ({}));
    const user = [...userById.values()].find((user) => user.username === body.username && user.id !== ALICE);
    if (!user) return json({ message: "Unknown User", code: 80004 }, 400);
    if (relationships.get(user.id) === 1) return json({ message: "You're already friends with that user.", code: 80007 }, 400);
    if (user.id === strangers.frank!.id) return json({ message: "Friend request failed", code: 80000 }, 400);
    request(user);
    return empty();
  }
  if ((m = path.match(/^\/users\/@me\/relationships\/(\d+)$/)) && (method === "PUT" || method === "DELETE")) {
    const id = m[1]!;
    const user = userById.get(id);
    if (!user || id === ALICE) return notFound("Unknown User", 10013);
    const location = where();
    if (!location) return json({ message: "Invalid Form Body", code: 50035 }, 400);
    const before = relationships.get(id);
    if (method === "DELETE") {
      relationshipChanges.push({ method, user: id, type: null, location });
      if (before === undefined) return notFound("Unknown Relationship", 10011);
      relationships.delete(id);
      nicknames.delete(id);
      dispatch("RELATIONSHIP_REMOVE", { id, type: before, nickname: null });
      return empty();
    }
    const body: any = await req.json().catch(() => ({}));
    relationshipChanges.push({ method, user: id, type: typeof body.type === "number" ? body.type : null, location });
    if (body.type === 2) {
      nicknames.delete(id);
      befriend(user, 2);
      return empty();
    }
    // A stranger's request is accepted only with the confirmation the client
    // shows a warning for; without it Discord answers 80013.
    if (strangerRequests.has(id) && body.confirm_stranger_request !== true) {
      return json({ message: "You must confirm the friend request to add this user.", code: 80013 }, 400);
    }
    request(user);
    return empty();
  }
  if ((m = path.match(/^\/users\/@me\/relationships\/(\d+)\/ignore$/)) && (method === "PUT" || method === "DELETE")) {
    const id = m[1]!;
    if (!userById.get(id) || id === ALICE) return notFound("Unknown User", 10013);
    if (method === "PUT") ignored.add(id);
    else ignored.delete(id);
    dispatch("RELATIONSHIP_UPDATE", wireRelationship(id, relationships.get(id) ?? 0));
    return empty();
  }
  if (method === "PATCH" && (m = path.match(/^\/users\/@me\/relationships\/(\d+)$/))) {
    const id = m[1]!;
    if (relationships.get(id) !== 1) return json({ message: "Invalid Form Body", code: 50035 }, 400);
    const body: any = await req.json().catch(() => ({}));
    if (typeof body.nickname === "string" && body.nickname.length > 32) {
      return json({ message: "Invalid Form Body", code: 50035 }, 400);
    }
    if (body.nickname) nicknames.set(id, body.nickname);
    else nicknames.delete(id);
    dispatch("RELATIONSHIP_UPDATE", wireRelationship(id, 1));
    return empty();
  }

  // Alice's notes on people: Discord answers 404 for someone she has none on.
  if ((m = path.match(/^\/users\/@me\/notes\/(\d+)$/))) {
    const id = m[1]!;
    if (method === "GET") {
      noteReads += 1;
      const note = notes.get(id);
      if (note === undefined) return notFound("Unknown User", 10013);
      return json({ note, note_user_id: id, user_id: ALICE });
    }
    if (method === "PUT") {
      const body: any = await req.json().catch(() => ({}));
      if (typeof body.note === "string" && body.note.length > 256) {
        return json({ message: "Invalid Form Body", code: 50035 }, 400);
      }
      if (body.note) notes.set(id, body.note);
      else notes.delete(id);
      dispatch("USER_NOTE_UPDATE", { id, note: body.note ?? "" });
      return empty();
    }
  }

  // "Server"'s channels and categories, which Crew, and so Alice, may
  // manage: making one, reading, changing and deleting it, as Discord does.
  if (method === "POST" && path === `/guilds/${GUILD}/channels`) {
    const body: any = await req.json().catch(() => ({}));
    const type = body.type ?? 0;
    const known = guildChannels();
    const parent = body.parent_id ?? null;
    // Announcement channels and stages are a Community server's alone.
    const community = serverSettings.features.includes("COMMUNITY");
    const tags = Array.isArray(body.available_tags) ? (body.available_tags as any[]) : [];
    const invalid =
      typeof body.name !== "string" || body.name.length < 1 || body.name.length > 100 ||
      ![0, 2, 4, 15, ...(community ? [5, 13] : [])].includes(type) ||
      tags.length > 20 || tags.some((tag) => typeof tag?.name !== "string" || tag.name.length < 1 || tag.name.length > 50) ||
      (parent !== null && (type === 4 || !known.some((channel) => channel.id === parent && channel.type === 4))) ||
      (body.topic != null && String(body.topic).length > 4096) ||
      (body.rate_limit_per_user != null && !(body.rate_limit_per_user >= 0 && body.rate_limit_per_user <= 21600)) ||
      (body.default_auto_archive_duration != null && ![60, 1440, 4320, 10080].includes(body.default_auto_archive_duration));
    if (invalid) return json({ message: "Invalid Form Body", code: 50035 }, 400);
    // Only the permissions Alice holds in the server may be set.
    const overwrites = (Array.isArray(body.permission_overwrites) ? body.permission_overwrites : []).map((overwrite: any) => overwriteOf(overwrite)) as Overwrite[];
    const held = serverPermissions(ALICE);
    if (overwrites.some((overwrite) => ((BigInt(overwrite.allow) | BigInt(overwrite.deny)) & ~held) !== 0n)) {
      return json({ message: "Missing Permissions", code: 50013 }, 403);
    }
    const id = nextId(Date.now());
    // Discord makes text channel names lower case, with dashes for spaces.
    const name = [0, 5, 15].includes(type) ? body.name.trim().toLowerCase().replace(/\s+/g, "-") : body.name.trim();
    const siblings = known.filter((channel) => channel.parent_id === parent && (channel.type === 4) === (type === 4));
    const channel = guildChannel(id, name, type, body.position ?? siblings.length, parent);
    channel.permission_overwrites = overwrites;
    // A forum starts with what the body gives it: a copy, with its source's.
    if (type === 15) {
      Object.assign(channel, {
        flags: 0, topic: body.topic ?? null, last_message_id: null,
        available_tags: tags.map((tag) => ({
          id: nextId(Date.now()), name: tag.name, moderated: !!tag.moderated,
          emoji_id: tag.emoji_id ?? null, emoji_name: tag.emoji_name ?? null,
        })),
        default_reaction_emoji: body.default_reaction_emoji ?? null,
        default_sort_order: body.default_sort_order ?? null, default_forum_layout: body.default_forum_layout ?? 0,
      });
    }
    if (type === 0 || type === 5) {
      messages.set(id, []);
      Object.assign(channel, { topic: body.topic ?? null, nsfw: body.nsfw === true, rate_limit_per_user: body.rate_limit_per_user ?? 0 });
      if (body.default_auto_archive_duration != null) (channel as any).default_auto_archive_duration = body.default_auto_archive_duration;
    }
    madeChannels.set(id, channel);
    dispatch("CHANNEL_CREATE", channel);
    return json(channel, 201);
  }
  // The voice regions "Server"'s voice channels may be set to.
  if (method === "GET" && path === `/guilds/${GUILD}/regions`) return json(VOICE_REGIONS);
  // Dragging channels and categories in the channel list moves them, each
  // `{id, position, parent_id?, lock_permissions?}`, with CHANNEL_UPDATE
  // for each one that changed. Locking a channel's permissions gives it
  // its new category's overwrites.
  if (method === "PATCH" && path === `/guilds/${GUILD}/channels`) {
    const body: any = await req.json().catch(() => null);
    const known = guildChannels();
    const valid = Array.isArray(body) && body.every((entry: any) => {
      const channel = known.find((channel) => channel.id === entry?.id);
      const parent = entry?.parent_id;
      return channel !== undefined && (entry.position === undefined || Number.isInteger(entry.position)) &&
        (parent === undefined || parent === null ||
          (channel.type !== 4 && known.some((other) => other.id === parent && other.type === 4)));
    });
    if (!valid) return json({ message: "Invalid Form Body", code: 50035 }, 400);
    const manageChannels = 1n << 4n;
    if ((serverPermissions(ALICE) & manageChannels) === 0n) return json({ message: "Missing Permissions", code: 50013 }, 403);
    channelMoves.push(body);
    for (const entry of body) {
      const before = known.find((channel) => channel.id === entry.id)!;
      const edit: Partial<GuildChannel> = { ...channelEdits.get(entry.id) };
      if (entry.position !== undefined) edit.position = entry.position;
      if (entry.parent_id !== undefined) edit.parent_id = entry.parent_id;
      const parent = known.find((channel) => channel.id === (edit.parent_id ?? before.parent_id));
      if (entry.lock_permissions === true && parent) edit.permission_overwrites = parent.permission_overwrites;
      channelEdits.set(entry.id, edit);
      const after = guildChannels().find((channel) => channel.id === entry.id)!;
      if (JSON.stringify(after) !== JSON.stringify(before)) dispatch("CHANNEL_UPDATE", after);
    }
    return empty();
  }
  if (method === "GET" && (m = path.match(/^\/channels\/(\d+)$/)) && closedDms.has(m[1]!)) {
    return json(wirePrivate(m[1]!, closedDms.get(m[1]!)!, "objects"));
  }
  if (method === "GET" && (m = path.match(/^\/channels\/(\d+)$/)) && threads.has(m[1]!)) {
    return json(wireThread(threads.get(m[1]!)!));
  }
  // Closing, opening, locking and unlocking a thread, as its menu does.
  if (method === "PATCH" && (m = path.match(/^\/channels\/(\d+)$/)) && threads.has(m[1]!)) {
    const thread = threads.get(m[1]!)!;
    const body = (await req.json().catch(() => ({}))) as { archived?: boolean; locked?: boolean };
    threadStates.push({ thread: thread.id, ...body });
    if (typeof body.locked === "boolean") thread.locked = body.locked;
    if (typeof body.archived === "boolean" && body.archived !== thread.archived) {
      thread.archived = body.archived;
      thread.archiveChanged = Date.now();
    }
    dispatch("THREAD_UPDATE", wireThread(thread));
    return json(wireThread(thread));
  }
  const envServer = (m = path.match(/^\/channels\/(\d+)$/)) ? world?.channelGuild.get(m[1]!) : undefined;
  if (method === "GET" && envServer) return json(envGuild(envServer).channels.find((channel) => channel.id === m![1]));
  // A channel's overwrites, one at a time, as Channel Permissions saves them.
  if ((m = path.match(/^\/channels\/(\d+)\/permissions\/(\d+)$/)) && guildChannels().some((channel) => channel.id === m![1])) {
    const [id, target] = [m[1]!, m[2]!];
    const refused = () => json({ message: "Missing Permissions", code: 50013 }, 403);
    const channel = () => guildChannels().find((known) => known.id === id)!;
    const others = (channel().permission_overwrites as Overwrite[]).filter((known) => known.id !== target);
    let overwrites: Overwrite[];
    if (method === "PUT") {
      const overwrite = overwriteOf(await req.json().catch(() => ({})), target);
      if (!mayOverwrite(channel(), [overwrite])) return refused();
      overwrites = [...others, overwrite];
    } else if (method === "DELETE") {
      if (!mayOverwrite(channel(), [])) return refused();
      overwrites = others;
    } else {
      return notFound("404: Not Found", 0);
    }
    channelEdits.set(id, { ...channelEdits.get(id), permission_overwrites: overwrites });
    dispatch("CHANNEL_UPDATE", channel());
    return empty();
  }
  if ((m = path.match(/^\/channels\/(\d+)$/)) && guildChannels().some((channel) => channel.id === m![1])) {
    const id = m[1]!;
    const channel = () => guildChannels().find((known) => known.id === id)!;
    if (method === "GET") return json(channel());
    if (method === "PATCH") {
      const body: any = await req.json().catch(() => ({}));
      const before = channel();
      if (("name" in body && (typeof body.name !== "string" || body.name.length < 1 || body.name.length > 100)) ||
        (body.topic != null && String(body.topic).length > 4096) ||
        (body.rate_limit_per_user != null && !(body.rate_limit_per_user >= 0 && body.rate_limit_per_user <= 21600)) ||
        (body.default_auto_archive_duration != null && ![60, 1440, 4320, 10080].includes(body.default_auto_archive_duration))) {
        return json({ message: "Invalid Form Body", code: 50035 }, 400);
      }
      const edit: Partial<GuildChannel> = { ...channelEdits.get(id) };
      // Sync Now sends the category's overwrites whole.
      if (Array.isArray(body.permission_overwrites)) {
        const overwrites = body.permission_overwrites.map((overwrite: any) => overwriteOf(overwrite));
        if (!mayOverwrite(before, overwrites)) return json({ message: "Missing Permissions", code: 50013 }, 403);
        edit.permission_overwrites = overwrites;
      }
      if ("name" in body) edit.name = before.type === 0 ? body.name.trim().toLowerCase().replace(/\s+/g, "-") : body.name.trim();
      for (const key of ["position", "parent_id"] as const) if (key in body) (edit as any)[key] = body[key];
      if (before.type === 0 || before.type === 5) {
        for (const key of ["topic", "nsfw", "rate_limit_per_user", "default_auto_archive_duration"] as const) if (key in body) (edit as any)[key] = body[key];
        // Announcement Channel turns a text channel into one, and back,
        // only in a server with announcement channels (a Community one).
        if ("type" in body) {
          if (![0, 5].includes(body.type) || !serverSettings.features.includes("COMMUNITY")) {
            return json({ message: "Invalid Form Body", code: 50035 }, 400);
          }
          (edit as any).type = body.type;
        }
      }
      // A voice channel's settings, within what Discord takes: a bitrate
      // up to the server's boosts' limit, a user limit up to 99, a region
      // of /guilds/{id}/regions or null for Automatic, and Auto (1) or
      // 720p (2) video.
      if (before.type === 2) {
        const most = [96000, 128000, 256000, 384000][Math.min(serverSettings.premium_tier, 3)]!;
        if ((body.bitrate != null && !(body.bitrate >= 8000 && body.bitrate <= most)) ||
          (body.user_limit != null && !(body.user_limit >= 0 && body.user_limit <= 99)) ||
          ("rtc_region" in body && body.rtc_region !== null && !VOICE_REGIONS.some((region) => region.id === body.rtc_region)) ||
          (body.video_quality_mode != null && ![1, 2].includes(body.video_quality_mode))) {
          return json({ message: "Invalid Form Body", code: 50035 }, 400);
        }
        for (const key of ["bitrate", "user_limit", "rtc_region", "video_quality_mode"] as const) {
          if (key in body) (edit as any)[key] = body[key];
        }
      }
      // What a forum chooses for its posts, and its guidelines and flags.
      if (before.type === 15) {
        const reaction = body.default_reaction_emoji;
        if ((body.default_sort_order != null && ![0, 1].includes(body.default_sort_order)) ||
          (body.default_forum_layout != null && ![0, 1, 2].includes(body.default_forum_layout)) ||
          (body.default_thread_rate_limit_per_user != null &&
            !(body.default_thread_rate_limit_per_user >= 0 && body.default_thread_rate_limit_per_user <= 21600)) ||
          (reaction != null && (reaction.emoji_id != null) === (reaction.emoji_name != null))) {
          return json({ message: "Invalid Form Body", code: 50035 }, 400);
        }
        for (const key of ["topic", "nsfw", "rate_limit_per_user", "default_auto_archive_duration", "flags",
          "default_reaction_emoji", "default_sort_order", "default_forum_layout", "default_thread_rate_limit_per_user"] as const) {
          if (key in body) (edit as any)[key] = body[key];
        }
      }
      // A forum's tags go whole: those left out are deleted, a new one gets
      // an id, and at most one of its emoji fields is set.
      if (before.type === 15 && Array.isArray(body.available_tags)) {
        const tags = body.available_tags as any[];
        if (tags.length > 20 || tags.some((tag) => typeof tag.name !== "string" || tag.name.length < 1 || tag.name.length > 50 ||
          (tag.emoji_id != null && tag.emoji_name != null))) {
          return json({ message: "Invalid Form Body", code: 50035 }, 400);
        }
        forumTagEdits.push(tags);
        (edit as any).available_tags = tags.map((tag) => ({
          id: tag.id ?? nextId(Date.now()), name: tag.name, moderated: !!tag.moderated,
          emoji_id: tag.emoji_id ?? null, emoji_name: tag.emoji_name ?? null,
        }));
      }
      channelEdits.set(id, edit);
      dispatch("CHANNEL_UPDATE", channel());
      return json(channel());
    }
    if (method === "DELETE") {
      const gone = channel();
      deletedChannels.add(id);
      // A category's channels stay, outside any category.
      if (gone.type === 4) {
        for (const child of guildChannels().filter((known) => known.parent_id === id)) {
          channelEdits.set(child.id, { ...channelEdits.get(child.id), parent_id: null });
          dispatch("CHANNEL_UPDATE", { ...child, parent_id: null });
        }
      }
      dispatch("CHANNEL_DELETE", gone);
      return json(gone);
    }
  }

  // Leaving "Server", which Bob owns, as a member rather than lurking.
  if (method === "DELETE" && path === `/users/@me/guilds/${GUILD}`) {
    if (leftServer) return json({ message: "Unknown Guild", code: 10004 }, 404);
    leftServer = true;
    dispatch("GUILD_DELETE", { id: GUILD });
    dispatch("GUILD_MEMBER_REMOVE", { guild_id: GUILD, user: wireUser(users.alice) });
    return new Response(null, { status: 204 });
  }

  // Clean Up Inactive Group DMs: leaving up to 1000 groups at once, telling
  // nobody, each with its CHANNEL_DELETE.
  if (method === "POST" && path === "/users/@me/channels/bulk-leave") {
    const body: any = await req.json().catch(() => ({}));
    const ids: unknown = body.channel_ids;
    if (!Array.isArray(ids) || ids.length < 1 || ids.length > 1000 || ids.some((id) => typeof id !== "string")) {
      return json({ message: "Invalid Form Body", code: 50035 }, 400);
    }
    if (ids.some((id) => privates.get(id)?.type !== 3)) return notFound("Unknown Channel", 10003);
    for (const id of ids as string[]) {
      groupLeaves.push({ channel: id, silent: "bulk" });
      const wire = wirePrivate(id, privates.get(id)!, "objects");
      privates.delete(id);
      dispatch("CHANNEL_DELETE", wire);
    }
    return new Response(null, { status: 204 });
  }

  // Closing a DM takes it out of her list until either of them writes;
  // leaving a group takes her out of it.
  if (method === "DELETE" && (m = path.match(/^\/channels\/(\d+)$/))) {
    const dm = privates.get(m[1]!);
    if (!dm) return notFound("Unknown Channel", 10003);
    if (dm.type === 3) groupLeaves.push({ channel: m[1]!, silent: url.searchParams.get("silent") });
    privates.delete(m[1]!);
    if (dm.type === 1) closedDms.set(m[1]!, dm);
    const wire = wirePrivate(m[1]!, dm, "objects");
    dispatch("CHANNEL_DELETE", wire);
    return json(wire);
  }

  // Alice's notification settings for a server or her DMs: what the body
  // gives changes, and the rest stays. Channels' overrides come by id.
  const knownGuild = (guild: string) => guild === GUILD || fillers.some((filler) => filler.id === guild) || !!world?.byId.has(guild);
  const changeGuildSettings = (guild: string, body: any) => {
    const settings = settingsOf(guild);
    for (const key of ["muted", "message_notifications", "suppress_everyone", "suppress_roles", "hide_muted_channels", "flags", "mobile_push", "mute_scheduled_events", "notify_highlights"] as const) {
      if (key in body) (settings as any)[key] = body[key];
    }
    if ("mute_config" in body) settings.mute_config = body.mute_config;
    if (!settings.muted) settings.mute_config = null;
    for (const [channel, change] of Object.entries<any>(body.channel_overrides ?? {})) {
      const override = settings.overrides.get(channel) ?? { muted: false, mute_config: null, message_notifications: 3, collapsed: false, flags: 0 };
      for (const key of ["muted", "mute_config", "message_notifications", "collapsed", "flags"] as const) {
        if (key in change) (override as any)[key] = change[key];
      }
      if (!override.muted) override.mute_config = null;
      settings.overrides.set(channel, override);
    }
    const wire = wireGuildSettings(guild);
    dispatch("USER_GUILD_SETTINGS_UPDATE", wire);
    return wire;
  };
  if (method === "PATCH" && (m = path.match(/^\/users\/@me\/guilds\/(\d+|@me)\/settings$/))) {
    const guild = m[1]!;
    if (guild !== "@me" && !knownGuild(guild)) return notFound("Unknown Guild", 10004);
    const body: any = await req.json().catch(() => ({}));
    return json(changeGuildSettings(guild, body));
  }
  // Several servers' at once, never her DMs': a list of each one's
  // settings, and an update for each.
  if (method === "PATCH" && path === "/users/@me/guilds/settings") {
    const body: any = await req.json().catch(() => ({}));
    const guilds = Object.entries<any>(body.guilds ?? {});
    if (guilds.length === 0 || guilds.some(([guild]) => !knownGuild(guild))) {
      return json({ message: "Invalid Form Body", code: 50035 }, 400);
    }
    return json(guilds.map(([guild, change]) => changeGuildSettings(guild, change)));
  }

  // Alice's main profile: her display name and avatar, then her bio,
  // pronouns, banner and banner colour; see "Server members" above.
  if (method === "PATCH" && path === "/users/@me") {
    const body: any = await req.json().catch(() => ({}));
    const alice: any = users.alice;
    if (typeof body.global_name === "string" && body.global_name.length > 32) return tooLong("global_name", 32);
    if (body.display_name_font_id != null && !nitro) return premiumRequired("display_name_font_id");
    // Her username, email and password, which take her password; see
    // "Account security".
    const guarded = ["username", "email", "new_password"].filter((field) => field in body);
    let token: string | null = null;
    if (guarded.length > 0) {
      if (body.password !== FAKE_PASSWORD) return fieldError("password", "PASSWORD_DOES_NOT_MATCH", "Password does not match.");
      if ("username" in body) {
        const username = String(body.username);
        if (!/^[a-z0-9_.]{2,32}$/.test(username)) return fieldError("username", "USERNAME_INVALID_CHARACTERS", "Username can only contain lowercase letters, numbers, periods and underscores.");
        const taken = [...Object.values(users), ...Object.values(strangers)].some((user) => user.username === username && user.id !== ALICE);
        if (taken) return fieldError("username", "USERNAME_ALREADY_TAKEN", "Username is unavailable. Try adding numbers, letters, underscores _ , or periods.");
        alice.username = username;
      }
      if ("email" in body) {
        if (!emailTokens.delete(String(body.email_token ?? ""))) return fieldError("email_token", "EMAIL_TOKEN_INVALID", "Verify your current email first.");
        if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(String(body.email))) return fieldError("email", "EMAIL_TYPE_INVALID_FORMAT", "Not a well formed email address.");
      }
      if ("new_password" in body) {
        const length = String(body.new_password).length;
        if (length < 8 || length > 72) return fieldError("new_password", "BASE_TYPE_BAD_LENGTH", "Must be between 8 and 72 in length.");
        // A new password ends every login; this request's carries on as a new one.
        authSessions = authSessions.filter((session) => session.id_hash === CURRENT_SESSION);
        token = newLogin();
      }
      accountChanges.push(Object.fromEntries(guarded.map((field) => [field, field === "new_password" ? true : body[field]])));
    }
    if ("avatar" in body && body.avatar !== null) {
      if (String(body.avatar).startsWith("data:image/gif") && !nitro) return premiumRequired("avatar");
      const kept = keepPicture(body.avatar);
      if ("error" in kept) return json({ message: "Invalid Form Body", code: 50035, errors: { avatar: { _errors: [{ code: "IMAGE_INVALID", message: kept.error }] } } }, 400);
      alice.avatar = kept.hash;
    } else if ("avatar" in body) {
      alice.avatar = null;
    } else if ("avatar_id" in body) {
      const recent = recentAvatars.find((avatar) => avatar.id === body.avatar_id);
      if (!recent) return notFound("Unknown Avatar", 10013);
      alice.avatar = recent.storage_hash;
    }
    if ("global_name" in body) alice.global_name = body.global_name || null;
    if ("display_name_font_id" in body) {
      alice.style = body.display_name_font_id == null
        ? undefined
        : { font: body.display_name_font_id, effect: body.display_name_effect_id ?? 1, colors: body.display_name_colors ?? [] };
    }
    if ("avatar_decoration_sku_id" in body) alice.decoration = body.avatar_decoration_sku_id ?? undefined;
    // Custom typing indicators take Nitro, as Discord's do; null resets.
    if ("typing_indicator_style" in body) {
      if (body.typing_indicator_style !== null && !nitro) return premiumRequired("typing_indicator_style");
      alice.typingStyle = body.typing_indicator_style ?? undefined;
    }
    if ("nameplate_sku_id" in body) {
      alice.nameplate = body.nameplate_sku_id == null
        ? undefined
        : { sku: String(body.nameplate_sku_id), palette: alice.nameplate?.palette ?? "sky" };
    }
    const wire = { ...wireUser(users.alice), premium_type: nitro ? 2 : 0 };
    dispatch("USER_UPDATE", wire);
    return json(token ? { ...wire, token } : wire);
  }
  if (method === "PUT" && path === "/users/@me/clan") {
    const body: any = await req.json().catch(() => ({}));
    const alice: any = users.alice;
    const guild = body.identity_guild_id;
    if (guild !== null && guild !== GUILD) return json({ message: "Unknown Guild", code: 10004 }, 404);
    alice.clan = guild === null
      ? null
      : { identity_guild_id: guild, identity_enabled: body.identity_enabled, tag: "CREW", badge: "crew" };
    const wire = { ...wireUser(users.alice), premium_type: nitro ? 2 : 0 };
    dispatch("USER_UPDATE", wire);
    return json(wire);
  }
  if (method === "PATCH" && path === "/users/@me/profile") {
    const body: any = await req.json().catch(() => ({}));
    if (typeof body.pronouns === "string" && body.pronouns.length > 40) return tooLong("pronouns", 40);
    if (typeof body.bio === "string" && body.bio.length > 300) return tooLong("bio", 300);
    if (body.banner && !nitro) return premiumRequired("banner");
    if (body.theme_colors && !nitro) return premiumRequired("theme_colors");
    if (body.profile_effect_id && !nitro) return premiumRequired("profile_effect_id");
    if ("theme_colors" in body) aliceProfile.theme_colors = body.theme_colors ?? null;
    if ("profile_effect_id" in body) (users.alice as User).effect = body.profile_effect_id ?? undefined;
    if ("profile_frame_sku_id" in body) aliceFrame = body.profile_frame_sku_id ?? null;
    if ("banner" in body) {
      const kept = body.banner === null ? { hash: null } : keepPicture(body.banner);
      if ("error" in kept) return json({ message: "Invalid Form Body", code: 50035, errors: { banner: { _errors: [{ code: "IMAGE_INVALID", message: kept.error }] } } }, 400);
      aliceProfile.banner = kept.hash;
    }
    if ("accent_color" in body) {
      const colour = body.accent_color;
      if (colour !== null && !(Number.isInteger(colour) && colour >= 0 && colour <= 0xffffff)) {
        return json({ message: "Invalid Form Body", code: 50035, errors: { accent_color: { _errors: [{ code: "NUMBER_TYPE_COERCE", message: "Value is not int." }] } } }, 400);
      }
      aliceProfile.accent_color = colour;
    }
    if (typeof body.pronouns === "string" || body.pronouns === null) aliceProfile.pronouns = body.pronouns ?? "";
    if (typeof body.bio === "string" || body.bio === null) aliceProfile.bio = body.bio ?? "";
    dispatch("USER_UPDATE", {
      ...wireUser(users.alice),
      banner: aliceProfile.banner,
      accent_color: aliceProfile.accent_color,
      premium_type: nitro ? 2 : 0,
    });
    return json(aliceProfile);
  }

  // Alice's own profile in "Server": banner, bio and pronouns, as the
  // per-server profile editor sends them; see "Server members" above.
  if (method === "PATCH" && (m = path.match(/^\/guilds\/(\d+)\/profile\/@me$/))) {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    const body: any = await req.json().catch(() => ({}));
    const profile = serverProfile(ALICE);
    if (typeof body.pronouns === "string" && body.pronouns.length > 40) return tooLong("pronouns", 40);
    if (typeof body.bio === "string" && body.bio.length > 300) return tooLong("bio", 300);
    if (body.bio && !nitro) return premiumRequired("bio");
    if (body.banner && !nitro) return premiumRequired("banner");
    let banner: string | null | undefined;
    if ("banner" in body) {
      const kept = body.banner === null ? { hash: null } : keepPicture(body.banner);
      if ("error" in kept) return json({ message: "Invalid Form Body", code: 50035, errors: { banner: { _errors: [{ code: "IMAGE_INVALID", message: kept.error }] } } }, 400);
      banner = kept.hash;
    }
    if (typeof body.pronouns === "string" || body.pronouns === null) profile.pronouns = body.pronouns ?? "";
    if (typeof body.bio === "string" || body.bio === null) profile.bio = body.bio ?? "";
    if (banner !== undefined) profile.banner = banner;
    return json(guildMemberProfile(ALICE));
  }

  // Bans in Server Settings: the list, its search, and lifting one; see
  // "Server members" above.
  if ((m = path.match(/^\/guilds\/(\d+)\/bans(?:\/(search|\d+))?$/)) && (method === "GET" || method === "DELETE")) {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    const refused = () => json({ message: "Missing Permissions", code: 50013 }, 403);
    const which = m[2];
    if (method === "DELETE" && which !== undefined && which !== "search") {
      if (!aliceMay(2)) return refused();
      const ban = bans.get(which);
      if (!ban) return notFound("Unknown Ban", 10026);
      bans.delete(which);
      logAudit(23, which);
      dispatch("GUILD_BAN_REMOVE", { guild_id: GUILD, user: ban.user });
      return empty();
    }
    if (method !== "GET" || (which !== undefined && which !== "search")) return notFound("Unknown Ban", 10026);
    if (!aliceMay(2) && !aliceMay(7)) return refused();
    const query = url.searchParams;
    const limit = Math.min(Number(query.get("limit") ?? 1000) || 1000, which === "search" ? 10 : 1000);
    const byId = (a: string, b: string) => (BigInt(a) < BigInt(b) ? -1 : BigInt(a) > BigInt(b) ? 1 : 0);
    let found = [...bans.values()].sort((a, b) => byId(a.user.id, b.user.id));
    if (which === "search") {
      const name = (query.get("query") ?? "").toLowerCase();
      const ids = query.getAll("user_ids");
      found = found.filter(({ user }) =>
        ids.includes(user.id) ||
        (name !== "" && (user.username.toLowerCase().startsWith(name) || (user.global_name ?? "").toLowerCase().startsWith(name))));
    } else {
      const after = query.get("after");
      if (after) found = found.filter(({ user }) => byId(user.id, after) > 0);
    }
    return json(found.slice(0, limit));
  }

  // AutoMod in Server Settings; see "AutoMod" above.
  if ((m = path.match(/^\/guilds\/(\d+)\/auto-moderation\/rules(?:\/(\d+))?$/))) {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    if (!aliceMay(5)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    const id = m[2];
    const invalid = (errors: Record<string, unknown>) => json({ message: "Invalid Form Body", code: 50035, errors }, 400);
    if (id === undefined && method === "GET") return json([...automodRules.values()]);
    if (id === undefined && method === "POST") {
      const body: any = await req.json().catch(() => ({}));
      automodSent.push({ method, rule: null, body });
      const rule: AutomodRule = {
        enabled: false, trigger_metadata: {}, exempt_roles: [], exempt_channels: [], ...body,
        id: snowflake(Date.now(), ++automodMade % 4096), guild_id: GUILD, creator_id: ALICE,
      };
      const problem = automodProblem(rule);
      if (problem) return invalid(problem);
      const same = [...automodRules.values()].filter((known) => known.trigger_type === rule.trigger_type).length;
      if (same >= AUTOMOD_LIMITS[rule.trigger_type]!) {
        return invalid({ trigger_type: { _errors: [{ code: "AUTO_MODERATION_MAX_RULES_OF_TYPE_EXCEEDED", message: "Maximum number of rules of this type reached" }] } });
      }
      automodRules.set(rule.id, rule);
      logAudit(140, rule.id);
      dispatch("AUTO_MODERATION_RULE_CREATE", rule);
      return json(rule);
    }
    const known = id === undefined ? undefined : automodRules.get(id);
    if (!known) return notFound("Unknown Auto Moderation Rule", 10066);
    if (method === "GET") return json(known);
    if (method === "PATCH") {
      const body: any = await req.json().catch(() => ({}));
      automodSent.push({ method, rule: known.id, body });
      const { trigger_type: _type, id: _id, guild_id: _guild, creator_id: _creator, ...change } = body;
      const rule: AutomodRule = { ...known, ...change };
      const problem = automodProblem(rule);
      if (problem) return invalid(problem);
      automodRules.set(known.id, rule);
      logAudit(141, known.id);
      dispatch("AUTO_MODERATION_RULE_UPDATE", rule);
      return json(rule);
    }
    if (method === "DELETE") {
      automodSent.push({ method, rule: known.id, body: null });
      automodRules.delete(known.id);
      logAudit(142, known.id);
      dispatch("AUTO_MODERATION_RULE_DELETE", known);
      return empty();
    }
    return notFound();
  }

  // Audit Log in Server Settings, newest first; see "auditEntries".
  if (method === "GET" && (m = path.match(/^\/guilds\/(\d+)\/audit-logs$/))) {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    if (!aliceMay(7)) return json({ message: "Missing Permissions", code: 50013 }, 403);
    const query = url.searchParams;
    const limit = Math.min(Math.max(Number(query.get("limit") ?? 50) || 50, 1), 100);
    const before = query.get("before");
    const user = query.get("user_id");
    const action = query.get("action_type");
    const target = query.get("target_id");
    const found = auditEntries
      .filter((entry) => before === null || BigInt(entry.id) < BigInt(before))
      .filter((entry) => user === null || entry.user_id === user)
      .filter((entry) => action === null || entry.action_type === Number(action))
      .filter((entry) => target === null || entry.target_id === target)
      .reverse()
      .slice(0, limit);
    const named = new Set(found.flatMap((entry) => [entry.user_id, entry.target_id]));
    const known = [...userById.values(), ...BANNED].filter((who) => named.has(who.id));
    return json({
      audit_log_entries: found.map((entry) => ({ changes: [], options: {}, reason: null, ...entry })),
      users: known.map(wireUser),
      integrations: [], webhooks: [], guild_scheduled_events: [], threads: [],
      application_commands: [], auto_moderation_rules: [],
    });
  }

  // Safety Setup: whether moderators need 2FA, which only the owner may
  // change, with 2FA on.
  if (method === "POST" && (m = path.match(/^\/guilds\/(\d+)\/mfa$/))) {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    if (serverSettings.owner !== ALICE || !serverSettings.alice_mfa) {
      return json({ message: "Missing Permissions", code: 50013 }, 403);
    }
    const body: any = await req.json().catch(() => ({}));
    if (![0, 1].includes(body.level)) {
      return json({ message: "Invalid Form Body", code: 50035, errors: { level: { _errors: [{ code: "BASE_TYPE_CHOICES", message: "Value must be one of {0, 1}." }] } } }, 400);
    }
    if (mfa.on !== (body.level === 1)) {
      logAudit(1, GUILD, { changes: [{ key: "mfa_level", old_value: mfa.on ? 1 : 0, new_value: body.level }] });
    }
    mfa.on = body.level === 1;
    const { properties } = guild();
    dispatch("GUILD_UPDATE", { ...properties, roles: serverRoles, emojis: guild().emojis });
    return json({ level: body.level });
  }

  // A member's menu in "Server": nicknames, roles, timeouts, kicks and
  // bans, as far as Alice's roles allow; see "Server members" above.
  if ((m = path.match(/^\/guilds\/(\d+)\/(members|bans)\/(\d+|@me)(?:\/roles\/(\d+))?$/))) {
    // In an env's server, moving someone in voice or muting them there, which
    // Alice may in each: for demos.
    if (env && m[1] !== GUILD && m[2] === "members" && !m[4] && method === "PATCH") {
      const user = userById.get(m[3]!);
      const state = user && voice.get(user.id);
      const body: any = await req.json().catch(() => ({}));
      if (user && state?.guild === m[1] && ["mute", "deaf", "channel_id"].some((field) => field in body)) {
        const before = { ...state };
        if ("mute" in body) state.mute = !!body.mute;
        if ("deaf" in body) state.deaf = !!body.deaf;
        if (body.channel_id) state.channel = String(body.channel_id);
        else if (body.channel_id === null) voice.delete(user.id);
        moved(user.id, before, origin);
        return json(memberIn(m[1], user));
      }
    }
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    const [kind, who, role] = [m[2]!, m[3]!, m[4]];
    const user = userById.get(who === "@me" ? ALICE : who);
    if (!user || (removed.has(user.id) && kind === "members")) return notFound("Unknown Member", 10007);
    const refused = () => json({ message: "Missing Permissions", code: 50013 }, 403);
    const header = req.headers.get("x-audit-log-reason");
    const audit = (action: string, changes?: AuditEntry["changes"]) => {
      const reason = header === null ? null : decodeURIComponent(header);
      auditLog.push({ action, user: user.id, reason });
      const type = { kick: 20, ban: 22, timeout: 24, "timeout-removed": 24 }[action] ?? 24;
      logAudit(type, user.id, { ...(reason ? { reason } : {}), ...(changes ? { changes } : {}) });
    };
    if (kind === "members" && role !== undefined && (method === "PUT" || method === "DELETE")) {
      const known = serverRoles.find((found) => found.id === role);
      if (!known) return notFound("Unknown Role", 10011);
      // Below her highest role, and not @everyone or a managed one.
      if (!aliceMay(28) || known.id === GUILD || known.managed || known.position >= rank(ALICE)) return refused();
      changeMembers(() => {
        const roles = (memberRoles.get(user.id) ?? []).filter((held) => held !== role);
        memberRoles.set(user.id, method === "PUT" ? [...roles, role] : roles);
        memberUpdated(user);
      });
      return empty();
    }
    if (kind === "members" && role === undefined && method === "PATCH") {
      const body: any = await req.json().catch(() => ({}));
      // All of a member's roles at once, as Manage Members' remove sends
      // them: each given or taken must be one Alice may.
      if (Array.isArray(body.roles)) {
        const wanted: string[] = body.roles.map(String);
        const had = memberRoles.get(user.id) ?? [];
        const changed = [...wanted.filter((id) => !had.includes(id)), ...had.filter((id) => !wanted.includes(id))];
        const may = (id: string) => {
          const known = serverRoles.find((found) => found.id === id);
          return known && known.id !== GUILD && !known.managed && known.position < rank(ALICE);
        };
        if (!aliceMay(28) || !changed.every(may)) return refused();
        changeMembers(() => {
          memberRoles.set(user.id, wanted);
          memberUpdated(user);
        });
        return json(member(user));
      }
      if ("nick" in body && !(who === "@me" ? aliceMay(26) : aliceMay(27, user.id))) return refused();
      if ("nick" in body && (body.nick ?? "").length > 32) return tooLong("nick", 32);
      let avatar: string | null | undefined;
      if (who === "@me" && "avatar" in body) {
        if (body.avatar !== null && !nitro) return premiumRequired("avatar");
        const kept = body.avatar === null ? { hash: null } : keepPicture(body.avatar);
        if ("error" in kept) return json({ message: "Invalid Form Body", code: 50035, errors: { avatar: { _errors: [{ code: "IMAGE_INVALID", message: kept.error }] } } }, 400);
        avatar = kept.hash;
      }
      // Muting, deafening and moving need only the permission, not rank,
      // and someone in the server's voice; a null channel disconnects.
      const inVoice = voice.get(user.id)?.guild === GUILD ? voice.get(user.id) : undefined;
      const voiceFields = ["mute", "deaf", "channel_id"].filter((field) => field in body);
      if (voiceFields.length) {
        if (("mute" in body && !aliceMay(22)) || ("deaf" in body && !aliceMay(23)) || ("channel_id" in body && !aliceMay(24))) return refused();
        const limited = body.channel_id ? takeMove() : undefined;
        if (limited && !limited.goes) {
          const body = { message: "You are being rate limited.", retry_after: limited.after, global: false };
          return Response.json(body, { status: 429, headers: { ...limited.headers, "retry-after": String(Math.ceil(limited.after)) } });
        }
        if (!inVoice) return json({ message: "Target user is not connected to voice.", code: 40032 }, 400);
        const to = body.channel_id;
        if (to && !guild().channels.some((channel) => channel.id === to && channel.type === 2)) {
          return json({ message: "Invalid Form Body", code: 50035 }, 400);
        }
        const before = { ...inVoice };
        if ("channel_id" in body && to !== inVoice.channel) endStream(streamKey(GUILD, inVoice.channel, user.id), "user_requested");
        if ("mute" in body) inVoice.mute = !!body.mute;
        if ("deaf" in body) inVoice.deaf = !!body.deaf;
        if ("channel_id" in body) {
          if (to) inVoice.channel = to;
          else voice.delete(user.id);
        }
        moved(user.id, before, origin);
        voiceChanges.push({ user: user.id, ...Object.fromEntries(voiceFields.map((field) => [field, body[field]])) });
        if (limited) return Response.json({ ...member(user), guild_id: undefined }, { headers: limited.headers });
      }
      if ("communication_disabled_until" in body) {
        const until = body.communication_disabled_until;
        const admin = (serverPermissions(user.id) & (1n << 3n)) !== 0n;
        if (!aliceMay(40, user.id) || admin) return refused();
        if (until !== null && Date.parse(until) > Date.now() + 28 * 86_400_000) {
          return json({ message: "Invalid Form Body", code: 50035 }, 400);
        }
      }
      changeMembers(() => {
        if ("nick" in body) {
          if (body.nick) memberNicks.set(user.id, body.nick);
          else memberNicks.delete(user.id);
        }
        if (avatar !== undefined) serverProfile(user.id).avatar = avatar;
        if ("communication_disabled_until" in body) {
          const until = body.communication_disabled_until;
          const was = timeouts.get(user.id) ?? null;
          if (until === null) timeouts.delete(user.id);
          else timeouts.set(user.id, until);
          audit(until === null ? "timeout-removed" : "timeout", [
            { key: "communication_disabled_until", old_value: was, new_value: until },
          ]);
        }
        memberUpdated(user);
      });
      return json({ ...member(user), guild_id: undefined });
    }
    const removing = (kind === "members" && role === undefined && method === "DELETE") || (kind === "bans" && method === "PUT");
    if (removing) {
      if (!aliceMay(kind === "bans" ? 2 : 1, user.id)) return refused();
      const body: any = kind === "bans" ? await req.json().catch(() => ({})) : {};
      audit(kind === "bans" ? "ban" : "kick");
      if (kind === "bans") bans.set(user.id, { user: wireUser(user), reason: header === null ? null : decodeURIComponent(header) });
      changeMembers(() => {
        removed.add(user.id);
        if (kind === "bans") {
          dispatch("GUILD_BAN_ADD", { guild_id: GUILD, user: wireUser(user), delete_message_secs: Number(body.delete_message_seconds ?? 0) });
        }
        dispatch("GUILD_MEMBER_REMOVE", { guild_id: GUILD, user: wireUser(user) });
      });
      return empty();
    }
  }

  // Alice may ring her friends in a DM, and anyone in a group.
  if (method === "GET" && (m = path.match(/^\/channels\/(\d+)\/call$/))) {
    const dm = privates.get(m[1]!);
    if (!dm) return notFound("Unknown Channel", 10003);
    return json({ ringable: ringable(dm) });
  }

  // Ringing for a DM call: everyone not in it, or these people; stopping
  // rings no more, by default this account, which declines.
  if (method === "POST" && (m = path.match(/^\/channels\/(\d+)\/call\/(ring|stop-ringing)$/))) {
    const channel = m[1]!;
    const call = calls.get(channel);
    const dm = privates.get(channel);
    if (!call || !dm) return notFound("Unknown Channel", 10003);
    const body: any = await req.json();
    const recipients: string[] | null = body.recipients ?? null;
    if (m[2] === "ring") {
      if (!ringable(dm)) return json({ message: "Missing Permissions", code: 50013 }, 403);
      const inCall = (user: string) => voice.get(user)?.channel === channel;
      ring(channel, (recipients ?? dm.recipients.map((user) => user.id)).filter((user) => !inCall(user)), origin);
    } else {
      for (const user of recipients ?? [ALICE]) call.ringing.delete(user);
      dispatch("CALL_UPDATE", wireCall(channel));
    }
    return empty();
  }

  // An invite to a channel of one of Alice's servers, as Discord makes
  // them: it lasts max_age seconds (a day unless asked, never with 0) and
  // works max_uses times (any number with 0). `unique` asks for a new one
  // rather than a similar one reused, which the fake never does anyway.
  // Each keeps where Alice's client said it was made, as `location`.
  // A group DM's invite takes only max_age, up to 7 days, and never runs
  // out of uses.
  if (method === "POST" && (m = path.match(/^\/channels\/(\d+)\/invites$/)) && privates.get(m[1]!)?.type === 3) {
    const group = privates.get(m[1]!)!;
    const body: any = await req.json().catch(() => ({}));
    const maxAge = body.max_age ?? 86400;
    if (Object.keys(body).some((key) => key !== "max_age") || !Number.isInteger(maxAge) || maxAge < 1 || maxAge > 604800) {
      return json({ message: "Invalid Form Body", code: 50035 }, 400);
    }
    const now = Date.now();
    const code = Array.from({ length: 8 }, () => "abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789"[Math.floor(Math.random() * 57)]).join("");
    const invite = {
      type: 1,
      code,
      inviter: wireUser(users.alice),
      max_age: maxAge,
      created_at: iso(now),
      expires_at: iso(now + maxAge * 1000),
      channel: { id: m[1]!, type: 3, name: group.name ?? null, icon: null, recipients: group.recipients.map((user) => ({ username: user.username })) },
      uses: 0,
      max_uses: 0,
      temporary: false,
    };
    invites.push({ ...invite, location: where() });
    return json(invite);
  }
  if (method === "POST" && (m = path.match(/^\/channels\/(\d+)\/invites$/))) {
    const server = [...(world ? world.guilds.map(envGuild) : [guild()]), ...fillers].find((known) => known.channels.some((channel) => channel.id === m![1]));
    const channel = server?.channels.find((known) => known.id === m![1] && known.type !== 4);
    if (!server || !channel) return notFound("Unknown Channel", 10003);
    const body: any = await req.json().catch(() => ({}));
    if (body.unique !== undefined && typeof body.unique !== "boolean") {
      return json({ message: "Invalid Form Body", code: 50035 }, 400);
    }
    const maxAge = body.max_age ?? 86400;
    const maxUses = body.max_uses ?? 0;
    // Only IS_GUEST_INVITE may be asked for here, and only to a voice channel.
    const flags = body.flags ?? 0;
    if (flags !== 0 && (flags !== 1 || channel.type !== 2)) {
      return json({ message: "Invalid Form Body", code: 50035 }, 400);
    }
    // An invite to an Activity: target_type 2 (an embedded application),
    // naming Watch Together, the one Activity, by target_application_id,
    // only to a voice channel.
    const activity = body.target_type !== undefined;
    if (activity && (body.target_type !== 2 || body.target_application_id !== WATCH_TOGETHER || channel.type !== 2)) {
      return json({ message: "Invalid Form Body", code: 50035 }, 400);
    }
    if (!Number.isInteger(maxAge) || maxAge < 0 || maxAge > 5184000 || !Number.isInteger(maxUses) || maxUses < 0 || maxUses > 100) {
      return json({ message: "Invalid Form Body", code: 50035 }, 400);
    }
    const now = Date.now();
    const code = Array.from({ length: 8 }, () => "abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789"[Math.floor(Math.random() * 57)]).join("");
    const invite = {
      type: 0,
      code,
      inviter: wireUser(users.alice),
      max_age: maxAge,
      created_at: iso(now),
      expires_at: maxAge === 0 ? null : iso(now + maxAge * 1000),
      guild: { id: server.id, name: server.properties.name, icon: server.properties.icon, splash: null, banner: null, description: null, features: [], verification_level: 0, vanity_url_code: null, nsfw_level: 0, premium_subscription_count: 0 },
      guild_id: server.id,
      channel: { id: channel.id, type: channel.type, name: channel.name },
      uses: 0,
      max_uses: maxUses,
      temporary: body.temporary === true,
      flags,
      ...(activity ? { target_type: 2, target_application: applications[WATCH_TOGETHER] } : {}),
    };
    invites.push({ ...invite, location: where() });
    const { guild: _, channel: wire, ...rest } = invite;
    dispatch("INVITE_CREATE", { ...rest, channel_id: wire.id, guild_id: server.id });
    return json(invite);
  }

  // Resolving an invite before joining by it, and joining. The invite is
  // one Alice made, or "server" for "Server"'s #general. Joining "Server"
  // after leaving it brings her back; joining a server she's in does
  // nothing more, as on Discord, which answers that she isn't new.
  const knownInvite = (code: string) => {
    const made = invites.find((invite) => invite.code === code) as any;
    if (made) {
      const { location: _, ...invite } = made;
      return invite;
    }
    if (code !== "server") return undefined;
    const server = guild();
    return {
      type: 0,
      code,
      inviter: null,
      expires_at: null,
      guild: { id: GUILD, name: server.properties.name, icon: server.properties.icon, splash: null, banner: null, description: null, features: [], verification_level: 0, vanity_url_code: "server", nsfw_level: 0, premium_subscription_count: 0 },
      guild_id: GUILD,
      channel: { id: GENERAL, type: 0, name: "general" },
    };
  };
  if ((m = path.match(/^\/invites\/([\w-]+)$/)) && (method === "GET" || method === "POST")) {
    const invite = knownInvite(m[1]!);
    if (!invite) return notFound("Unknown Invite", 10006);
    if (method === "GET") {
      return json({ ...invite, approximate_member_count: Object.keys(users).length, approximate_presence_count: 3 });
    }
    const body: any = await req.json().catch(() => ({}));
    const live = [...sockets].some((ws) => ws.data.identified && ws.data.session === body.session_id);
    if (!live) return json({ message: "Invalid Form Body", code: 50035 }, 400);
    if (inviteCaptcha) {
      const solved = req.headers.get("x-captcha-key") === "solved"
        && req.headers.get("x-captcha-rqtoken") === TICKET_CAPTCHA.captcha_rqtoken
        && req.headers.get("x-captcha-session-id") === TICKET_CAPTCHA.captcha_session_id;
      if (!solved) return json(TICKET_CAPTCHA, 400);
      inviteCaptcha = false;
    }
    let context: unknown;
    try {
      context = JSON.parse(atob(req.headers.get("x-context-properties") ?? ""));
    } catch {
      context = null;
    }
    inviteJoins.push({ code: invite.code, session_id: body.session_id, context });
    const newMember = invite.guild.id === GUILD && leftServer;
    if (newMember) rejoin();
    const form = inviteForm;
    inviteForm = false;
    return json({ ...invite, new_member: newMember, show_verification_form: form });
  }

  // "Server"'s events: the list with their counts, who's interested, and
  // making, changing and deleting the ones Alice made, each sending the
  // gateway event Discord sends; see "madeEvents". A `recurrence_rule`
  // repeats one, in the shapes Discord takes (see recurrenceValid), or null
  // stops it.
  if (method === "GET" && (m = path.match(/^\/guilds\/(\d+)\/scheduled-events$/))) {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    const counted = url.searchParams.get("with_user_count") === "true";
    const base = { ...scheduledEvent(), ...(counted ? { user_count: eventInterested ? 8 : 7 } : {}) };
    return json([base, ...[...madeEvents.values()].map((event) => madeEvent(event, counted))]);
  }
  if (method === "GET" && (m = path.match(/^\/guilds\/(\d+)\/scheduled-events\/(\d+)\/users$/))) {
    if (m[1] !== GUILD || (m[2] !== SCHEDULED_EVENT && !madeEvents.has(m[2]))) return notFound("Unknown Guild Scheduled Event", 10070);
    const interested = m[2] === SCHEDULED_EVENT ? [users.bob, ...(eventInterested ? [users.alice] : [])] : madeEvents.get(m[2]).alice ? [users.alice] : [];
    const withMember = url.searchParams.get("with_member") === "true";
    return json({
      users: interested.map((user) => ({ ...wireUser(user), ...(withMember ? { guild_member: member(user) } : {}) })),
    });
  }
  if (method === "POST" && (m = path.match(/^\/guilds\/(\d+)\/scheduled-events$/))) {
    if (m[1] !== GUILD) return notFound("Unknown Guild", 10004);
    const body: any = await req.json().catch(() => ({}));
    const invalid = (field: string, message: string) =>
      json({ message: "Invalid Form Body", code: 50035, errors: { [field]: { _errors: [{ code: "BASE_TYPE_REQUIRED", message }] } } }, 400);
    if (typeof body.name !== "string" || !body.name.trim()) return invalid("name", "This field is required");
    if (body.entity_type === 3 && (!body.entity_metadata?.location || !body.scheduled_end_time)) {
      return invalid("entity_metadata", "An event somewhere else needs a location and an end time");
    }
    if (body.entity_type !== 3 && !body.channel_id) return invalid("channel_id", "This field is required");
    if (!recurrenceValid(body.recurrence_rule)) return invalid("recurrence_rule", "Invalid recurrence rule");
    const id = nextId(Date.now());
    const event = {
      id, guild_id: GUILD, channel_id: body.entity_type === 3 ? null : body.channel_id, creator_id: ALICE,
      creator: wireUser(users.alice), name: body.name, description: body.description ?? null,
      scheduled_start_time: body.scheduled_start_time, scheduled_end_time: body.scheduled_end_time ?? null,
      privacy_level: body.privacy_level ?? 2, status: 1, entity_type: body.entity_type, entity_id: null,
      entity_metadata: body.entity_metadata ?? null, image: body.image ? `cover${id}` : null,
      recurrence_rule: body.recurrence_rule ?? null, guild_scheduled_event_exceptions: [], count: 1, alice: true,
    };
    madeEvents.set(id, event);
    eventWrites.push({ method, event: id, body });
    dispatch("GUILD_SCHEDULED_EVENT_CREATE", madeEvent(event));
    // Discord subscribes the one who made it.
    dispatch("GUILD_SCHEDULED_EVENT_USER_ADD", { guild_scheduled_event_id: id, guild_scheduled_event_exception_id: null, user_id: ALICE, guild_id: GUILD });
    return json(madeEvent(event));
  }
  if ((m = path.match(/^\/guilds\/(\d+)\/scheduled-events\/(\d+)$/)) && (method === "PATCH" || method === "DELETE") && madeEvents.has(m[2])) {
    const event = madeEvents.get(m[2]);
    const body: any = method === "PATCH" ? await req.json().catch(() => ({})) : null;
    eventWrites.push({ method, event: event.id, body });
    if (method === "DELETE") {
      madeEvents.delete(event.id);
      dispatch("GUILD_SCHEDULED_EVENT_DELETE", madeEvent(event));
      return empty();
    }
    // Only Discord's manual steps: scheduled to active or canceled, active to completed.
    if (body.status !== undefined) {
      const allowed = (event.status === 1 && [2, 4].includes(body.status)) || (event.status === 2 && body.status === 3);
      if (!allowed) return json({ message: "Cannot update event status", code: 180002 }, 400);
    }
    if (body && !recurrenceValid(body.recurrence_rule)) {
      return json({ message: "Invalid Form Body", code: 50035, errors: { recurrence_rule: { _errors: [{ code: "BASE_TYPE_INVALID", message: "Invalid recurrence rule" }] } } }, 400);
    }
    for (const key of ["name", "description", "scheduled_start_time", "scheduled_end_time", "entity_type", "channel_id", "entity_metadata", "status", "privacy_level", "recurrence_rule"]) {
      if (key in body) event[key] = body[key];
    }
    if (body.image) event.image = `cover${event.id}e`;
    if (event.status > 2) madeEvents.delete(event.id);
    // A stage event's stage starts and ends with it.
    if (event.entity_type === 1 && event.channel_id === TOWN_HALL) {
      if (body.status === 2) startStage(event.name, event);
      if (body.status === 3) endStage(TOWN_HALL);
    }
    dispatch("GUILD_SCHEDULED_EVENT_UPDATE", madeEvent(event));
    return json(madeEvent(event));
  }
  if ((m = path.match(/^\/guilds\/(\d+)\/scheduled-events\/(\d+)\/users\/@me$/)) && (method === "PUT" || method === "DELETE") && madeEvents.has(m[2])) {
    const event = madeEvents.get(m[2]);
    const interested = method === "PUT";
    if (event.alice !== interested) {
      event.alice = interested;
      event.count += interested ? 1 : -1;
      dispatch(interested ? "GUILD_SCHEDULED_EVENT_USER_ADD" : "GUILD_SCHEDULED_EVENT_USER_REMOVE", { guild_scheduled_event_id: event.id, guild_scheduled_event_exception_id: null, user_id: ALICE, guild_id: GUILD });
    }
    return interested ? json({ guild_scheduled_event_id: event.id, user_id: ALICE, response: 1 }) : empty();
  }

  // One occurrence of a recurring event Alice made: POST .../exceptions
  // changes or skips the one that would start at original_scheduled_start_time
  // (replacing what was said of it), PATCH .../exceptions/{id} changes it and
  // DELETE puts it back as the series has it, each sending
  // GUILD_SCHEDULED_EVENT_EXCEPTION_CREATE, _UPDATE or _DELETE.
  if ((m = path.match(/^\/guilds\/(\d+)\/scheduled-events\/(\d+)\/exceptions(?:\/(\d+))?$/)) && madeEvents.has(m[2])
    && ((method === "POST" && !m[3]) || ((method === "PATCH" || method === "DELETE") && m[3]))) {
    const event = madeEvents.get(m[2]);
    if (!event.recurrence_rule) return json({ message: "Event is not recurring", code: 180000 }, 400);
    const body: any = method === "DELETE" ? null : await req.json().catch(() => ({}));
    eventWrites.push({ method, event: event.id, exception: m[3] ?? null, body });
    let id = m[3];
    if (method === "POST") {
      const original = Date.parse(body.original_scheduled_start_time ?? "");
      if (Number.isNaN(original)) {
        return json({ message: "Invalid Form Body", code: 50035, errors: { original_scheduled_start_time: { _errors: [{ code: "BASE_TYPE_REQUIRED", message: "This field is required" }] } } }, 400);
      }
      if (body.is_canceled == null && body.scheduled_start_time == null && body.scheduled_end_time == null) {
        return json({ message: "An exception must change something", code: 180005 }, 400);
      }
      id = snowflake(original);
    }
    const list: any[] = event.guild_scheduled_event_exceptions;
    const known = list.findIndex((exception) => exception.event_exception_id === id);
    if (method === "DELETE") {
      if (known < 0) return notFound("Unknown Guild Scheduled Event", 10070);
      const [gone] = list.splice(known, 1);
      dispatch("GUILD_SCHEDULED_EVENT_EXCEPTION_DELETE", { ...gone, guild_id: GUILD });
      return empty();
    }
    if (method === "PATCH" && known < 0) return notFound("Unknown Guild Scheduled Event", 10070);
    const exception = {
      event_id: event.id, event_exception_id: id, is_canceled: body.is_canceled ?? false,
      scheduled_start_time: body.scheduled_start_time ?? null, scheduled_end_time: body.scheduled_end_time ?? null,
    };
    if (known < 0) list.push(exception);
    else list[known] = exception;
    dispatch(known < 0 ? "GUILD_SCHEDULED_EVENT_EXCEPTION_CREATE" : "GUILD_SCHEDULED_EVENT_EXCEPTION_UPDATE", { ...exception, guild_id: GUILD });
    return json(exception);
  }

  // Making a server, from nothing or from a template; see "serversMade".
  if (method === "POST" && path === "/guilds") {
    const body: any = await req.json().catch(() => ({}));
    const name = typeof body.name === "string" ? body.name.trim() : "";
    if (name.length < 2 || name.length > 100) {
      return json({ message: "Invalid Form Body", code: 50035, errors: { name: { _errors: [{ code: "BASE_TYPE_BAD_LENGTH", message: "Must be between 2 and 100 in length." }] } } }, 400);
    }
    const channels = Array.isArray(body.channels) && body.channels.length ? body.channels : DEFAULT_CHANNELS;
    return json(makeServer(name, body.icon ?? null, channels, { body, template: null }));
  }
  if ((m = path.match(/^\/guilds\/templates\/(\w+)$/)) && (method === "GET" || method === "POST")) {
    if (m[1] !== TEMPLATE_CODE) return notFound("Unknown Guild Template", 10057);
    if (method === "GET") return json(guildTemplate());
    const body: any = await req.json().catch(() => ({}));
    const name = typeof body.name === "string" ? body.name.trim() : "";
    if (name.length < 2 || name.length > 100) {
      return json({ message: "Invalid Form Body", code: 50035, errors: { name: { _errors: [{ code: "BASE_TYPE_BAD_LENGTH", message: "Must be between 2 and 100 in length." }] } } }, 400);
    }
    return json(makeServer(name, body.icon ?? null, guildTemplate().serialized_source_guild.channels, { body, template: m[1] }));
  }

  // The scheduled event in "Server"'s Lounge, from its link, and Alice's
  // interest in it: marking it fires the gateway event Discord sends.
  if (method === "GET" && path === "/users/@me/scheduled-events") {
    const asked = url.searchParams.getAll("guild_ids").includes(GUILD);
    const occurrences = [...occurrenceAnswers.entries()].map(([key, response]) => {
      const [event, exception] = key.split(":");
      return { guild_scheduled_event_id: event, guild_scheduled_event_exception_id: exception, user_id: ALICE, response };
    });
    return json(asked ? [...(eventInterested ? [eventSubscription()] : []), ...occurrences] : []);
  }
  // Alice's answer for one occurrence of a recurring event, by the
  // occurrence's id (the snowflake of its start): PUT with a `response`
  // of 0 or 1, DELETE to follow the series again, each sending USER_ADD or
  // _REMOVE with the occurrence's id as Discord does.
  if ((m = path.match(/^\/guilds\/(\d+)\/scheduled-events\/(\d+)\/(\d+)\/users\/@me$/)) && (method === "PUT" || method === "DELETE")) {
    const event = madeEvents.get(m[2]);
    if (m[1] !== GUILD || !event) return notFound("Unknown Guild Scheduled Event", 10070);
    if (!event.recurrence_rule) return json({ message: "Event is not recurring", code: 180000 }, 400);
    const body: any = method === "PUT" ? await req.json().catch(() => ({})) : {};
    if (method === "PUT" && body.response !== 0 && body.response !== 1) {
      return json({ message: "Invalid Form Body", code: 50035, errors: { response: { _errors: [{ code: "BASE_TYPE_REQUIRED", message: "This field is required" }] } } }, 400);
    }
    const key = `${event.id}:${m[3]}`;
    if (method === "PUT") occurrenceAnswers.set(key, body.response);
    else occurrenceAnswers.delete(key);
    eventInterest.push({ event: event.id, occurrence: m[3], response: body.response ?? null });
    const answer = { guild_scheduled_event_id: event.id, guild_scheduled_event_exception_id: m[3], user_id: ALICE, guild_id: GUILD };
    if (method === "DELETE") {
      dispatch("GUILD_SCHEDULED_EVENT_USER_REMOVE", answer);
      return empty();
    }
    dispatch("GUILD_SCHEDULED_EVENT_USER_ADD", { ...answer, response: body.response });
    return json({ ...answer, response: body.response });
  }
  if (method === "GET" && (m = path.match(/^\/guilds\/(\d+)\/scheduled-events\/(\d+)$/))) {
    if (m[1] !== GUILD || m[2] !== SCHEDULED_EVENT) return notFound("Unknown Guild Scheduled Event", 10070);
    // Discord counts the interested only when asked to.
    const counted = url.searchParams.get("with_user_count") === "true";
    return json({ ...scheduledEvent(), ...(counted ? { user_count: eventInterested ? 8 : 7 } : {}) });
  }
  if ((m = path.match(/^\/guilds\/(\d+)\/scheduled-events\/(\d+)\/users\/@me$/)) && (method === "PUT" || method === "DELETE")) {
    if (m[1] !== GUILD || m[2] !== SCHEDULED_EVENT) return notFound("Unknown Guild Scheduled Event", 10070);
    const body: any = method === "PUT" ? await req.json().catch(() => ({})) : {};
    if (method === "PUT" && body.response !== 0 && body.response !== 1) {
      return json({ message: "Invalid Form Body", code: 50035, errors: { response: { _errors: [{ code: "BASE_TYPE_REQUIRED", message: "This field is required" }] } } }, 400);
    }
    eventInterested = method === "PUT" && body.response === 1;
    eventInterest.push({ event: SCHEDULED_EVENT, interested: eventInterested, response: body.response ?? null });
    dispatch(method === "PUT" ? "GUILD_SCHEDULED_EVENT_USER_ADD" : "GUILD_SCHEDULED_EVENT_USER_REMOVE", { guild_scheduled_event_id: SCHEDULED_EVENT, guild_scheduled_event_exception_id: null, user_id: ALICE, guild_id: GUILD, response: body.response ?? 1 });
    if (method === "DELETE") return empty();
    return json(eventSubscription(body.response));
  }

  // Resolving a gift before redeeming it, and redeeming it. The gift is
  // Bob's Nitro; redeeming it a second time is refused, as on Discord. A
  // second gift needs a payment source, which only Discord's client sends.
  if ((m = path.match(/^\/entitlements\/gift-codes\/([\w-]+)(\/redeem)?$/)) && (method === "GET" || method === "POST")) {
    const code = m[1];
    if (code !== GIFT_CODE && code !== PAID_GIFT_CODE) return notFound("Unknown Gift Code", 10038);
    const redeemed = giftRedeems.some((redeem) => redeem.code === code);
    if (method === "GET" && !m[2]) {
      const withPlan = new URL(req.url).searchParams.get("with_subscription_plan") === "true";
      return json({
        code,
        sku_id: "521847234246082599",
        application_id: "521842831262875670",
        uses: redeemed ? 1 : 0,
        max_uses: 1,
        redeemed,
        expires_at: null,
        ...(code === PAID_GIFT_CODE ? { flags: 1 } : {}),
        user: wireUser(users.bob),
        store_listing: { id: "521848044908576803", summary: " ", sku: { id: "521847234246082599", type: 5, name: "Nitro", slug: "nitro" } },
        ...(withPlan ? { subscription_plan: { id: "642251038925127690", name: "Nitro Monthly", interval: 1, interval_count: 1 } } : {}),
        subscription_plan_id: "642251038925127690",
      });
    }
    if (method === "POST" && m[2]) {
      if (redeemed) return json({ message: "This gift has been redeemed already.", code: 50050 }, 400);
      const body: any = await req.json().catch(() => ({}));
      const channel = body.channel_id ?? null;
      giftRedeems.push({
        code,
        channel_id: channel,
        gateway_checkout_context: "gateway_checkout_context" in body ? body.gateway_checkout_context : "missing",
      });
      const entitlement = { id: "521900000000000001", type: 6, sku_id: "521847234246082599", application_id: "521842831262875670", user_id: ALICE, deleted: false, starts_at: null, ends_at: null, gift_code_flags: 0 };
      dispatch("ENTITLEMENT_CREATE", entitlement);
      dispatch("GIFT_CODE_UPDATE", { code, sku_id: "521847234246082599", uses: 1, ...(channel ? { channel_id: channel, ...guildOf(channel) } : {}) });
      return json(entitlement);
    }
    return unknown(req, path);
  }

  // Apps' commands, once Alice types "/"; see "Commands" in the header.
  const commandIndex = commandIndexRoute(method, path);
  if (commandIndex) return commandIndex;

  // Alice uses Status Bot's controls; see "Interactions" in the header.
  if (method === "POST" && path === "/interactions") {
    // JSON only: Discord's client uploads files first (POST
    // /channels/{id}/attachments), then names them in data.attachments by
    // uploaded_filename, as a message does.
    if (!(req.headers.get("content-type") ?? "").startsWith("application/json")) {
      return json({ message: "Invalid Form Body", code: 50035 }, 400);
    }
    const body: any = await req.json().catch(() => ({}));
    const files = new Map<string, Blob>();
    for (const file of body.data?.attachments ?? []) {
      const upload = uploads.get(file.uploaded_filename);
      if (typeof file.id === "string" && upload?.data && upload.filename === file.filename) {
        files.set(file.id, new File([upload.data], upload.filename));
        uploads.delete(file.uploaded_filename);
      }
    }
    const live = [...sockets].some((ws) => ws.data.identified && ws.data.session === body.session_id);
    const form = body.type !== 5 || formsOpened.has(body.data?.id);
    // Each attachment named was uploaded, an option or file upload names
    // one by its index, a number, and a command is named whole.
    const named = (body.data?.attachments ?? []).every((file: any) => files.has(file.id))
      && fileIndexes(body.data).every((index) => typeof index === "number" && files.has(String(index)));
    const command = ![2, 4].includes(body.type) || (typeof body.data?.id === "string" && typeof body.data?.name === "string");
    if (!live || typeof body.nonce !== "string" || ![2, 3, 4, 5].includes(body.type) || !form || !named || !command) {
      return json({ message: "Invalid Form Body", code: 50035 }, 400);
    }
    const disboard = disboardInstalled && body.application_id === DISBOARD_APP;
    if (body.application_id !== statusBot.id && !disboard) return notFound("Unknown Application", 10002);
    interactionsSent.push({ ...body, ...(files.size ? { files: [...files].map(([index, file]) => ({ index, name: (file as globalThis.File).name, size: file.size })) } : {}) });
    const id = nextId(Date.now());
    setTimeout(() => answerInteraction(body, id, origin, files), 0);
    return empty();
  }

  // Authorizing Alien App from its link: the preview its dialog shows,
  // and making it, in the server picked.
  if (path === "/oauth2/authorize" && (method === "GET" || method === "POST")) {
    if (url.searchParams.get("client_id") !== OAUTH_APP) return notFound("Unknown Application", 10002);
    const scope = url.searchParams.get("scope") ?? "";
    const scopes = scope.split(/\s+/).filter(Boolean);
    const integrationType = Number(url.searchParams.get("integration_type") ?? 0);
    if (method === "GET") {
      return json({
        application: { id: OAUTH_APP, name: "Alien App", description: "Beams messages up.", icon: null, bot_public: true },
        user: wireUser(users.alice),
        authorized: oauthAuthorizations.length > 0,
        integration_type: integrationType,
        redirect_uri: url.searchParams.get("redirect_uri"),
        ...(scopes.includes("bot") ? { bot: { id: OAUTH_APP, username: "alienapp", global_name: "Alien App", avatar: null, discriminator: "0", public_flags: 0, bot: true } } : {}),
        ...(integrationType === 0 && scopes.some((asked) => ["bot", "applications.commands", "webhook.incoming"].includes(asked)) ? { guilds: [
          { id: GUILD, name: "Server", icon: null, mfa_level: 0, permissions: "40" },
          { id: "1400000000000000200", name: "Elsewhere", icon: null, mfa_level: 0, permissions: "1048576" },
        ] } : {}),
      });
    }
    const body: any = await req.json().catch(() => ({}));
    if (body.authorize !== true) return json({ message: "Invalid Form Body", code: 50035 }, 400);
    oauthAuthorizations.push({ query: url.search.slice(1), client_id: OAUTH_APP, scope, guild_id: body.guild_id ?? null, permissions: body.permissions ?? null, integration_type: body.integration_type ?? 0 });
    const redirect = url.searchParams.get("redirect_uri");
    const state = url.searchParams.get("state");
    // Discord's client reads `location`; without a redirect it's Discord's
    // own "authorized" page.
    return json({ location: redirect ? `${redirect}?code=fake-auth-code${state ? `&state=${state}` : ""}` : "https://discord.com/oauth2/authorized" });
  }

  if (method === "POST" && (m = path.match(/^\/channels\/(\d+)\/attachments$/))) {
    const body: any = await req.json();
    const attachments = (body.files ?? []).map((file: any) => {
      const name = `uploads/${++uploadCount}/${file.filename}`;
      uploads.set(name, { filename: file.filename });
      return {
        id: file.id,
        upload_url: `${origin}/_upload/${name}`,
        upload_filename: name,
      };
    });
    return json({ attachments });
  }

  // An attachment's link signed anew; links here never run out.
  if (method === "POST" && path === "/attachments/refresh-urls") {
    const body: any = await req.json();
    return json({ refreshed_urls: (body.attachment_urls ?? []).map((url: string) => ({ original: url, refreshed: url })) });
  }

  if (method === "DELETE" && path.startsWith("/attachments/")) {
    uploads.delete(decodeURIComponent(path.slice("/attachments/".length)));
    return empty();
  }

  return unknown(req, path);
}

function unknown(req: Request, path: string): Response {
  console.error(`unhandled: ${req.method} ${path}`);
  return notFound();
}

function serveFile(path: string, url: URL, range: string | null): Response {
  const file = files.get(decodeURIComponent(path));
  if (!file) return notFound();
  let data = file.data;
  const width = Number(url.searchParams.get("width"));
  const height = Number(url.searchParams.get("height"));
  if (file.draw && width > 0 && height > 0 && width <= 4096 && height <= 4096) {
    const key = `${path}@${width}x${height}`;
    data = scaled.get(key) ?? file.draw(width, height);
    scaled.set(key, data);
  }
  return servePart(data, file.contentType, range);
}

// A file, or the part a Range header asks for, as Discord's CDN answers it:
// 206 with Content-Range for `bytes=FROM-` or `bytes=FROM-TO`, 416 past
// the end.
function servePart(data: Uint8Array, contentType: string, range: string | null): Response {
  const headers = { "content-type": contentType, "accept-ranges": "bytes" };
  const asked = range?.match(/^bytes=(\d+)-(\d*)$/);
  if (!asked) return new Response(data, { headers });
  const from = Number(asked[1]);
  const to = Math.min(asked[2] ? Number(asked[2]) : data.length - 1, data.length - 1);
  if (from >= data.length || to < from) {
    return new Response(null, { status: 416, headers: { "content-range": `bytes */${data.length}` } });
  }
  return new Response(data.subarray(from, to + 1), {
    status: 206,
    headers: { ...headers, "content-range": `bytes ${from}-${to}/${data.length}` },
  });
}

// --- Embeds -----------------------------------------------------------------

// A bot that posts cards; it shares no server member list with anyone.
const statusBot: User = { id: "1400000000000000007", username: "statusbot", global_name: "Status Bot", avatar: null, bot: true };
/** DISBOARD's bot, which shares its application's id. */
const disboardBot: User = { id: "302050872383242240", username: "DISBOARD", global_name: null, avatar: null, bot: true };

/** An embed picture as Discord's proxy gives it: drawn here at any size. */
function proxied(origin: string, name: string, width: number, height: number) {
  return {
    url: `https://example.com/${name}.png`,
    proxy_url: `${origin}/external/${name}/${width}x${height}.png`,
    width,
    height,
    content_type: "image/png",
  };
}

// A GIF as Tenor serves it, an MP4: three seconds into the Mandelbrot set.
const gifVideo = readFileSync(new URL("gif-mandelbrot.mp4", fixtures));

// Serves /external/{name}/{width}x{height}.png at its size, or at the
// width and height asked for, as the media proxy scales, and a GIF's video
// at /external/{name}/video.mp4, the linked post's clip at
// /external/post/video.mp4, and a GIF provider's file linked directly at
// /external/klipy/https/static.klipy.com/ii/{name}.{webp,gif}.
function serveExternal(path: string, url: URL, range: string | null): Response | undefined {
  const linked = path.match(/^\/external\/klipy\/https\/static\.klipy\.com\/ii\/([a-z]+)\.(webp|gif)$/);
  if (linked) {
    try {
      const data = readFileSync(new URL(`gifs/${linked[1]}.${linked[2]}`, fixtures));
      return new Response(data, { headers: { "content-type": `image/${linked[2]}` } });
    } catch {
      return undefined;
    }
  }
  if (/^\/external\/[\w-]+\/video\.mp4$/.test(path)) {
    const data = path === "/external/post/video.mp4" ? clip : gifVideo;
    return servePart(data, "video/mp4", range);
  }
  const m = path.match(/^\/external\/([\w-]+)\/(\d+)x(\d+)\.png$/);
  if (!m) return undefined;
  let [width, height] = [Number(m[2]), Number(m[3])];
  const [askedWidth, askedHeight] = [Number(url.searchParams.get("width")), Number(url.searchParams.get("height"))];
  if (askedWidth > 0 && askedHeight > 0) [width, height] = [askedWidth, askedHeight];
  if (width > 4096 || height > 4096) return notFound();
  const key = `${path}@${width}x${height}`;
  let data = scaled.get(key);
  if (!data) {
    const hue = crc32(new TextEncoder().encode(m[1]!));
    const light = [(hue >>> 16) & 255, (hue >>> 8) & 255, hue & 255].map((c) => 96 + (c % 160));
    const dark = light.map((c) => c >> 1);
    data = png(width, height, (x, y) => [...((x / width) * 0.6 + (y / height) * 0.4 < 0.5 ? light : dark), 255]);
    scaled.set(key, data);
  }
  return new Response(data, { headers: { "content-type": "image/png" } });
}

const ARTICLE = "https://example.com/news/bridges";
function articleEmbed(origin: string) {
  return {
    type: "article",
    url: ARTICLE,
    title: "City opens its first bridge for bikes only",
    description: "The 300-metre crossing links the old town to the station, and **cars** are kept off it for good.",
    color: 0x2b6cb0,
    provider: { name: "Example News" },
    thumbnail: proxied(origin, "bridge", 1200, 630),
  };
}

function postEmbeds(origin: string, channel = GENERAL) {
  const now = Date.now();
  const article = post(channel, users.bob, `Have you seen this? ${ARTICLE}`, now);
  dispatch("MESSAGE_CREATE", dispatched(article, origin));
  // Discord fetches the page after the message is sent, then updates it.
  setTimeout(() => {
    article.embeds = (origin) => [articleEmbed(origin)];
    dispatch("MESSAGE_UPDATE", previewUpdate(article, origin));
  }, 800);
  const video = post(channel, users.bob, "This one too https://www.youtube.com/watch?v=talk", now + 1, {
    embeds: (origin) => [
      {
        type: "video",
        url: "https://www.youtube.com/watch?v=talk",
        title: "Building a bike bridge in 90 seconds",
        description: "A time-lapse of the whole build.",
        color: 0xff0000,
        provider: { name: "YouTube", url: "https://www.youtube.com" },
        author: { name: "Example City", url: "https://www.youtube.com/@example" },
        thumbnail: proxied(origin, "timelapse", 1280, 720),
        video: { url: "https://www.youtube.com/embed/backcord", width: 1280, height: 720 },
      },
    ],
  });
  dispatch("MESSAGE_CREATE", dispatched(video, origin));
  const gif = post(channel, users.bob, "https://tenor.com/view/bike-gif-1", now + 2, {
    embeds: (origin) => [
      {
        type: "gifv",
        url: "https://tenor.com/view/bike-gif-1",
        provider: { name: "Tenor", url: "https://tenor.co" },
        thumbnail: proxied(origin, "bike-gif", 498, 280),
        video: { url: "https://media.tenor.com/bike.mp4", proxy_url: `${origin}/external/bike-gif/video.mp4`, width: 498, height: 280 },
      },
    ],
  });
  dispatch("MESSAGE_CREATE", dispatched(gif, origin));
  const card = post(channel, statusBot, "", now + 3, {
    embeds: (origin) => [
      {
        type: "rich",
        title: "Server status",
        url: "https://status.example.com",
        description: "## All systems normal\nEverything is running. Ask <@" + users.bob.id + "> if something looks off.\n```\nweb  ok\napi  ok\n```",
        color: 0x57f287,
        fields: [
          { name: "Uptime", value: "**99.98%**", inline: true },
          { name: "Players", value: "42", inline: true },
          { name: "Region", value: "Europe", inline: true },
          { name: "Notes", value: "> Maintenance on Sunday, see https://status.example.com/maintenance", inline: false },
        ],
        footer: { text: "Status Bot" },
        timestamp: iso(now),
        thumbnail: proxied(origin, "status", 256, 256),
      },
    ],
  });
  dispatch("MESSAGE_CREATE", dispatched(card, origin));
}

function postWelcome(origin: string, channel: string) {
  const card = post(channel, statusBot, "", Date.now(), {
    embeds: (origin) => [
      { type: "rich", color: 0x2b2d31, image: proxied(origin, "welcome", 800, 450) },
      {
        type: "rich",
        color: 0x2b2d31,
        title: `$ Welcome to /Server <:talk:${EMOJI_TALK}>`,
        description:
          "```\n            Look at this!\n```\n" +
          "> `` - `` **Server**, the best **community** around, __hands down__.\n\n" +
          "> `` - `` Our __own__ **community** has things __**never seen**__ here before. *(events, features, more…)*\n\n" +
          "> `` - `` __Meet__ __our people__ in <#" + GENERAL + "> or in the **voice chats**!\n" +
          "> **Enjoy** your __stay__ in **Server**!\n" +
          "```\n            discord.gg/server\n```",
        footer: { text: "Server $$ discord.gg/server" },
      },
    ],
  });
  dispatch("MESSAGE_CREATE", dispatched(card, origin));
}

/** A custom emoji or sticker: a ring of colour picked from its id, transparent around it. */
function badge(id: string, size: number): Uint8Array {
  const hue = crc32(new TextEncoder().encode(id));
  const color = [(hue >>> 16) & 255, (hue >>> 8) & 255, hue & 255].map((c) => 96 + (c % 160));
  return png(size, size, (x, y) => {
    const distance = Math.hypot(x + 0.5 - size / 2, y + 0.5 - size / 2) / (size / 2);
    if (distance > 1) return [0, 0, 0, 0];
    if (distance > 0.8) return [...color.map((c) => c >> 1), 255];
    return distance < 0.35 ? [255, 255, 255, 255] : [...color, 255];
  });
}

function postShowcase(origin: string) {
  const now = Date.now();
  const send = (message: Message) => dispatch("MESSAGE_CREATE", dispatched(message, origin));
  send(post(GENERAL, users.bob, "The ending: ||the butler did it||, and ||**nobody** saw it coming||.", now));
  send(post(GENERAL, users.bob, `Ship it <:talk:${EMOJI_TALK}> today <a:party:${EMOJI_PARTY}>`, now + 1));
  const jumbo = post(GENERAL, users.bob, `<:talk:${EMOJI_TALK}><a:party:${EMOJI_PARTY}>`, now + 2);
  jumbo.reactions.push({ name: "talk", id: EMOJI_TALK, users: new Set([users.carol.id]) });
  send(jumbo);
  send(post(GENERAL, users.bob, "", now + 3, {
    stickers: [
      { id: STICKER_WAVE, name: "Wave", format_type: 1 },
      { id: STICKER_BOUNCE, name: "Bounce", format_type: 4 },
      { id: STICKER_LOTTIE, name: "Lottie", format_type: 3 },
    ],
  }));
  const dance = addFile({
    id: snowflake(now + 3, 2),
    channel: GENERAL,
    filename: "dance.gif",
    contentType: "image/gif",
    data: bouncing(120, 12, [255, 191, 71]),
    width: 120,
    height: 120,
  });
  send(post(GENERAL, users.bob, "It moves", now + 3, { files: [dance] }));
  const hidden = addFile({
    id: snowflake(now + 4, 1),
    channel: GENERAL,
    filename: "SPOILER_sunset.png",
    contentType: "image/png",
    data: sunset(800, 500),
    width: 800,
    height: 500,
    draw: sunset,
  });
  send(post(GENERAL, users.bob, "Don't look", now + 4, { files: [hidden] }));
  send(post(GENERAL, users.bob, "As the welcome said", now + 5, { reply: messages.get(GENERAL)![0]!.id }));
  relationships.set(users.dave.id, 2);
  dispatch("RELATIONSHIP_ADD", { id: users.dave.id, type: 2, nickname: null, user: wireUser(users.dave), since: iso(now) });
  send(post(GENERAL, users.dave, "Alice, you can't see this", now + 6));
}

// A clip with sound, as people attach them: six seconds of test pattern and
// beeps. Its poster, which Discord's proxy makes from the first frame, is
// drawn here instead.
const clip = readFileSync(new URL("video-clip.mp4", fixtures));

/** Bob's voice message: IS_VOICE_MESSAGE, and one Ogg Opus attachment. */
function postVoiceMessage(origin: string, channel: string) {
  const now = Date.now();
  const recording = addFile({
    id: snowflake(now, 1),
    channel,
    filename: "voice-message.ogg",
    contentType: "audio/ogg",
    data: new Uint8Array(readFileSync(new URL("voice-tone.ogg", fixtures))),
    // A steady tone that swells in and fades out.
    voice: { seconds: 2.0065, waveform: Uint8Array.from({ length: 40 }, (_, i) => Math.min(200, 40 * Math.min(i + 1, 40 - i))) },
  });
  dispatch("MESSAGE_CREATE", dispatched(post(channel, users.bob, "", now, { files: [recording], flags: 1 << 13 }), origin));
}

function postVideo(origin: string, channel: string) {
  const now = Date.now();
  const video = addFile({
    id: snowflake(now, 1),
    channel,
    filename: "clip.mp4",
    contentType: "video/mp4",
    data: new Uint8Array(clip),
    width: 480,
    height: 270,
    draw: sunset,
  });
  const watch = post(channel, users.bob, "Watch this", now, { files: [video] });
  dispatch("MESSAGE_CREATE", dispatched(watch, origin));
  // Carol forwards it: the forward's own content is empty.
  dispatch("MESSAGE_CREATE", dispatched(post(channel, users.carol, "", now + 2, { forward: watch.id }), origin));
  // vxtwitter's card for a post with a video: rich, with the video the
  // proxy has beside a thumbnail.
  const link = "https://vxtwitter.com/bob/status/1";
  const linked = post(channel, users.bob, link, now + 1, {
    embeds: (origin) => [
      {
        type: "rich",
        url: link,
        description: "Six seconds of test pattern",
        color: 0x1da1f2,
        author: { name: "Bob (@bob)", url: link },
        footer: { text: "vxTwitter / fixvx" },
        thumbnail: proxied(origin, "post", 1280, 720),
        video: { url: "https://vxtwitter.com/tvid/1", proxy_url: `${origin}/external/post/video.mp4`, width: 480, height: 270 },
      },
    ],
  });
  dispatch("MESSAGE_CREATE", dispatched(linked, origin));
}

// --- Components --------------------------------------------------------------

/** The message flag of a message made of components alone. */
const IS_COMPONENTS_V2 = 1 << 15;
// Discord's own account, which writes notices in a DM of its own.
const discordSystem: User = { id: "643945264868098049", username: "discord", global_name: "Discord", avatar: null, bot: true };
const DM_SYSTEM = "1400000000000000127";

/** An attachment as a component's unfurled media item refers to it. */
function unfurled(file: File, origin: string) {
  const attachment = wireAttachment(file, origin);
  return {
    url: attachment.url,
    proxy_url: attachment.proxy_url,
    content_type: file.contentType,
    attachment_id: file.id,
    ...(file.width ? { width: file.width, height: file.height } : {}),
    loading_state: 2,
  };
}

function postComponents(origin: string): string {
  const now = Date.now();
  if (!privates.has(DM_SYSTEM)) {
    const channel: Private = { type: 1, recipients: [discordSystem] };
    privates.set(DM_SYSTEM, channel);
    messages.set(DM_SYSTEM, []);
    dispatch("CHANNEL_CREATE", wirePrivate(DM_SYSTEM, channel, "objects"));
  }
  const notice = post(DM_SYSTEM, discordSystem, "", now, {
    flags: IS_COMPONENTS_V2,
    components: (origin) => [
      {
        type: 17, id: 1, accent_color: 0x5865f2,
        components: [
          { type: 10, id: 2, content: "# A new sign-in to your account\nWe noticed a sign-in from a new device. If it was you, there's nothing to do." },
          { type: 12, id: 3, items: [{ media: { ...proxied(origin, "notice-banner", 1200, 480), loading_state: 2 } }] },
          { type: 14, id: 4, divider: true, spacing: 1 },
          {
            type: 9, id: 5,
            components: [{ type: 10, id: 6, content: "**Linux · BACKCORD**" }, { type: 10, id: 7, content: "Prague, Czechia" }],
            accessory: { type: 11, id: 8, media: { ...proxied(origin, "device", 160, 160), loading_state: 2 } },
          },
          {
            type: 9, id: 9,
            components: [{ type: 10, id: 10, content: "Not you? Change your password and turn on two-factor authentication." }],
            accessory: { type: 2, id: 11, style: 5, label: "Secure account", url: "https://discord.com/settings/account" },
          },
          { type: 14, id: 12, divider: false, spacing: 2 },
          { type: 10, id: 13, content: "-# Sent by Discord. We'll never ask for your password." },
          {
            type: 1, id: 14,
            components: [
              { type: 2, id: 15, style: 5, label: "Learn more", url: "https://support.discord.com/" },
              { type: 2, id: 16, style: 2, label: "It was me", custom_id: "dismiss", emoji: { name: "👍" } },
            ],
          },
        ],
      },
    ],
  });
  dispatch("MESSAGE_CREATE", dispatched(notice, origin));
  const deployed = post(GENERAL, statusBot, "Deploy **v2.4** finished.", now + 1, {
    components: () => [
      {
        type: 1, id: 1,
        components: [
          { type: 2, id: 2, style: 3, label: "Approve", custom_id: "ok" },
          { type: 2, id: 3, style: 4, label: "Roll back", custom_id: "fail" },
          { type: 2, id: 4, style: 2, label: "Retry", custom_id: "retry", disabled: true },
          { type: 2, id: 5, style: 5, label: "Logs", url: "https://example.com/logs" },
        ],
      },
      {
        type: 1, id: 6,
        components: [{
          type: 3, id: 7, custom_id: "environment", placeholder: "Pick an environment",
          options: [
            { label: "Staging", value: "staging", description: "staging.example.com", emoji: { name: "🧪" } },
            { label: "Production", value: "production", description: "example.com", emoji: { name: "🚀" } },
          ],
        }],
      },
      {
        type: 1, id: 8,
        components: [
          { type: 2, id: 9, style: 1, label: "Write notes", custom_id: "form" },
          { type: 2, id: 10, style: 2, label: "Check later", custom_id: "slow" },
          { type: 2, id: 11, style: 2, label: "Take survey", custom_id: "survey" },
        ],
      },
      {
        type: 1, id: 12,
        components: [{
          type: 3, id: 13, custom_id: "checks", placeholder: "Checks to run", min_values: 1, max_values: 3,
          options: [
            { label: "Unit tests", value: "unit", emoji: { name: "🧩" }, default: true },
            { label: "Screenshots", value: "screenshots", emoji: { name: "📸" } },
            { label: "Load test", value: "load", description: "Takes ten minutes", emoji: { name: "🏋️" } },
          ],
        }],
      },
    ],
  });
  dispatch("MESSAGE_CREATE", dispatched(deployed, origin));
  const shots = (["before.png", "after.png"] as const).map((filename, index) => {
    const tint = index ? [90, 200, 140] : [220, 110, 90];
    const draw = (w: number, h: number) => png(w, h, (x, y) => [tint[0]! * x / w, tint[1]!, tint[2]! * y / h, 255].map(Math.round));
    return addFile({ id: snowflake(now + 2, 1 + index), channel: GENERAL, filename, contentType: "image/png", data: draw(640, 400), width: 640, height: 400, draw });
  });
  const notes = addFile({
    id: snowflake(now + 2, 3), channel: GENERAL, filename: "release-notes.txt", contentType: "text/plain",
    data: new TextEncoder().encode("Faster start, fewer bugs.\n"),
  });
  const report = post(GENERAL, statusBot, "", now + 2, {
    files: [...shots, notes],
    flags: IS_COMPONENTS_V2,
    components: (origin) => [
      { type: 10, id: 1, content: "## Release report\nScreens before and after, and the notes." },
      { type: 12, id: 2, items: shots.map((shot) => ({ media: unfurled(shot, origin) })) },
      { type: 13, id: 3, file: unfurled(notes, origin), name: notes.filename, size: notes.data.length },
    ],
  });
  dispatch("MESSAGE_CREATE", dispatched(report, origin));
  return notice.id;
}

// --- Environments -------------------------------------------------------------
// With --env, the fixture made above is emptied and the env's content fills
// the same stores: people in userById, history through post(), DMs in
// privates, attachments through addFile(), pictures in uploadedPictures for
// the CDN, voice states and streams. Its servers are plain objects, as the
// fillers are, in `world`, which READY, member lists, op 8 and op 37 use in
// place of "Server". See testing/fake_discord_env.ts for the format.

type EnvServer = {
  id: string;
  name: string;
  icon: string | null;
  owner: string;
  roles: (typeof serverRoles)[number][];
  channels: GuildChannel[];
  /** Its members by user id: their roles' ids and nickname. */
  members: Map<string, { roles: string[]; nick: string | null }>;
};
type World = {
  guilds: EnvServer[];
  byId: Map<string, EnvServer>;
  /** Each server's channels' server, by channel id. */
  channelGuild: Map<string, EnvServer>;
  email: string;
  profiles: Map<string, { bio: string; pronouns: string; banner: string | null; accent_color: number | null }>;
  /** What viewers of a stream are sent, by stream key, when the env gave a video. */
  recordings: Map<string, typeof recordings & { fps?: number }>;
};
const ENV_IDS = 1_450_000_000_000_000_000n;

/** The controls that make sense in any env: those that report, or act on
 *  the account's own session and calls. The rest name the fixture's people
 *  and channels. */
const GENERIC_CONTROLS = new Set([
  "media-requests", "history", "forwards", "gif-selects", "nitro", "profile", "profile-reset", "server-profile", "health", "presence", "logouts",
  "voice-identifies", "voice-asks", "voice-open", "voice-changes", "call-audio", "call-video", "voice-link", "voice-drop", "voice-move", "voice-kick",
  "stream-move", "stream-drop", "sessions", "other-session", "cookies", "list-requests", "audit-log", "slow", "gateway-reconnect", "gateway-close", "qr-scan",
  "qr-confirm", "qr-captcha", "qr-exchanges", "qr-cancel", "qr-expire", "voice-audio", "video", "stream-codec", "reactor-pages",
  "reactor-removals", "reaction-clears", "burst-reactions", "flag-edits", "thread-searches", "thread-creates", "thread-members", "thread-settings", "forum-tags", "typed", "acks", "invites",
  "invite-joins", "invite-captcha", "invite-form", "event-interest", "gift-redeems", "oauth-authorizations", "mfa", "soundboard-sends", "custom-call-sounds", "voice-effects",
  "devices", "account-changes", "account-state", "totp-code", "linked-state", "domain-proved", "family-state", "boost-state", "gift-state", "quest-state", "remote-logins", "data-state", "reports",
  "shop-large", "shop-pictures",
]);

/** A status's emoji as the env gives it, Unicode or `<:name:id>`, as Discord sends it. */
function statusEmoji(emoji: string): { name: string; id: string | null; animated?: boolean } {
  const custom = /^<(a?):(\w+):(\d+)>$/.exec(emoji);
  if (!custom) return { name: emoji, id: null };
  return { name: custom[2]!, id: custom[3]!, ...(custom[1] ? { animated: true } : {}) };
}

/** A presence as the env describes it. */
function envPresence(person: { status?: Status; playing?: string; customStatus?: CustomStatus; mobile?: boolean }) {
  const status = person.status ?? "online";
  const custom = person.customStatus;
  return {
    status,
    activities: [
      ...(custom
        ? [{ type: 4, name: "Custom Status", ...(custom.text ? { state: custom.text } : {}), ...(custom.emoji ? { emoji: statusEmoji(custom.emoji) } : {}) }]
        : []),
      ...(person.playing ? [{ type: 0, name: person.playing }] : []),
    ],
    ...(person.mobile ? { client_status: { mobile: status } } : {}),
  };
}

function applyEnv({ env, dir }: { env: Env; dir: string }): World {
  const now = Date.now();
  let ids = 0n;
  const newId = () => (ENV_IDS + ids++).toString();
  for (const store of [messages, byId, privates, files, scaled, relationships, readStates, voice, streams, pins, threads, userById]) {
    store.clear();
  }
  for (const id of Object.keys(presences)) delete presences[id];
  lastId = 0n;

  /** A picture file as a CDN hash; `fallback` without a file, null for none. */
  const pictureHash = (path: string | null | undefined, fallback: string | null) => {
    if (path === null) return null;
    if (path === undefined) return fallback;
    const media = readMedia(dir, path);
    const hash = `env${crc32(media.data).toString(16).padStart(8, "0")}`;
    uploadedPictures.set(hash, { type: media.contentType, data: media.data });
    return hash;
  };

  const me = env.me ?? {};
  Object.assign(users.alice, {
    username: me.username ?? users.alice.username,
    global_name: me.name ?? me.username ?? users.alice.global_name,
    avatar: pictureHash(me.avatar, users.alice.avatar),
    decoration: undefined,
    nameplate: undefined,
    style: undefined,
    effect: undefined,
    ...collectiblesOf(me),
  });
  userById.set(ALICE, users.alice);
  nitro = me.nitro ?? nitro;
  presences[ALICE] = envPresence(me);
  // Her status and custom status, as her settings keep them.
  const custom = me.customStatus;
  const status = new Uint8Array([
    ...(me.status ? protoBytes(1, protoBytes(1, text(me.status === "offline" ? "invisible" : me.status))) : []),
    ...(custom
      ? protoBytes(2, new Uint8Array([
          ...(custom.text ? protoBytes(1, text(custom.text)) : []),
          ...(custom.emoji ? (({ name, id }) => [
            ...(id ? protoFixed64(2, BigInt(id)) : []), ...protoBytes(3, text(name)),
          ])(statusEmoji(custom.emoji)) : []),
        ]))
      : []),
  ]);
  settings = Buffer.from(status.length ? protoBytes(11, status) : new Uint8Array()).toString("base64");

  const byKey = new Map<string, User>([["me", users.alice]]);
  const profiles: World["profiles"] = new Map();
  for (const person of env.people ?? []) {
    if (byKey.has(person.key)) throw new Error(`env: two people are "${person.key}"`);
    const username = person.username ?? person.key;
    const user: User = {
      id: newId(), username, global_name: person.name ?? username, avatar: pictureHash(person.avatar, `${person.key}1`),
      ...(person.bot ? { bot: true } : {}),
      ...collectiblesOf(person),
    };
    byKey.set(person.key, user);
    userById.set(user.id, user);
    presences[user.id] = envPresence(person);
    if (person.relationship) relationships.set(user.id, { friend: 1, blocked: 2, incoming: 3, outgoing: 4 }[person.relationship]);
    profiles.set(user.id, {
      bio: person.bio ?? "", pronouns: person.pronouns ?? "", banner: pictureHash(person.banner, null),
      accent_color: person.accentColor ? parseColor(person.accentColor) : null,
    });
  }
  const who = (key: string) => {
    const user = byKey.get(key);
    if (!user) throw new Error(`env: nobody is "${key}"`);
    return user;
  };

  // Each channel's messages, posted once all are known, oldest first, so
  // their ids follow their times.
  const pending: { channel: string; server?: EnvServer; spec: EnvMessage; ms: number }[] = [];
  const unread = new Map<string, Unread & { dm: boolean }>();
  const queue = (channel: string, list: EnvMessage[] = [], read: Unread & { dm: boolean }, server?: EnvServer) => {
    messages.set(channel, []);
    unread.set(channel, read);
    let ms = now - (list.length + 1) * 60_000;
    for (const spec of list) {
      ms = spec.at ? parseTime(spec.at, now) : ms + 60_000;
      pending.push({ channel, server, spec, ms });
    }
  };

  for (const dm of env.dms ?? []) {
    const id = newId();
    privates.set(id, { type: 1, recipients: [who(dm.with)] });
    queue(id, dm.messages, { ...dm, dm: true });
  }
  for (const group of env.groups ?? []) {
    const id = newId();
    privates.set(id, { type: 3, recipients: group.with.map(who), ...(group.name ? { name: group.name } : {}) });
    queue(id, group.messages, { ...group, dm: true });
  }

  const channelGuild = new Map<string, EnvServer>();
  const recordingsByStream: World["recordings"] = new Map();
  const guilds = (env.servers ?? []).map((spec) => {
    const id = newId();
    const roles = [
      { ...serverRoles[0]!, id },
      ...(spec.roles ?? []).map((role, index, all) => ({
        id: newId(), name: role.name, permissions: role.permissions ?? "0", position: all.length - index,
        color: parseColor(role.color), hoist: !!role.hoist, managed: false, mentionable: !!role.mentionable, flags: 0,
      })),
    ];
    const owner = who(spec.owner ?? "me");
    const server: EnvServer = { id, name: spec.name, icon: pictureHash(spec.icon, null), owner: owner.id, roles, channels: [], members: new Map() };
    for (const entry of spec.members ?? []) {
      const member = typeof entry === "string" ? { who: entry } : entry;
      const held = (member.roles ?? []).map((name) => {
        const role = roles.find((role) => role.name === name);
        if (!role) throw new Error(`env: ${spec.name} has no role "${name}"`);
        return role.id;
      });
      server.members.set(who(member.who).id, { roles: held, nick: member.nick ?? null });
    }
    const join = (user: User) => {
      if (!server.members.has(user.id)) server.members.set(user.id, { roles: [], nick: null });
    };
    join(users.alice);
    join(owner);
    const channel = (made: NonNullable<typeof spec.channels>[number], position: number, parent: string | null) => {
      const channelId = newId();
      channelGuild.set(channelId, server);
      if (made.type === "voice") {
        server.channels.push(guildChannel(channelId, made.name, 2, position, parent, id));
        for (const seat of made.people ?? []) {
          const user = who(seat.who);
          join(user);
          voice.set(user.id, {
            guild: id, channel: channelId, self_mute: !!seat.mute, self_deaf: !!seat.deaf, session: `voice-${user.id}`,
            self_video: !!seat.video, self_stream: !!seat.stream, mute: !!seat.serverMute, deaf: !!seat.serverDeaf,
          });
          if (!seat.stream) continue;
          const key = streamKey(id, channelId, user.id);
          streams.set(key, { viewers: new Set(), paused: false });
          if (typeof seat.stream === "string") {
            const recording = readRecording(dir, seat.stream);
            recordingsByStream.set(key, { vp8: ivf(recording.vp8), h264: annexB(recording.h264), fps: recording.fps });
          }
        }
        return;
      }
      server.channels.push(Object.assign(guildChannel(channelId, made.name, 0, position, parent, id), { topic: made.topic ?? null }));
      for (const message of made.messages ?? []) join(who(message.from));
      queue(channelId, made.messages, { ...made, dm: false }, server);
    };
    (spec.channels ?? []).forEach((made, index) => channel(made, index, null));
    (spec.categories ?? []).forEach((category, index) => {
      const categoryId = newId();
      server.channels.push(guildChannel(categoryId, category.name, 4, index, null, id));
      category.channels.forEach((made, position) => channel(made, position, categoryId));
    });
    // Her notifications follow the server's default: all messages.
    settingsOf(id).message_notifications = 3;
    return server;
  });

  // The text of a message: `<@key>`, `<#name>` and `<@&name>` as Discord's mentions.
  const mentions = (content: string, server?: EnvServer) =>
    content
      .replace(/<@([^\d&!>][^>]*)>/g, (_, key: string) => `<@${who(key).id}>`)
      .replace(/<#([^\d>][^>]*)>/g, (all, name: string) => {
        const found = server?.channels.find((channel) => channel.name === name && channel.type !== 4);
        return found ? `<#${found.id}>` : all;
      })
      .replace(/<@&([^\d>][^>]*)>/g, (all, name: string) => {
        const found = server?.roles.find((role) => role.name === name);
        return found ? `<@&${found.id}>` : all;
      });
  const named = new Map<string, Message>();
  let attached = 0;
  for (const { channel, server, spec, ms } of pending.sort((a, b) => a.ms - b.ms)) {
    const files = (spec.files ?? []).map((entry) => {
      const { path, name, spoiler } = typeof entry === "string" ? { path: entry, name: undefined, spoiler: false } : entry;
      const media = readMedia(dir, path);
      const filename = `${spoiler ? "SPOILER_" : ""}${name ?? basename(path)}`;
      const poster = media.poster;
      return addFile({
        id: snowflake(ms, 1 + (attached++ % 4000)), channel, filename, contentType: media.contentType, data: media.data,
        ...(media.width ? { width: media.width, height: media.height } : {}),
        ...(poster ? { draw: () => poster } : {}),
      });
    });
    const reply = spec.reply === undefined ? undefined : named.get(`${channel}:${spec.reply}`)?.id;
    if (spec.reply !== undefined && !reply) throw new Error(`env: no message "${spec.reply}" before its reply`);
    const message = post(channel, who(spec.from), mentions(spec.text ?? "", server), ms, { files, ...(reply ? { reply } : {}) });
    if (spec.id) named.set(`${channel}:${spec.id}`, message);
    for (const reaction of spec.reactions ?? []) {
      message.reactions.push({ name: reaction.emoji, id: null, users: new Set(reaction.by.map((key) => who(key).id)) });
    }
    if (spec.pinned) pins.set(channel, [{ message, at: ms }, ...(pins.get(channel) ?? [])]);
  }

  // What she has read: all but each channel's `unread` newest messages.
  for (const [channel, read] of unread) {
    const list = messages.get(channel)!;
    if (list.length === 0) continue;
    const count = Math.min(read.unread ?? 0, list.length);
    const last = count < list.length ? list[list.length - 1 - count]!.id : (BigInt(list[0]!.id) - 1n).toString();
    readStates.set(channel, { last, mentions: read.mentions ?? (read.dm ? count : 0) });
  }

  return {
    guilds,
    byId: new Map(guilds.map((server) => [server.id, server])),
    channelGuild,
    email: me.email ?? `${users.alice.username}@example.org`,
    profiles,
    recordings: recordingsByStream,
  };
}

/** An env server as READY lists it, and invites name it. */
function envGuild(server: EnvServer) {
  const channels = server.channels.map((channel) =>
    channel.type === 0 ? { ...channel, last_message_id: messages.get(channel.id)?.at(-1)?.id ?? null } : channel,
  );
  return {
    id: server.id,
    properties: {
      id: server.id, name: server.name, owner_id: server.owner, icon: server.icon, banner: null, splash: null,
      description: null, features: [], preferred_locale: "en-US", verification_level: 0, default_message_notifications: 0,
      explicit_content_filter: 0, mfa_level: 0, nsfw_level: 0, premium_tier: 0,
      system_channel_id: channels.find((channel) => channel.type === 0)?.id ?? null, afk_channel_id: null, afk_timeout: 300,
    },
    channels,
    roles: server.roles,
    emojis: [],
    stickers: [],
    threads: [],
    stage_instances: [],
    guild_scheduled_events: [],
    activity_instances: [],
    member_count: server.members.size,
    joined_at: JOINED_AT,
    large: false,
    lazy: true,
    premium_subscription_count: 0,
    data_mode: "full",
    version: 1,
  };
}

/** A member of a server as events carry it: of an env server, with its roles
 *  and nickname, else of "Server". */
function memberIn(guild: string | null | undefined, user: User) {
  const server = guild ? world?.byId.get(guild) : undefined;
  if (!server) return member(user);
  const held = server.members.get(user.id);
  return { ...member(user, held?.roles ?? []), nick: held?.nick ?? null, avatar: null, banner: null, communication_disabled_until: null };
}

/** An env server's member list, as Discord groups it: those online under
 *  their highest hoisted role, or Online, then everyone offline, each group
 *  by name. */
function envMemberList(server: EnvServer, id: string) {
  const offline = (user: User) => (presences[user.id]?.status ?? "offline") === "offline";
  const name = (user: User) => server.members.get(user.id)?.nick ?? user.global_name ?? user.username;
  const people = [...server.members.keys()].map((user) => userById.get(user)!).sort((a, b) => name(a).localeCompare(name(b)));
  const hoisted = server.roles.filter((role) => role.hoist).sort((a, b) => b.position - a.position);
  const groupOf = (user: User) => {
    if (offline(user)) return "offline";
    const held = server.members.get(user.id)!.roles;
    return hoisted.find((role) => held.includes(role.id))?.id ?? "online";
  };
  const groups = [...hoisted.map((role) => role.id), "online", "offline"]
    .map((group) => ({ id: group, count: people.filter((user) => groupOf(user) === group).length }))
    .filter((group) => group.count > 0);
  const items = groups.flatMap((group) => [
    { group },
    ...people
      .filter((user) => groupOf(user) === group.id)
      .map((user) => ({ member: { ...memberIn(server.id, user), presence: { user: { id: user.id }, client_status: {}, ...presences[user.id] } } })),
  ]);
  return {
    guild_id: server.id,
    id,
    member_count: people.length,
    online_count: people.filter((user) => !offline(user)).length,
    groups,
    ops: [{ op: "SYNC", range: [0, 99], items }],
  };
}

/** Op 8 for an env server: members found by name, or these users. */
function envMembersChunk(server: EnvServer, d: any) {
  const people = [...server.members.keys()].map((id) => userById.get(id)!);
  const query = typeof d.query === "string" ? d.query.toLowerCase() : undefined;
  const ids: string[] = d.user_ids ?? [];
  const found = query !== undefined
    ? people.filter((user) => [user.username, user.global_name].some((name) => name.toLowerCase().startsWith(query))).slice(0, d.limit || 100)
    : people.filter((user) => ids.includes(user.id));
  dispatch("GUILD_MEMBERS_CHUNK", {
    guild_id: server.id,
    members: found.map((user) => memberIn(server.id, user)),
    chunk_index: 0,
    chunk_count: 1,
    ...(query === undefined ? { not_found: ids.filter((id) => !found.some((user) => user.id === id)) } : {}),
    ...(d.nonce ? { nonce: d.nonce } : {}),
  });
}

/** READY_SUPPLEMENTAL for an env: each server's voice states and the
 *  members in them, and the presences of friends and people she has DMs
 *  with who aren't offline, as Discord sends them. */
function envReadySupplemental(world: World) {
  const inVoice = (server: EnvServer) => [...voice].filter(([, state]) => state.guild === server.id);
  const known = new Set([
    ...[...relationships].filter(([, type]) => type === 1).map(([id]) => id),
    ...[...privates.values()].flatMap((channel) => channel.recipients.map((user) => user.id)),
  ]);
  return {
    guilds: world.guilds.map((server) => ({
      id: server.id,
      voice_states: inVoice(server).map(([user, state]) => {
        const { guild_id: _, ...wire } = wireVoiceState(user, state);
        return wire;
      }),
      embedded_activities: [],
      activity_instances: [],
    })),
    merged_members: world.guilds.map((server) =>
      inVoice(server).map(([id]) => {
        const { user: _, ...profile } = memberIn(server.id, userById.get(id)!);
        return profile;
      }),
    ),
    merged_presences: {
      guilds: world.guilds.map(() => []),
      friends: [...known].filter((id) => presences[id] && presences[id].status !== "offline").map((id) => ({ user_id: id, ...presences[id] })),
    },
    lazy_private_channels: [],
    disclose: [],
    game_invites: [],
  };
}

/** GET /users/{id}/profile in an env: the person's bio, pronouns, banner and
 *  colour, their member in an env server asked for, and the servers shared. */
function envProfile(world: World, user: User, guild: string | null) {
  const profile = world.profiles.get(user.id) ?? { bio: "", pronouns: "", banner: null, accent_color: null };
  const server = guild ? world.byId.get(guild) : undefined;
  return {
    user: { ...wireUser(user), banner: profile.banner, accent_color: profile.accent_color, bio: profile.bio },
    user_profile: { ...profile, profile_effect: user.effect ? { id: user.effect, expires_at: null } : null },
    ...(server?.members.has(user.id)
      ? { guild_member_profile: guildMemberProfile(user.id, server.id), guild_member: { ...memberIn(server.id, user), bio: "" } }
      : {}),
    mutual_guilds: user.id === ALICE
      ? []
      : world.guilds
          .filter((server) => server.members.has(user.id))
          .map((server) => ({ id: server.id, nick: server.members.get(user.id)!.nick })),
    mutual_friends: [],
    badges: [],
    premium_type: null,
  };
}

if (env) {
  world = applyEnv(env);
  // The env's people in voice, seated without a word, started their calls
  // as the fixture's did.
  voiceStarted.clear();
  syncVoiceStarted(Math.floor(Date.now() / 1000) - 47 * 60, false);
  // The env's servers, in its order: without a list, clients sort them
  // their own way, as BACKCORD does by name.
  const list = world.guilds.map((server) => [...folderEntry([server.id])]).flat();
  settings = Buffer.concat([Buffer.from(settings, "base64"), protoBytes(14, new Uint8Array(list))]).toString("base64");
}

// --- Control ----------------------------------------------------------------

let chat: ReturnType<typeof setInterval> | undefined;
let busy: ReturnType<typeof setInterval> | undefined;
let busyCount = 0;
// Channels Alice said she was typing in, oldest first.
const typed: string[] = [];
// Each read acknowledgement's channels, oldest first.
const acks: string[][] = [];
/** Alice's manual acknowledgements, Mark Unread's, oldest first. */
const manualAcks: { channel_id: string; message_id: string; mention_count: number }[] = [];
// Game Mentions' games, as GET /games answers, and what was searched for.
const MENTION_GAMES = [
  {
    id: "1402418696126992445",
    name: "Starfall Tactics",
    summary: "Fleets in space.",
    companies: [{ name: "Orbit Games", roles: [1, 2] }],
    first_release_date: "2019-04-02T00:00:00+00:00",
    websites: [{ url: "https://starfall.example", category: 1 }],
  },
  { id: "1158877933042143272", name: "Moss Garden", supplemental_game_data: { summary: "A quiet garden." } },
];
const gameSearches: string[] = [];
/** Server Insights' lists asked for, oldest first. */
const insightsAsks: { list: string; query: string }[] = [];
/** "Server"'s Server Insights, by list, two days of each. */
const INSIGHTS: Record<string, unknown[]> = (() => {
  const days = ["2026-12-01T00:00:00", "2026-12-02T00:00:00"];
  const both = (each: (day: string, at: number) => Record<string, unknown>[]) => days.flatMap((day, at) => each(day, at).map((row) => ({ day_pt: day, ...row })));
  return {
    "growth-activation/overview": both((_, at) => [{ new_members: 3 + at, new_communicators: 1 }]),
    "engagement/overview": both((_, at) => [{ visitors: 40 + 10 * at, communicators: 8, messages: 120, speaking_minutes: 30 }]),
    "growth-activation/membership": both((_, at) => [{ total_membership: 250 + at }]),
    "growth-activation/joins": both((_, at) => [{ joins: 4 + at }]),
    "growth-activation/retention": both(() => [{ new_members: 4, pct_retained: 0.25 }]),
    "growth-activation/joins-by-source": both(() => [{ invites: 3, discovery_joins: 1, vanity_joins: 0, hubs_joins: 0, bot_joins: 0, integration_joins: 0, other_joins: 0, total_joins: 4 }]),
    "growth-activation/joins-by-invite-link": both(() => [{ invite_link: "fakeinvite", joins: 2 }]),
    "growth-activation/leavers": both(() => [{ days_in_guild: "0-1", leavers: 1 }, { days_in_guild: "30+", leavers: 2 }]),
    "engagement/base": both(() => [{ visitors: 40, communicators: 8, pct_communicators: 0.2, messages: 120, messages_per_communicator: 15, speaking_minutes: 30 }]),
    "engagement/text-channels": both((_, at) => [{ channel_id: "1400000000000000101", channel_name: "general", participators: 20, communicators: 5 + at, messages_sent: 100 }]),
    "engagement/voice-channels": both(() => [{ channel_id: "1400000000000000102", channel_name: "Lounge", participators: 3, communicators: 2, messages_sent: 0 }]),
    "engagement/muters": both(() => [{ days_in_guild: "7-30", muters: 1 }]),
    "audience/participators-by-platform": both(() => [{ platform: "desktop", participators: 30 }, { platform: "mobile", participators: 12 }]),
    "audience/participators-by-reg-country": both(() => [{ country_code: "IT", participators: 25 }, { country_code: "US", participators: 17 }]),
    "audience/new-members-by-discord-tenure": both(() => [{ tenure: "0-30 days", new_members: 1 }]),
    "audience/participators-by-guild-tenure": both(() => [{ tenure: "1 year+", participators: 20 }]),
  };
})();
/** The App Directory's searches, oldest first. */
const directorySearches: { query: string; category: number | null; page: number }[] = [];
/** The App Directory's apps, as its entries read. */
const DIRECTORY_APPS = [
  {
    id: "1450000000000000001", name: "Dicey", icon: "dicey", description: "Rolls dice",
    categories: [{ id: 1, name: "Games" }],
    install_params: { scopes: ["bot", "applications.commands"], permissions: "2048" },
    integration_types_config: { "0": {}, "1": { oauth2_install_params: { scopes: ["applications.commands"], permissions: "0" } } },
    directory_entry: {
      guild_count: 1200, short_description: "Roll dice with friends", detailed_description: "Rolls **any** dice.", supported_locales: ["en-US"],
      carousel_items: [{ type: 1, url: "https://example.org/dicey.png", proxy_url: "https://media.discordapp.net/dicey.png" }],
      popular_application_commands: [{ id: "1", name: "roll", description: "Rolls a die" }],
      external_urls: [{ name: "Website", url: "https://dicey.example" }],
    },
  },
  {
    id: "1450000000000000002", name: "Diceroller Pro", icon: null, description: "More dice",
    categories: [{ id: 1, name: "Games" }],
    install_params: { scopes: ["applications.commands"], permissions: "0" },
    directory_entry: { guild_count: 50, short_description: "Even more dice", supported_locales: [] },
  },
  {
    id: "1450000000000000003", name: "Dice Guard", icon: null, description: "Moderates dice",
    categories: [{ id: 2, name: "Moderation" }],
    install_params: { scopes: ["bot"], permissions: "8" },
    directory_entry: { guild_count: 9, short_description: "Keeps dice fair", supported_locales: [] },
  },
  {
    id: "1450000000000000004", name: "Sitely", icon: null, description: "A site",
    categories: [{ id: 2, name: "Moderation" }],
    custom_install_url: "https://sitely.example/add",
    directory_entry: { guild_count: 3, short_description: "Installs from its site", supported_locales: [] },
  },
];
// The HypeSquad houses Alice asked for, oldest first; 0 for leaving.
const hypesquad: number[] = [];
/** Each GET /users/@me/mentions's query string, oldest first, and the
 *  mentions Alice took off her list. */
const mentionQueries: string[] = [];
const mentionsDeleted = new Set<string>();
/** Alice's notification center, the inbox's For You, the newest first. */
const notificationItems = [
  {
    id: snowflake(Date.now() - 60_000), type: "friend_request_pending", item_enum: null,
    body: "**Carol** sent you a friend request.", acked: false, completed: false, deeplink: "https://discord.com/channels/@me",
    other_user: { id: users.carol!.id, username: "carol", global_name: "Carol", avatar: "carol1" },
  },
  {
    id: snowflake(Date.now() - 3_600_000), type: "reaction_sent", item_enum: null,
    body: "**Bob** reacted to your message.", acked: false, completed: false, deeplink: "https://discord.com/channels/@me",
    other_user: { id: users.bob!.id, username: "bob", global_name: "Bob", avatar: "bob1" },
  },
];
/** Alice's saved messages, the newest saved first, as PUT and DELETE
 *  /users/@me/saved-messages/{channel}/{message} leave them. */
const saved: {
  channel_id: string;
  message_id: string;
  guild_id: string | null;
  at: number;
  author_summary: string;
  channel_summary: string;
  message_summary: string;
  notes: string;
  due_at: string | null;
}[] = [];
let chatCount = 0;

function chatTick(origin: string) {
  const message = post(GENERAL, users.bob, `Live ${sample(chatCount)}`, Date.now());
  chatCount++;
  dispatch("MESSAGE_CREATE", dispatched(message, origin));
}

/** API requests that sent back the device cookie, and how often it was set. */
const cookieCounts = { set: 0, returned: 0 };

/** Sets a device cookie on the first API answer, as Discord does, and counts
 *  the requests that send it back. */
function withDeviceCookie(req: Request, response: Response) {
  if (/(^|;\s*)__dcfduid=fake-device(;|$)/.test(req.headers.get("cookie") ?? "")) {
    cookieCounts.returned++;
    return response;
  }
  cookieCounts.set++;
  const headers = new Headers(response.headers);
  headers.append("set-cookie", "__dcfduid=fake-device; Max-Age=31536000; Path=/; HttpOnly");
  return new Response(response.body, { status: response.status, statusText: response.statusText, headers });
}

// Private test diagnostics: how much media the UI actually asks for.
const mediaRequests = { avatars: 0, previews: 0 };
// The query of each request for a channel's messages, oldest first.
const historyRequests: string[] = [];
// Each forward's channel and its X-Context-Properties, oldest first.
const forwards: { target: string; context: string }[] = [];
const server = Bun.serve<SocketData>({
  hostname: args.host,
  port: Number(args.port),
  async fetch(req, server) {
    const url = new URL(req.url);
    const path = url.pathname;
    const origin = url.origin;
    if (world && path.startsWith("/_control/") && !GENERIC_CONTROLS.has(path.slice("/_control/".length))) {
      return new Response("not in this environment\n", { status: 400 });
    }
    if (path === "/_control/media-requests") {
      if (req.method === "POST") Object.assign(mediaRequests, { avatars: 0, previews: 0 });
      return Response.json(mediaRequests);
    }
    if (path === "/_control/history") {
      if (req.method === "POST") historyRequests.length = 0;
      return Response.json(historyRequests);
    }
    if (path === "/_control/forwards") return Response.json(forwards);
    if (req.method === "GET") {
      if (/^\/(icons|avatars|banners|embed\/avatars|guilds)\//.test(path)) mediaRequests.avatars++;
      if (/^\/(attachments|media\/attachments|external)\//.test(path)) mediaRequests.previews++;
    }
    // Slowed, so loading states can be seen: history, attachments and links' pictures.
    if (slowMs > 0 && req.method === "GET" && (/\/channels\/\d+\/messages$/.test(path) || path.startsWith("/attachments/") || path.startsWith("/external/"))) {
      await Bun.sleep(slowMs);
    }
    if (path === "/" && req.headers.get("upgrade")?.toLowerCase() === "websocket") {
      const compress = url.searchParams.get("compress");
      if (compress && compress !== "zlib-stream" && compress !== "zstd-stream") {
        return new Response("only zlib-stream and zstd-stream compression are supported", { status: 400 });
      }
      const session = `fake-session-${++sessions}`;
      if (server.upgrade(req, { data: { sequence: 0, identified: false, session, origin, zlib: compress === "zlib-stream", zstd: compress === "zstd-stream" } })) {
        return undefined;
      }
      return new Response("upgrade failed", { status: 400 });
    }
    if (path === "/remote-auth/" && req.headers.get("upgrade")?.toLowerCase() === "websocket") {
      if (req.headers.get("origin") !== "https://discord.com") return new Response("bad origin", { status: 403 });
      if (server.upgrade(req, { data: { sequence: 0, identified: false, session: "", origin, remoteAuth: {} } })) {
        return undefined;
      }
      return new Response("upgrade failed", { status: 400 });
    }
    if (path === "/voice/" && req.headers.get("upgrade")?.toLowerCase() === "websocket") {
      if (Date.now() < voiceAway) return new Response("away", { status: 503 });
      if (server.upgrade(req, { data: { sequence: 0, identified: false, session: "", origin, voice: true } })) {
        return undefined;
      }
      return new Response("upgrade failed", { status: 400 });
    }
    if (sendBreaks.size && req.method === "POST" && /^\/api\/v9\/channels\/\d+\/messages$/.test(path)) {
      const sent: any = await req.clone().json();
      const breaks = sendBreaks.get(String(sent.content));
      if (breaks) breaks.tries++;
      if (breaks && breaks.left > 0) {
        breaks.left--;
        await api(req, path.slice("/api/v9".length), origin);
        // Never answered: Bun closes the connection once it's idle this long.
        server.timeout(req, 1);
        await new Promise<never>(() => {});
      }
    }
    if (path.startsWith("/api/v9/")) {
      const response = await api(req, path.slice("/api/v9".length), origin);
      return withDeviceCookie(req, response);
    }
    if (req.method === "GET" && path.startsWith("/attachments/")) {
      return serveFile(path.slice("/attachments/".length), url, req.headers.get("range"));
    }
    // The games Discord detects, from its CDN as the desktop client asks:
    // with the version it has, the answer is that it's unchanged.
    if (req.method === "GET" && path === "/detectables/games-v1.json") {
      const etag = 'W/"fixture-games"';
      if (req.headers.get("if-none-match") === etag) return new Response(null, { status: 304, headers: { etag } });
      return Response.json(DETECTABLE_GAMES, { headers: { etag } });
    }
    // The GIF provider's pictures.
    const gif = req.method === "GET" ? path.match(/^\/_gifs\/([a-z]+)\.(webp|gif)$/) : null;
    if (gif) {
      const file = Bun.file(new URL(`gifs/${gif[1]}.${gif[2]}`, fixtures));
      if (!(await file.exists())) return notFound();
      return new Response(file, { headers: { "content-type": `image/${gif[2]}` } });
    }
    const favorite = req.method === "GET" ? path.match(/^\/_favorites\/(\d+)\.(gif|webp)$/) : null;
    const favoriteGif = favorite && envFavorites?.[Number(favorite[1])];
    if (favoriteGif) {
      return new Response(favoriteGif.media.data, { headers: { "content-type": favoriteGif.media.contentType } });
    }
    if (path === "/_control/gif-selects") return Response.json(gifSelects);
    if (req.method === "GET" && path.startsWith("/media/attachments/")) {
      return serveFile(path.slice("/media/attachments/".length), url, req.headers.get("range"));
    }
    // Discord's CDN: server icons, avatars and banners, and those uploaded
    // as they came.
    // Discord's own assets, such as the large pictures of badges' levels.
    if (req.method === "GET" && /^\/assets\/content\/[0-9a-f]+\.svg$/.test(path)) {
      const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="156" height="100" viewBox="0 0 156 100"><rect width="156" height="100" rx="16" fill="#7a8a99"/></svg>`;
      return new Response(svg, { headers: { "content-type": "image/svg+xml" } });
    }
    // The large catalogue's pictures, each noted as it's asked for.
    const large = shopLarge && req.method === "GET" ? largePicture(path) : null;
    if (shopLarge && large) {
      const { delay, since } = shopLarge;
      const asked: (typeof shopPictures)[number] = {
        path, sku: large.sku, kind: large.kind, moving: large.frames > 1, at: Date.now() - since, done: null, bytes: 0,
      };
      shopPictures.push(asked);
      if (large.part === "animated") collectibleAnimations++;
      const [made] = await Promise.all([largeDrawnFile(path, large), Bun.sleep(delay)]);
      asked.done = Date.now() - since;
      asked.bytes = made.length;
      return new Response(made, { headers: { "content-type": "image/png" } });
    }
    // Activities' pictures: games' icons and assets, and Spotify's covers.
    const effectLayer = req.method === "GET" ? path.match(/^\/assets\/profile_effects\/(\d+)\/(\w+)\.png$/) : null;
    if (effectLayer && profileEffects.has(effectLayer[1]!)) {
      return new Response(effectPicture(effectLayer[2]!), { headers: { "content-type": "image/png" } });
    }
    // A frame's layers: a brass bar with a knob for the staple, and a
    // brass edge down either side for the border.
    const frameLayer = req.method === "GET" ? path.match(/^\/media\/v1\/collectibles-shop\/(\d+)\/([12])\/static$/) : null;
    if (frameLayer) {
      const brass = [196, 150, 60, 255];
      const picture = frameLayer[2] === "1"
        ? png(460, 110, (x, y) => (y > 70 && y < 90) || Math.hypot(x - 230, y - 60) < 40 ? brass : [0, 0, 0, 0])
        : png(460, 200, (x) => x < 14 || x >= 446 ? brass : [0, 0, 0, 0]);
      return new Response(picture, { headers: { "content-type": "image/png" } });
    }
    const movingBanner = req.method === "GET" ? path.match(/^\/banners\/\d+\/a_[a-z]+\.(gif|webp)$/) : null;
    // As WebP, the moving version only with `animated=true`, as Discord's
    // CDN gives it; without, its first frame.
    if (movingBanner && (movingBanner[1] === "gif" || url.searchParams.get("animated") === "true")) {
      return new Response(Bun.file(new URL("gifs/hello.gif", fixtures)), { headers: { "content-type": "image/gif" } });
    }
    const collectible = req.method === "GET" ? path.match(COLLECTIBLES_PATH) : null;
    if (collectible) {
      if (collectible[2] === "animated") collectibleAnimations++;
      return new Response(collectiblePicture(collectible[1]!, collectible[2] === "animated"), { headers: { "content-type": "image/png" } });
    }
    if (req.method === "GET" && /^\/(app-icons\/\d+\/[a-z0-9]+\.png|app-assets\/\d+\/[a-z0-9]+\.png|spotify\/[A-Za-z0-9]+)$/.test(path)) {
      return new Response(picture(path), { headers: { "content-type": "image/png" } });
    }
    if (req.method === "GET" && /^\/(icons\/\d+|avatars\/\d+|banners\/\d+|splashes\/\d+|role-icons\/\d+|clan-badges\/\d+|badge-icons|embed\/avatars|guilds\/\d+\/users\/\d+\/(avatars|banners))\/[^/]+\.(png|webp)$/.test(path)) {
      // Asked for as WebP, as Discord's client asks, or as PNG.
      const uploaded = uploadedPictures.get(path.slice(path.lastIndexOf("/") + 1, path.lastIndexOf(".")));
      if (uploaded) return new Response(uploaded.data, { headers: { "content-type": uploaded.type } });
      return new Response(picture(path), { headers: { "content-type": "image/png" } });
    }
    if (req.method === "POST" && path === "/_control/nitro") {
      nitro = !url.searchParams.has("off");
      dispatch("USER_UPDATE", { ...wireUser(users.alice), premium_type: nitro ? 2 : 0 });
      return new Response(nitro ? "Alice has Nitro\n" : "Alice has no Nitro\n");
    }
    if (path === "/_control/profile") {
      const { global_name, avatar } = users.alice;
      return Response.json({ global_name, avatar, ...aliceProfile });
    }
    if (req.method === "POST" && path === "/_control/profile-reset") {
      Object.assign(users.alice, { global_name: "Alice", avatar: "alice1", clan: null, ...aliceLook, style: undefined, effect: undefined });
      Object.assign(aliceProfile, { bio: "", pronouns: "", banner: null, accent_color: null, theme_colors: null });
      aliceFrame = null;
      aliceBoard = [];
      dispatch("USER_UPDATE", { ...wireUser(users.alice), premium_type: nitro ? 2 : 0 });
      return new Response("Alice's profile is as it started\n");
    }
    if (path === "/_control/server-profile") {
      return Response.json({ nick: memberNicks.get(ALICE) ?? null, ...serverProfile(ALICE) });
    }
    if (req.method === "PUT" && path.startsWith("/_upload/")) {
      const upload = uploads.get(decodeURIComponent(path.slice("/_upload/".length)));
      if (!upload) return notFound();
      upload.data = new Uint8Array(await req.arrayBuffer());
      return new Response(null, { status: 200 });
    }
    if (path === "/_control/health") return new Response("ok\n");
    if (path === "/_control/presence") return Response.json(alicePresence);
    if (req.method === "POST" && path === "/_control/other-session") {
      // Alice's phone comes online playing a song, as SESSIONS_REPLACE
      // lists every session of hers with what each shows.
      const own = [...sockets].filter(ws => ws.data.identified).map(ws => ({
        session_id: ws.data.session, status: "online", activities: [], active: true,
        client_info: { client: "web", os: "linux", version: 0 },
      }));
      const song = {
        type: 2, name: "Spotify", id: "spotify:1", application_id: null, created_at: Date.now(),
        details: "Song on the phone", state: "An artist", sync_id: "4uLU6hMCjMI75M1A2tKUQC",
        timestamps: { start: Date.now() - 30_000, end: Date.now() + 150_000 },
        assets: { large_image: "spotify:ab67616d0000b273", large_text: "An album" },
      };
      // With more than one session, Discord puts a merged one, "all", first.
      dispatch("SESSIONS_REPLACE", [{
        session_id: "all", status: "online", active: true,
        client_info: { client: "unknown", os: "unknown", version: 0 },
        activities: [song],
      }, ...own, {
        session_id: "fake-phone", status: "online", active: true,
        client_info: { client: "mobile", os: "ios", version: 0 },
        activities: [song],
      }]);
      return new Response("online\n");
    }
    if (path === "/_control/settings") return Response.json({ settings, reads: settingsReads });
    if (req.method === "POST" && path === "/_control/bob-away") {
      // Bob goes idle with a custom status, as his friends hear it.
      presences[users.bob.id] = {
        status: "idle",
        activities: [{ type: 4, name: "Custom Status", state: "brb, making tea", emoji: { name: "🍵" } }],
      };
      dispatch("PRESENCE_UPDATE", { user: { id: users.bob.id }, client_status: {}, ...presences[users.bob.id] });
      return new Response("Bob is away\n");
    }
    if (req.method === "POST" && path === "/_control/bob-mobile") {
      presences[users.bob.id] = { status: "online", activities: [], client_status: { mobile: "online" } };
      dispatch("PRESENCE_UPDATE", { user: { id: users.bob.id }, ...presences[users.bob.id] });
      return new Response("Bob is on his phone\n");
    }
    if (req.method === "POST" && path === "/_control/churn-start") {
      let turn = 0;
      clearInterval(churn);
      churn = setInterval(() => {
        const person = listed[(turn++ * 7) % listed.length]!;
        changeMembers(() => {
          presences[person.id] = presences[person.id]!.status === "offline"
            ? lookPresence(listed.indexOf(person))
            : { status: "offline", activities: [] };
          dispatch("PRESENCE_UPDATE", { user: { id: person.id }, client_status: {}, ...presences[person.id] });
        });
      }, 100);
      return new Response("churn\n");
    }
    if (req.method === "POST" && path === "/_control/churn-stop") {
      clearInterval(churn);
      return new Response("no churn\n");
    }
    if (req.method === "POST" && path === "/_control/bob-offline") {
      presences[users.bob.id] = { status: "offline", activities: [] };
      dispatch("PRESENCE_UPDATE", { user: { id: users.bob.id }, client_status: {}, ...presences[users.bob.id] });
      return new Response("Bob is offline\n");
    }
    if (path === "/_control/logouts") return Response.json(logouts);
    if (path === "/_control/sign-ins") return Response.json(signIns);
    if (req.method === "POST" && path === "/_control/stage") {
      if (!stageMade) {
        stageMade = true;
        // Its chat, beside the stage, as any voice channel's.
        messages.set(TOWN_HALL, []);
        dispatch("CHANNEL_CREATE", guildChannels().find((made) => made.id === TOWN_HALL));
      }
      return new Response("Town Hall is a stage in Server\n");
    }
    if (req.method === "POST" && path === "/_control/stage-audience") {
      const body: any = await req.json().catch(() => ({}));
      const user = String(body.user ?? "");
      if (!userById.has(user) || !stageMade) return new Response("no such person or no stage\n", { status: 400 });
      const before = voice.get(user);
      voice.set(user, {
        guild: GUILD, channel: TOWN_HALL, self_mute: true, self_deaf: false, session: `voice-stage-${user}`,
        suppress: true, request: body.hand ? new Date().toISOString() : null,
      });
      moved(user, before, origin);
      return new Response("in the audience\n");
    }
    if (req.method === "POST" && path === "/_control/stage-invite") {
      const state = voice.get(ALICE);
      if (state?.channel !== TOWN_HALL) return new Response("Alice isn't on the stage\n", { status: 400 });
      state.suppress = false;
      state.request = new Date().toISOString();
      announce(ALICE);
      return new Response("Alice is invited to speak\n");
    }
    if (path === "/_control/stage-changes") return Response.json(stageChanges);
    if (path === "/_control/stage-starts") return Response.json(stageStarts);
    if (path === "/_control/devices") return Response.json(authSessions.map((session) => session.id_hash));
    if (path === "/_control/account-changes") return Response.json(accountChanges);
    if (path === "/_control/domain-proved") {
      domainProved = true;
      return json({});
    }
    if (path === "/_control/linked-state") return Response.json({ connections, tokens: oauthTokens.map((token) => token.id) });
    if (path === "/_control/family-state") {
      if (req.method === "POST") {
        const side = url.searchParams.get("as");
        if (side !== "parent" && side !== "teen" && side !== "none") return new Response("as=parent, teen or none\n", { status: 400 });
        familySide = side;
        familyLinks = null;
      }
      return Response.json(Object.fromEntries(familyNow().map((link) => [link.other, link.link_status])));
    }
    if (path === "/_control/boost-state") return Response.json(boostSlots);
    if (path === "/_control/billing-orders") return Response.json(billingOrders);
    if (req.method === "POST" && path === "/_control/billing") {
      billingMode = url.searchParams.get("mode") ?? "";
      return new Response(`billing: ${billingMode || "as usual"}\n`);
    }
    if (path === "/_control/gift-state") return Response.json(giftCodes.map((one) => one.code));
    if (path === "/_control/shop-purchases") return Response.json(shopPurchases);
    if (path === "/_control/shop-previews") return Response.json(shopPreviews);
    if (req.method === "POST" && path === "/_control/shop-large") {
      shopLarge = url.searchParams.has("off")
        ? null
        : {
          delay: Math.max(0, Number(url.searchParams.get("delay") ?? 50) || 0), since: Date.now(),
          times: Math.min(40, Math.max(1, Math.round(Number(url.searchParams.get("times"))) || 1)),
          frames: Math.min(10, Math.max(1, Number(url.searchParams.get("frames")) || 1)),
        };
      shopPictures = [];
      return new Response(shopLarge ? `the Shop sells its large catalogue, each picture after ${shopLarge.delay} ms\n` : "the Shop sells its few products\n");
    }
    if (path === "/_control/shop-pictures") {
      if (req.method === "POST") shopPictures = [];
      return Response.json(shopPictures);
    }
    if (path === "/_control/reports") return Response.json(reportsTaken);
    if (path === "/_control/quest-state") return Response.json({ statuses: quests.map((quest) => quest.user_status), ...questsHeard });
    if (path === "/_control/data-state") return Response.json({ ...dataState, consented: consents, categories: emailCategories });
    if (path === "/_control/account-state") return Response.json({ ...accountState, keys: securityKeys.map((found) => found.id) });
    if (path === "/_control/totp-code") return new Response(totpCode(url.searchParams.get("secret") ?? "") ?? "");
    if (path === "/_control/voice-open") {
      return Response.json({
        open: [...voiceSockets].map((ws) => ws.data.stream ?? "call").sort(),
        cameUp: Object.fromEntries(cameUpTimes),
      });
    }
    if (path === "/_control/voice-asks") return Response.json(voiceAsks);
    if (path === "/_control/voice-identifies") return Response.json(voiceIdentifies);
    if (path === "/_control/voice-changes") return Response.json(voiceChanges);
    if (path === "/_control/channel-info") return Response.json(channelInfoRequests);
    if (path === "/_control/voice-statuses") return Response.json(voiceStatusSets);
    if (req.method === "POST" && path === "/_control/activity") {
      activityRunning = !url.searchParams.has("stop");
      dispatch("EMBEDDED_ACTIVITY_UPDATE_V2", activityInstance());
      return new Response(`Watch Together ${activityRunning ? "runs" : "ended"} in the Lounge\n`);
    }
    if (path === "/_control/move-limit") {
      if (req.method === "POST") {
        const body: any = await req.json().catch(() => ({}));
        Object.assign(moveLimit, { limit: 10, window: 10, taken: 0, reset: 0, refused: 0 }, body);
      }
      return Response.json(moveLimit);
    }
    if (req.method === "POST" && path === "/_control/voice-crowd") {
      const count = Number(await req.text());
      const made = () => guild().channels.filter((made) => made.id === CROWD || made.id === HALL);
      for (const user of voiceCrowd) {
        const before = voice.get(user);
        voice.delete(user);
        moved(user, before, origin);
      }
      for (const gone of made()) dispatch("CHANNEL_DELETE", gone);
      voiceCrowd.length = 0;
      for (let at = 0; at < count; at++) voiceCrowd.push(String(1400000000000100000n + BigInt(at)));
      for (const channel of made()) dispatch("CHANNEL_CREATE", channel);
      voiceCrowd.forEach((id, at) => {
        userById.set(id, { id, username: `crowd${at}`, global_name: `Crowd ${at}`, avatar: null });
        voice.set(id, { guild: GUILD, channel: CROWD, self_mute: false, self_deaf: false, session: `voice-crowd-${at}` });
        moved(id, undefined, origin);
      });
      return new Response(`${count} people in Crowd\n`);
    }
    if (req.method === "POST" && path === "/_control/voice-batch") {
      const query = new URL(req.url).searchParams;
      const asked: any = await req.json().catch(() => []);
      if (query.has("raw")) {
        dispatch("VOICE_STATE_UPDATE_BATCH", asked);
        return new Response("sent\n");
      }
      const states = [];
      for (const { user, channel } of asked) {
        const who = userById.get(user);
        if (!who) return new Response(`nobody is ${user}\n`, { status: 404 });
        const before = voice.get(user);
        const session = before?.session ?? `voice-${who.username}`;
        if (channel) voice.set(user, { self_mute: false, self_deaf: false, ...before, guild: GUILD, channel, session });
        else voice.delete(user);
        states.push({ ...wireVoiceState(user, voice.get(user)), session_id: session, member: memberIn(GUILD, who) });
      }
      const bare = states.map(({ guild_id: _, ...state }) => state);
      dispatch("VOICE_STATE_UPDATE_BATCH", query.has("servers") ? { guilds: [{ id: GUILD, voice_states: bare }] } : { guild_id: GUILD, voice_states: bare });
      if (query.has("also")) for (const state of states) dispatch("VOICE_STATE_UPDATE", state);
      return new Response(`told of ${states.length} at once\n`);
    }
    if (req.method === "POST" && path === "/_control/voice-reset") {
      // Bob, Carol and Dave back in the Lounge as they started, after a
      // test moved or disconnected them.
      for (const [user, state] of startingVoice()) {
        if (user === users.bob.id) continue;
        const before = voice.get(user);
        voice.set(user, state);
        moved(user, before, origin);
      }
      return new Response("Carol and Dave are back in the Lounge\n");
    }
    if (path === "/_control/call-audio") return Response.json(Object.fromEntries(callAudio));
    if (path === "/_control/call-video") {
      return json({
        cameras: [...callCameras.values()].map(({ key: _, ...camera }) => camera),
        wants: Object.fromEntries(callWants),
        watchers: [...cameraWatchers.values()].map(({ timer: _, resend: _resend, repairs: _repairs, ...watcher }) => watcher),
        repairs: cameraRepairs,
      });
    }
    if (req.method === "POST" && path === "/_control/camera") {
      const query = new URL(req.url).searchParams;
      const name = query.get("who") ?? "bob";
      const filmer = filmers[name];
      const state = filmer && voice.get(filmer.user);
      if (!filmer || !state) return new Response(`${name} isn't in a call\n`, { status: 409 });
      state.self_video = !query.has("off");
      announce(filmer.user);
      const calls = [...voiceSockets].filter((ws) => !ws.data.stream && ws.data.callKey && callChannel(ws) === state.channel);
      for (const ws of calls) {
        if (state.self_video) offerCamera(ws, name, true);
        else withdrawCamera(ws, name);
      }
      return new Response(`${name}'s camera is ${state.self_video ? "on" : "off"} in ${calls.length} call(s)\n`);
    }
    if (path === "/_control/soundboard-sends") return Response.json(soundboardSends);
    if (path === "/_control/custom-call-sounds") return Response.json(customCallSounds);
    if (path === "/_control/voice-effects") return Response.json(voiceEffects);
    if (req.method === "POST" && path === "/_control/soundboard-play") {
      const who = url.searchParams.get("user") ?? "bob";
      const user = Object.values(users).find((found) => found.username === who);
      const id = url.searchParams.get("sound") ?? SOUND_APPLAUSE;
      const sound = [...DEFAULT_SOUNDS, ...serverSounds].find((found) => found.sound_id === id);
      if (!user || !sound) return new Response("no such person or sound\n", { status: 400 });
      return playSound(user.id, sound)
        ? new Response(`${user.username} played ${sound.name}\n`)
        : new Response(`${user.username} isn't in voice\n`, { status: 409 });
    }
    if (req.method === "POST" && path === "/_control/soundboard-add") {
      const added: SoundboardSound = {
        sound_id: snowflake(Date.now(), serverSounds.length), name: url.searchParams.get("name") ?? "New sound",
        volume: 1, emoji_id: null, emoji_name: "🔔", guild_id: GUILD, user_id: users.bob.id, available: true,
      };
      serverSounds.push(added);
      dispatch("GUILD_SOUNDBOARD_SOUND_CREATE", added);
      return new Response(`${added.sound_id}\n`);
    }
    if (req.method === "POST" && path === "/_control/bob-speak") {
      const calls = [...voiceSockets].filter((ws) => !ws.data.stream && ws.data.callKey);
      const spoke = calls.filter((ws) => bobSpeaks(ws)).length;
      return new Response(`Bob speaks in ${spoke} call(s)\n`, { status: spoke ? 200 : 409 });
    }
    if (req.method === "POST" && path === "/_control/voice-link") {
      voiceLink.ping = Number(url.searchParams.get("ping") ?? 0);
      voiceLink.loss = Number(url.searchParams.get("loss") ?? 0);
      return new Response(`heartbeat ACKs ${voiceLink.ping} ms late, ${voiceLink.loss}% of call audio lost\n`);
    }
    if (req.method === "POST" && path === "/_control/discovery-drop") {
      discovery.drop = Number(url.searchParams.get("count") ?? 1);
      return new Response(`passing over the next ${discovery.drop} address discovery ask(s)\n`);
    }
    if (req.method === "GET" && path === "/_control/discovery-drop") {
      return Response.json({ dropped: discovery.dropped, answered: discovery.answered });
    }
    if (req.method === "POST" && path === "/_control/voice-discovery") {
      discoveryOff = url.searchParams.has("off");
      return new Response(`address discovery ${discoveryOff ? "ignored" : "answered"}\n`);
    }
    if (req.method === "POST" && path === "/_control/voice-drop") {
      const calls = [...voiceSockets].filter((ws) => !ws.data.stream && ws.data.callKey);
      voiceAway = Date.now() + Number(url.searchParams.get("away") ?? 0) * 1000;
      if (url.searchParams.get("code") === "4006") {
        voiceToken = MOVED_VOICE_TOKEN;
        voiceGone = calls.length > 0;
        callSessions.clear();
        for (const ws of calls) ws.close(4006, "Session is no longer valid.");
      } else {
        for (const ws of calls) ws.close(4015, "Voice server crashed.");
      }
      // With ?maybe=1 it's fine that no call is up.
      const fine = calls.length > 0 || url.searchParams.has("maybe");
      return new Response(`dropped ${calls.length} call connection(s)\n`, { status: fine ? 200 : 409 });
    }
    if (req.method === "POST" && path === "/_control/voice-move") {
      // Discord moves Alice's call in the server to another voice server: it
      // names the new one, and the old one closes with 4014 once she's there.
      // Someone moving her to ?channel=ID on another voice server goes as on
      // Discord: her voice state says where, the old server closes her call
      // with 4014 (or ?code=), and the new one is named 40 ms later.
      const state = voice.get(ALICE);
      if (!state?.guild) return new Response("Alice isn't in a server's voice channel\n", { status: 409 });
      const name = (token = MOVED_VOICE_TOKEN) => {
        voiceToken = MOVED_VOICE_TOKEN;
        for (const ws of sockets) {
          if (ws.data.session !== state.session) continue;
          send(ws, 0, { guild_id: state.guild, token, endpoint: voiceEndpoint(ws) }, "VOICE_SERVER_UPDATE");
        }
      };
      const from = state.channel;
      const named = url.searchParams.get("named");
      const to = url.searchParams.get("channel");
      // Without a channel, ?named=refused names a server that doesn't take
      // her, while the old one still would, alone there; asked again, Discord
      // names one that does.
      if (!to && named === "refused") {
        const kept = voiceToken;
        name(STALE_VOICE_TOKEN);
        voiceToken = kept;
        voiceGone = true;
        nextMoved = true;
        return new Response("moved Alice's call to a server that refuses it\n");
      }
      if (!to) {
        name();
        return new Response("moved Alice's call\n");
      }
      state.channel = to;
      announce(ALICE);
      // ?named=before names the new server while the old one still has her;
      // ?named=twice names one first that no longer takes her (4006).
      if (named === "before") name();
      if (named === "twice") name(STALE_VOICE_TOKEN);
      // ?code=4022 closes it as Discord does when a bot moves her: Call
      // terminated, after which the old session neither resumes nor
      // identifies again (4006).
      const code = Number(url.searchParams.get("code") ?? 4014);
      // ?opening closes a call still connecting too.
      const opening = url.searchParams.has("opening");
      const closing = [...voiceSockets].filter((ws) => !ws.data.stream && (ws.data.callKey || opening));
      if (code === 4022) {
        voiceToken = MOVED_VOICE_TOKEN;
        for (const ws of closing) {
          for (const [session, ssrc] of callSessions) if (ssrc === ws.data.ssrc) callSessions.delete(session);
        }
      }
      for (const ws of closing) ws.close(code, code === 4022 ? "Disconnected: Call terminated." : "Disconnected.");
      // Unless she left meanwhile: the token would change under her next
      // call, which nobody would tell of it.
      if (named !== "before") {
        setTimeout(() => {
          const now = voice.get(ALICE);
          if (now?.session === state.session && now.channel === to) name();
        }, Number(url.searchParams.get("late") ?? 40));
      }
      // ?crossed: her client said something of herself, such as a mute,
      // before it heard of the move. Discord takes that for going back.
      if (url.searchParams.has("crossed")) {
        const d = { guild_id: state.guild, channel_id: from, self_mute: state.self_mute, self_deaf: state.self_deaf, self_video: state.self_video };
        const hers = [...sockets].find((ws) => ws.data.session === state.session);
        if (hers) gatewayMessage(hers, JSON.stringify({ op: 4, d }));
      }
      return new Response(`moved Alice to ${to}\n`);
    }
    if (req.method === "POST" && path === "/_control/voice-kick") {
      // Someone disconnects Alice from voice: her voice state has no
      // channel, and the voice server closes her call with 4014.
      const before = voice.get(ALICE);
      if (!before?.guild) return new Response("Alice isn't in a server's voice channel\n", { status: 409 });
      voice.delete(ALICE);
      moved(ALICE, before, origin);
      for (const ws of voiceSockets) if (!ws.data.stream && ws.data.callKey) ws.close(4014, "Disconnected.");
      // ?crossed: a mute sent before she heard of it comes 100 ms later,
      // which Discord takes for joining again.
      if (url.searchParams.has("crossed")) {
        const d = { guild_id: before.guild, channel_id: before.channel, self_mute: true, self_deaf: before.self_deaf, self_video: false };
        setTimeout(() => {
          const hers = [...sockets].find((ws) => ws.data.session === before.session);
          if (hers && !voice.get(ALICE)) gatewayMessage(hers, JSON.stringify({ op: 4, d }));
        }, 100);
      }
      return new Response("disconnected Alice from voice\n");
    }
    if (req.method === "POST" && path === "/_control/elsewhere") {
      // Alice joins the Lounge on another client, such as her phone, or
      // with ?leave leaves it there. Discord gives that client her voice
      // state, and the voice server ends calls of hers with 4014.
      const before = voice.get(ALICE);
      if (url.searchParams.has("leave")) {
        if (before?.session !== OTHER_CLIENT) return new Response("Alice isn't in voice on another client\n", { status: 409 });
        voice.delete(ALICE);
      } else {
        if (before) endStream(streamKey(before.guild, before.channel, ALICE), "user_requested");
        voice.set(ALICE, { guild: GUILD, channel: LOUNGE, self_mute: false, self_deaf: false, session: OTHER_CLIENT });
        for (const ws of voiceSockets) if (!ws.data.stream && ws.data.callKey) ws.close(4014, "Disconnected.");
      }
      moved(ALICE, before, origin);
      return new Response(url.searchParams.has("leave") ? "Alice left on another client\n" : "Alice joined the Lounge on another client\n");
    }
    if (req.method === "POST" && path === "/_control/stream-viewer") {
      // Someone starts watching, or with ?stop stops watching, a stream:
      // ?user=bob watches Alice's, or with &of=bob, Bob's.
      const viewer = users[url.searchParams.get("user") ?? ""];
      const streamer = users[url.searchParams.get("of") ?? "alice"];
      if (!viewer || !streamer) return new Response("name a user and a streamer\n", { status: 400 });
      const found = [...streams.entries()].find(([key]) => key.endsWith(`:${streamer.id}`));
      if (!found) return new Response("no such stream\n", { status: 409 });
      const [key, stream] = found;
      const decodes = url.searchParams.get("decodes")?.toUpperCase().split(",");
      stream.decodes ??= new Map();
      if (url.searchParams.has("stop")) {
        stream.viewers.delete(viewer.id);
        stream.decodes.delete(viewer.id);
      } else {
        stream.viewers.add(viewer.id);
        if (decodes) stream.decodes.set(viewer.id, decodes);
      }
      for (const record of received.values()) if (record.stream === key) chooseStreamCodec(record);
      dispatch("STREAM_UPDATE", wireStream(key, stream));
      return new Response(`${[...stream.viewers].length} watching ${key}\n`);
    }
    if (req.method === "POST" && path === "/_control/stream-drop") {
      // Discord's side drops Alice's stream connection: cut, as a TLS
      // connection closed without close_notify, or closed with ?code=.
      const key = (await req.text()).trim();
      const code = url.searchParams.get("code");
      const dropped = [...voiceSockets].filter((ws) => ws.data.stream === key && ws.data.ssrc !== undefined && received.has(ws.data.ssrc + 1));
      for (const ws of dropped) code ? ws.close(Number(code), "Session is no longer valid.") : ws.terminate();
      return new Response(`dropped ${dropped.length} stream connection(s)\n`, { status: dropped.length ? 200 : 409 });
    }
    if (req.method === "POST" && path === "/_control/stream-move") {
      // Discord moves a stream Alice is in to another server, named by a new
      // STREAM_CREATE, then STREAM_SERVER_UPDATE.
      const key = (await req.text()).trim();
      const stream = streams.get(key);
      const state = voice.get(ALICE);
      if (!stream || !state) return new Response("no such stream\n", { status: 409 });
      for (const ws of sockets) {
        if (ws.data.session !== state.session) continue;
        send(ws, 0, { ...wireStream(key, stream), rtc_server_id: "fake-rtc-moved" }, "STREAM_CREATE");
        send(ws, 0, streamServer(ws, key), "STREAM_SERVER_UPDATE");
      }
      return new Response(`moved ${key}\n`);
    }
    if (path === "/_control/sessions") return Response.json(sessionCounts);
    if (path === "/_control/cookies") return Response.json(cookieCounts);
    if (path === "/_control/list-requests") return Response.json(listRequests);
    if (path === "/_control/note-reads") return Response.json(noteReads);
    if (path === "/_control/badge-reads") return Response.json(badgeReads);
    if (path === "/_control/collectible-animations") return Response.json(collectibleAnimations);
    if (req.method === "POST" && path === "/_control/note-elsewhere") {
      const id = url.searchParams.get("user") ?? "";
      const note = url.searchParams.get("note") ?? "";
      if (note) notes.set(id, note);
      else notes.delete(id);
      dispatch("USER_NOTE_UPDATE", { id, note });
      return new Response("changed\n");
    }
    if (path === "/_control/audit-log") return Response.json(auditLog);
    if (path === "/_control/automod") return Response.json(automodSent);
    if (req.method === "POST" && path === "/_control/automod-reset") {
      resetAutomod();
      return new Response("ok\n");
    }
    if (req.method === "POST" && path === "/_control/audit-entries") {
      const body: any = await req.json().catch(() => ({}));
      const count = Number(body.count) || 0;
      const start = Date.now() - count * 60_000;
      for (let n = 0; n < count; n++) {
        logAudit(72, users.dave.id, { options: { channel_id: GENERAL, count: "1" } }, users.bob.id, start + n * 60_000);
      }
      return new Response(`${auditEntries.length} entries\n`);
    }
    if (req.method === "POST" && path === "/_control/members") {
      const body: any = await req.json().catch(() => ({}));
      if (body.indexing === true) membersIndexing = true;
      if (body.count !== undefined) {
        const count = Number(body.count) || 0;
        if (count === 0) extraMembers.length = 0;
        for (let n = 0; n < count; n++) {
          const index = extraMembers.length + 1;
          extraMembers.push({ id: String(1300000000000000000n + BigInt(index) * 4194304000n), username: `member_${index}`, global_name: null, avatar: null });
        }
      }
      return new Response(`${searchable().length} members\n`);
    }
    if (req.method === "POST" && path === "/_control/audit-reset") {
      seedAudit();
      return new Response("ok\n");
    }
    if (req.method === "POST" && path === "/_control/bans") {
      const body: any = await req.json().catch(() => ({}));
      const count = Number(body.count) || 0;
      for (let n = 0; n < count; n++) {
        const id = String(1500000000000000000n + BigInt(bans.size + 1));
        bans.set(id, { user: wireUser({ id, username: `banned_${bans.size + 1}`, global_name: null, avatar: null }), reason: n % 2 ? null : "Raid" });
      }
      return new Response(`${bans.size} bans\n`);
    }
    if (req.method === "POST" && path === "/_control/member-leaves") {
      const user = userById.get((await req.text()).trim());
      if (user === undefined) return new Response("no such member\n", { status: 404 });
      removed.add(user.id);
      dispatch("GUILD_MEMBER_REMOVE", { guild_id: GUILD, user: wireUser(user) });
      return new Response(`${user.username} left\n`);
    }
    if (req.method === "POST" && path === "/_control/member-joins") {
      const user = userById.get((await req.text()).trim());
      if (user === undefined) return new Response("no such member\n", { status: 404 });
      removed.delete(user.id);
      dispatch("GUILD_MEMBER_ADD", { guild_id: GUILD, ...member(user) });
      // The rows the session has still hold them, as no operation took them
      // away: the list syncs afresh.
      dispatch("GUILD_MEMBER_LIST_UPDATE", memberList());
      return new Response(`${user.username} joined\n`);
    }
    if (path === "/_control/member-updates") return Response.json([...memberUpdateGuilds]);
    if (req.method === "POST" && path === "/_control/members-reset") {
      changeMembers(() => {
        const changed = [...memberRoles.keys(), ...memberNicks.keys(), ...timeouts.keys()];
        resetMembers();
        for (const id of new Set(changed)) memberUpdated(userById.get(id)!);
      });
      return new Response("members as they were\n");
    }
    // Bob times Alice out for as many seconds as the body says, or ends it with 0.
    if (req.method === "POST" && path === "/_control/timeout-alice") {
      const seconds = Number(await req.text()) || 0;
      if (seconds > 0) timeouts.set(ALICE, new Date(Date.now() + seconds * 1000).toISOString());
      else timeouts.delete(ALICE);
      changeMembers(() => memberUpdated(users.alice));
      return new Response(seconds > 0 ? `Alice is timed out for ${seconds} s\n` : "Alice's timeout ended\n");
    }
    // Bob invites Alice to join his Factorio, in their DM.
    if (req.method === "POST" && path === "/_control/game-invite") {
      const invite = post(DM_BOB, users.bob, "", Date.now(), { activity: { type: 1, application: FACTORIO, party: "bob-party" } });
      dispatch("MESSAGE_CREATE", dispatched(invite, ""));
      return new Response(`Bob invited Alice to play Factorio: ${invite.id}\n`);
    }
    // Bob invites Alice to listen along with his Spotify, in their DM.
    if (req.method === "POST" && path === "/_control/listen-invite") {
      const invite = post(DM_BOB, users.bob, "", Date.now(), { activity: { type: 3, party: `spotify:${users.bob.id}` } });
      dispatch("MESSAGE_CREATE", dispatched(invite, ""));
      return new Response(`Bob invited Alice to listen along: ${invite.id}\n`);
    }
    if (req.method === "POST" && path === "/_control/restyle-bob") {
      // Bob changes his display name and name style on another client:
      // GUILD_MEMBER_UPDATE carries his user, as Discord tells the servers
      // he's in.
      const name = (await req.text()).trim() || "Bobby";
      changeMembers(() => {
        Object.assign(users.bob, { global_name: name, style: { font: 7, effect: 2, colors: [0x112233, 0x445566] } });
        memberUpdated(users.bob);
      });
      return new Response(`Bob is ${name} now\n`);
    }
    // Alice's nickname in "Server" as the fake holds it, empty for none.
    if (req.method === "GET" && path === "/_control/alice-nick") {
      return new Response(memberNicks.get(ALICE) ?? "");
    }
    if (req.method === "POST" && path === "/_control/rename-alice") {
      const nick = (await req.text()).trim();
      changeMembers(() => {
        if (nick) memberNicks.set(ALICE, nick);
        else memberNicks.delete(ALICE);
        memberUpdated(users.alice);
      });
      return new Response(nick ? `Bob renamed Alice ${nick}\n` : "Bob took Alice's nickname away\n");
    }
    if (req.method === "POST" && path === "/_control/slow") {
      slowMs = Number(await req.text()) || 0;
      return new Response(`history and media take ${slowMs} ms\n`);
    }
    if (req.method === "POST" && path === "/_control/send-break") {
      const count = url.searchParams.get("count") ?? "1";
      sendBreaks.set(await req.text(), { left: count === "all" ? Infinity : Number(count), tries: 0 });
      return new Response(`the next ${count} send(s) of it break\n`);
    }
    if (req.method === "POST" && path === "/_control/sends") {
      const text = await req.text();
      const posted = [...messages.values()].flat().filter((message) => message.content === text).length;
      return Response.json({ tries: sendBreaks.get(text)?.tries ?? 0, posted });
    }
    if (req.method === "POST" && path === "/_control/gateway-close") {
      const code = Number(url.searchParams.get("code") ?? 4004);
      for (const ws of sockets) if (ws.data.identified) ws.close(code, code === 4004 ? "Authentication failed." : "Closed by the test.");
      return new Response(`closed gateways with ${code}\n`);
    }
    if (req.method === "POST" && path === "/_control/gateway-reconnect") {
      // Discord's op 7: the client should drop the connection and resume.
      for (const ws of sockets) if (ws.data.identified) send(ws, 7, null);
      return new Response("asked gateways to reconnect\n");
    }
    if (path === "/_control/ready-kinds") return json(readyKinds);
    if (req.method === "POST" && path === "/_control/stale-sessions") {
      // As Discord does to some sessions up for hours: every stream is
      // refused to them, and given to the next.
      for (const ws of sockets) if (ws.data.identified) staleSessions.add(ws.data.session);
      return new Response("the sessions there are now may watch no stream\n");
    }
    if (path === "/_control/watch-asks") return json(watchAsks);
    if (req.method === "POST" && path === "/_control/offline-changes") {
      channelEdits.set(FORUM, { ...channelEdits.get(FORUM), name: "ideas-renamed" });
      deletedChannels.add(CREATE_ROOM);
      serverRoles.push(serverRole(nextId(Date.now()), "Night shift", 0, serverRoles.length));
      post(GENERAL, users.bob, "Posted while Alice was away", Date.now());
      for (const ws of sockets) if (ws.data.identified) send(ws, 9, false);
      return new Response("changed \"Server\" while Alice was away\n");
    }
    if (req.method === "POST" && path === "/_control/offline-delete") {
      deletedChannels.add((await req.text()).trim());
      unsyncedDeletes = url.searchParams.has("unsynced");
      for (const ws of sockets) if (ws.data.identified) send(ws, 9, false);
      return new Response("deleted it while Alice was away\n");
    }
    if (path === "/_control/bot") return Response.json(botSeen);
    if (req.method === "POST" && path === "/_control/refresh-token") {
      refreshingTo = (await req.text()).trim();
      // Op 9, not resumable: the client identifies again, and gets the new
      // login in READY.
      for (const ws of sockets) if (ws.data.identified) send(ws, 9, false);
      return new Response("the next READY refreshes the login\n");
    }
    if (req.method === "POST" && path === "/_control/qr-scan") {
      return eachRemoteLogin(async (ws, key) => {
        ws.data.remoteAuth!.scanned = true;
        const payload = `${ALICE}:0:${users.alice.avatar}:${users.alice.username}`;
        ws.send(JSON.stringify({ op: "pending_ticket", encrypted_user_payload: await seal(key, payload) }));
      });
    }
    if (req.method === "POST" && path === "/_control/qr-confirm") {
      return eachRemoteLogin((ws, key) => {
        if (!ws.data.remoteAuth!.scanned) return;
        const ticket = `fake-ticket-${crypto.randomUUID()}`;
        tickets.set(ticket, { key });
        ws.send(JSON.stringify({ op: "pending_login", ticket }));
        if (url.searchParams.has("close")) ws.close(1000);
      });
    }
    if (req.method === "POST" && path === "/_control/qr-captcha") {
      const captchas = [{ challenge: TICKET_CAPTCHA, solution: "solved" }];
      if (url.searchParams.has("twice")) {
        captchas.push({ challenge: SECOND_TICKET_CAPTCHA, solution: "second-solution" });
      }
      ticketCaptchas = captchas;
      rejectTicket = url.searchParams.has("reject");
      return new Response("the next ticket asks for a captcha\n");
    }
    if (path === "/_control/qr-exchanges") return json(qrExchanges);
    if (req.method === "POST" && path === "/_control/qr-cancel") {
      return eachRemoteLogin((ws) => {
        ws.send(JSON.stringify({ op: "cancel" }));
        ws.close(1000);
      });
    }
    if (req.method === "POST" && path === "/_control/qr-expire") {
      return eachRemoteLogin((ws) => ws.close(1000));
    }
    if (path === "/_control/voice-audio") {
      return json(Object.fromEntries([...callAudio].map(([ssrc, { speaking, ...call }]) => [ssrc, { ...call, speaking: speaking.at(-1) ?? null, spoke: speaking.includes(1) }])));
    }
    if (path === "/_control/video") {
      return json({
        received: [...received.values()].map(({ key: _, socket: _socket, ...stream }) => stream),
        watchers: [...watchers.values()].map(({ timer: _, resend: _resend, repairs: _repairs, ...watcher }) => watcher),
        repairs,
        previews,
        notified: streamNotifications,
      });
    }
    if (req.method === "POST" && path === "/_control/stream-codec") {
      const codec = (await req.text()).trim();
      if (codec !== "vp8" && codec !== "h264" && codec !== "h265" && codec !== "av1") return new Response("vp8, h264, h265 or av1\n", { status: 400 });
      streamCodec = codec;
      return new Response(`streams are ${codec}\n`);
    }
    if (req.method === "POST" && path === "/_control/chat-start") {
      clearInterval(chat);
      chat = setInterval(() => chatTick(origin), CHAT_INTERVAL);
      return new Response("chat started\n");
    }
    if (req.method === "GET" && path.startsWith("/external/")) {
      return serveExternal(path, url, req.headers.get("range")) ?? notFound();
    }
    // Discord's CDN: soundboard sounds.
    const sound = req.method === "GET" ? path.match(/^\/soundboard-sounds\/(\d+)$/) : null;
    if (sound) {
      if (DEFAULT_SOUNDS.some((found) => found.sound_id === sound[1])) {
        return new Response(soundFiles.mp3, { headers: { "content-type": "audio/mpeg" } });
      }
      if (serverSounds.some((found) => found.sound_id === sound[1])) {
        return new Response(soundFiles.ogg, { headers: { "content-type": "audio/ogg" } });
      }
      return notFound();
    }
    // Discord's CDN: custom emoji and stickers.
    if (req.method === "GET" && /^\/stickers\/\d+\.json$/.test(path)) {
      if (cdnDelay > 0) await Bun.sleep(cdnDelay);
      return new Response(Bun.file(new URL("./fixtures/sticker.json", import.meta.url)), {
        headers: { "content-type": "application/json" },
      });
    }
    const emoji = req.method === "GET" ? path.match(/^\/(emojis|stickers)\/(\d+)\.(png|gif|webp)$/) : null;
    if (emoji) {
      if (cdnDelay > 0) await Bun.sleep(cdnDelay);
      const size = Math.min(Number(url.searchParams.get("size")) || 128, 512);
      const uploaded = expressions.pictures.get(emoji[2]!);
      if (uploaded) return new Response(uploaded.data, { headers: { "content-type": uploaded.type } });
      if (emoji[3] === "gif") {
        return new Response(bouncing(size, 10, [124, 196, 255]), { headers: { "content-type": "image/gif" } });
      }
      return new Response(badge(emoji[2]!, size), { headers: { "content-type": "image/png" } });
    }
    if (req.method === "POST" && path === "/_control/showcase") {
      postShowcase(origin);
      return new Response("showcase posted\n");
    }
    if (req.method === "POST" && path === "/_control/clip") {
      postVideo(origin, url.searchParams.get("channel") ?? GENERAL);
      return new Response("video posted\n");
    }
    if (req.method === "POST" && path === "/_control/voice-message") {
      postVoiceMessage(origin, url.searchParams.get("channel") ?? GENERAL);
      return new Response("voice message posted\n");
    }
    if (req.method === "POST" && path === "/_control/components") {
      return new Response(`${postComponents(origin)}\n`);
    }
    if (req.method === "POST" && path === "/_control/unlooked-reply") {
      const channel = url.searchParams.get("channel") ?? GENERAL;
      const to = url.searchParams.get("to");
      if (!to) return new Response("to is required\n", { status: 400 });
      const message = post(channel, users.bob, "About that", Date.now(), { reply: to, unlooked: true });
      dispatch("MESSAGE_CREATE", dispatched(message, origin));
      return new Response(message.id);
    }
    if (req.method === "POST" && path === "/_control/welcome-embed") {
      postWelcome(origin, url.searchParams.get("channel") ?? GENERAL);
      return new Response("welcome posted\n");
    }
    if (req.method === "POST" && path === "/_control/embeds") {
      postEmbeds(origin, url.searchParams.get("channel") ?? GENERAL);
      return new Response("embeds posted\n");
    }
    if (req.method === "POST" && path === "/_control/gallery") {
      const now = Date.now();
      const shades: [string, number, number, number[]][] = [
        ["dawn.png", 1600, 1000, [240, 160, 90]],
        ["noon.png", 1000, 1600, [90, 170, 230]],
        ["dusk.png", 1200, 1200, [140, 90, 200]],
      ];
      const files = shades.map(([filename, width, height, [r, g, b]], index) => {
        const draw = (w: number, h: number) => png(w, h, (x, y) => [(r! * (w - x)) / w, (g! * (h - y)) / h, b!, 255].map(Math.round));
        return addFile({ id: snowflake(now, 10 + index), channel: GENERAL, filename, contentType: "image/png", data: draw(width, height), width, height, draw });
      });
      const message = post(GENERAL, users.bob, "Three from today", now, { files });
      dispatch("MESSAGE_CREATE", dispatched(message, origin));
      return new Response("gallery posted\n");
    }
    if (req.method === "POST" && path === "/_control/dm") {
      if (!privates.has(DM_DAVE)) {
        const channel: Private = { type: 1, recipients: [users.dave] };
        privates.set(DM_DAVE, channel);
        messages.set(DM_DAVE, []);
        dispatch("CHANNEL_CREATE", wirePrivate(DM_DAVE, channel, "objects"));
      }
      const message = post(DM_DAVE, users.dave, `Hi Alice, it's Dave (${messages.get(DM_DAVE)!.length + 1})`, Date.now());
      dispatch("MESSAGE_CREATE", dispatched(message, origin));
      return new Response("Dave wrote\n");
    }
    if (req.method === "POST" && path === "/_control/request") {
      if (url.searchParams.has("delete")) {
        const gone = messages.get(REQUEST_ERIN)!.pop()!;
        byId.delete(gone.id);
        dispatch("MESSAGE_DELETE", { id: gone.id, channel_id: REQUEST_ERIN });
        return new Response("Erin deleted a message\n");
      }
      const message = post(REQUEST_ERIN, strangers.erin!, "Never mind, I found it", Date.now());
      dispatch("MESSAGE_CREATE", dispatched(message, origin));
      return new Response("Erin wrote\n");
    }
    if (req.method === "POST" && path === "/_control/call") {
      const channel = url.searchParams.has("group") ? WEEKEND : DM_BOB;
      joinCall(users.bob.id, channel, origin);
      const others = privates.get(channel)!.recipients.map((user) => user.id).filter((user) => user !== users.bob.id);
      ring(channel, [ALICE, ...others], origin);
      return new Response("Bob is calling\n");
    }
    if (req.method === "POST" && path === "/_control/hang-up") {
      for (const [user, state] of [...voice]) {
        if (user === ALICE || state.guild) continue;
        const back = returnTo.get(user);
        returnTo.delete(user);
        if (back) voice.set(user, back);
        else voice.delete(user);
        moved(user, state, origin);
      }
      return new Response("everyone hung up\n");
    }
    if (req.method === "POST" && path === "/_control/hide-from-bots") {
      // The channel in the body is hidden from the Bots role, which gives it
      // a member list of its own; an empty body shows it again.
      const id = await req.text();
      const hidden = { id: BOTS, type: 0, allow: "0", deny: String(bit(10)) };
      for (const channel of guildChannels()) {
        const overwrites = channel.id === id ? [hidden] : [];
        if (JSON.stringify(channel.permission_overwrites) === JSON.stringify(overwrites)) continue;
        channelEdits.set(channel.id, { ...channelEdits.get(channel.id), permission_overwrites: overwrites });
        dispatch("CHANNEL_UPDATE", { ...channel, permission_overwrites: overwrites });
      }
      return new Response("hidden from Bots\n");
    }
    if (req.method === "POST" && path === "/_control/topic") {
      generalTopic = (await req.text()) || null;
      dispatch("CHANNEL_UPDATE", guild().channels.find((channel) => channel.id === GENERAL));
      return new Response("#general's topic changed\n");
    }
    if (req.method === "POST" && path === "/_control/thread-reply") {
      const message = post(plans.id, users.carol, "Bringing the map", Date.now());
      dispatch("MESSAGE_CREATE", dispatched(message, url.origin));
      return Response.json(message.id);
    }
    if (req.method === "POST" && path === "/_control/thread-start") {
      const now = Date.now();
      const thread = makeThread(nextId(now), "Movie night", users.bob, now, [users.bob.id]);
      dispatch("THREAD_CREATE", { ...wireThread(thread), newly_created: true });
      const notice = post(GENERAL, users.bob, thread.name, now, { type: 18, notice: thread.id });
      dispatch("MESSAGE_CREATE", dispatched(notice, url.origin));
      const first = post(thread.id, users.bob, "Friday at 8?", now);
      dispatch("MESSAGE_CREATE", dispatched(first, url.origin));
      return Response.json(thread.id);
    }
    if (req.method === "GET" && path === "/_control/reactor-pages") {
      return Response.json(reactorPages);
    }
    if (req.method === "GET" && path === "/_control/reactor-removals") {
      return Response.json(reactorRemovals);
    }
    if (req.method === "GET" && path === "/_control/burst-reactions") {
      return Response.json(burstReactions);
    }
    if (req.method === "GET" && path === "/_control/reaction-clears") {
      return Response.json(reactionClears);
    }
    if (req.method === "GET" && path === "/_control/flag-edits") {
      return Response.json(flagEdits);
    }
    if (req.method === "GET" && path === "/_control/edit-uploads") {
      return Response.json(editUploads);
    }
    if (req.method === "GET" && path === "/_control/searches") {
      return Response.json(searches);
    }
    if (req.method === "GET" && path === "/_control/thread-searches") {
      return Response.json(threadSearches);
    }
    if (req.method === "GET" && path === "/_control/thread-creates") {
      return Response.json(threadCreates);
    }
    if (req.method === "GET" && path === "/_control/thread-members") {
      return Response.json(threadMemberRequests);
    }
    if (req.method === "GET" && path === "/_control/thread-settings") {
      return Response.json(threadSettings);
    }
    if (req.method === "GET" && path === "/_control/thread-states") {
      return Response.json(threadStates);
    }
    if (req.method === "GET" && path === "/_control/forum-tags") {
      return Response.json(forumTagEdits);
    }
    if (req.method === "GET" && path === "/_control/post-data") {
      return Response.json(postDataRequests);
    }
    // Carol posts in #ideas, as Discord tells of a new post: THREAD_CREATE,
    // then its first message.
    if (req.method === "POST" && path === "/_control/forum-require-tag") {
      forumRequiresTag = !url.searchParams.has("off");
      dispatch("CHANNEL_UPDATE", guild().channels.find((channel) => channel.id === FORUM));
      return new Response(`#ideas ${forumRequiresTag ? "requires" : "doesn't require"} a tag\n`);
    }
    if (req.method === "POST" && path === "/_control/forum-post") {
      const now = Date.now();
      const thread = makePost("Emoji picker search", users.carol, now, "Searching emoji by keyword would help.", { tags: [FEATURE] });
      const { member: _member, ...wire } = wireThread(thread) as Record<string, unknown>;
      dispatch("THREAD_CREATE", { ...wire, newly_created: true });
      dispatch("MESSAGE_CREATE", dispatched(byId.get(thread.id)!, url.origin));
      return Response.json(thread.id);
    }
    if (req.method === "POST" && path === "/_control/thread-archive") {
      plans.archived = !url.searchParams.has("open");
      plans.archiveChanged = Date.now();
      dispatch("THREAD_UPDATE", wireThread(plans));
      return new Response("ok\n");
    }
    // Plans goes quiet in ?in milliseconds, as if opened again an hour ago
    // with an hour's archive duration, though Discord doesn't archive it;
    // ?reset opens it again for its three days.
    if (req.method === "POST" && path === "/_control/thread-quiet") {
      const reset = url.searchParams.has("reset");
      plans.autoArchive = reset ? 4320 : 60;
      plans.archiveChanged = reset ? Date.now() : Date.now() - 3_600_000 + Number(url.searchParams.get("in") ?? 0);
      dispatch("THREAD_UPDATE", wireThread(plans));
      return new Response("ok\n");
    }
    if (req.method === "POST" && path === "/_control/mention") {
      const message = post(GENERAL, users.bob, `<@${users.alice.id}> are you in for co-op tonight?`, Date.now());
      dispatch("MESSAGE_CREATE", dispatched(message, origin));
      return new Response("Bob mentioned Alice\n");
    }
    if (req.method === "POST" && path === "/_control/ghost-ping") {
      const now = Date.now();
      const draw = (w: number, h: number) => png(w, h, () => [200, 60, 60, 255]);
      const file = addFile({ id: snowflake(now, 20), channel: GENERAL, filename: "proof.png", contentType: "image/png", data: draw(64, 64), width: 64, height: 64, draw });
      const message = post(GENERAL, users.bob, `<@${ALICE}> look at this`, now, { files: [file] });
      dispatch("MESSAGE_CREATE", dispatched(message, origin));
      const list = messages.get(GENERAL)!;
      list.splice(list.indexOf(message), 1);
      byId.delete(message.id);
      dispatch("MESSAGE_DELETE", { id: message.id, channel_id: GENERAL, ...guildOf(GENERAL) });
      return new Response("Bob ghost pinged Alice\n");
    }
    if (req.method === "POST" && path === "/_control/mentions") {
      const now = Date.now();
      let alices = messages.get(GENERAL)!.findLast((message) => message.author.id === ALICE);
      if (!alices) {
        alices = post(GENERAL, users.alice, "I'll bring the map", now - 1000);
        dispatch("MESSAGE_CREATE", dispatched(alices, origin));
      }
      const said = [
        `<@${ALICE}> can you check the route?`,
        `<@&${CREW}> meet at the bridge at nine`,
        "@everyone the ferry is cancelled",
        "@here anyone still online?",
        "",
        `<@&${MODS}> please pin the plan`,
        "See you all there",
      ];
      said.forEach((content, index) => {
        const message = post(GENERAL, users.bob, content || "Good idea, bring the big one", now + index, content ? {} : { reply: alices!.id });
        dispatch("MESSAGE_CREATE", dispatched(message, origin));
      });
      return new Response("Bob mentioned Alice\n");
    }
    if (req.method === "POST" && path === "/_control/lounge-chat") {
      const now = Date.now();
      for (const [index, content] of ["Who's up for a round?", `<@${ALICE}> hop in when you can`].entries()) {
        const message = post(LOUNGE, users.bob, content, now + index);
        dispatch("MESSAGE_CREATE", dispatched(message, origin));
      }
      return new Response("Bob wrote in the Lounge's chat\n");
    }
    if (req.method === "POST" && path === "/_control/typing") {
      const dm = url.searchParams.has("dm");
      // With ?styled Bob types with his custom typing indicator: three
      // cats, a wave and "meowing".
      const styled = url.searchParams.has("styled");
      dispatch("TYPING_START", {
        channel_id: dm ? DM_BOB : GENERAL,
        ...(dm ? {} : { guild_id: GUILD, member: member(users.bob) }),
        user_id: users.bob.id,
        timestamp: Math.floor(Date.now() / 1000),
        ...(styled
          ? { typing_indicator_style: { emojis: ["🐱", "😺", "😸"].map((unicode_emoji) => ({ unicode_emoji })), animation: 3, typing_suggestion: 7 } }
          : {}),
      });
      return new Response("Bob is typing\n");
    }
    if (req.method === "POST" && path === "/_control/react") {
      const message = messages.get(GENERAL)!.at(-1)!;
      let reaction = message.reactions.find((r) => r.name === "🎉" && r.id === null);
      if (!reaction) message.reactions.push((reaction = { name: "🎉", id: null, users: new Set() }));
      // With ?burst it's a super reaction, which counts apart.
      const burst = url.searchParams.has("burst");
      const who = burst ? (reaction.burst ??= new Set()) : reaction.users;
      const add = !who.has(users.carol.id);
      if (add) who.add(users.carol.id);
      else who.delete(users.carol.id);
      if (reaction.users.size === 0 && !reaction.burst?.size) message.reactions.splice(message.reactions.indexOf(reaction), 1);
      dispatch(add ? "MESSAGE_REACTION_ADD" : "MESSAGE_REACTION_REMOVE", {
        user_id: users.carol.id,
        channel_id: GENERAL,
        message_id: message.id,
        guild_id: GUILD,
        emoji: { id: null, name: "🎉" },
        burst,
        type: burst ? 1 : 0,
        ...(burst && add ? { burst_colors: BURST_COLORS } : {}),
        ...(add ? { member: member(users.carol), message_author_id: message.author.id } : {}),
      });
      return new Response(add ? "Carol reacted\n" : "Carol took her reaction back\n");
    }
    if (req.method === "POST" && path === "/_control/poll") {
      const now = Date.now();
      const closed = url.searchParams.has("closed");
      const poll: Poll = {
        question: "Where should we eat after the ferry?",
        answers: [
          { id: 1, text: "Pizza by the harbour", emoji: { id: null, name: "🍕" } },
          { id: 2, text: "Ramen", emoji: { id: null, name: "🍜" } },
          { id: 3, text: "Wherever the talk is", emoji: { id: EMOJI_TALK, name: "talk" } },
          { id: 4, text: "Home, I'm tired" },
        ],
        expiry: closed ? now - 60_000 : now + 24 * 3_600_000,
        multiselect: url.searchParams.has("multi"),
        votes: new Map([
          [1, new Set([users.carol.id])],
          [2, new Set([users.dave.id, users.bob.id])],
        ]),
        finalized: closed,
      };
      const author = url.searchParams.has("alice") ? users.alice : users.bob;
      const message = post(GENERAL, author, "", now, { poll });
      dispatch("MESSAGE_CREATE", dispatched(message, origin));
      if (closed) {
        const notice = post(GENERAL, author, "", now + 1, { type: 46, pollResult: message.id });
        dispatch("MESSAGE_CREATE", dispatched(notice, origin));
      }
      return new Response(`${message.id}\n`);
    }
    if (req.method === "POST" && path === "/_control/poll-vote") {
      const message = messages.get(GENERAL)!.findLast((message) => message.poll);
      const answer = Number(url.searchParams.get("answer") ?? 1);
      if (!message?.poll?.answers.some((known) => known.id === answer)) return new Response("No such poll answer\n", { status: 400 });
      const voters = message.poll.votes.get(answer) ?? new Set<string>();
      message.poll.votes.set(answer, voters);
      const add = !voters.has(users.carol.id);
      if (add) voters.add(users.carol.id);
      else voters.delete(users.carol.id);
      dispatch(add ? "MESSAGE_POLL_VOTE_ADD" : "MESSAGE_POLL_VOTE_REMOVE", {
        user_id: users.carol.id,
        channel_id: GENERAL,
        message_id: message.id,
        guild_id: GUILD,
        answer_id: answer,
      });
      return new Response(add ? "Carol voted\n" : "Carol took her vote back\n");
    }
    if (req.method === "GET" && path === "/_control/poll-votes") {
      return Response.json(pollVotes);
    }
    if (req.method === "GET" && path === "/_control/polls") {
      return Response.json(polls);
    }
    if (req.method === "GET" && path === "/_control/tts") {
      return Response.json(spokenAloud);
    }
    if (req.method === "GET" && path === "/_control/typed") {
      return Response.json(typed);
    }
    if (req.method === "GET" && path === "/_control/acks") {
      return Response.json(acks);
    }
    if (req.method === "GET" && path === "/_control/game-searches") {
      return Response.json(gameSearches);
    }
    if (req.method === "GET" && path === "/_control/insights") {
      return Response.json(insightsAsks);
    }
    if (req.method === "GET" && path === "/_control/directory-searches") {
      return Response.json(directorySearches);
    }
    if (req.method === "GET" && path === "/_control/hypesquad") {
      return Response.json(hypesquad);
    }
    if (req.method === "GET" && path === "/_control/manual-acks") {
      return Response.json(manualAcks);
    }
    if (req.method === "GET" && path === "/_control/recent-mentions") {
      return Response.json({ queries: mentionQueries, deleted: [...mentionsDeleted] });
    }
    if (req.method === "GET" && path === "/_control/saved-messages") {
      return Response.json(saved.map((save) => `${save.channel_id}/${save.message_id}`));
    }
    if (req.method === "GET" && path === "/_control/invites") {
      return Response.json(invites);
    }
    if (req.method === "GET" && path === "/_control/crossposts") return Response.json(crossposts);
    if (req.method === "GET" && path === "/_control/followers") return Response.json(followed);
    if (req.method === "GET" && path === "/_control/channel-moves") {
      return Response.json(channelMoves);
    }
    if (req.method === "GET" && path === "/_control/group-leaves") {
      return Response.json(groupLeaves);
    }
    if (req.method === "GET" && path === "/_control/remote-logins") {
      return Response.json(loginApprovals);
    }
    if (req.method === "GET" && path === "/_control/relationship-changes") {
      return Response.json(relationshipChanges);
    }
    if (req.method === "GET" && path === "/_control/invite-joins") {
      return Response.json(inviteJoins);
    }
    if (req.method === "GET" && path === "/_control/event-interest") {
      return Response.json(eventInterest);
    }
    if (req.method === "GET" && path === "/_control/event-writes") {
      return Response.json(eventWrites);
    }
    if (req.method === "GET" && path === "/_control/servers-made") {
      return Response.json(serversMade);
    }
    if (req.method === "GET" && path === "/_control/gift-redeems") {
      return Response.json(giftRedeems);
    }
    if (req.method === "GET" && path === "/_control/interactions") {
      return Response.json(interactionsSent);
    }
    if (req.method === "GET" && path === "/_control/command-permission-writes") {
      return json(commandPermissionWrites);
    }
    if (req.method === "GET" && path === "/_control/command-index-fetches") {
      return Response.json(commandIndexFetches);
    }
    if (req.method === "POST" && path === "/_control/disboard") {
      disboardInstalled = true;
      serverCommandsVersion += 1n;
      dispatch("GUILD_APPLICATION_COMMAND_INDEX_UPDATE", { guild_id: GUILD, version: String(serverCommandsVersion) });
      return new Response("DISBOARD joined Server\n");
    }
    if (req.method === "POST" && path === "/_control/commands-changed") {
      serverCommandsVersion += 1n;
      dispatch("GUILD_APPLICATION_COMMAND_INDEX_UPDATE", { guild_id: GUILD, version: String(serverCommandsVersion) });
      return new Response("Server's commands changed\n");
    }
    if (req.method === "GET" && path === "/_control/oauth-authorizations") {
      return Response.json(oauthAuthorizations);
    }
    if (req.method === "POST" && path === "/_control/mfa") {
      if (url.searchParams.has("off")) {
        mfa.on = false;
        return new Response("Discord no longer asks for 2FA\n");
      }
      const body: any = await req.json().catch(() => ({}));
      mfa.on = true;
      if (Array.isArray(body.methods)) mfa.methods = body.methods.map(String);
      if (typeof body.code === "string") mfa.code = body.code;
      return new Response(`Discord asks for 2FA by ${mfa.methods.join(", ")}\n`);
    }
    if (req.method === "GET" && path === "/_control/mfa") {
      return Response.json(mfa.tried);
    }
    if (req.method === "POST" && path === "/_control/roles-reset") {
      changeMembers(() => {
        for (const role of serverRoles) {
          if (!SERVER_ROLES().some((known) => known.id === role.id)) dispatch("GUILD_ROLE_DELETE", { guild_id: GUILD, role_id: role.id });
        }
        serverRoles.splice(0, serverRoles.length, ...SERVER_ROLES());
        roleConnections.clear();
        for (const [role, groups] of ROLE_CONNECTIONS()) roleConnections.set(role, groups);
        for (const role of serverRoles) dispatch("GUILD_ROLE_UPDATE", { guild_id: GUILD, role });
      });
      return new Response("roles as they were\n");
    }
    if (req.method === "POST" && path === "/_control/guild") {
      const body: any = await req.json().catch(() => ({}));
      if (typeof body.premium_tier === "number") serverSettings.premium_tier = body.premium_tier;
      if (Array.isArray(body.features)) serverSettings.features = body.features.map(String);
      if (typeof body.owner === "string") serverSettings.owner = body.owner;
      if (typeof body.alice_mfa === "boolean") {
        serverSettings.alice_mfa = body.alice_mfa;
        dispatch("USER_UPDATE", { ...wireUser(users.alice), mfa_enabled: body.alice_mfa });
      }
      const { properties } = guild();
      dispatch("GUILD_UPDATE", { ...properties, roles: serverRoles, emojis: guild().emojis });
      return new Response(`Server is at boost level ${serverSettings.premium_tier}\n`);
    }
    // Gives "Server" a Server Guide: Bob's welcome, a task in #general,
    // and #general as a resource page.
    if (req.method === "POST" && path === "/_control/server-guide") {
      communityPages.guide = {
        guild_id: GUILD, enabled: true,
        welcome_message: { author_ids: [users.bob.id], message: "Hi [@username]! Glad you're here." },
        new_member_actions: [{ channel_id: GENERAL, action_type: 1, title: "Say hello", description: "Introduce yourself", emoji: { id: null, name: "👋" }, icon: null }],
        resource_channels: [{ channel_id: GENERAL, title: "Read me first", description: "How things work here", emoji: null, icon: null }],
      };
      return new Response("Server has a Server Guide\n");
    }
    // Marks the server's template as behind the server.
    if (req.method === "POST" && path === "/_control/template-dirty") {
      for (const template of communityPages.templates) template.is_dirty = true;
      return new Response("the template is behind the server\n");
    }
    if (req.method === "POST" && path === "/_control/guild-reset") {
      const hadMfa = serverSettings.alice_mfa;
      const hadStickers = expressions.stickers.length > 0;
      const hadEmojis = JSON.stringify(expressions.emojis) !== JSON.stringify(SERVER_EMOJIS());
      resetGuild();
      if (hadStickers) dispatch("GUILD_STICKERS_UPDATE", { guild_id: GUILD, stickers: [] });
      if (hadEmojis) dispatch("GUILD_EMOJIS_UPDATE", { guild_id: GUILD, emojis: guild().emojis });
      if (hadMfa) dispatch("USER_UPDATE", { ...wireUser(users.alice), mfa_enabled: false });
      const { properties } = guild();
      dispatch("GUILD_UPDATE", { ...properties, roles: serverRoles, emojis: guild().emojis });
      return new Response("Server is as it started\n");
    }
    if (req.method === "POST" && path === "/_control/invite-captcha") {
      inviteCaptcha = true;
      return new Response("the next join by an invite asks for a captcha\n");
    }
    if (req.method === "POST" && path === "/_control/invite-form") {
      inviteForm = true;
      return new Response("the next join by an invite has a form to fill in\n");
    }
    if (req.method === "POST" && path === "/_control/rejoin") {
      if (!leftServer) return new Response("Alice is in Server\n", { status: 400 });
      rejoin();
      return new Response("Alice joined Server again\n");
    }
    if (req.method === "POST" && path === "/_control/busy-start") {
      if (fillerList.length === 0) return new Response("no filler servers; start with --servers N\n", { status: 400 });
      clearInterval(busy);
      busy = setInterval(() => {
        const channel = fillerList[(busyCount * 7919) % fillerList.length]!;
        busyCount++;
        dispatch("MESSAGE_CREATE", dispatched(post(channel, users.bob, `Busy ${busyCount}`, Date.now()), origin));
      }, 100);
      return new Response("busy started\n");
    }
    if (req.method === "POST" && path === "/_control/busy-stop") {
      clearInterval(busy);
      busy = undefined;
      return new Response("busy stopped\n");
    }
    if (req.method === "POST" && path === "/_control/crowd-start") {
      clearInterval(crowd);
      crowd = setInterval(() => {
        const n = crowdCount++;
        const person: User = {
          id: (1_800_000_000_000_000_000n + BigInt(n)).toString(),
          username: `crowd${n}`,
          global_name: `Crowd ${n}`,
          avatar: `c${n}`,
          ...memberLook(n),
        };
        const message = post(rooms.at(-1) ?? GENERAL, person, `Hello from ${person.global_name}`, Date.now());
        dispatch("MESSAGE_CREATE", dispatched(message, origin));
      }, 20);
      return new Response("crowd started\n");
    }
    if (req.method === "POST" && path === "/_control/speakers-start") {
      const calls = [...voiceSockets].filter((ws) => !ws.data.stream && ws.data.callKey);
      // Carol and Dave sit muted in the Lounge; they unmute to speak.
      for (const user of [users.carol.id, users.dave.id]) {
        const state = voice.get(user);
        if (state?.self_mute) {
          voice.set(user, { ...state, self_mute: false, self_deaf: false });
          announce(user);
        }
      }
      const spoke = calls.filter((ws) => speakersStart(ws)).length;
      return new Response(`three speak in ${spoke} call(s)\n`, { status: spoke ? 200 : 409 });
    }
    if (req.method === "POST" && path === "/_control/speakers-stop") {
      for (const timer of speakerTimers.splice(0)) clearInterval(timer);
      return new Response("speakers stopped\n");
    }
    if (req.method === "GET" && path === "/_control/burst") {
      return Response.json({ posted: burstPosted, total: burstTotal, done: burst === undefined });
    }
    if (req.method === "POST" && path === "/_control/burst") {
      clearInterval(burst);
      burstPictures ??= Array.from({ length: 6 }, (_, k) =>
        png(960, 640, (x, y) => [(k * 40 + Math.floor(x / 4)) & 255, (k * 70 + Math.floor(y / 3)) & 255, (x ^ y) & 255, 255]));
      const pictures = burstPictures;
      burstTotal = Number(url.searchParams.get("count") ?? 1000);
      burstPosted = 0;
      const elsewhere = [...rooms, ...fillerList];
      let general = 0;
      const picture = (channel: string, id: string, n: number) =>
        addFile({ id, channel, filename: `burst${n}.png`, contentType: "image/png", data: pictures[n % pictures.length]!, width: 960, height: 640 });
      burst = setInterval(() => {
        for (let tick = 0; tick < 150 && burstPosted < burstTotal; tick++) {
          const n = burstPosted++;
          const now = Date.now();
          const author = burstAuthors[n % burstAuthors.length]!;
          if (n % 3 === 0 || elsewhere.length === 0) {
            const g = general++;
            const files = g % 4 === 0 ? [picture(GENERAL, snowflake(now, 200 + tick), n)] : [];
            const shown = g % 5 === 0 ? picture(GENERAL, snowflake(now, 400 + tick), n + 1) : undefined;
            const embeds = shown
              ? (origin: string) => [{
                type: "rich", title: `Burst article ${n}`, description: "A link someone posted, with its picture.",
                color: 0x5865f2, image: { ...wireAttachment(shown, origin), url: `${origin}/attachments/${GENERAL}/${shown.id}/${shown.filename}` },
              }]
              : undefined;
            const message = post(GENERAL, author, `Burst ${n}: a message with a few words in it`, now, { files, ...(embeds ? { embeds } : {}) });
            dispatch("MESSAGE_CREATE", dispatched(message, origin));
          } else {
            const channel = elsewhere[n % elsewhere.length]!;
            dispatch("MESSAGE_CREATE", dispatched(post(channel, author, `Burst ${n} elsewhere`, now), origin));
          }
        }
        if (burstPosted >= burstTotal) {
          clearInterval(burst);
          burst = undefined;
        }
      }, 10);
      return new Response(`burst of ${burstTotal} started\n`);
    }
    if (req.method === "POST" && path === "/_control/crowd-stop") {
      clearInterval(crowd);
      crowd = undefined;
      return new Response(`crowd stopped after ${crowdCount}\n`);
    }
    if (req.method === "POST" && path === "/_control/activity-stale") {
      dispatch("CONTENT_INVENTORY_INBOX_STALE", { refresh_after_ms: 0 });
      return new Response("activity feed stale\n");
    }
    if (req.method === "GET" && path === "/_control/activity-fetches") return json(feedFetches);
    if (req.method === "POST" && path === "/_control/chat-stop") {
      clearInterval(chat);
      chat = undefined;
      return new Response("chat stopped\n");
    }
    return unknown(req, path);
  },
  websocket: {
    open(ws) {
      if (ws.data.remoteAuth) {
        remoteLogins.add(ws);
        ws.data.remoteAuth.timer = setTimeout(() => ws.close(1000), REMOTE_AUTH_TIMEOUT_MS);
        ws.send(JSON.stringify({ op: "hello", heartbeat_interval: HEARTBEAT_INTERVAL, timeout_ms: REMOTE_AUTH_TIMEOUT_MS }));
        return;
      }
      if (ws.data.voice) {
        voiceSockets.add(ws);
        ws.send(JSON.stringify({ op: 8, d: { heartbeat_interval: 13_750 } }));
        return;
      }
      sockets.add(ws);
      sendGateway(
        ws,
        JSON.stringify({
          op: 10,
          d: { heartbeat_interval: HEARTBEAT_INTERVAL, _trace: ['["fake-gateway",{"micros":0}]'] },
          s: null,
          t: null,
        }),
      );
    },
    message(ws, message) {
      if (ws.data.remoteAuth) {
        const text = typeof message === "string" ? message : new TextDecoder().decode(message);
        remoteAuthMessage(ws, text).catch((error) => {
          console.error(`remote login: ${error}`);
          ws.close(4000, "bad message");
        });
        return;
      }
      if (ws.data.voice) {
        if (typeof message === "string") voiceMessage(ws, message);
        return;
      }
      gatewayMessage(ws, typeof message === "string" ? message : new TextDecoder().decode(message));
    },
    close(ws, code) {
      if (ws.data.remoteAuth) {
        clearTimeout(ws.data.remoteAuth.timer);
        remoteLogins.delete(ws);
        return;
      }
      if (ws.data.voice && ws.data.ssrc) clearInterval(watchers.get(ws.data.ssrc)?.timer);
      if (ws.data.voice && ws.data.ssrc) for (const name of ws.data.cameras ?? []) stopCamera(ws, filmers[name]!.ssrc + 1);
      if (ws.data.voice && ws.data.ssrc && ws.data.callKey) resumedKeys.set(ws.data.ssrc, ws.data.callKey);
      voiceSockets.delete(ws);
      sockets.delete(ws);
      if (!ws.data.voice && !ws.data.stream && ws.data.identified && code !== 1000 && code !== 1001) {
        parked.set(ws.data.session, { sequence: ws.data.sequence, missed: [] });
      }
    },
  },
});

console.error(
  `fake Discord on http://${server.hostname}:${server.port} ` +
    (world
      ? `(${args.env}: ${world.guilds.length} servers, ${privates.size} DMs, ${byId.size} messages)`
      : `(${general.length} messages in #general ${GENERAL}, server ${GUILD})`),
);
