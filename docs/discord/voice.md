# Discord voice

Scope for the beta:

- Server voice channels: join, leave, a participant list, speaking indicators,
  mute, deafen and per-person volume.
- DM and group DM calls, both incoming with ringing and outgoing.
- One connection at a time across BACKCORD and Discord. Joining Discord voice asks
  to leave a BACKCORD call, and the other way round.
- The same devices, push-to-talk, voice activation and echo cancellation as
  BACKCORD calls. Noise suppression is DeepFilterNet, or
  RNNoise, rather than WebRTC's, as described under Microphone below.

Clicking a voice channel joins through the same voice dock and one-call rule as
Matrix voice, and, as Discord's client does, without showing the call: a second
click on the channel, or its line in the dock, does that. Discord's client goes
to the channel as it joins only when its chat has a mention, where it opens the
chat, and from buttons that say so, such as Join Voice on a voice channel's
popout, which BACKCORD doesn't have. Calls start with the microphone on unless
the account was last muted or deafened, in a call or from the account card out
of one, whichever came last: as in Discord's client, that outlives the call, a
restart, a crash and a kill (`Layout::hushed` in `layout.json`, by account,
written as it changes, and noted first in `layout.json.now`, which doesn't wait
for a busy disk), and the card shows it before any call. The chat
windows of Pop Out Chat share it both ways, at once and in a call too (muted in
one, the call in the main window is muted), and a mic test's deafening isn't
kept. Rejoin Voice joins so too, and muted from a file that doesn't say. Mute and deafen show in Discord, and a voice gate
sends audio only during speech. Audio goes through `audio_io.rs`, PulseAudio
on Linux and WASAPI on Windows, and libwebrtc's processing module; see the
[Windows guide](../windows-beta.md#discord-voice-on-windows) for what's been checked there.
davey's change for Go Live groups is described in
`vendor/davey/README.backcord.md`.

Discord may move a call to another voice server, saying so with a new
`VOICE_SERVER_UPDATE` while the call is connected. BACKCORD connects the call
there and it goes on. The old server may drop the connection before that
word comes, so a dropped connection waits five seconds for it before the
call ends. Someone moving the account to a channel on another voice server
goes that way: its voice state names the channel, the old server closes the
connection with 4014, or with 4022 (Call terminated) when a bot that makes
rooms moves it, and `VOICE_SERVER_UPDATE` follows some 40 ms later. A
connection closed with 4022 can't resume or identify again (Discord answers
4006). The call's connection, closed with either, doesn't try; it keeps its media and waits up to
90 s for the move, as Discord closes it so too when the main gateway's
session was dropped, and a new one must open first; being disconnected from
voice gets no new server, and the call's owner ends it after five seconds. Where Discord hasn't named the new
server, BACKCORD asks with a voice state update, muted and deafened as the
account is; once the call follows, it says so again where that changed
meanwhile.

A call joins as it starts: the voice state update that asks for the channel
says already whether this account is muted and deafened
(`discord_audio::set_joins`, `Discord::join_as`), as Discord's client does.
Joined muted and unmuted once connected, as BACKCORD did, it named the channel
a second time some 450 ms after the first. A bot that makes rooms (join to
create) moves the account at that very moment, Discord took the second one
for going back to the channel it left, and the bot, its new room empty,
disconnected the account. What Discord was told already isn't said again for
the same reason (`Said::already`), and a call that starts another way than it
joined says so a second later. Moved while the first connection still opens,
the old server cuts it off before the new one is named: the call waits five
seconds for that rather than leaving (`voice::cut_off`).

Discord may also name the new server before the old call ends, and that
server then answers 4006 (Session is no longer valid) once the move has
ended the old call: the call keeps waiting, goes on to the newest server
Discord named meanwhile or else asks where it is, and follows to the fresh
one. It ends, saying the move failed, only once that failed too; a server
that refuses a call nobody moved gets five seconds for another to be named,
then the call tries that server again and asks; never the one it had before,
which may still take it, alone there.
A mute, deafening or camera names the channel, and Discord takes naming the
one just left for going back there. So the session names the channel Discord
last showed the account in (`VoiceJoin::place`), unless one asked for isn't
shown yet, and says nothing where Discord shows the session nowhere: that
would join again after a moderator disconnected it. One already on its way
then does join it, with the call over: the session, which had nothing to
leave, leaves once Discord shows it there (`Said::still_in`), never for
another client of the account. One already on its way when the move happens still takes the
account back; the call then reads all Discord said before it asks for
anything, and goes on where the account ended up. Leaving, muting and deafening
work while it connects there.
After an outage longer than the connection's own tries, the call first goes
back to the server it had, as Discord names none for a call that hasn't
moved, and asks for one only when that server refuses it (`return_to`) and
it has read what Discord said meanwhile, such as a move or a kick; in a
new gateway session, which isn't in the call, it asks at once.
Moved to another channel by someone, what this account shares ends at once,
and the call says why, whether or not `STREAM_DELETE` comes: it was for the
people of the channel left.
To another server, a stream moves the same way, with a new `STREAM_CREATE` and
`STREAM_SERVER_UPDATE`: sharing sends to the new server, after waiting up to
75 s for it when the old connection of a live stream ends (the gateway may
need a new session first), and watching connects again.
Discord refuses a server's streams (`STREAM_DELETE`, `unauthorized`) to some gateway
sessions up for hours, even after the call is joined again, and gives them to a
new session. A stream refused to a session up for 30 minutes or more
(`STALE_AFTER`) starts a new one: the call goes on meanwhile, joins again there,
and asks for its streams again. One refused to a newer session is refused, and
the call says so.
A stream's connection Discord only drops resumes or connects again on its
own, for up to 30 s without one, as [Go Live](go-live.md#when-discord-drops-the-connection)
says.

A voice channel at its user limit is full for an account that may not move
members (`MOVE_MEMBERS`, or Administrator), who may join one anyway: the gateway
answers nothing to its voice state update, so the join would only time out.
As Discord's client does, BACKCORD checks before asking
(`AppState::voice_full`, from `ChatRoom::voice_moves` and the people listed in
it) and says "This voice channel is full." instead. While a Discord join
waits for its server, another channel may be chosen: the switch leaves the
join under way and asks for the new one.

Waiting for a spot (Vencord's WaitForSlot): the notice a full channel raises
offers "Wait for a spot" (`AppState::full_voice` remembers which channel,
until the notice is dismissed), which joins as soon as there is room, and a
full channel's menu offers "Notify me when a spot frees up" or "Join as soon
as there is room" (`Action::WaitForSpot`, one channel at a time, on this
device only). While waiting, a line over the conversation says which
channel, with Stop waiting; the menu says "Stop waiting for a spot". Nothing
is asked of Discord: the voice states it sends anyway (`VOICE_STATE_UPDATE`)
change who the channel lists, and after each list change
(`Application::watch_spot`) a channel with room again raises a notification,
"A spot opened up" with the channel's name (`OwnNotice::Spot`), which plays
the message sound even while the channel is in front, and, if asked, joins
it as a click would, asking first when this account is in another call.
Waiting stops then, or when the channel goes or this account joins it some
other way; a join waits while another join or leave is under way.

A join that fails says why in the dock. Discord's gateway errors are
sentences of their own ("Discord disconnected while joining voice."); a
voice server that fails says the step: "Couldn't connect to Discord voice:
the voice server didn't answer address discovery, asked 5 times over 5 s.",
where address discovery is the UDP exchange a firewall or VPN may block. The log has a warning at the
default level with the whole chain of causes, whether it was a server's
channel or a DM, and the step: asking Discord, or connecting to its voice
server. A stream that can't start or be watched logs its chain the same way.
`a_call_that_cant_connect_says_why` checks it, with the fake's voice server
ignoring address discovery (`POST /_control/voice-discovery?off`).

The account may be in voice on another client too, such as Discord's app on
a phone. BACKCORD tells that client's voice state from its own by the
`session_id` it carries: READY's is this gateway session's, and a voice
state with another is the other client's. The voice channel lists the
account there as Discord does: dimmed until hovered, without its icons, with
the tooltip "Connected on another client". Joining here takes the call over,
from the channel's row, from Move to in the account's menu there, or by
[dragging it onto another channel](servers.md#dragging-someone-to-another-voice-channel),
and the join waits for a voice state of this session. When the other client
joins voice, BACKCORD's call ends without sending op 4 with no channel, which
would end the other client's call too; BACKCORD sends that only for a join under
way or a voice state of its own session.

Camera video works in server voice channels and DM calls; see
[Camera video](#camera-video). Go Live is in [go-live.md](go-live.md).

Since March 2026, Discord voice requires its end-to-end encryption, DAVE, and
[rejects clients without
it](https://support.discord.com/hc/en-us/articles/38749827197591-A-V-E2EE-Enforcement-for-Non-Stage-Voice-Calls).
[davey](https://github.com/Snazzah/davey) (MIT) implements DAVE in Rust. Calls
run on BACKCORD's own voice connection, the one Go Live uses, rather than
[songbird](https://github.com/serenity-rs/songbird); [How calls carry
video](#how-calls-carry-video) says why.

The group a commit or a welcome leaves is checked before it's used: one with a
person in it twice, or a member without a user id, is refused, as DAVE's
protocol asks, and the call answers with op 31 and a new key package. It isn't
refused for one commit that removes someone and adds them again. When the call
goes back to version 0, for someone whose app has no DAVE, unencrypted frames
of others pass for up to 120 s before the switch, and for 10 s after the way
back up. The call warns (`call_stats.rs`'s `Alarm`) when its encryption
stopped after it had been on, and when for 5 s its group is being made again,
while nothing is sent, or has someone in it the call doesn't show. openmls
works the group's keys out on at most four threads (`dave::few_threads`), started
with the first encrypted call; left alone it starts one for each of the
processor's, 32 on a large one, which stay.

BACKCORD's current audio path runs inside LiveKit's libwebrtc. Discord voice
needs its own Opus encoding and decoding plus the same audio processing.
libwebrtc's device module can't be reused outside a LiveKit room: it hands
captured audio straight to WebRTC and only plays remote WebRTC streams. Its
audio processing module can, through
`livekit::webrtc::native::apm::AudioProcessingModule`. So Discord voice gets a
small path of its own: `audio_io.rs` for the microphone and speakers at 48 kHz,
the processing module for echo cancellation and gain (noise suppression is
DeepFilterNet; see [Microphone](#microphone)), then BACKCORD's voice connection
for Opus and DAVE. Feed the speaker mix to the processing module's reverse
stream so echo cancellation has its reference.

Opus comes from the libopus inside BACKCORD's libwebrtc archive, called directly
(`backcord_discord::opus`), not from a crate such as `opus2` that builds a
libopus of its own: two copies of the same symbols risk a clash when
linking, particularly with MSVC on Windows.

## How fast a call joins

From the click to the first sound, each step waits for the one before:

1. Discord's gateway is asked and names a voice server: one round trip.
2. The voice server's WebSocket: DNS, TCP, TLS and the upgrade, three or four
   round trips. Then Identify and Ready, one; UDP address discovery, one, asked
   again after a second if lost; Select Protocol and the session's key, one.
3. DAVE's key package, and the group's welcome, before others can be heard.

What needs no answer from Discord goes on beside those rather than after: the
speakers open, the noise suppressor loads on the microphone's thread
(`MicrophoneThread::warm`, only when calls start with the microphone on), and
the encryption key is made or read. The microphone itself opens only once the
call has connected, so a join that fails never listened. Mute and Deafen
pressed while it connects count: the window's toggles then set how calls start
(`toggle_on_join`), which acts as the call connects, and a command that comes
another way, as an automation's, is kept by the call (`silence_joining`) and not
undone by those preferences (`Application::silenced_joining`). A device, a
camera's or a stream's quality chosen meanwhile shows at once and counts too
(`Chosen::choose`). The log has the milliseconds since asking, at info
level: "Discord named the call's voice server", "the call's voice server is ready" and "the call's speakers play".

### Quality of Service

Settings › Voice & Video › Connection has Discord's switch, off unless turned
on, as some routers handle marked packets badly. From the next call on,
`qos.rs` marks the call's UDP packets as voice: on Windows through qWAVE
(`QOSAddSocketToFlow`, voice traffic, looked up as BACKCORD runs, on a small
thread that then sleeps until the call ends), as Windows ignores the mark set
on a socket; on Linux with DSCP Expedited Forwarding on the socket. The call
goes on unmarked where the system refuses, which the log says, and through
Voice Relay. Streams aren't marked.

### Persistent verification codes

As the [public protocol](https://daveprotocol.com/#signature-keypairs) has it,
each call signs with a new key pair, which its streams share: the window tells
their workers (`StreamServer::with_key`), and moves and reconnections keep it.
With Persistent verification codes on (off unless turned on: others can then
tell it's the same device each time), one key pair lasts as long as the
account's sign-in (`dave_keys.rs`). Its private half stays in the OS credential
store (`discord-dave-key-` and the account's id), never sent or logged; its
public half goes to Discord once, with `PUT /voice/public-keys`, signed for the
sign-in READY names (`static_client_session_id`). Another sign-in makes
another. If the store, Discord or READY fails, or the key takes over a second
beside the join, that call has a key of its own.

## How long a channel's call has gone on

The core keeps when each busy voice channel's call started, counted from
when its first person joined (`ChatRoom::voice_started`); with Call
Timer on, its row in the channel list and the page of a channel not joined
show it (`call::dock::call_clock`). Discord keeps that time,
not BACKCORD. Opening a server asks for its voice channels' start times with
op 43 (Request Channel Info, `fields: ["status", "voice_start_time"]`, the
web client's own request, whose statuses the list shows too), once a
session, and again when the server comes back from an outage or is joined
again; a new session asks again only for the server on screen, and the
others as they're opened. Discord answers with CHANNEL_INFO, which lists the
server's channels with a time on each busy one; a voice channel without one
is quiet. Then it sends VOICE_CHANNEL_START_TIME_UPDATE when a channel's
call starts or ends.
CHANNEL_INFO is documented with an ISO 8601 time and the update with Unix
seconds, so the tracker reads either. A channel that empties loses
its time at once, though Discord's word that its call ended may come after.

## Who is in a voice channel

Discord reports who is in every voice channel, and the channel list shows
them under each one without joining it. As in Discord's client, pointing at
a busy voice channel's row also opens a card beside it: a line summing the
channel up, "3 people · 1 live · 1 camera", then each person with their
camera and LIVE marks, the first eight and how many more. It comes from the
voice states the gateway already sent (`self_stream`, `self_video`), so it
asks Discord nothing; `voice_roster` in backcord-core counts them. This
account on another client is dimmed there without its marks, as under the
row. The card follows the channel while it shows, moving with its row as
people above join or leave. It goes as the pointer leaves the row, and stays
away after a click, a drag or the row's menu until the pointer comes back; it goes too as
the list scrolls or shows another server, as a dialog, the quick switcher
or a ringing call covers the window, and as its channel empties, is deleted
or is filtered out by the channel search.

## Voice states in batches

In a call Discord also sends `VOICE_STATE_UPDATE_BATCH`, seen hundreds of
times in an hour and documented nowhere, so its shape isn't known.
`voice_batch.rs` takes from it each object of a list that has a `user_id` and
a `channel_id`, in the event, in one of its fields or in each of a list of
servers, with the server's id from the state or from what holds it. Each goes
on in order as a `VOICE_STATE_UPDATE` (`Session::event`), and one snapshot
shows them all. A state with no `channel_id`, or no server's id at all, is
left, as is this account's own without a `session_id`: nobody leaves a call by
guess. Until a batch is read whole, What Discord changed lists the event with
its fields. A state that comes both alone and in a batch is told once to what
counts or tells of them: plug-ins' "voice", Surveillance, automations and this
account's own call. Plug-ins that hear the whole gateway get the batch as it
came, then its states. Untested against Discord's own: only the fake's
`POST /_control/voice-batch` was read.

## A voice channel's status

As in Discord's client, a voice channel's status, the line its people set
for it ("Chilling", with emoji), shows muted under its name in the channel
list. CHANNEL_INFO gives each channel's, and VOICE_CHANNEL_STATUS_UPDATE
each change (`Snapshot::voice_status`). Under the voice channel this
account is connected to, where it may set the status, a channel without
one shows "Set a channel status" with a pencil, as Discord's list does
(`Application::voice_status_offered`); a click on it, or on the status
there, opens the status dialog, as Set channel status in the channel's
menu does: Discord's "What are we chatting about?", whose field starts
with the status set (empty when it holds custom emoji, which the field
would only write as their names). Enter or Set Status sends
`PUT /channels/{id}/voice-status` with `{"status": ...}`, up to 500
characters, empty sending `null`, which clears it; Escape cancels.
Discord takes it with Set Voice Channel Status (which the owner and
administrators hold) from inside the channel, even without Connect, and
from outside only with Manage Channels as well, which the menu's choice
follows (`Application::may_set_voice_status`). Without it, the status
shows as text that opens nothing, and the line isn't offered.

## The call's channel line

As in Discord's voice panel, the dock's line under the status ("gen ·
End-to-end encrypted") is a link to the call: a server's voice channel opens
on its server showing its call, and a DM's or group DM's call opens its DM,
the friends list included. While the call's channel or DM already shows, its
chat beside the call included, it does nothing rather than reopening it.
It's underlined with a pointer while hovered, and takes the keyboard's focus
as the dock's buttons do, underlined while focused, Enter or Space following
it. The status and the signal icon open the connection details instead.

## Connection details

As in Discord's voice panel, the dock's status has a signal icon graded by
the call's connection, and hovering it or the status shows the last ping
("42 ms"). The same icon sits in the call's conversation header. A click on
either opens the details, as Discord's popout from its panel has them: a
Connection tab with a graph of the ping over the last five minutes, the
average and last ping, and the outbound packet loss rate; and while the call
is end-to-end encrypted with someone else in it, a Privacy tab with the voice
privacy code in six groups of five digits, to compare with the others, and
a button that copies it. A stream has a DAVE group of its own, so under it
Stream Privacy Code has the code of each stream watched and of this
account's own, which its streamer and viewers all see: the worker sends it
with the numbers it reports each second (`InboundStats::privacy_code`,
`StreamStats::privacy_code`), and the tab says nothing of streams while none
is encrypted. Under those, Verify People has each other member of
the DAVE group with their verification code, as Discord's person menu
does: DAVE's displayable code (45 digits, groups of five) of the pairwise
fingerprint of this account's key and theirs
(`DaveSession::get_key_fingerprint_pair` and davey's scrypt, the same as
its `get_verification_code`), which their client shows for this account.
The call's thread reads the members' key fingerprints only when the
group's epoch changes (`CallStats::group_at`); the codes, about 16 MB and
tens of milliseconds of scrypt each, are made one at a time on a thread of
their own while the details' Privacy tab shows (`Link::make_codes`),
once per key. Mark as Verified keeps
the person's key, a SHA-256 of its fingerprint cut to 16 bytes
(`dave::key_id`), on this device; a later call where their key differs
says Key changed until it's verified again. BACKCORD's own key is new each
call, as Discord's web client's is, so the codes change from call to call,
unless [persistent verification codes](#persistent-verification-codes) are on;
someone whose client keeps its key keeps their verification. Discord's
client shows its graph only in developer
mode; BACKCORD shows it to everyone. A notice at the bottom says "End-to-end
encrypted" while DAVE encrypts the call's frames, and "Secure connection"
otherwise, as Discord's does; the dock's detail line says the same.

The ping is the voice gateway's heartbeat round trip, from op 3's nonce,
the time it was sent, until op 6 echoes it, as Discord's web client
measures it. Heartbeats go every 5 s rather than the 13.75 s the server
asks, as that client caps them, and the call keeps the last 60 pings, 120
bytes. The average is over all of them; Discord's client averages its
oldest 20. The loss rate comes from the RTCP receiver reports Discord's
server sends about this account's audio and camera: the packets reported
lost between two reports, out of those expected, summed over both, as
Discord's client sums its outbound streams. It's 0 while nothing is sent,
and unknown until two reports came. The grades are Discord's: bad past
500 ms or 10% lost, average past 250 ms or 5%, fine below; the icon is
grey until the first ping.

The call's thread writes these into `backcord_discord::call_stats::CallStats`.
BACKCORD copies the pings out only when the tooltip opens and each second while
the popout is open. The state the UI refreshes from changes only when the
grade or the encryption does. `talks_to_the_fake_server` checks the ping and
the loss are measured.

While this account's screen is live, a Stream tab says how it goes out:
the encoder and where it runs ("NVENC on the GPU", "x264 on the CPU"), the
codec Discord chose, the size and frame rate sent, the bitrate sent over
the last second beside the one aimed for, which follows what the uplink
carries ([Go Live](go-live.md)), and the keyframes viewers asked for and the packets resent to
them. Discord's client shows its stream's numbers only in developer mode.
The stream worker reports them once a second while live
(`Report::Sending`), counting what `StreamSender` sends; the call keeps
the last report beside its own numbers, without refreshing the UI's state,
and the popout reads it as it reads the pings. A report more than 3 s old
means the stream stopped, and the tab goes. `talks_to_the_fake_server`
checks the bytes counted and a resend.

Matrix calls don't have these yet. LiveKit's SDK measures its signal
connection's round trip but doesn't expose it, and `Room::get_stats`
serialises all of WebRTC's statistics to JSON and parses them back, too much
to run every few seconds for a graph. A Matrix call's detail line says
"End-to-end encrypted" while LiveKit encrypts its frames.

## How calls carry video

Calls run on the connection Go Live uses (`voice_connection.rs`, shared by
`stream_connection.rs` and `call_connection.rs`), not on songbird with video
added. Video in songbird would have meant patching most of its driver, which
speaks version 4 of the voice gateway and has DAVE for Opus only, and keeping
those patches through its releases, while BACKCORD already had a version 8
connection carrying video with DAVE. It also leaves one libopus, libwebrtc's.
`backcord_core` drives a call through `Call`, `Microphone`, `Track` and
`Listener`, and the fake voice server exchanges audio both ways to test it.

A call's connection sends Opus stereo at 128 kbit/s in its music mode, 20 ms
a packet, with five silent frames when the microphone pauses, as Discord's
clients do. After a second in which both channels carried the same sound, as
a microphone alone gives, it encodes the one for both, which sounds the same
for less work, until a frame differs (`ALIKE` in `call_connection.rs`); the
widener and panning set them apart, so it applies with both off. Otherwise the
encoder is held to two channels, which at a low bit rate Opus would fold.

While over 5% of the microphone's packets get lost, by the server's receiver
reports, over 4 s of talking, the voice goes out for speech at 64 kbit/s with
Opus's forward error correction, from which listeners rebuild a lost packet out
of the next (`Lossy`). It's back at 128 kbit/s after 16 s of talking with at
most 2% lost, and after 32 s, then 64 s, each time that didn't hold. Studio mode
keeps its rate. The call's details show the rate and the correction. It
marks speaking with op 5 when it starts. A tick with less than
20 ms of the microphone waiting, as when the microphone's thread is held up,
sends nothing, and what waited goes in the next packet: others' clients
conceal the missing one, which sounds smoother than a frame cut short with
silence. The RTP timestamp
goes on 20 ms every tick, sending or not, as a microphone's clock does.
WebRTC's jitter buffer (NetEq), which Discord's clients play others through,
compares packets' arrival times with their timestamps, so with a timestamp
that stopped during pauses, every packet after a pause looked as late as the
pause was long, and the start of speech was held back by up to half the pause
(`decision_logic.cc`, `packet_arrival_history.cc` in NetEq's source). When the
voice gateway drops, the connection resumes with op 7, and connects again
from scratch if resuming fails. If that fails too, it tries again, up to
three times in a row, waiting longer each time, then waits five seconds for
Discord to move the call. With no move, and Discord still counting the account
in the channel, the call asks for a voice server again, as Discord's client
does. Lost again soon after, it stays "Reconnecting voice..." and asks after 8
seconds, then 16, 32 and at most 60 (`Asking`), starting over once two minutes
passed without an ask; it ends when Discord names no server that takes it, or
when someone disconnected the account. Leaving, or a move to another
voice server, doesn't wait for a try to end, a call's first one neither.
Devices open on a thread of their own, so a slow headset holds up nothing.
While no speakers open, the call goes on, says so, and tries again every five
seconds; a microphone or speakers that go away give way to the default ones
until they're back, which the dock says (`Capture::away`, `Speakers::away`). When the UDP socket failed instead (a send or
receive error, as "host unreachable" after a Wi-Fi switch, or its reader
thread stopped), it connects again from scratch at once, with a new socket:
resuming keeps the socket, and a call resumed with a dead reader heard
nothing and dropped again until it ended (`socket_failed` in
`call_connection.rs`). Nor does it resume on another network, where the
socket is still bound to the old one's address: before resuming, and at a
heartbeat (every five seconds) while the one before is unanswered, the
connection asks the system which address the voice server is now reached from
(`rerouted` in `voice_connection.rs`, which sends nothing), and connects afresh
if it's another. When the system tells of a change (`network.rs`), it doesn't
wait for the heartbeats: it sends one at once, and looks at the address 2
seconds later if no answer came (`Route`, `Connection::look`). So a call or a
stream is back a few seconds after a switch of Wi-Fi or a VPN, and one whose
connection still works isn't touched.

While the voice connection is away for more than a second, the call says
"Reconnecting voice..." and stays as it is (`CallStats::reconnecting`,
`connected_phase` in `discord_voice.rs`). The main gateway dropping no longer
ends it: the voices have a connection of their own, so the call goes on for up
to a minute (`GATEWAY_GRACE`), keeping its people on screen. When the gateway
resumes, the call only tells Discord again whether it's muted, deafened and
filming, since what changed as the connection died may never have reached it.
An outage too short for the call to notice (under three seconds) loses such
words too, so the session keeps what it said last (`Said` in
`service/voice_join.rs`) and compares it with what Discord tells once it
resumes: a mute, a deafen, a camera or a leave Discord missed is said again,
as are a join still waited for and the end of the account's own stream while
Discord still shows it live. When it's back in a new session, which Discord
doesn't count in the call, BACKCORD waits for the session's voice states, asks
for the channel again and moves the call to the voice server it names; but if
another client of the account has it in voice since (`taken_over`), the call
ends here instead, as when that's told live.

After a sleep of a minute or more (`clock::slept_through`, noticed on
Windows and Linux) the call comes back by itself, always muted: the microphone opens only
once the person unmutes. Deafened stays as it was, the camera and the shared
screen stay off, and the streams watched are asked for again. What the gateway
said before the sleep isn't believed: the call waits until it resumed, began a
session or answered its probe (`answers`, of this account's own gateway,
`Discord::gateway_health`: Alt Viewer's has its own drops), then connects as after a drop
(`after_sleep`), trying again every 5 s for 80 s (`WAKE_GRACE`, within the
90 s its connection waits to be told where to go). Until then nothing about
the call is sent on the gateway, which Discord would take for joining it. The
dock says it's back muted for a minute, or until unmuted. A DM's call with
nobody left in it ends quietly instead of starting another, and one another
client took over stays there. The window notices the sleep as well
(`call::mute_after_sleep`) and keeps the account muted for a call going on, or
about to be joined again: one that ends anyway is muted too when
Anti-Disconnect, Rejoin Voice, a restart on the CPU or a chat window joins it
again. With the fake Discord,
`clock::pretend_slept` stands in for a sleep, and
`network::pretend_address` for a change of network.

A new gateway session knows none of the call's streams, so once the call is joined BACKCORD goes live again, with the
screen captured all along, and asks again for each stream it watches
(`Share::again`, `Watch::again`), whose tile and pop-out stay meanwhile. A
stream cut off while the gateway is away waits for it too, and is the only
one asked for again when the session resumes.

A new session's READY doesn't say who is in voice; READY_SUPPLEMENTAL, right
after, does. From the drop until then (`Snapshot::voice_unknown`) the voice
automations, Follow, waiting for a spot, Voice Watch, Voice Alerts and Anti
Mod do nothing with the empty lists, and then compare with who was there
before: only those who came or went meanwhile count. A bot gets no
READY_SUPPLEMENTAL, so its lists count from READY.

### Playing what others say

Received audio waits in a jitter buffer per speaker (`Speaker` in
`call_connection.rs`). Playing starts once 60 ms has arrived, and each 20 ms
tick of the call's thread decodes one frame from everyone and mixes them
(`Hearing` in `discord_audio.rs`). A packet that hasn't come yet plays as
Opus's loss concealment, and the packet itself plays next when it comes, so
nothing is cut; a packet lost while the next has come is rebuilt from the
next one's forward error correction. A speaker's audio plays to its end: the
five silent frames Discord's clients send as they stop, and a speaking
message saying they stopped, change nothing, and only after 100 ms with no
packets do they drop out of the mix until they speak again.

A packet that DAVE drops, such as an unencrypted frame in an encrypted call
outside a transition, plays as nothing rather than as a lost frame to
conceal. NetEq plays by timestamp, so Discord's clients never conceal those
frames. Some senders' streams carry such packets between their sealed frames,
one for every frame or bursts of 50 at once, and counting each one as lost
played those speakers at half speed or cut them out. A dropped packet that
held 20 ms of its own, though, its RTP timestamp the one that follows what
played and the next packet to play's later, is concealed in its place, as
NetEq conceals it: played from the next packet instead, everything after
came 20 ms early and the cushion against late packets ran out. Dropped
packets alone never start a speaker who has stopped, however many pile up,
as from someone whose frames stopped decrypting. The log line "dropping a
speaker's audio" gives the first such packet's size and Opus TOC byte. After
an upgrade from transport-only encryption, unencrypted frames pass for 10 s,
libdave's transition expiry, and all along a pending downgrade.

The 40 ms that waits once playing has started is the cushion against late
packets, and it learns, as NetEq's target delay does: a packet that comes
after frames were concealed waiting for it (nothing after it had come
either) grows that speaker's cushion by as many frames, up to 200 ms, so the
next as late plays in time; ten seconds with none late gives a frame back,
and the cushion stays across their pauses, and a speaker starts once it is
full and one more waits. A fixed 40 ms, given back within a second,
concealed every spike of a jittery Wi-Fi or mobile link, frame after frame,
and voices sounded robotic. When more than that waited for a whole second, as a sender whose
clock runs fast makes it, one frame quieter than -50 dBFS is skipped, and
any frame once four more wait. The skipped frame fades into the next over
5 ms so the skip doesn't click. Packets shorter than 20 ms play as many to a
tick as fill it (`Speaker::fill`). Counting the cushion as surplus, or taking
frames under -40 dBFS as quiet, cut the end of words: the first quiet frame
after a second of speech is usually a word dying away.

Before a tick plays, it reads the packets waiting in the socket, up to 64 of
them and for at most 2 ms; what's left is read between ticks. After a stall,
the ticks missed run at once, and would otherwise run before those packets
were read, concealing audio that had come. The 2 ms keeps the reading from
holding up the next tick's microphone, whatever a packet costs to read.

The mix goes through a queue of up to four frames to the speakers' thread,
which keeps 60 ms queued at the device (run dry, as while deafened, they get
silence ahead of the next frame until 60 ms wait again: `cushion` in
`audio_io.rs`, on Windows), and skips a frame quieter than
-50 dBFS when frames have waited to spare for a second, as the speakers'
clock and the call's drift apart. The call's thread and the speakers' thread
raise their priority as they start (`audio_io::raise_thread_priority`): on
Windows they join MMCSS's "Pro Audio" task, as Discord's and browsers' audio
threads do, so a game using every core doesn't hold them up past the 40 ms
the speakers have queued. On Linux they ask for `SCHED_FIFO` at priority 10,
below PipeWire's, which works where the user's limits allow real-time
priority, as PipeWire's set them for its group; otherwise they stay as they
were. The microphone's thread, which runs the noise suppressor, raises its
priority a step below theirs (`audio_io::raise_capture_priority`): MMCSS's
"Audio" task on Windows, `SCHED_FIFO` at 9 on Linux. Above every ordinary
thread, a stream's x264 encoder or a game on a weak processor doesn't hold it
up past the microphone's buffer, which others hear as a robotic voice; see
[Microphone](#microphone) for how it catches up when it's held up all the
same. Each thread logs at info level, once as it starts, whether it was
raised ("an audio thread raised its priority", with `thread` `call`,
`speakers` or `microphone`) or why not. `BACKCORD_VOICE_NO_PRIORITY` leaves
them at normal priority (see [Troubleshooting](#troubleshooting)).

While a call goes on, BACKCORD holds `audio_io::FullSpeed`: on Windows the
process opts out of power throttling (`SetProcessInformation` with
`ProcessPowerThrottling`, clearing `PROCESS_POWER_THROTTLING_EXECUTION_SPEED`
and `PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION`), as Windows 11 may
otherwise run a process that isn't in front at EcoQoS, on efficient
cores at a low clock, and asks for a 1 ms timer (`timeBeginPeriod`), so the
call's 20 ms ticks come on time rather than on Windows' 15.6 ms clock. The call
ending gives both back. Linux has neither.

### Even volumes

Voice & Video's Even out people's volumes (`voice_level`, off unless turned
on) follows how loud each person is while they talk, over about 10 s, and
brings them towards -24 dBFS, by at most 9 dB and 3 dB a second, on top of the
volume chosen for them (`Leveler` in `discord_audio.rs`). Pauses change
nothing, a voice goes up only as far as its peaks stay whole, and music bots
and people whose effects are bypassed play as they come.

### Voice limiter

Voice & Video's Voice limiter, under the speakers' volume
(`voice_limit` in `layout.json`, off unless set), holds each person's
voice under a ceiling from -40 dBFS up, so someone shouting or playing loud
into their microphone plays no louder than it. Its slider goes in 1 dB
steps; all the way up is off. Each voice goes through its own look-ahead
limiter (`voice_limiter.rs`), in `mix` after their own volume, also over 100%, and
the speakers'. It turns the voice's gain, not each sample: the voice plays 5 ms
late, the gain ramps down smoothly as a loud peak enters those 5 ms, so it
is at the ceiling when the peak plays, and comes back up over 150 ms once
the voice is quieter. Both channels go down by the same share. A hard
limiter, turning each sample over the ceiling down on its own, flattened
the wave's tops and made loud voices distort; this one keeps the wave's
shape. Each voice is limited on its own, so the others play as
they come. Only voices go through it: streams' sound, the soundboard and
BACKCORD's own sounds don't, nor a Matrix call's voices in a build with
Matrix, nor bots' voices.

Under it, "High-pass filter (100 Hz)" (`voice_high_pass`, off unless turned
on) takes rumble, hum and breath out of each person's voice
(`voice_filters.rs`): a 12 dB per octave Butterworth high-pass, 3 dB down at
100 Hz (or 150 or 200), a second-order IIR filter, so it adds no latency; at
300 Hz, the most, two in a row, 24 dB per octave. The Voice gate
(`voice_gate`, in dBFS from -70 to -20, off unless set) silences a voice
while it stays under its level, so the noise in someone's pauses doesn't
play: its level is the voice's peak, falling over 20 ms; it opens in 1 ms
once the voice reaches the level, and closes quickly: 50 ms after it goes
4 dB under it, over 10 ms, its level falling in 20 ms. Before it, the
Voice expander (`voice_expander`, in dBFS from -70 to -20, off unless set,
its own slider) eases the voice down with no latency
(`voice_filters::Expander`) from its level, 2 dB more for each dB under it (1:3, a
4 dB soft knee), at most 20 dB, coming up in 1 ms and going down over 30 ms
after 30 ms of hold,
so the gate's cut isn't heard as a step. It follows the
voice as it comes, with no look-ahead.

Under it, the Voice compressor (`voice_compressor`, off unless turned on)
evens out each person's voice (`voice_compressor.rs`): above -30 dBFS it
turns the level down by 4:1, with a 6 dB soft knee. Like the limiter it
turns the gain, never each sample: the level is a 5 ms running mean of the
voice's power, and the gain follows it down in 5 ms and back up in 60 ms.
7.5 dB of makeup gain after it leaves speech at -20 dBFS where it was, so
quieter voices come up and louder ones go down.

After it, the De-esser (`voice_deesser`, off unless turned on) softens the
harsh "s" and "sh" (`voice_deesser.rs`): BACKQUALIZER's De-esser, as set
there to its "Intelligente" detection on "Tutto il segnale", 5000 to
20000 Hz, 40% sensitivity and at most 7 dB. The band of the "s" is weighed
against the rest of the voice under 3.5 kHz, each a 1.5 ms running mean of
its power, so it doesn't depend on how loud someone speaks; when the band is
more than 3.6 dB over the rest the whole voice is turned down by how much,
with a 4 dB soft knee, the gain going down in 0.5 ms and back up in 50 ms.
The voice is delayed 95 samples (about 2 ms) so the gain is down before
the "s" plays.

Before all of them, Noise reduction for others (`voice_denoise`, off
unless turned on) takes the noise out of each voice with the microphone's
networks (`noise.rs`): Low latency's RNNoise (`voice_denoise_low_latency`),
10 ms behind and light, or High quality's DeepFilterNet, 30 ms behind and
the default, limited to 20 dB as Light strength is, so a little of the room
stays and the voice itself isn't thinned. It never makes
stereo mono, and never moves a voice between the ears: one network hears both
channels together (`noise::ears_together`), and the gains, the deep filter and the
click removal it decides on go on each channel's own sound alike, at the same
instant. A network for each channel let one ear through while it closed the
other, so people were heard in one ear for a moment. What the network hears is,
at each frequency, as strong as both channels on average, so neither a sound
in one ear alone nor opposite phases are lost, and its phase holds still, so a
voice is as loud in either ear. Channels that are the same cost
what one does; as they start to differ both go on from what the one held, and
after 5 s the same they're one again, neither heard. The effects after it turn both channels by the same gain. Each voice's network loads on a thread of
its own, the voice playing as it came until it's there, so the speakers
never wait on it; in DeepFilterNet's pauses of noise alone, half a second
of it, only its encoder runs, a third of its work. DeepFilterNet's weights,
8 MiB, are read once for the microphone and every voice (`noise::Loaded`):
each runs on them with a state of its own, 0.3 MiB, and they go
with the last one. Reading the weights is most of what a voice costs, so the
voices of a frame go through the networks side by side
(`noise::ears_together`), each weight read once for up to four: at a call's
pace two voices take about 0.7 ms rather than 0.9, four 1.1 rather than 1.4,
each the same to the bit as alone. Each voice's network is kept a minute after it was last heard,
since Discord sends nothing while someone is quiet.

Past eight DeepFilterNet networks, a new voice gets RNNoise's. It does sooner
where the processor can't keep up (`Strain`): once all of the noise reduction
takes over 5 ms of each 20 ms, over about a second, and until it hasn't for a
minute. Voices that have DeepFilterNet keep it, and one that came meanwhile
keeps RNNoise until it's forgotten, as changing networks is heard. Stereo
stays stereo either way.

Each voice goes through the noise reduction, the high-pass, the gate, the
compressor, the de-esser, then the limiter, all in `VoiceEffects` in `discord_audio.rs`, and a voice not heard
for a second is forgotten. Someone's menu in a voice channel has "Bypass
Effects" beside Mute Soundboard (`effects_bypassed_people`): their voice then
skips all but the limiter, at once, with no latency. Bots go through none: a music bot plays as it comes. A bot is
one whose user object says `bot`, as Discord's APP tag does
(`message::known_bot`): guilds' voice states carry the member, and for those
in this account's call whose server profile isn't known yet, the session asks
the gateway for it (`Tracker::unknown_in_call`), each once.

Before it selects the protocol, a connection, a call's or a stream's, learns
its public address and port with UDP address discovery: a 74-byte ask, which
the voice server answers with them. A lost packet would otherwise end the
connection, so it asks again each second while no answer comes, up to five
times, and takes the first answer it can read, passing over any other packet.
After five asks without one, five seconds, the connection fails with "the
voice server didn't answer address discovery". At the default log level, an
answer to a later ask logs at info ("address discovery answered on attempt 3
of 5"), and giving up logs a warning with the number of asks.

## Camera video

Turning the camera on in a call does what Discord's clients do: the main
gateway's voice state says `self_video`, and the call's connection announces
the camera with op 12, its video and RTX SSRCs (those op 2 assigned) and one
stream at rid "100", at most 1280×720 and 30 frames a second. Discord's
clients offer a second layer at quality 50; BACKCORD sends one, as its Go Live
does. Someone else's camera is forgotten as they leave the call (op 13), with
or without an op 12 that says it stopped, and one announced that sends nothing
for 8 s shows only if their voice state says they film: who films is told to
the call's tiles at each op 12 and 13 and once a second. Their sound and their
Priority Speaker go with op 13 too. A stream watched whose person's voice
state said they were live, and has said for 5 s that they aren't, ends here
even if Discord's STREAM_DELETE was missed while the gateway was away. Turning it off sends
op 12 again with a video SSRC of 0 and no streams, and the camera closes on a blocking thread rather than the call's
loop (`Camera::close`), its last pictures going nowhere. One camera opens or
closes at a time (`camera::OPENING`): one chosen while another is still
opening waits for it, where both used to open the device at once and the
second found it in use, turning the camera off. BACKCORD offers H264 to encode, as for Go Live, and both H264 and VP8 to
decode. The camera's pictures go to x264 on the camera's own thread (above
720p30, or at 720p30 on a busy processor, to the GPU's encoder; see
[Cameras](../voice.md#cameras)), at 2.5 Mbit/s for 720p30, and each frame to the call's thread, which encrypts it with DAVE
and sends it as Go Live's packetizer does: sender reports, a resend from RTX
for each NACK, and a keyframe when someone asks with a PLI. Its packets
leave out the screen content type (extension 7) a stream's carry, as
libwebrtc leaves out a camera's unspecified one, and go out paced as a
stream's do: a frame's first 8 at once, the rest at 2.5 times the camera's
target, or faster when that wouldn't send the frame within two frames'
time, from a branch of the call's loop of their own, so the call's sound and
RTCP go on meanwhile; the next frame is taken once they're out. A frame the
call's thread can't take in time is dropped, and the next one is a keyframe.
The camera's bitrate follows the uplink as a stream's does ([Go
Live](go-live.md)), the server's transport feedback included.

While the uplink carries less than the camera's size starts at, the camera
is sent smaller at the same frame rate, as libwebrtc's "maintain framerate"
degradation sends a camera (`Degrade` in `discord_video.rs`): libwebrtc's
bitrate limits for one layer (`EncoderInfoSettings`) say 720p starts at
1.5 Mbit/s, 540p at 800 kbit/s, 360p at 500, 270p at 300 and 180p at any
(above 720p, growing with the pixels as the camera's bitrate does). Two
seconds under the size's limit take it a step smaller, as libwebrtc's
adapter alternates 3/4 and 2/3 of the side (720p, 540p, 360p, 270p, 180p, no
smaller); five seconds at a fifth over the next size's limit take it a step
back up. The picture is scaled with libyuv's box filter into a buffer the
camera keeps, and the encoder starts again at the new size with a keyframe,
which receivers decode as any change of size; op 12 still announces the
camera's own size, the most it sends.

The others' cameras arrive the same way round. Op 12 says who films on which
SSRC; told again of a camera already known on the same SSRC, as its video
state changes, BACKCORD lets it go on as it was, its frames kept and nothing
asked again. Discord Discord forwards a camera only to those who ask for it with op 15
("media sink wants"): `{"any": 0, "<video SSRC>": quality, "pixelCounts":
{...}}`, quality from 0 to 100. The sender films at the quality asked of it, on a
ladder Discord's clients work out from 1280×720: 100 is 1280×720 at up to
2.5 Mbit/s, 90 896×504, 80 672×378, 70 640×360, 60 512×288, 50 416×234 at
264 kbit/s, down to 20. BACKCORD asks for each camera whose tile is in
sight at 100 with at least 1920×1080 pixels, a tile larger than that with
its own (physical pixels, at the window's scale, whichever way the
camera's frames come), so a sender films at its best whatever the tile,
and never for fewer pixels than it asked before while the tile stays in
sight (`discord_video::steady`), within the receive limit when one is
set. Asked for 1280×720 under 1080p and the tile's pixels over it, a
camera was asked again each time its tile grew past 1080p and shrank back,
and the sender changed its size each time. Any other camera, 0. Frames come together as Go Live's
do (reordering, NACK, a PLI after a loss, again until a keyframe comes) and are decrypted with the
sender's DAVE key. Whole frames go to one thread, `backcord-discord-video`,
which keeps an FFmpeg H264 or libvpx VP8 decoder on one thread for each
camera in sight, and writes each picture straight into the tile's feed at the
tile's size. A tile that leaves the screen loses its decoder within a second,
and its buffers at once; a new decoder starts from a keyframe. The others'
voice states say `self_video`, which marks them with a camera in the channel
list and gives their tile a feed.

A phone films in its sensor's orientation, on its side when held upright,
and says how to turn each frame in the RTP header extension
`urn:3gpp:video-orientation` (CVO), which Discord's native clients number 4
(their WebRTC SDP says 13; see docs.discord.food, Voice Connections). Its
byte is `0000CFRR`: quarter turns clockwise in `RR`, a left-right flip in
`F`, and the front or back camera in `C`, which changes nothing shown.
libwebrtc sends it on a frame's last packet while the frame isn't upright,
and once more when it turns back, so `rtp::parse` reads it from the
one-byte (or two-byte) extension elements and `call_video.rs` keeps the
last one each camera gave and hands it on with each frame. The decoding
thread then fits the upright picture in the tile: a half turn or a flip
works in the frame's own buffer, and a quarter turn scales the picture as
it came into a buffer of the shown size, which it keeps while frames come
turned, and turns it from there. An upright frame costs nothing more. The
tile's image fits the upright picture, a portrait one with bars at its
sides.

`talks_to_the_fake_server` checks cameras both ways in a server's voice channel
and in a DM call, against the fake's. `testing/measure_discord_cameras.py`
measures a call with cameras; see [measurements](../measurements/README.md).

### Compared with Discord's client

What Discord's desktop client does for video, from
[docs.discord.food's Voice Connections](https://docs.discord.food/topics/voice-connections),
a Select Protocol a client sent
([Discord-video-stream#70](https://github.com/dank074/Discord-video-stream/issues/70)),
Discord's posts on [voice with WebRTC](https://discord.com/blog/how-discord-handles-two-and-half-million-concurrent-voice-users-using-webrtc)
and [Go Live](https://discord.com/blog/how-it-all-goes-live-an-overview-of-discords-streaming-technology),
and libwebrtc's defaults, which its engine is built on
([`webrtc_video_engine.cc`](https://webrtc.googlesource.com/src/+/refs/heads/main/media/engine/webrtc_video_engine.cc)),
beside BACKCORD:

| | Discord's client | BACKCORD |
|---|---|---|
| Codecs | AV1, H265, H264, VP8, VP9, each with RTX; payload types differ between versions | H264 (Go Live: AV1, H265 first on the GPU); VP8 decoded |
| Extensions | 1 audio level, 3 abs-send-time, 4 orientation, 5 transport-wide sequence, 6 playout delay, 7 content type, 11/12 rid | 5, 7 on a stream only, 11/12; 4 read |
| Feedback | NACK, PLI, FIR, REMB, transport-wide (205/15) | NACK, PLI, receiver reports; transport-wide read by a sender and sent by a receiver |
| Resends | RTX | RTX |
| FEC | none for video found | none |
| Camera layers | usually two, rid 100 and 50 | one, rid 100 |
| Bandwidth | GCC: trendline on transport feedback, loss | trendline on transport feedback, round trip and loss from receiver reports, REMB |
| Degradation | camera keeps its frame rate, a screen its resolution | the same |
| Pacing | libwebrtc's pacer | a frame's first 8 packets, then 2.5 times the target |
| Keyframes | as asked; `keyframe_interval` in op 4 and 14; libwebrtc's 3000 frames otherwise | the same; a keyframe quantized as the frames around it (ipratio 1.0) |
| Camera encoder | OpenH264 or the GPU's | x264 up to 720p30, the GPU's above or when x264 is busy |
| Receiving | libwebrtc's jitter buffer, timed rendering | reordering, NACK, frames put together as their last packet comes and shown at their RTP time's pace (up to 80 ms later) |

No voice server has yet given a `keyframe_interval` in the calls logged so
far (December 2026: no "the voice server gives a keyframe interval" line), so
the camera and Go Live keep libwebrtc's 3000 frames
(`encode::LONG_GOP`) and send a keyframe whenever a PLI or FIR asks;
whichever op 4 or 14 names one, its milliseconds take over for encoders
opened after it (`call_video::server_keyframe_ms`). Discord-video-stream,
which can't hear PLIs, sends a keyframe every second instead.

As a receiver, BACKCORD tells the voice server what reaches it, as Discord's
clients do: each packet that carries a transport sequence number (extension
5) is noted with when it arrived, and every 50 ms (libwebrtc's interval at a
camera's bitrate) a transport feedback
message (RTCP 205/15) tells the server of those since the last, the missing
ones as lost (`transport_cc::Receipts`); a call also sends a receiver report
about each camera it asks for every second, with the interarrival jitter
and the camera's last sender report echoed (LSR/DLSR) so the server can
tell the round trip, as libwebrtc's receivers fill them in. Without it the server has nothing to
estimate this end's downlink from. A Go Live viewer sends the same
feedback. The call logs "telling the voice server what arrives" with
the first message.

What arrives is read on a thread of its own (`voice_connection::Inbox`),
each datagram timed as it comes off the socket, whose receive buffer asks
for 4 MB rather than Windows' 64 KB. The media loop also encodes, decrypts
and plays: a camera's frame comes as a burst of packets, bigger the more
it moves, and while the loop was busy the end of one overflowed the
buffer, and packets waiting for it were timed late. Both told the server
of a congested downlink exactly when movement needed more bitrate. A gap
in a camera's numbering is asked for again (NACK) when the packet after it
arrives, not at the next 20 ms tick; the frame waits for the resend up to
300 ms and is never decoded with a hole. With the round trip the voice
gateway's heartbeats measure, a packet still missing is asked for again a
round trip and a half (and 10 ms) after, at least 30 ms and at most 80 ms
apart, up to six times: near Discord's servers a resend lost too still
comes in time, and the picture doesn't freeze waiting for a keyframe. Each camera's 5-second report,
with its kbit/s and largest frame, is logged at the info level when
packets went missing or were dropped, and the decoding thread logs a frame
that took longer than 33 ms.

A camera's frame is put together and handed to the decoder as its last
packet arrives, not at the next 20 ms tick, and the decoding thread shows
each at the pace it was filmed (`discord_video::Playout`): its RTP time
after the earliest any came over the last two seconds, plus the delay that
covered 95 in 100 of them, at most 80 ms, rising at once and falling a
millisecond a frame. The network bunches a frame's packets, so frames came
10 ms apart, then 60, and movement looked jerky; on a steady connection
nothing waits.

A camera whose tile comes back into sight starts from the first packet to
come: those the server held back meanwhile aren't lost, nor asked for. A
decoder's wish for a keyframe, said once, waits until another may be asked
for. This account's camera keeps its numbering for as long as its SSRC
lasts, also turned off and on (`call_video::Numbering`); a new connection's
SSRC starts a new one and measures the uplink's delay afresh. One turned
off while the call reconnects is told of once it resumes.

Not confirmed anywhere public: the quality 50 layer's size and bitrate, the
quality ladder op 15 maps to, and the playout delay Discord's clients send.

## Stages

A stage channel's call is a stage, as Discord's client runs one; see
[docs.discord.food](https://docs.discord.food/resources/stage-instance).
`ready::Server::stages` keeps each live stage, its topic, from READY's and
GUILD_CREATE's `stage_instances` and STAGE_INSTANCE_CREATE, _UPDATE and
_DELETE, with the scheduled event it's of (`guild_scheduled_event_id`); each voice state's `suppress` and `request_to_speak_timestamp` say
who is in the audience and who asked to speak (`VoiceMember::suppressed`,
`requested_to_speak`). The core's `Application::call_stage` says what the
call's view shows, and `discord_text/stage.rs` sends the changes.

- **Joining** joins the audience: Discord suppresses everyone who joins a
  stage. The call's participants are its speakers, then its audience
  (`Participant::listens`: suppressed, or invited and not yet answered); the
  tiles are the speakers alone, and the audience shows in a grid under them,
  raised hands first, with their count; with nobody speaking it has the
  whole view. A click on a stage channel joins it and opens its view at once,
  as Discord's client does (`Application::select_room`), and so do Join in
  the quick switcher, Friends in Voice and the channel's menu
  (`Action::JoinAndShow`), Join Without Entrance Sound too; its chat already
  open stays. A plain voice channel leaves what's on screen, and so does a
  call joined again by itself. A stage's page before joining shows
  its topic, how many speak and listen, and Join Stage.
- **The microphone.** While this account is suppressed, or invited and
  hasn't said yes, its microphone sends nothing: the call closes it, shows
  this account muted. Leaving the audience, by accepting, by a moderator or
  by moving to another channel, it stays muted until this account unmutes
  it: it never opens unasked. Moved to the audience, a camera or a stream
  ends.
- **Over the tiles**, the topic while the stage is live, and what this
  account may do there (quiet buttons, End Stage alone red; where the words
  would be cut they are icons, then on a line under them, and invited in a
  narrow call Accept and Decline show alone): in the audience Request to Speak (with Request to
  Speak on the stage) or Lower Hand, `PATCH
  /guilds/{id}/voice-states/@me` with `request_to_speak_timestamp` now or
  null; as a speaker Move to Audience (`suppress: true`); invited, "You're
  invited to speak." with Accept (`suppress: false` and the request null)
  and Decline (`suppress: true`).
- **Moderators**, with Manage Channels, Mute Members and Move Members on the
  stage: Start Stage while nobody started it, a dialog with its topic (1 to 120
  characters), which `POST /stage-instances`
  starts, seen by the server alone, with Notify @everyone for one who may
  mention @everyone (`send_start_notification`, off unless ticked), and then makes them
  a speaker; Edit Topic (`PATCH /stage-instances/{channel}`), the same dialog,
  and End Stage (`DELETE`), which asks first and offers Leave Quietly too; in
  the audience, Become a Speaker. Under the tiles each of the
  audience has Invite to Speak under the pointer, and so has their menu, as a speaker's has
  Move to Audience,
  `PATCH /guilds/{id}/voice-states/{user}` with `suppress` false or true:
  Discord marks an invitation with a request's time until it's answered.
  Over the audience, Allow requests to speak from @everyone ticks while
  @everyone holds Request to Speak there (the server's and the channel's
  permissions for no role); ticking it sets @everyone's overwrite on the
  channel, `PUT /channels/{id}/permissions/{guild}`, with Request to Speak
  allowed or denied and the rest of it kept.
- **Requests to speak.** Over the audience a moderator's "N requests to speak
  pending" lists them in its place, each with Invite to Speak and Dismiss
  request, which suppresses the person again: Discord then clears the
  request. A change Discord hasn't answered isn't sent twice
  (`StageState::waiting`), and its button waits. What's open and asked is
  about one stage (`StageState::room`): moved to another, it goes, and late
  answers about the first say nothing.
- **Who is who.** A Stage Moderator (the three permissions above, from
  their roles) wears a shield beside their name and on their tile. Beside a
  raised hand (under the pointer; in words by each request), a moderator sees how new its person is, as Discord's client
  says it: New to Discord (an account, by its id's time, made in the last
  week), New Member (joined in the last week, by the member's
  `joined_at`), Visitor (Non-Member) for a guest, Member with Role(s), or
  Member.
- **Guests.** A guest invite lets someone into one voice or stage channel
  without joining the server; Discord kicks them as they leave it. Their
  member object, which their voice state carries, has the guild member
  flag `IS_GUEST` (`1 << 4`, see
  [docs.discord.food](https://docs.discord.food/resources/guild#guild-member-flags));
  `message::Names` keeps who has it while BACKCORD runs, set or cleared by
  each member object with `flags` (one without says nothing). As Discord's
  client says it (its `GUEST_NAME_SUFFIX`), their name says (Guest) on
  their tile, under the voice channel in the channel list and in a stage's
  audience; beside a guest's raised hand, a moderator reads Visitor
  (Non-Member). Discord's client has no other guest badge, so the member
  list shows none. A stage's listener who isn't a member at all, which
  Stage Discovery once allowed, can't be told apart from a member
  BACKCORD hasn't learned, and shows nothing.
- **Over the audience** are the count of its people, the requests to speak
  waiting, and Search audience, which keeps those whose names hold it.
  The first time this account is in an audience, Welcome to Stages! (its
  mic muted until invited, leaving without noise, asking to speak) takes
  a card over the audience until Got it!, which the layout remembers.
- **Invite** beside a live topic opens the invite dialog for the stage
  channel, "Invite friends to Stage", whose link lands in it.
- **Video.** A server lets so many be on a stage while video shows
  there: its `max_stage_video_channel_users`, which boosts raise. With
  more on the stage, the dock's camera and Share Your Screen don't start
  and say "This Stage has reached its audience limit for Video Stages.",
  as Discord's client; a camera already on may still be turned off. In the
  audience neither starts: "Only speakers can share video on a Stage."
- **The call's dock** says the stage's topic and this account's place there;
  invited, it has Accept and Decline, whatever channel is open. In the
  audience the call's Leave reads Leave Quietly.
- **An invitation to speak** also notifies (`Application::tell_invitation`,
  `OwnNotice::Invited`): "You're invited to speak." with the stage's and the
  server's name, once for each, told from another by its request's time.
  Discord's voice state doesn't say who invited. It's a desktop notification
  while BACKCORD isn't in front, a card while another channel is open, and
  nothing in front of the stage; Do Not Disturb, Focus Mode, Stream Proof,
  Quiet Hours, a game's rules and App Lock hold it back or hide it as any
  notification, whose sound it has. A click shows the stage. It goes once
  it's answered or taken back, or the stage is in front
  (`shell::clear_invitation`); App Lock takes it away as it shuts, and one
  that still stands is told again as it opens.
- **Scheduled events.** Discord ties a stage event to its stage itself, so
  one request does both: starting the event (`PATCH` with `status` 2) makes
  the stage live, ending it ends the stage, `POST /stage-instances` with
  `guild_scheduled_event_id` starts the event, and `DELETE` completes it.
  Start Stage offers the channel's event that's due, from 15 minutes before
  its start, to one who may manage it: Start the event "{name}", off until
  ticked, whose name is the topic unless one is written. A live stage of an
  event has a calendar in its bar, which names it and opens the server's
  events, and names it before it's joined; End Stage says the event ends
  too. The event's card, while it goes on, says how many speak and listen,
  with Join Stage or Open Stage (`EventsAction::GoToStage`).
- **The soundboard** is off in the audience and while invited, "Soundboard
  disabled when suppressed".
- **In the channel list**, a live stage has a card under its channel: Live
  Now, its topic, how many speak and how many are in its audience, from
  the voice states known without joining, and Listen In, which joins it. A
  live stage this account isn't on also has a row at the list's top, "Live
  stage" and its topic, which joins it (`Application::stage_to_hear`).
- A change Discord refuses is said under the topic until dismissed; one to
  the topic, in its dialog.

Not done: choosing the stage's privacy, and its waiting music.

## DM calls

A DM or group DM has a call, as in Discord. The phone in its header starts
one, or joins the one going on, through the same voice dock and one-call
rule as a voice channel. Joining sends op 4 without a server, naming the DM
as the channel; VOICE_STATE_UPDATE and VOICE_SERVER_UPDATE come back without
a server too, the latter with the channel's id, and the voice connection
identifies with the DM's id where a server's call gives the server's. BACKCORD
keeps those voice states under the server `@me`, as DM room ids do.

Discord sends CALL_CREATE, CALL_UPDATE and CALL_DELETE for the DMs' calls,
including one for each call going on when BACKCORD connects (the
AUTO_CALL_CONNECT capability BACKCORD already asks for). Each names whom the call
rings. Starting a call, rather than joining one with someone in it, rings the
others with `POST /channels/{id}/call/ring` and no recipients, once Discord
has reported the call: it rings only in a call it knows. Calling and ringing
are allowed separately. In a DM, BACKCORD rings a friend at once and anyone else
only when `GET /channels/{id}/call` says they're `ringable`, as discord.py-self
does; otherwise, or when Discord refuses, the call says so until someone
comes, and the other person sees the call only in the DM. BACKCORD plays a soft
ringback while nobody has come. People
being rung show in the call faded, "Calling...", until they answer or Discord
stops ringing them.

A call ringing this account shows a card at the top of the window with the
DM's picture, Decline and Accept, and BACKCORD rings: a rising arpeggio
synthesized in `ring.rs` and played through `audio_io.rs` on the call's speakers
until the call is answered, declined or stops ringing. While BACKCORD isn't in
front a desktop notification says who is calling. On Do Not Disturb the card
shows without the ring or the notification. Accepting joins, leaving any
other call without asking, since answering already chose, and leaves what's
on screen as it was, as Discord's client does for a voice call: the call shows
in the dock, whose channel line opens the DM.
Declining posts `POST /channels/{id}/call/stop-ringing` with this account,
which leaves the call to the others. The DM's own call shows the same choice
above its messages when it's open.

With Anti Group Call on (`Action::AntiGroupCall`, an Extra Feature, off by
default), a group DM's call never rings this account: `discord.rs` leaves
its `incoming` off, so no card, ring or notification shows. A group DM with
a call going on, which a ringing call is too, is left at once
(`Application::leave_group_calls`, after each list and voice change): its
call first, if this account is in it here, then the group, silently, as
Leave Group's dialog can, so the others see no message that it left. It
leaves each group once. It leaves too a group whose call this account
starts or joins, so calling a group takes turning it off.

While this account is in a DM's call, the call's stage shows above the DM's
messages, taking less than half the conversation, more while watching a
stream. Without it, a DM with a call going on shows who is in it and a button
to join, and its row in the DM list a green phone. Discord's call messages
(type 3) read "started a call.", and once Discord adds when it ended, "started
a call that lasted 5 minutes."; a call someone else started that this account
didn't join (not in its `participants`) reads "You missed a call from Bob that
lasted 5 minutes." with a red phone. Go Live works in DM calls too: op 18 with the
type `call` and no server, and the stream key `call:{channel}:{user}`. The
fake server covers all of this. Message requests
have no call until accepted. A DM call through real Discord, and Go Live in
one, haven't been checked by hand yet.

## Soundboard

The soundboard button, before the camera in the dock and among the call's
controls, opens Suggested Sounds first, as Phoenix's quick access does: up
to eight of the sounds the call offers, those the account played most
lately first, then the favourites and the soundboard's order, two to a
row, each played on a click, and See All, which opens the soundboard (the
button again closes it). What it played is Discord's count, kept for every
client in `FrecencyUserSettings.played_sound_frecency` (field 11, a map
from a sound's id to its uses), which BACKCORD reads with the favourites
and ranks by its uses, the latest weighing most. Each sound played counts
there, as Discord's client counts it: once Discord played it, BACKCORD reads
the settings with `GET /users/@me/settings-proto/2`, adds one use and the
play's time (the last ten kept) and writes the whole field back with
`PATCH`, one count at a time (`Discord::count_sound_play`); the
suggestions take the play at once. The soundboard lists
Discord's sounds: the account's favourites first, then in a server's
call "Top Sounds in {server}", then the call's server's, then with Nitro
the account's other servers', then Discord's own, each with its emoji. A click plays one for everyone in the
call. Hovering over one offers hearing it first, here only, and a star that
adds it to the favourites or takes it out; a favourite's star stays lit. In
a server's voice channel that takes Speak and Use Soundboard, as Discord's
client checks, and other servers' sounds take Use External Sounds too; a DM
call always has the soundboard. While deafened or muted by the server, it
says so and plays nothing, as Discord's does. A sound the server can't keep
without its boosts (`available: false`) doesn't show.

A right click on a sound opens its menu, as Phoenix's: Download Sound asks
where to save it and downloads its file from the CDN there; with Nitro, Set
as Global Entrance Sound and, in a server's call, Set as Server Entrance
Sound make it the entrance sound (see below); Edit Sound, for a server's sound this account may
change (Manage Expressions, or its own with Create Expressions); Copy
Sound ID. Upload a Sound, top right beside the volume where the account
may add sounds to a server, opens Phoenix's form with the server to add it
to, chosen among those, then the file, name, emoji and volume; Edit Sound
opens the same without the server and the file. They post `POST
/guilds/{id}/soundboard-sounds` or `PATCH .../{sound}`, as the server's
settings do (see [server-settings.md](server-settings.md)); the new or
changed sound reaches the call in GUILD_SOUNDBOARD_SOUND_CREATE or _UPDATE.
With the soundboard's volume at 0 the preview says "Increase your
Soundboard volume setting to preview" and plays nothing.

A sound played in the call, by anyone this account doesn't mute the
soundboard of, shows over the foot of the stage for 8 s after it last
played, as Discord's soundboard echo: its emoji and name, the faces of the
last three who played it, and how many times, its tooltip saying who
("Played by Ann and Bob", Discord's words), then where the sound is from,
as Discord's echo says it: "Discord Default", "This sound can be used
anywhere."; the server's name and "This sound is from your server."; for a
server this account isn't in, which the effect names in `source_guild_id`,
BACKCORD asks once a call for `GET /guilds/{id}/preview`: a discoverable
server's name and "This sound is from a discoverable server.", else
"Private Server", "This sound is from an invite-only server.". Phoenix's
Preview Server isn't offered. A click plays it again, where this account
may play it. Each play counts on the same sound's echo, and
three show at most, the oldest going. The core keeps them
(`voice::State::echoes`), counting this account's own plays as they're
sent and others' from VOICE_CHANNEL_EFFECT_SEND.

Sounds don't go through the voice connection. Playing one posts
`POST /channels/{id}/send-soundboard-sound` with its id and emoji, and for a
server's sound `source_guild_id`, as Discord's client does. Discord sends
VOICE_CHANNEL_EFFECT_SEND to everyone in the call, and each client
downloads the sound from the CDN, `/soundboard-sounds/{id}`, MP3 or Ogg,
and plays it at the sound's volume. BACKCORD plays its own at once, as
Discord's client does, and leaves out the effect that comes back for it.
The sounds mix into the call's speakers in `Hearing`, at the sound's
volume times the soundboard volume times the speakers', so echo
cancellation takes them out of the microphone; eight play at once at
most, and deafening stops them. With no speakers open a sound waits 2 s for
them, then goes unplayed. A sound Soundboard Everywhere plays through the
microphone goes nowhere while this account is muted, as the others would
hear it. libwebrtc's FFmpeg demuxes and decodes
the file (`Video::open_sound`), resampled to 48 kHz stereo and cut at
6 s, Discord's limit being 5.2 s. A call keeps the files it downloaded,
up to 2 MiB, to play them again, and lets them go when it ends. This
account's own is asked for as its button is pressed (`Command::LoadSound`),
and the click that follows waits for that download rather than make another
(`soundboard::file`).

As a call connects, BACKCORD asks for Discord's own sounds with
`GET /soundboard-default-sounds`, once a session, and for the server's with
the gateway's op 31, REQUEST_SOUNDBOARD_SOUNDS, which SOUNDBOARD_SOUNDS
answers; Discord's client asks for them then too. With Nitro it asks for
every server's, as Discord's client does; without, only the call's server's,
since no other's can be played. GUILD_SOUNDBOARD_SOUND_CREATE, _UPDATE and
_DELETE, and GUILD_SOUNDBOARD_SOUNDS_UPDATE, keep the list current. The list
lives in the call and goes with it.

The favourites are Discord's, kept for every client of the account in the
second settings, `FrecencyUserSettings`, as `favorite_soundboard_sounds`
(field 8): the ids, and their order. A call reads them as it connects with
`GET /users/@me/settings-proto/2`, and USER_SETTINGS_PROTO_UPDATE brings
another client's changes; a star writes the whole list back with `PATCH`,
250 at most, Discord's limit. So before the list came, or when it failed to,
a star writes nothing: the call says it's still loading and asks again.

Top Sounds in {server} (Phoenix's `SOUNDBOARD_CATEGORY_TOP_SOUNDS`, its
section kind `top_sounds`) is the server's most played sounds as Discord
ranks them for everyone in it, not this account's plays. As the call to a
server's voice channel connects, BACKCORD asks
`GET /guilds/{id}/top-soundboard-sounds`, the route Phoenix's
`soundboard.rs` calls, whose `TopSounds` answer holds `TopSound`s of a
`sound_id` and a `sound_rank` (`soundboard::parse_top`). docs.discord.food
doesn't list the route yet: the `items` array around them is read as
Discord's sibling `GET /guilds/{id}/top-emojis` gives its `TopEmoji`s
(`emoji_id`, `emoji_rank`). The sounds are listed best ranked first,
those this account may play there and BACKCORD knows of; a DM's call has
none, and when the request fails, or Discord ranks none, the section
doesn't show. It is asked once a call, with the rest. No gateway event or
settings field carries it.

Someone's menu in a voice channel has Mute Soundboard beside Mute (see
[servers.md](servers.md#someones-menu-in-a-voice-channel)): the sounds they
play from then on stay silent here. Discord's client keeps it locally, and
so does BACKCORD, in its layout.

### The soundboard's own speakers

Under the volume, Soundboard plays on (Same as calls unless chosen) sends the
soundboard's sounds, and only those, to other speakers than the call's: what
others and this account play, previews, and SoundPad's and Soundboard
Everywhere's sounds as heard here. It's kept in `devices.json` as
`soundboard_speaker`. The call then mixes the sounds in a frame of their own
(`discord_audio/sound_output.rs`) for a second output, opened as a sound plays
and closed 2 s after the last; meanwhile the sound waits, and the volumes, the
stop buttons, deafening and Force Mono work as in the call's mix. Room mode's
reverb isn't on them. Speakers that aren't connected, that go away mid-sound or
that don't open within 2 s leave the sounds to the call's; the next sound tries
again ones that weren't there or went, while ones only slow play the sounds from
when they've opened, and stay open. One output opens at a time: others chosen
meanwhile wait for it. The echo canceller is fed the call's speakers alone, so a
microphone near the others can pick the sounds up, which the note says.

### Soundboard volume and entrance sounds

Settings, Voice & Video, has Discord's soundboard volume, a slider from 0%
to 100%, and the account's entrance sounds, both kept by Discord for every
client in the first settings, `PreloadedUserSettings`. The volume is
`voice_and_video.soundboard_settings.volume` (fields 5, 9, 1), a float
Discord stores on its slider's curve, (slider / 100)^2.8 × 100, the same
curve as the volume sliders; sounds play at that over 100. Letting go of
the slider writes it.

An entrance sound, a join sound in Discord's code, plays to everyone in a
voice channel as the account joins it, with Nitro. Each server's settings
in `guilds` (field 3, a map by server id) may hold one, `join_sound` (field
6): the sound's id and its own server's, 0 for Discord's own; the entry
under server 0 is the one for every server. Settings chooses one for "All
servers" or a server in the same picker as the call's, listing Discord's
sounds and every server's, which it asks for with op 31 as it opens, and
Remove takes it away. A `PATCH /users/@me/settings-proto/1` replaces each
top-level field it sends whole, so BACKCORD reads the settings with `GET`
first and sends the whole of `voice_and_video` or `guilds` with the one
value changed.

As a call connects, with Nitro and outside a stage channel, BACKCORD looks
up the server's entrance sound, else the one for every server, as Discord's
client does; a DM's call takes the one for every server. Once the sounds
have come, within 10 s, and if the account may play that one there and
isn't deafened or muted by the server, it plays it here and posts `POST
/channels/{id}/custom-call-sounds` with one of Discord's emoji animations,
`{"animation_type": 0, "animation_id": 10..15}`. Discord reads the sound
from the settings and sends the others VOICE_CHANNEL_EFFECT_SEND. The
sound's emoji rises over the account's tile as it plays, and another's join
sound, an effect with a sound and an animation, rises over theirs.

A voice channel's menu offers Join Without Entrance Sound where a join
sound would play there (one for its server or every server): that join
plays none and posts no `custom-call-sounds` (`soundboard::join_quietly`,
which the next call's start takes).

### Emoji in a call

"Send an emoji", among a Discord call's controls, opens the emoji picker;
the emoji picked goes to everyone in the call as Discord's voice channel
effects do: `POST /channels/{id}/voice-channel-effects` with `emoji_id`
(a custom one's) and `emoji_name`, and with Nitro `animation_type` 0 and
one of the animations 0 to 20 at random, else 1 and 0, the standard one.
Discord takes it only from someone in the call, not deafened or muted by
the server, so BACKCORD sends none then. Discord sends everyone
VOICE_CHANNEL_EFFECT_SEND with the emoji; an effect with an emoji and no
sound is one (`soundboard::reacted`). Each emoji rises over its sender's
tile for 3 s (`voice::State::reactions`, 24 at most); this account's own
rises as it's sent, and the effect coming back for it is left out. The
animation itself isn't Discord's: BACKCORD draws every one the same way.

`plays_the_soundboard` (with an emoji sent in the call and the top sounds) and
`keeps_the_soundboards_settings` (with plays counted) check the service
against the fake, whose sounds are `testing/fixtures`' tones.

## Microphone

Discord's own client suppresses noise with Krisp, a neural network, and
WebRTC's suppressor sounded different from it. So BACKCORD's Discord microphone
runs, in 10 ms blocks: a noise suppressor, which also tells the gate which
blocks are speech; WebRTC's echo cancellation and high-pass filter; then the
microphone's volume, from
[Settings](../voice.md#sounds). On Windows the microphone skips the system's
own effects unless asked; see [Windows](../windows-beta.md#discord-voice-on-windows).

No automatic gain control runs: what's sent moves only with the
microphone's volume.

The input profiles, as Discord's, set the processing below at once: Voice
Isolation is what BACKCORD starts with, Studio is studio mode with noise
suppression and echo reduction off, and any other choice is Custom, which is
kept (`custom_input`) while another profile is on.

When DeepFilterNet falls behind the microphone for 5 seconds in about a minute
(`Pace`), the dock says this computer is too busy for it and offers RNNoise.

Studio mode (`studio_voice`) sends with Opus at its best: 320 kbit/s unless
another is chosen under its switch (`studio_bitrate`, 1 to 510 kbit/s, the
most Discord takes; `studio::set_bitrate`, which a call going on takes at its
next block), complexity 10, fullband, in its music mode, rather
than 128 kbit/s with the bandwidth and signal left to Opus. Noise
suppression and echo reduction stay as chosen, so a noisy or echoey room can
have it too; with both off the microphone goes out as it came, at its volume.
The microphone is captured mono, so its two channels are the same until the
stereo widener, on at 20% unless turned off, sets them apart; the Studio
profile has no widener, and turning it on there makes the profile Custom.
A stereo sound from SoundPad keeps its left and right through the widener:
what its ears share is widened, and what sets them apart goes on beside it
(`Apart` in `spatial.rs`).

Nothing makes stereo mono, neither in what's sent nor in what's heard, but
Force Mono, which is off unless turned on. Tests hold each step to it, and all
that a voice heard goes through at once
(`nothing_done_to_a_voice_makes_stereo_mono`).

Noise comes out first and echo after it, as Settings order them: the
blocks go two at a time, a call's 20 ms frame (`PAIR` in `noise.rs`),
through the suppressor, then each through echo cancellation, which hears
what the speakers played as each block is read. A suppressor ahead of it
changes the microphone in ways the speakers' sound doesn't, which can leave
more echo than cancelling first would, and DeepFilterNet puts the
microphone 30 ms later, a delay AEC3's own search finds. DeepFilterNet runs its networks once for
both, which took it from 188 µs to 143 µs per 10 ms on a Ryzen 9 9900X when
tract ran them, and each block comes out as it would alone. The call sends only whole 20 ms
frames, so the first block waited for the second anyway, and what's sent is
no later. In voice activity the 100 ms the gate sends from before it opens
stays queued ahead of the voice until it shuts. Push to talk has no such
queue, so the key is read as each pair comes and both blocks are sent or
neither: what's sent starts and ends with a whole pair, as the call's frames
do, and a key pressed during a pair sends its first block, up to 10 ms from
before the press.

The suppressor is DeepFilterNet 3, through libDF, its Rust implementation
(crate `deep_filter`; the code and the model's weights are MIT or
Apache-2.0). crates.io has only libDF 0.2.5, from before DeepFilterNet 3, so
BACKCORD takes the repository's last commit, `d375b2d`, in `vendor/deep_filter`,
taking several hops per call, and its `default-model` feature builds the 8 MB
model into BACKCORD. libDF runs the networks on tract, a general engine;
BACKCORD runs them as written out in `dfn3.rs` there and ships no tract: at a
call's pace, where each pair finds the weights gone from the processor's
nearer caches, a voice took 0.30 ms per 10 ms rather than tract's 0.58 ms, and
each of three 0.21 ms rather than 0.43 ms (i9-14900KS), within a tenth of a
16-bit step of the same sound. The same sums are compiled for processors with
AVX2 and FMA, with AVX and FMA, with AVX alone and with neither, and the
fastest the processor has runs. tract stays for the tests, which compare each
of them with it (`noise.rs`; its cost beside theirs:
[measurements](../measurements/README.md#what-noise-suppression-costs-without-tract)). It runs both of its stages on every
block but in a pause or while push to talk sends nothing, as libDF's command
line does on every block. The library's defaults skip deep filtering above
20 dB SNR, which dulled clean speech and took up to 5 dB off speech over a
fan. A pause starts after 500 ms of blocks its SNR estimate puts below -10 dB,
past the gate's 400 ms hold, and lasts until a block isn't: only its encoder
runs, a third of its work, and the block's gains are zero, which leaves the
strength's mix of the microphone. A pair starts and ends a pause, and runs the
decoders for both blocks when either isn't noise; in the comparison's mixes
40 blocks of 9,000, all in pauses, came out more than 1 dB apart from one
block at a time, and the gate sent no more of the pauses. Skipping the decoders from the first such
block dulled what the gate sent. Push to talk sends pauses too while the key
is down, so it runs in full then, and with the key up only its encoder runs,
whatever the microphone hears.

RNNoise, through `nnnoiseless` (BSD-3-Clause; patched in `vendor/nnnoiseless`), lets keyboard clicks through,
and they hold the gate open. Settings → Voice & Video → "Noise suppression in
Discord calls" still chooses it, to compare the two, as does Off, for a quiet
room: RNNoise then only tells the gate which blocks are speech. BACKCORD keeps
the choice in `layout.json` as `noise_suppression`. The microphone's menu, from
the caret beside mute, has the same three choices. During a Discord call, a
button beside Leave in the call panel turns suppression off, shown red while
it's off, and on again to the kind last used, wherever it was chosen:
DeepFilterNet unless RNNoise was. A BACKCORD call has no such button, as WebRTC
suppresses its noise. A
call going on switches at its next pair, after DeepFilterNet's 30 ms load if
switching to it.

The microphone's thread keeps an estimate of how much audio waits in the
microphone's buffer (`Pace` in `discord_audio.rs`): a read that waits found
it empty, and one that doesn't took a block of what waited while the last
block was processed. Once 40 ms waits, past what a device's larger packets
leave, DeepFilterNet runs only its encoder, as in a pause, but passes the
pair as it came, at its usual delay, until less than a block waits. That
takes about a quarter of the time, so a thread held up 60 ms catches up in
about six blocks, rather than losing audio. Those blocks go out with no
noise suppressed, and the gate still decides whether they're sent: 60 ms of
background noise between suppressed audio, where a machine always too slow
for DeepFilterNet would flicker between the two.
Falling behind and catching up log at debug level with counts, as does
Windows saying the microphone lost audio before it was read
(`AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY`).

Muting closes the microphone, but the call's microphone thread,
`backcord-discord-in`, waits with the suppressor until the call ends, 8 MiB
for DeepFilterNet (shared with the voices whose noise is taken out), so unmuting or switching microphones doesn't load it
again. What it kept from before made no difference: after 30 s of another
room, the PESQ of what the gate sent moved by at most 0.02.

"Noise suppression strength" limits how far noise is turned down: Full takes
out all it can, Medium at most 30 dB and Light 20 dB (`noise_strength`, Medium
unless changed). Full cuts people's laughs: DeepFilterNet takes high-pitched
giggles (a pitch of 440-760 Hz) for noise, with its SNR estimate at -15 dB as
for typing, and puts out silence for them. The lighter limits let a few more
chair creaks open the gate. libDF's threshold for silencing a block, a pitch
detector and RNNoise's speech probability as a second opinion didn't save the
giggles: the network's own gains silence them, and the last two found at most
half of each while firing on typing over a hum. libDF mixes the microphone back
into its output spectrum to keep to the limit; RNNoise's output gets the same
mix of the input it lines up with, a block earlier. Below 20 dB, typing that
DeepFilterNet left got past the gate's level (measured with the gain control
BACKCORD then had), so there's no lighter step.

The voice gate opens on three blocks in a row that the suppressor takes for
speech and that are louder than the input sensitivity, -60 dBFS unless changed,
or that are 18 dB louder still. While open, each such block holds it another
400 ms. What DeepFilterNet leaves of a mouse click comes out over two blocks,
since its frames overlap, louder than the sensitivity, and its estimate takes
it for speech, so fewer than three blocks let clicks open the gate. Under
speech, DeepFilterNet turns clicks down far less than in pauses; the declicker,
below, takes out more. Levels are RMS over the block, after echo cancellation
and at the microphone's volume, so at 0% the gate stays shut and a boosted quiet
microphone opens it sooner.
"Input sensitivity in Discord calls" sets it from -80 to 0 dBFS
(`input_sensitivity`); behind its handle, the microphone's level goes from
green through orange at -18 dBFS to red at -6, with whether the gate is open.
"Automatically determine input sensitivity" (`automatic_sensitivity`), on
unless a sensitivity was set, finds it instead: 8 dB over the level of the
blocks that aren't speech, followed down in about 0.2 s and up in about 2 s
(`RoomNoise`), and always from -60 to -40 dBFS. It goes up only 0.3 s after
the last speech, so a quiet talker's "s" and breaths aren't taken for noise.
Silence BACKCORD makes itself, after an unmute or while a call waits for a VST
plug-in, isn't taken for the room's.
Unmuting goes on from what the same microphone's room was. A mark on the level
shows where it is. Studio mode keeps to the sensitivity set, as a guitar or
singing isn't speech and would be taken for the room's noise.
While the setting shows, BACKCORD runs the chosen microphone through a call's
processing on a thread of its own, `backcord-gate-meter`, and sends nothing; in
a call that's a second copy of the processing. DeepFilterNet takes a block for
speech when its own estimate of the block's SNR is at least 5 dB, RNNoise when
its speech probability is at least 0.6. A 0 dB threshold let typing open the
gate in pauses, and 10 dB missed quiet speech. RNNoise's probability beside
DeepFilterNet's output did no better, so BACKCORD doesn't run both. The gate
keeps the last 100 ms while shut and sends them when it opens, so a soft start
such as an "h" isn't cut off; speech goes out that much later until the gate
closes. It stays shut for the first 200 ms after the microphone opens, while
the suppressor learns the noise, but keeps what's said by then, so a word
said as one unmutes keeps its start; quiet before that word isn't sent, and
what still goes out later than 100 ms is caught up on, 10 ms at each quiet
moment, or every 250 ms if none comes. The call, which lets go of a frame when
a fast microphone clock leaves some to spare, doesn't count what the gate is
still to catch up on (`Microphone::set_late`). The suppressor goes on from before the
mute, so it first runs on 80 ms of silence, which pushes out what it heard
then (`Denoiser::forget`). While push-to-talk's key is up, or push-to-mute's
down, a call's microphone goes no further than the suppressor, which forgets
it the same way before the next that's sent, and for the first 80 ms
the sound skips the echo canceller, whose output still carries some of it:
neither the call nor a plug-in gets any of it later, and the word keeps its
start.

The declicker (`crates/backcord-core/src/declick.rs`, on unless
`noise::set_declick` turns it off) takes out what DeepFilterNet leaves of mouse
clicks while someone speaks. A click is a burst above 4 kHz whose band above
12 kHz jumps at least 25 dB within half a millisecond and comes within 15 dB of
the whole signal; an "s" or a "t" comes on slower and is weaker up there. It's
found in DeepFilterNet's input, and when it comes out 30 ms later the band
above 4 kHz is held for up to 30 ms to the level it had just before. A
linear-phase filter splits the bands, which puts the output 1 ms later; one
that shifts phase left much of a click between 4 and 10 kHz. Rebuilding the
click's samples from the speech around them (least-squares AR interpolation)
did worse: at 48 kHz an order of 32 spans less than a pitch period.

Echo cancellation is WebRTC's AEC3 with its defaults, fed the speakers' mix
as it's written to PulseAudio. It takes no echo out with the speakers 600 ms
or more behind, past what its delay search covers. A room reverberating for
0.65 s or more leaves enough of the echo for the gate to send some of it,
which longer filters in AEC3's configuration could help.

`scripts/compare-noise-suppression [LIMIT]` compares the two, and Off through
the whole microphone, at a strength's limit in dB, on 90 s of speech, two
Spoken Wikipedia readings at -26 dBFS with 1.5-4 s pauses, mixed with four
keyboard recordings (95% of blocks below -32 dBFS), a recorded fan high-passed
as WebRTC does (-42 dBFS), pink hiss (-45 dBFS), and pairs of them; for the
gate, the pairs again 14 dB quieter. PESQ is wideband, against the clean
speech.

DeepFilterNet is 21 ms later than RNNoise. Both lag by half their 20 ms window,
10 ms, DeepFilterNet also looks two blocks ahead, and the declicker adds 1 ms.
With the gate's 100 ms, speech goes out 131 ms late. The speech it doesn't send
is mostly the first second after the microphone opens, while its normalization
settles, and 10-50 ms at the quiet ends of words.

To hear the processing, run a recording through it: raw mono 16-bit 48 kHz in
`BACKCORD_AUDIO_IN`, with `BACKCORD_AUDIO_OUT` and optionally `BACKCORD_AUDIO_SENT`, then
`cargo test -p backcord-core processes_a_recording -- --ignored --nocapture`.
`BACKCORD_SUPPRESSOR=rnnoise` or `off` chooses the suppressor,
`BACKCORD_NOISE_LIMIT` limits it in dB. `BACKCORD_AUDIO_FAR`, in the same
format and as long, is what the speakers played, for echo cancellation;
`BACKCORD_AUDIO_ECHOED` then gets the microphone with only echo cancelled.

### Each microphone's own noise settings

Each microphone keeps its own noise settings, a switch of Voice & Video's
Advanced mode that's off unless turned on, keeps the input profile, the
noise suppression and its strength, echo reduction, studio mode and the
gate's sensitivity apart for each microphone used
(`layout/microphone_noise.rs`). As another microphone comes into use, chosen
by hand or taken as it's plugged in, those in force are put by for the one
left and those it last had come back, in the call going on too; one never used
before starts with those in force. The settings in force stay under their usual
keys; `microphone_noise` lists the others', 16 at most, the one in use first. A
microphone is known by its id, or by its name once the system gives it another,
unless settings are kept under that id already: two of one name are two. A chat
window that holds the call takes the settings too, and leaves writing them to
the main window; the system's default counts as one of its own. Volume, pitch, width and panning
stay the same for all. Turned off, the settings in force stay for every
microphone; Reset Voice Settings empties the list.

## Anti-Disconnect and Follow

A VOICE_STATE_UPDATE for this account's session with no channel, while its
call goes on, means someone disconnected it: `Live::VoiceLeft` ends the
call at once with "You were disconnected from the voice channel.", rather
than when the connection drops (the update names the session whose state
went, as the fake's `/_control/voice-kick` does). The call leaves on its way
out, so the error comes after `Phase::Leaving`, not straight after
`Connected`. With Anti-Disconnect on, a call that got connected and ends
with an error (that, or a dropped connection) joins its channel again
(`Application::rejoin_voice`), if it's a Discord server's voice channel still
listed that this account may join and isn't full, its own place left in it
aside (`AppState::voice_full`). A DM's or a Matrix call isn't, and doesn't
say it is about to be. It never
gives up on a join that fails: the next comes 3 seconds later
(`RETRY_MS`). When Discord's own connection went along with the call, it
waits for that to be back, for 10 minutes at most (`REJOIN_WAIT_MS`).
Meanwhile the dock says it reconnects, with Stop reconnecting; the keybind
that disconnects, joining another channel, or this account turning up in
another one with another client end the wait too; news of something else, as
of a headset plugged in, doesn't. Push to talk stays as in the
call that dropped (`game_rules::follow_input`, `call_rules::synced`), and
Call Sleep Timer's time goes on.
Leaving by hand, or joining on another client, ends without an error,
whatever went wrong earlier in the call, and stays left
(`Application::left_on_purpose`); so does a call that drops while Exit Sounds
plays its sound.

With Auto Unmute on (`Action::AutoUnmute`), this account server muted or
deafened in a Discord server's voice channel, on this client or another,
undoes it at once with the same request as a member's menu
(`Application::unmute_myself`, after each list and voice change), where it
may mute or deafen members there; its permissions decide, as they do for the
menu. It acts at once on each change Discord shows, and again every
3 seconds while the mute or deafening stays.

With Auto Voice Status on (`Action::AutoVoiceStatus`, with the status
written), the Discord server voice channel this account is connected to,
where it may set the channel's status, gets that status whenever the lists
show it empty or another (`Application::keep_voice_status`, after each
list and voice change), with `PUT /channels/{id}/voice-status` as Set
Channel Status does. Statuses are compared as the lists show them, custom
emoji by their `:name:`, which go out in Discord's form as a message's do.
It acts once on each change, and not after the fifth time in a minute.

Follow (`Action::FollowVoice`) follows one Discord user: each time the
lists show them in another server voice channel this account may join,
which is in a server it shares with them, it leaves its call and joins
theirs (`follow_into_voice`, after each list and voice change). It acts
once per channel they go to, so leaving theirs by hand stays left until
they move; going offline or leaving voice does nothing.

## Idle calls and the AFK channel

Discord's own client leaves a DM call by itself after a while alone in it,
and moves an idle member into the server's AFK channel (the server's
`afk_channel_id` after its `afk_timeout`, which docs.discord.food
describes as where idle members are moved, without saying who moves them).
Both are its client's own timers: Vencord's DisableCallIdle turns them off
by patching that client. BACKCORD has neither: it never leaves a call or
changes channel for being idle or alone, so a call lasts until this
account leaves, is disconnected or the call ends. Being away only marks the
session AFK in its presence (`settings::Away`), which moves nothing.

## Push to talk

Settings → Voice & Video → Input mode chooses voice activity or push to talk,
as Discord's Input Mode does (`input_mode` in `layout.json`). In push to talk
the microphone sends only while a push-to-talk keybind is held, and for a
release delay after it comes up: 20 ms unless changed, from 0 to 2 s, Discord's
default and its slider's range (`push_to_talk_release_delay`). As in Discord's
client, the voice gate and its sensitivity don't apply then, so the
sensitivity setting hides, and its meter doesn't run; the rest of the
processing still does, though with the key up DeepFilterNet runs only its
encoder (see [Microphone](#microphone)). With the key up nothing is sent and
the track pauses, as when the gate shuts, so Discord, the call's speaking ring
and the account panel's show the account not speaking. Muting still wins, and
so does a Push to Mute keybind held, in either mode: it sends nothing while
held, and the microphone comes back with no release delay.

Discord has no default key, and neither does BACKCORD. The Voice page records
one push-to-talk keybind (`push_to_talk_key`), and the Keybinds page may add
more; until there's one, settings say the microphone sends nothing. How
keybinds are recorded, kept and heard in other apps is in
[Keybinds](../keybinds.md).

`crates/backcord-core/src/push_to_talk.rs` keeps the mode, whether push to talk
or push to mute is held, and the delay in atomics. The microphone reads them
for each pair of 10 ms blocks, allocating nothing, and counts the delay in
blocks. Matrix
calls take them too, though their microphone is LiveKit's device module rather
than this processing: while nothing is to be sent their track is disabled,
which sends silence without showing others a mute, so LiveKit's active
speakers, which ring the account, leave it out. `matrix_voice`'s
`persistent_encrypted_voice_and_native_audio` checks it between two processes
on the local stack. `push_to_talk_sends_only_while_the_key_is_held`, against
the fake Discord, checks that beeps with the key up send nothing and with it
held do; it's ignored, and runs by hand (see its comment).

### Priority Speaker

Push to Talk (Priority) and Voice Activity Priority (see
[keybinds](../keybinds.md)) send with op 5's priority flag,
`{"speaking": 5}`, while they hold and the call's channel gives this
account Priority Speaker (permission bit 8, as `discord_voice.rs` reads it
from the channel's overwrites each beat of the call); a DM's call never
does. While someone, this account or another whose op 5 carries the flag, is
speaking with priority, the others play at a quarter of their volume
(`backcord_discord::priority::DUCK`) on top of their own volume. Someone not
heard here, muted for this account or silenced by Solo Audio or Stereo Guard,
turns nobody down.

### Why nobody can be talked to alone in a call

BACKCORD has no key to talk to one person of a call while the others hear
silence, as nothing documented can do it. A call's sound goes to Discord's
voice server once, which hands it to everyone in the channel: no op names who
gets it (op 5 has three flags, voice, soundshare and priority; op 15 is each
receiver's own choice of what it wants). DAVE doesn't tell them apart either:
everyone in the group derives every sender's key. Sound encrypted a second time
for one person would still reach the others, as broken packets rather than
silence, and an account is in one voice channel at a time, so a second channel
means leaving the first. Voice Relay only changes the way packets take to the
same server, and Double Call is a second account in another channel.

## Call tools in Plugins (`call_tools`)

Four plug-ins in Plugins → Voice, each off until turned on
(`settings/pages/call_tools_page.rs`, `call_tools.rs`):

- **Double Call.** Discord keeps one voice state per account: a second op 4
  from any session moves the account's call (see above, "Joining here takes
  the call over"). So the second channel is joined by a second saved
  account: a voice channel's menu offers Join with Second Account, which
  writes `call_tools-join.json` (the room, whether to join muted, when) in that
  account's window's data folder and opens the window as Account Windows
  does. An account window (`BACKCORD_WINDOW_ACCOUNT` set) looks for the
  file every 2 s, deletes it, and joins once Discord is online and the
  channel is known, for up to two minutes.
- **Microphone VST Plugins.** VST 2.4 effects (`backcord-core/src/microphone_vst.rs`)
  run on the microphone in `Processing::pair`, after the pitch and before
  the gate, at 48 kHz mono in 10 ms blocks. The chain is swapped under a
  generation counter the microphone thread checks each block; a plug-in
  two microphones would run at once is passed over by the second, and the
  input test passes over those a call's microphone has, from an unmute to the
  mute. A plug-in may give its sound back late, so nothing from before an
  unmute goes out: at the mute it's run on silence for the lag
  (`initialDelay`) and the tail it says it has, at most 5 s each, and a second
  more, faster than real time (`Plugin::silence`). It isn't stopped and
  started, which plug-ins expect on their editor's thread. That's done as the
  call takes it too if the input test ran it since, or if it took over a
  second; until it's done, or while the call before still has it (2 s at
  most), the call sends silence. Each
  one's chunk (or parameters) is saved in `vst-plugins/` in the data folder.
  Editors open on Windows, each in a window on a thread of its own.
- **Quiet Call.** In a call with the window minimized or in the tray, and no
  overlay, Picture in Picture or popped-out video showing, the
  window's thread runs at EcoQoS (`quiet_call.rs`) and unused memory is
  trimmed, at once as it's hidden, with no clock; the call's threads keep
  `FullSpeed`. The process's CPU time is measured while quiet and while
  shown, for its dialog.
- **Voice Relay.** `backcord-discord/src/voice_relay.rs`: a SOCKS5 UDP
  ASSOCIATE with the relay's server, or Security's proxy when it is a
  SOCKS5 one (VLESS Tunnel's Xray relays UDP). The call's socket is
  connected to a pump on 127.0.0.1 that wraps each datagram in SOCKS5's
  header for the voice server and unwraps the answers; address discovery
  goes through it too. When the relay can't be set up or discovery gets no
  answer through it within 6 s, the call connects straight, unless Relay
  only is on. Go Live's worker is told the proxy, the encrypted DNS and the
  relay as it starts (`net::for_worker`). So is an account's own window,
  which keeps that relay unless it has its own relay, proxy or tunnel on.
  With a proxy or tunnel on, the first call whose sound and video go straight
  says so in a notice (`call_tools::say_direct`): with the relay off, with no server
  for it, or once it failed, for a stream too, whose worker reports it
  (`Report::Traffic`). The call connects meanwhile as ever. It isn't said
  again until BACKCORD starts again or Voice Relay is set otherwise.

## Troubleshooting

`BACKCORD_VOICE_NO_PRIORITY` leaves audio threads at the priority they start
with, to tell without another build whether raising them is what makes a
machine's calls worse: `1` or `all` for every one, or a comma-separated list
of `call` (the call's thread, which sends the microphone and decodes and
mixes everyone), `speakers` (the thread that plays the mix) and
`microphone` (the thread that reads the microphone and suppresses its
noise). It's read as
each thread starts, so it applies from the next call. On Windows, for a run
from a command prompt:

```
set BACKCORD_VOICE_NO_PRIORITY=call
backcord.exe
```

The log says for each thread whether it was raised: "an audio thread raised
its priority" or "an audio thread stays at normal priority", with the
reason.

With `BACKCORD_LOG=backcord_discord::call_connection=debug`, the call's thread
sums up its audio every 5 s in one line, "the call's audio over the last
5 s", counted as it goes without logging anything else: `ticks`;
`mic_frames`, ticks that played the microphone, of which `mic_underfilled`
had less than 20 ms of it waiting and `mic_empty` none, and sent nothing; `mic_fewest`, the fewest samples
waiting as a frame was taken, and `mic_dropped`, samples the microphone's
buffer dropped as too old (more than 250 ms waiting); `late_p99_us` and
`late_most_us`, how late ticks came; `batch_most` and `batch_longest_us`, the
most datagrams a tick read before playing and the longest that took;
`speakers`, and the frames they `skipped` (to cut delay) and `concealed`;
and `dave_dropped`, audio packets DAVE dropped.

The call's details list what that thread's time goes to over about the last
ten seconds: `20 ms audio tick` how late ticks came, `audio tick` the whole of
each, and within it `decode voices` (Opus), `mix voices` (each voice's effects,
the noise reduction by far the heaviest, room mode and the mix) and `encode
microphone` (widening and Opus); `receive packet` is each datagram, decrypted.

## Fake Mute and Fake Deafen

The device menus' Fake Mute and Fake Deafen change only what this
account's voice state says to others: `client::set_fake_voice` holds them,
and every `VOICE_STATE_UPDATE` the session sends for a call
(`Request::SelfState`) says `self_mute` while either is on and
`self_deaf` while Fake Deafen is (`client::shown_voice`), as Discord says
a deafened account muted too. The call goes on sending the microphone and
playing what others say as the user's own mute and deafen have it. Turning
either on or off sends the state again at once (`Command::Announce`).
They last until BACKCORD closes.

## Activities

Discord tells of the Activities (embedded activity instances) in a
server's voice channels in READY_SUPPLEMENTAL's and GUILD_CREATE's
`activity_instances`, and of each start, change and end with
EMBEDDED_ACTIVITY_UPDATE_V2: `{application_id, composite_instance_id,
instance_id, launch_id, location: {id, kind, channel_id, guild_id},
participants: [{user_id, session_id, nonce}]}`, an instance with nobody in
it having ended. The tracker keeps them by channel
(`Snapshot::voice_activities`, `activity::VoiceActivity`); each room has its
own (`ChatRoom::voice_activities`). The application's icon is asked for as
an activity's is, with GET `/applications/public?application_ids=`, whose
answer names it too (`activity::application_name`).

Discord's client runs an Activity in a frame of its web view, which
speaks the Embedded App SDK with it (POST
`/activities/{channel.id}/{application.id}` launches one, or joins the one
going on there). Where the desktop has a web view (Windows), BACKCORD does
the same: Join Activity joins the voice channel, launches the Activity,
waits up to 15 seconds for Discord to tell of it with this account in it,
and opens its page in a window of its own (the root crate's
`activity_window.rs`), with `backcord_core::activity_host` answering the
SDK. The page is its maker's, so what it asks is held to bounds: four
sign-ins under way at once, a link opened a second, web pages only
(`browser::open_for_page`, whatever Block unsafe links says), and of its
`SET_ACTIVITY` only the fields Discord takes, texts cut to 128 characters.
Its `AUTHORIZE`, which signs it in and adds its application to the account
or to the call's server, waits for the person: a question in the window
(`MessageAsk::Activity`) names the Activity and says each scope in words,
with Don't Allow and Allow; Enter isn't its yes. Allow is kept for the
account, the application and those scopes (`activity_grants` in
`layout.json`), so only a scope not allowed before asks again. Don't Allow
lasts until the Activity's window closes, and the page gets the RPC error
5000 with OAuth2's `access_denied`. So it does, and may ask again, when
another dialog is open, BACKCORD is locked, or nobody answers in five
minutes. Elsewhere it opens the channel on discord.com.

Before it opens, the core (`Application::activity_refusal`) says in the
notice, in the words of Discord's client, why this account can't use the
Activity where BACKCORD can tell: a thread ("Activities cannot be launched
in Threads at this time"), an age-restricted channel, a voice channel its
roles don't let it connect to, or a server channel without Use Activities
(`USE_EMBEDDED_ACTIVITIES`, `1 << 39`). An Activity Discord refuses for
the account's age or region, which only Discord knows, isn't told apart:
its error shows as Discord words it.

Tracked Activities aren't only voice channels': one started in a text
channel or a DM is kept by its channel too, for the message that tells of
it. That message carries `activity_instance: {id}`
(`Message::activity_instance`), which names the instance by `instance_id` or
`composite_instance_id` (`VoiceActivity::named` takes either).

The application's public object may give `max_participants`, how many
may be in one of its Activities at once
(`activity::application_limit`), which shows as "Up to N participants".

Invite friends to an Activity makes an invite with `POST
/channels/{id}/invites` and `target_type` 2 (an embedded application)
with `target_application_id`, the Activity's application, besides
`max_age` and `max_uses` (`Api::create_activity_invite`); the invite's
`target_application` names it. Invite in its dialog sends that link in a
DM as it is (`Service::send_invite_link`).
