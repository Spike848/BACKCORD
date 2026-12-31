# Go Live

Sharing a screen or window with its sound on Discord, and watching others'
streams. The rest of Discord is in [the Discord docs](README.md).

Go Live streams come through Discord's gateway: op 18 starts sharing, op 20
watches someone, op 22 pauses and op 19 ends either. Discord answers with
STREAM_CREATE, naming the RTC server, then STREAM_SERVER_UPDATE with an
endpoint and token. The stream gets a voice connection of its own to that
server, reusing the call's voice session id; a stream waits for that id too,
if this account's voice state arrives after both answers. `backcord_discord::stream` names
streams by key (`guild:{server}:{channel}:{user}`) and
`Discord::{go_live, watch, end_stream, pause_stream}` run the signalling. Voice
states carry `self_stream`, which shows as a LIVE badge beside the person.
Sharing starts from the call's controls or from the voice panel's Share
button, which works wherever the window is; the panel says when the stream
is live and stops it. As Phoenix's, Watch Stream on someone's stream tile
watches it and shows it large; one watched otherwise (the eye beside
Watch Stream) plays in its own tile of the grid, the same size as the
others, until a click shows it large. A click beside the large one gives
the grid back, still watched. Someone who films as well has a second tile
for the stream. While the call is off
screen, the large tile's stream or camera, or else the stream being watched,
or this account's own, shows in a corner (`call/corner.rs`), as Discord's
picture in picture does. STREAM_UPDATE's `paused` on a watched stream
says its streamer paused it, as their app is minimised; the tile says so
([calls](../client/calls.md)). STREAM_CREATE and STREAM_UPDATE name a stream's
viewers in `viewer_ids`; BACKCORD keeps them for the stream it shares and the one
it watches, and shows them over the stream (`stream_viewers`
in `call/stage/mod.rs`) and as a count in
the voice panel; a click on it returns to the call. This account's
own stream has a tile of its own, which opens large as others' do, without
watching it through Discord: it shows the worker's preview.

Capture runs in a worker process, `backcord --stream-worker`, so its buffers take
memory only while sharing; the process exits when sharing stops. Playing a
video file runs there too (`Job::Play`, `video_player`), which also keeps
FFmpeg's reading of files people sent out of the window's process. The worker
has no window, so as it starts it opts out of Windows' power throttling
(`quiet_call::window_shown`, in `main.rs`): Windows 11 may otherwise decode its
frames on efficient cores at a low clock. A
video file shared as the stream is read from disk as it plays
(`stream_worker::OnDisk`), not into memory whole first: a 3 GB recording
took 3 GB for the whole stream. Of a file with more frames a second than
the stream's, only as many go out. Captured again at another resolution, it
goes on from where it was (`Captured::place`). Its
frames carry their time, which the seek bar shows.
Where the worker can't be started (BACKCORD's file moved, renamed or taken
by an antivirus while it runs, "file not found"), the job runs on a thread
of BACKCORD itself (`Worker::inside`), its controls through a pipe, so the
stream starts all the same; a warning in the log says so.
On Windows a worker that shares holds itself to 12 GB (`confine::share`), past
the 8.5 GB or so the largest share needs, so a leak ends the share, with the
message below, and not the call. It is a limit of the worker's process: BACKCORD
doing the job itself has none, nor does what the worker starts.
`stream_worker` starts it with one job as a JSON line and reads its reports
back. On Linux it starts `/proc/self/exe`, the running BACKCORD, since BACKCORD's path
names a deleted file once a rebuild or update replaces it. Frames reach the UI through `frames`, a triple buffer in a memory-mapped
file in the runtime directory. The file is unlinked once the worker opens it.
Windows won't delete a mapped file, so there it's a temporary file that
Windows deletes once both processes close it.
The UI takes the next frame only once it has drawn the last, so a second
without one taken means nobody sees them: the window is minimised or in the
tray, or something covers the stream (`Writer::unseen`). The worker then goes
on decoding, as each frame builds on the last, but scales and colours one
frame a second instead of all, and draws the shared screen's own view once a
second; Discord gets every frame as before. As soon as the UI takes a frame,
the last one decoded is made at once, a still stream's too.
On the graphics card a picture that won't show, as nobody sees it, the stream is
frozen or the limit passes it over, isn't read back to memory either
(`Decoder::decode_for`): the card copies it aside, and it's read once it's asked
for (`Decoder::last`), by the return to view, Freeze Picture or a screenshot. One
is read every 2 seconds all the same, so a card that falls behind is noticed.
The worker's standard error goes to BACKCORD's log file. If its output ends
without an `ended` report, as when it crashes, the popup says "Screen sharing
stopped unexpectedly." and BACKCORD logs a warning, "the stream worker ended
without saying why", with how it exited (`exit="signal=11 (SIGSEGV)"` on Unix,
the exit code on Windows), the job (`share`, `watch`, `play` or `glance`), the
encoder's `engine` and `codec` from the last stats a share reported, and the
picture `size` (or "up to" the job's bounds before one was reported).
`a_worker_that_dies_says_how` runs a worker script that kills itself, through
`BACKCORD_STREAM_WORKER`, which names the program to start instead of BACKCORD.
In a Wayland session, libwebrtc's capturer asks the screen sharing portal what
to share. The portal answers over D-Bus through GLib, so the worker runs GLib's main
context while it waits for the dialog and for frames. BACKCORD tells Discord it's
live only once frames flow, so a cancelled dialog shares nothing. Windows has
no such dialog, and libwebrtc uses the portal only on Wayland, so elsewhere,
as on Windows and in an X11 session such as XFCE's, the share menu lists the
screens and windows libwebrtc's capturers find (`stream_worker::shareable`),
and the worker captures the one picked by its id; see the
[Windows guide](../windows-beta.md#go-live-on-windows). On X11 the capturers
read the X server, and BACKCORD's own windows are listed too.
`stream_worker::portal_picks` makes the choice as libwebrtc does:
`XDG_SESSION_TYPE` starting with `wayland` and `WAYLAND_DISPLAY` set. The
ignored `glances_at_the_listed_screens` and `shares_a_listed_screen_and_window`
list, picture, share and switch between a screen and a window, under Xvfb on
Linux; the latter's comment says what the window there needs.
While live, the voice dock's share button switches what's shared without
ending the stream: the worker starts a second capturer (on Wayland, through
the dialog again) and keeps sending the first one's frames. When the second one
gives a frame, it replaces the first. If the dialog is cancelled, the first
one goes on. The encoder takes the new size on the same connection.
`BACKCORD_STREAM_TEST_PATTERN=1` shares moving colour bars instead of a screen.

A stream's colours follow its height (`picture::Colours::of_stream`):
BT.709 above 360 lines, BT.601 at or below, both in the limited range.
Discord's client takes a stream's colours from its size whatever the stream
says, so a stream in one matrix at every size changed colour for its
viewers between 360p and 480p. Captured frames at BT.709 are scaled in ARGB
and converted at the size sent (`argb_to_h420` in `native/picture.c`,
libyuv converting from BT.709 but not to it); the encoders announce the
matrix used, and a watched stream, the preview and the thumbnail are shown
by the same rule. The camera stays BT.601 at every size.

A camera can be shared too, such as OBS's virtual camera (v4l2loopback on
Linux, its DirectShow filter on Windows). The share menu lists the cameras
[the call's camera](voice.md#camera-video) lists, under CAMERAS, after the
screens and windows; on Wayland, where the portal picks a screen or window, a
"Screen or window" choice comes first, and switching with no camera listed
goes straight to the dialog. The worker films the camera through the same
capture module (`camera::Camera::open_at`), asking for the stream's
resolution and frame rate rather than the call camera's 720p at 30, and
copies each picture into one buffer it keeps for the next before the encoder
takes it. The Virtual Camera's file, Camera Image (each camera's own) and Hide My Eyes reach the
worker in its environment as it starts. A change of the first two shows from
the next share; Hide My Eyes' switch and picture are told to the one going on
at once (`Control::Eyes`); Hardening's camera switch refuses a camera shared
too. A camera that gives no picture for five seconds, as one unplugged, ends the stream,
saying so (`Captured::look`). Switching between a camera and a screen works as between two
screens. `BACKCORD_CAMERA_TEST_PATTERN=1` lists a test pattern camera to share.

Once Discord has started the stream, BACKCORD unpauses it with op 22, as
Discord-video-stream does, and the worker gets its server and sends the video
there (`backcord_discord::stream_connection`). The connection is a call's
(`voice_connection.rs`), on voice gateway version 8 as Discord's clients use:
heartbeats acknowledge the last sequence number, and binary DAVE messages start
with one. It identifies with the stream's RTC server and `video: true`,
discovers its address, then uses `aead_aes256_gcm_rtpsize` transport
encryption. BACKCORD offers H264, and AV1 then H265 before it where the GPU
encodes them ([Encoding on the GPU](#encoding-on-the-gpu)), and announces its
size with op 12, again whenever someone connects. H264 frames come from x264 (`vendor/x264-src`,
built from source) through `native/h264.c`, with a keyframe whenever RTCP asks
for one (a new viewer asks at once), and otherwise as often as the voice
server's `keyframe_interval` says, or every 3000 frames, libwebrtc's default,
as Discord's client does ([Cameras](../voice.md#cameras)); [Choosing the H264
encoder](#choosing-the-h264-encoder) says how it's set up and why. BACKCORD also
has VP8 (`native/vp8.c`, still built and tested); every Go Live sender known to
work sends H264. H264 goes as whole NAL units or FU-A fragments, H265 as whole
units or FU fragments (RFC 7798), and AV1 in AOM's [RTP payload
format](https://aomediacodec.github.io/av1-rtp-spec/v1.0.0.html), as
libwebrtc's packetizer sends it: OBU elements without their size fields,
temporal delimiters, tile lists and padding dropped, an element too large
for a packet carried on in the next, OBUs of different layers in packets of
their own, and a keyframe's first packet marked as starting a coded video
sequence (N). A frame with a malformed OBU isn't sent. DAVE leaves an AV1
frame's last OBU without its size, its trailer after it, and receivers keep
it so, since DAVE's decryptor reads the frame as it was sealed. Past a
frame's first 8 packets, the rest are paced at 2.5 times the stream's
target bitrate, as libwebrtc's pacer sends, or faster when that wouldn't
send the frame within two frames' time, so a keyframe doesn't hold back the
frames after it until they're dropped: a 1080p keyframe of 200 packets sent
at once can overflow buffers on the way, and fills the sender's uplink. A
frame's packets wait in a queue with when each is due, and go out from a
branch of their own, so the stream's sound, NACKs and receiver reports are
handled while a frame goes out, and a report is timed when it comes; the
next frame is taken once the queue is empty.
BACKCORD keeps the last 2048 video packets, and when a viewer reports
some lost with a generic NACK (RTCP 205), resends up to 128 of them as
Discord's client does: on the RTX SSRC with RTX's payload type and numbering,
the original sequence number before the payload (RFC 4588), and the repaired
stream id (extension 12) in place of the stream id. An RTCP sender report goes
out every second.

Before sharing, the share button's menu picks a resolution and a frame rate, as
Discord's client asks for them: 720p, 1080p or the screen's own size (up to
4K), at 15, 30 or 60 fps. Its "Higher quality" checkbox, which Discord's client
doesn't have, has x264 work harder on each frame. BACKCORD remembers the choice
beside the chosen audio devices (`devices.json`), and starts at 1080p30 without
it. With a stream preset in Per-game settings, Go Live, Toggle Screen Share and
Instant Screenshare start with the running game's instead; that stream's
quality is only lent (`voice::lend_quality`: `devices.json` keeps the person's
own, but for whether the pointer shows), and the own comes back as it ends, or at once if it never started; one
chosen by hand with no stream going on ends the loan. Over the menu's foot, Game (1080p60), Film (1080p30 with "Higher quality")
and Text (the screen's own size at 15 fps with "Higher quality") each choose
the three with a click (`share::Preset`); the bitrate's cap stays the size's, or
Stream Bitrate's. The encoder isn't told what kind of picture comes: "Higher
quality" is all a preset asks of it. "Try the encoder", beside them, encodes a
moving test picture for two seconds in a worker of its own (`Job::Rehearse`,
`stream_worker/rehearse.rs`), as fast as it goes, with the encoder, codec,
effort, cap and size the stream would get, and says how many frames a second it
made. It sends nothing, so it says nothing of the upload, which only a stream
measures. Choosing another source or quality, or closing the menu, stops it.
The menu lists every screen, window and camera, and is never taller than
the window: where they don't all fit, as with many windows open or the window
short or zoomed, the choices scroll as one above Go Live, which stays in view.
A larger screen is scaled down to the chosen lines (720, 1080, or 2160 for
the screen's own size), keeping its shape: a screen wider than 16:9, an
ultrawide or two screens side by side, keeps those lines up to 32:9's width
(3840 by 1080 at 1080p) rather than shrinking to 16:9's width, which sent a
32:9 screen at 1080p as 1920 by 540, and Discord showed it as 540p. BACKCORD
caps them at the bitrates Discord's client uses: at most 3.5 Mbit/s up to 720p
and 9 Mbit/s above, the cap op 12 announces, with the frame rate as its
`max_framerate`, told again when either changes during the stream
(`StreamSender::resize`, `retime`). Discord's client allows accounts without Nitro 720p30, but
trials 1080p30 at 3.5 or 5 Mbit/s for them. The worker converts captured
frames to I420 with libyuv, scales them with libyuv's filtering scaler, and
encodes those; the preview is the same picture scaled down to its tile's pixels,
720p at most, rather than to 720p for a small tile to scale again. While it's
drawn under 720p the last picture is drawn again as the
tile grows, since a still screen gives no new one (`Sink::draw_again`).

One picture's buffer is kept: each captured frame is converted over the last.
On Windows the capturer hands the same frame over again, at the stream's rate,
while nothing moves. It's known by its place in memory (each new frame goes in
the other of the capturer's two buffers), by nothing in it being marked as
changed, as a moved pointer is, and by the pointer being in it or out of it as
before (`last_frame_notes`, a BACKCORD patch to webrtc-sys). The last picture then
goes to the encoder again unconverted, so a still picture still sharpens and
the frames keep their pace. Zoomed in, or with an area hidden, each frame is
converted. The call's timings count these as `unchanged frame`, beside
`convert`.

Discord's preview is made from the whole picture where the tile's is smaller.

Under the cap, the bitrate follows what the sender's uplink carries
(`backcord_discord::congestion`). Sending more than it carries fills its
router's queue, and everything else the sender does online waits in it: a
game's ping climbs to hundreds of milliseconds and stays there while the
stream lasts. Discord's client runs libwebrtc's delay-based control on
transport-wide feedback (RTCP 205/15, about the sequence numbers of
extension 5), which Discord's stream server sends a sender on its UDP
connection too, about 9 a second. BACKCORD reads it too
(`backcord_discord::transport_cc`): each video packet sent, resends too, is
remembered by its transport sequence number with when it went and its size,
and each feedback message, put in the order the packets arrived, runs
through libwebrtc's delay-based detector with its constants: packets sent
within 5 ms of each other form a group, bursts included
(`inter_arrival_delta.cc`), and the trendline filter takes the slope of the
smoothed, accumulated delay between groups over 20 of them against a
threshold that adapts to it (`trendline_estimator.cc`). When it says a queue
is building (overuse), the target drops at once to 85% of what arrived over
the last half second of arrivals, as libwebrtc's AIMD control does, and holds
as after any back-off; another back-off follows no sooner than 300 ms
after, unless what arrived fell under half the target. Rising stays with
the receiver reports below. `BACKCORD_DELAY_BWE=0` turns the feedback's
back-offs off, leaving the receiver reports alone. With `BACKCORD_LOG=debug`,
`stream sent` adds what arrived (`acked_kbps`), the packets the feedback
reported and lost, and what the detector says (`usage`).

BACKCORD also measures the round trip from the receiver reports the server sends about the
video, about two a second, which echo the last sender report (`lsr`) with
the delay since (`dlsr`), as RFC 3550 describes, and reads the share of
packets lost from them. A queue at the router lengthens the round trip as
much as the delay it adds.

A stream starts at 2.5 Mbit/s, or its cap when that's lower. Each report
whose round trip is within 25 ms of the lowest of the last minute, with at
most 2% of packets lost, raises the target by 25% until it first backs off,
and by 8% after, up to the cap: about 6 s from the start to 1080p's
9 Mbit/s, with a report a second, so a stream isn't blurry for its first
seconds. It doesn't rise
past 1.5 times what went out over the last half second, video and resends,
counted in slices of 50 ms, nor before the stream has sent for that long: a
calm picture sends less than the target, and a target raised over it would
be tried on the uplink only once the picture gets busy, all at once. A
round trip more than 60 ms over the lowest in two reports in a row, not one
alone as after a keyframe, or more than 10% of packets lost in one, lowers
it to 85% of what Discord's server received, or of the target when that's
lower, and it doesn't rise again for 3 s. What the server received comes
from its receiver reports at least 0.4 s apart: how far the highest
sequence number it got went, less the packets it counted lost meanwhile, at
the size of the packets sent lately. While a queue builds that's what the
uplink carries, however much more went out, so when a calm picture turns
busy at once and sends far past it, one back-off takes the target under
it. Without a count, as before the second report, it backs off from what
went out over the last half second; with transport feedback, from what it
said arrived. The loss is judged over at least 20 packets, however many
reports they take, and when less than a quarter of the target went out, as
from a calm picture, it lowers the target to 85% of itself: what arrived then
says nothing of the uplink. From
80% of the rate it backed off from, each rise adds a hundredth of that rate,
so it comes back to where the queue built slowly and stays there longer
before the next back-off; past 115% of it the uplink carries more than it
did, and the target rises by 8% again. It stays under the server's bandwidth
estimate (REMB) when that's lower than the cap, and never goes below
500 kbit/s. Without a measured round trip, as when reports don't echo a
sender report, the target doesn't rise from where it started. The encoder
changes its bitrate only when it differs from the target by more than a
tenth, so a rise reaches it every second step and a fall at once.

Discord shows a still of each stream, in the call and to people outside it.
Like Discord's client, BACKCORD makes one once the stream connects and the
picture isn't black any more (a screen is black until what's shared draws),
then every 5 minutes: the picture scaled down to fit 512 by 288, a JPEG at
quality 92. The worker reports it as a data URI, and BACKCORD uploads it with
`POST /streams/{stream key}/preview`. A failed upload is tried again a minute
later, up to three times; a newer still replaces an upload not done yet, and
stopping the share cancels it. None is uploaded while the account hides its
stream previews: `disable_stream_previews` in its settings' `voice_and_video`
(field 10), which Settings › Voice & Video › Show Stream Previews and the
share window gear's "Hide stream preview" both set, as Discord's client does,
for every client of the account; the worker still makes its stills.

The gear's "Notify my friends in the server", shown only in a server's call
and remembered for the run (the Toggle Screen Share keybind goes live with
it), has BACKCORD send `POST /streams/{stream key}/notify` once Discord
answers the stream's start; Discord tells the account's friends in that
server who want stream notifications.

A shared screen carries the sound every other application plays, as Discord's
client and Vesktop share it; BACKCORD's own sound stays out, so viewers never hear
the call echoed back (`stream_audio`, with `audio_io::others` hearing the
applications), except the videos and voice messages it plays, which it
mixes in itself (below). On Linux, PulseAudio or PipeWire's
PulseAudio server monitors each application's playback stream on its own
(`pa_stream_set_monitor_stream`, as pavucontrol's level meters do), and
streams from BACKCORD's processes are skipped by process id. So are other Discord
clients' (Discord, Vesktop, Equibop, WebCord, Legcord, ArmCord, by application
name or program): with one of them in the call too, its sound echoed the call
back to the people in it. The worker mixes them every 20 ms, waiting until an
application has 40 ms queued and keeping at most 200 ms of each, turning the
whole down while loud sounds add up past full scale (`voice_limiter::Peaks`,
as the call's mix does), and encodes
Opus at 64 kbit/s, what Discord's client gives a stream's sound. Fallen more
than 100 ms behind its clock (the PC slept, the thread was held up), the
mixer lets the frames missed go and keeps time from then, rather than
sending a burst of them to catch up. Frames go out
as plain Opus RTP on the stream's audio SSRC, DAVE-encrypted, with sender
reports, and op 5 marks them as shared sound (speaking flag 2). Nothing is
sent while no application plays. On Windows, WASAPI's process loopback hears
everything but BACKCORD's own process tree as one stream, from Windows 10's 2004
update on. While an application plays into a microphone, it hears each other
application's tree in a stream of its own instead, leaving that one out, along
with BACKCORD and other Discord clients: an output counts as playing into a
microphone when it isn't the default one and its sound card records too, as a
virtual cable's input (VB-Cable) does into the output BACKCORD records, and a
mixer that plays the microphone and the call on to the speakers (Voicemeeter,
Elgato Wave Link, SteelSeries Sonar) counts by its name. Otherwise viewers
heard the streamer's voice, sent through Adobe Audition or Voicemeeter into
the microphone BACKCORD records, a second time in the stream. Every second it
lists the outputs' audio sessions again and follows the applications that
start and stop. Other systems share
video only for now, and so does the test pattern. Two ignored tests check the capture against the
machine's sound server with a quiet tone: another process's is heard, and
BACKCORD's own is not.

What BACKCORD plays as media goes into the stream all the same: a video
playing in the conversation view (its worker, `video_player`) and a voice
message (`voice_message`), but not the call's voices, its soundboard, a
watched stream or BACKCORD's notification sounds. Leaving out BACKCORD's processes
leaves those out too, so each player hands what it plays to the stream as it
writes it to the speakers, at the volume it plays (`stream_media`): when
sharing starts, BACKCORD creates a small memory-mapped file beside the
frames' (`backcord-mix-*`) with a ring buffer for each player, 250 ms of
48 kHz stereo, about 190 kB in all, and gives its path to the sharing worker
(`Job::Share`'s `media`) and to a video's worker (`Job::Play`, or
`Control::Media` when sharing starts or stops while it plays); voice messages
play in BACKCORD itself, which writes into the file directly. Each ring has
one writer and one reader and neither waits. The players write only while
the stream mixes its sound in (a flag the sharing worker sets), and not
silence; the worker mixes each ring in every 20 ms as it does an
application, once 40 ms wait and keeping at most 200 ms, so the sound
reaches the stream about 40 ms after the player writes it, about when it's
heard from the speakers, whose queue is 100 ms. Every player already plays
at the stream's rate, 48 kHz stereo, so nothing is resampled on the way. A
whole screen gets BACKCORD's media on every system; a shared window does on
Linux, where the stream hears every application anyway, but not on Windows,
where it hears the window's application alone and BACKCORD's windows can't be
shared. An application chosen for a screen's sound that isn't running is
waited for, and heard again when it's restarted. The worker has no settings
of its own: whether the stream has sound, the application chosen and Stream
Bitrate's cap go with its job (`Job::Share`'s `sound` and `bitrate`), and
the first two again with `Control::Sound` when they change meanwhile, taken up
with the next frame or check, as a minimized window gives no frame
(`Sink::follow_sound`). Its blur, with no frame to blur, sends a black picture
instead (`Sink::draw_veil`). A pause (`Control::Hold`) and what viewers see
(`Control::View`) are read before each frame (`Sink::heed`), the other controls
left in order for `Sink::check`: once the pause is read no frame filmed goes
to the stream, the preview Discord shows, the clips or this window, and a
still picture goes every half second in its place (`Sink::draw_still`,
`stream_worker/showing.rs`). A screen isn't captured meanwhile, and is
captured anew as it goes on; through Wayland's portal, which would ask
again, the last frame that came is sent. A pause and its end each have the
preview made again, 20 seconds from the last at the soonest. The part
viewers see is cut from the captured frame before it's scaled to the
stream's size, which never changes, and moves there over 200 ms, from a copy
of the last frame (`Kept`) while the screen is still; while they see the whole
there's no copy, but through the portal. Share to a Browser forgets its last
picture at a pause or a blur (`browser_share::forget`), and previews made
before a pause aren't uploaded after it. A stream told to go on while a
`Control::Switch` is under way keeps its still picture until what was asked
for takes over or fails (`Sink::switched`). The whiteboard
(`Source::Board`, `stream_worker/board.rs`) is drawn in the worker from the
window's strokes (`Control::Board`) at 2560 by 1440, and gives a frame only
as it changes, twice more after the last change, then none; the pause, the
blur, the part viewers see and the clips take it as a screen, and its sound is
a screen's. At rest it still gives one when the stream waits for it: its server
is only known then, a viewer asks for a keyframe, Discord wants another codec,
frames couldn't be encrypted yet, or the preview or a browser watching lacks
the picture. Its memory goes as something else is shared. As another source
takes over, the last preview, the browser's picture and the one kept to draw
on are forgotten and the new source is captured once more (not through the
portal), so nothing of the old one leaves after (`Sink::taken_over`); the
worker says what's shared then, or that the switch failed
(`Report::Shares`), and until it does no preview is uploaded. What's drawn over
any other source (`Control::Ink`, `stream_worker/over.rs`) is laid on each
picture after the cut to the part viewers see and before the preview and the
encoder, only the pixels under the strokes, which are put back after: a pause
sends none of it, a blur leaves it out. Strokes are places in the source, so
they follow the part viewers see. While anything is drawn the last picture is
kept too, and sent again as a stroke or its fade changes it, at the stream's
rate at most. With nothing drawn pictures aren't copied, the pen out or not:
if none comes in the 100 ms after a first stroke, the screen is captured anew
(not through the portal: there it waits for something to move), and the copy
stays for the next stroke until a newer picture or the pen is put away. Only
the box a stroke touched is looked through again (`Paint::take_changed`).
Something else shared starts with none of it (`Over::anew`,
`StreamShowing::changes`). When the system's sound can't be captured, as before Windows 10's
2004 update, the stream carries BACKCORD's media alone. The file goes when
sharing stops. `its_sound_reaches_a_shared_screen` and
`mixes_backcords_media_but_not_the_call` check it.

The areas this account hides (`Control::Areas`, `stream_worker/areas.rs`) are
smeared in each picture on its way to the preview, the browser's picture, a clip
and the encoder, the processor's and the graphics card's alike, as all of them
get it from `Sink::put_inked`: each is averaged into 8 by 8 cells at most,
none smaller than an eighteenth of the picture's height, which run into each
other. A picture they can't be laid on isn't sent. They're places in the source,
so they follow the part viewers see, and stay as something else is shared; more
than 8 hide it whole. A new one drops the preview kept, and the source is
captured again (not through the portal): if that takes over 700 ms, a black
picture goes.

The camera over the stream (`Control::Camera`, `stream_worker/inset.rs`) is
handed to the worker through a file of frames only while it films, is chosen and
a stream goes out (`stream_camera.rs`), and laid on after the strokes, never
over a pause or a blur.

Each video packet carries the one-byte extensions a Discord client sends: a
transport-wide sequence number (id 5), screen content type (7) and the
stream id `100` (11); Discord's clients also send playout delay (6), which
BACKCORD leaves out, as Discord's iOS app showed BACKCORD's stream black with
it. A call's camera leaves out the content type, as libwebrtc leaves out an
unspecified one ([Camera video](voice.md#camera-video)). The stream id is what ties a packet to
the stream op 12 declared. These ids aren't the ones in Discord's WebRTC
SDP, where 5 is playout delay: with only playout delay as id 5, Discord's
server drops every packet, and viewers time out with error 2012.

DAVE follows songbird's handshake (`dave.rs`) and encrypts each frame once the
group is ready. A stream's MLS group isn't the voice channel's: its id is the
RTC server id minus one, which Discord-video-stream found too. If the server's
proposals or commits name another group, BACKCORD moves to it. The vendored
davey's `set_channel_id` keeps the key package already sent, so the streamer's
welcome still opens. BACKCORD accepts the people op 11 names into the group, and
also those named in video attributes (op 12) or in the stream key.

With `BACKCORD_LOG=debug`, BACKCORD logs every 5 s while sharing what it sent and the
RTCP that came back (`stream sent`): receiver reports with the highest
sequence number Discord's server got and its echo of our sender reports
(`lsr`), its bitrate estimate (REMB), and keyframe requests, with the last
round trip measured (`round_trip_ms`), the target (`target_kbps`) and what
went out over the last half second (`sending_kbps`) and what the server
received (`received_kbps`). Each
change of the target is logged as "changing the stream's bitrate", with
`kbps`, the `reason`, the report's `round_trip_ms` and `lost` (out of 256),
and the lowest round trip (`lowest_ms`); the encoder following it logs "the
encoder follows the stream's target". The voice connection logs the voice server's RTCP too, to compare
with a sender Discord accepts. Messages the stream server sends are logged
too, except those carrying keys.

Watching works the same way in reverse. Clicking someone's LIVE badge, or their
tile in the call, sends op 20 and starts a worker with a watch job. The
process itself starts at the click (`Worker::warm`), as its start took about
80 ms on Windows, and waits for the job, which goes to it once Discord has
named the server. It holds itself to the same limits as one started then, and
one told another proxy, encrypted DNS or Voice Relay than is set by then isn't
taken. There is one spare at a time: a second stream opened meanwhile starts
its own. A stream Discord refuses leaves it unused, and it goes after a
minute. The worker
connects as a viewer, offers AV1, H265, H264 and VP8 for decoding only (H265
only where it's built, on Linux and Windows), and asks for video with op 15. It
learns the streamer's SSRCs and codec from op 12 and op 14, then puts RTP
packets back in order (`rtp::Reorder`) and together into frames
(`rtp::Assembler`: VP8 descriptors, H264 single units, STAP-A and FU-A, and
H265 single units, aggregation and fragmentation units, as Annex B; AV1's
OBU elements as OBUs, the last without its size, as DAVE's decryptor needs
it and dav1d takes it). As
Discord's client does, it asks for a missing packet again at once with a
generic NACK, again every 80 ms up to three times, and takes the resend from
the streamer's RTX SSRC (RFC 4588); padding there, which probes the path, is
dropped. Packets up to 3 s older than the newest are late however many come at
once; only 32 in a row further behind are a sender numbering anew, which it
starts again from. Packets after a gap wait for it at most 300 ms. A frame still missing
a packet is dropped, and so is everything after it until the next keyframe. So
are frames while none has come yet, after one the decoder was too far
behind to take, and after one DAVE couldn't decrypt: those used to go on to
the decoder against the missing one, the picture smearing until the
streamer's next keyframe. The first H264 or H265 keyframe counts only with its parameter sets: its
first packets missing leave no gap to see, and it went to the decoder without
them. The connection asks for a keyframe with a picture loss
indication, at most every 500 ms, until one reaches the decoder: a loss
within 500 ms of the last request used to be forgotten, and a screen that
changed no more kept its old picture. A streamer back on another SSRC is
asked for one too if none came within 500 ms. It sends a receiver report every second
(packets lost, the highest received, and the streamer's last sender report
echoed). The worker shows frames at the pace they were filmed, 80 ms after
they came (`stream_worker::Playout`); when all of two seconds' frames
waited longer, as after one a loss held up set the pace, the rest is taken
off 2 ms a frame, so the picture doesn't stay behind its sound. With
`BACKCORD_LOG=debug` it logs what it received every 5 s (`stream received`): packets out of order, resent, recovered, given up on, and keyframes
asked for. The worker decodes with libvpx or with the FFmpeg H264 decoder in
libwebrtc's archive (`native/decode.c`), AV1 with the dav1d in the same
archive (`native/av1.c`), a picture out for each frame in, or H265 with the
HEVC decoder of `vendor/ffmpeg-src`'s FFmpeg (`native/hevc.c`), which
libwebrtc's lacks, and writes RGBA at up to 1080p into the shared frames.
dav1d takes 0.07 of a core for 1080p30 AV1 at 3.6 Mbit/s, against 0.1 for
H265 at the same bitrate. That FFmpeg is built with
its x86-64 assembly, without which H265 took over three times the processor
time. Up to four streams are watched at once, as Discord's client watches several: each click on another adds it, its tile beside the others, and a fifth takes the oldest's place. Each has its own worker, sound and Stop watching; the bar's red button stops them all. Watching is possible only in the call you're in, so clicking someone
sharing in another channel joins it first, once asked, and watches once the
call is connected; Discord drops a watch sent before. The stream's sound, Opus
on the streamer's audio SSRC, is DAVE-decrypted as audio and played by the
worker through `audio_io.rs` on the call's speakers (`stream_audio::Player`),
about 100 ms queued. When the network stands still and then sends what
waited at once, one 20 ms frame a second is skipped until the sound is back
on time: a quiet one, or any while over 80 ms wait to spare (`Late`). At
most 320 ms wait: what's older is let go of at once. A clip keeps the skipped
ones too. It moves with them when others are chosen in the call
(`Control::Speakers`). Being deafened doesn't silence it: only its own volume
and mute do. BACKCORD's workers play as "BACKCORD", which sharing
leaves out, so a stream you watch never reaches one you share. Watching a
stream from Discord's own client works: H264 with DAVE. Discord's client shows
BACKCORD's stream at 1080p with its sound, without the call's.

The fake server (`testing/fake_discord.ts`) checks what a stream sends, without
DAVE, and streams its recordings to viewers; its header lists the controls
that add a viewer, change a stream's codec, or drop a stream's connection.

## When Discord drops the connection

Discord's side may drop a stream's connection while it runs: a TLS
connection cut without close_notify, a voice gateway that stops answering,
or a close with 4013 or 4015. As Discord's client does, the connection comes
back on its own (`Recovery` in `stream_connection.rs`), sharing or
watching alike. It resumes the voice gateway's session with op 7 (server
id, session id, token and the last sequence number), at once and again a
second later, keeping its UDP socket, keys, SSRCs and DAVE group; a sender
then announces its video (op 12) and shared sound (op 5) again and follows a
codec Discord switched to meanwhile (op 14, replayed), and a viewer
asks for video (op 15) again. When resuming fails, Discord answers 4006 or
4009, or the UDP socket fails, it identifies again from scratch, after 2,
4, then 8 s between tries. On another network than it connected from, which it
looks into as soon as the system tells of the change, it identifies again
rather than resumes, and three heartbeats unanswered count
as a drop, as in a call ([Voice](voice.md)). Capture and encoding go on meanwhile: frames
that can't go out are dropped, and the first after is a keyframe. The
stream ends only when 30 s pass without a connection that carries it for 2 s
or more (one that held a minute starts the waits over too), or when
Discord closes it with a code that says not to come back (4014, 4021, 4022)
or refuses it (4004 and the like). The voice panel then says "Lost the
stream connection: Discord's server stopped answering" ("Lost the stream:
…" when watching), or Discord's close code, each cause once. A first
connection that fails ends the stream at once. A new
`STREAM_SERVER_UPDATE` moves the stream to another server, as
[Voice](voice.md) says.

## Choosing the H264 encoder

OpenH264, in libwebrtc's archive, doesn't suit Go Live: on anything that moves
it drops frames rather than lower their quality, and with frame skipping off
its rate control runs far past the target.

x264 encodes every frame within the bitrate. `native/h264.c` uses its superfast
preset, or faster with "Higher quality" (`encode::X264::choose`, logged as
"x264 settings"), tuned for zero latency (a frame out
for each frame in, no B-frames or lookahead, a slice for each of up to four
threads), in Main profile, which Discord's client sends (profile-level-id
`4d0033`). Superfast is the default because it costs little processor time;
faster takes about twice as much for about NVENC's quality. Adaptive
quantization is off: it was the one setting that helped both screens and games
against x264's defaults. The bitrate peaks at the target over half a second's
buffer; a second's buffer let a second reach twice the cap, and a two-frame
buffer starved keyframes. Capped CRF ran past Discord's cap.

## Decoding on the GPU

On Windows, "Decode streams with the GPU" in Settings, Advanced, has the
graphics card decode H264 and H265 (`decode/gpu.rs`), through Media
Foundation's decoders on a Direct3D 11 device, and AV1, through FFmpeg on the
same device (below): the streams you watch, cameras
in a call, videos in messages, and a video file shared as a stream. The choice
lives in `layout.json` as `gpu_decoding`, and reaches a worker with its
`Job::Watch`, `Job::Play` or `Job::Share`, so it applies from the next one
opened. VP8 stays on the processor. The call's details say which decoder
runs and where.

Until it's chosen, it's off, and turns on by itself once the card passed a
check (`decode/proof.rs`): 20 seconds after a stream or video first wanted it, a
worker process encodes 45 frames of a moving 1080p picture in H264, decodes
them on the card and on the processor, and compares them. The card passes when
no sample is more than 3 levels off and a frame takes it 8 ms at most on
average. How it went is kept in `card-decoding.txt` in the data folder with the
card and its driver's version, and another card or driver is checked anew. That
it's trying is written first: a card whose check ends the worker counts as
failed, and one whose check BACKCORD or the computer didn't outlive is tried
once more.

- A stream always goes to the card, but for AV1's small and unusual ones
  (below).
- A camera does when two others already decode and its tile has at least
  480 by 270 pixels (`Decoder::for_camera`): a few cost the processor little,
  and one thread decodes them all, waiting for the card each time. The card's
  decoder opens on a thread of its own while the processor decodes, and takes
  over at the next keyframe, which the camera is asked for.
- A video file does when its longer side is 1920 or more and it's 4:2:0 at 8
  bits, or in H265 at 10 (`decode/gpu_file.rs`); in AV1, when it has no film
  grain either. `native/video.c` still reads the file and
  hands over its packets, which `decode/annex_b.rs` turns into Annex B with
  the parameter sets before each keyframe. The decoder gives pictures in the
  order they show; each takes its time from the packet with the nearest time.
  Moving flushes it. A file of joined clips whose parameters change midway goes
  to the processor. A picture drawn at half its size or less is first made a
  half or a quarter as large on the card (`decode/gpu_scale.rs`), so less of it
  crosses to memory; a card that can't do so hands it over whole. Streams
  always come whole, as their size is reported and clips keep it.

AV1 goes through `vendor/ffmpeg-src`'s FFmpeg (`native/av1_card.c`,
`decode/gpu_av1.rs`), which reads the stream and has the card decode it with
D3D11VA: Media Foundation would need Microsoft's AV1 extension, which many
computers lack. Its pictures come back to memory as the others do. Each AV1
keyframe carries a sequence header, which `decode/av1.rs` reads before
anything decodes, and the choice is made there (`Decoder::choose`):

- dav1d keeps pictures of fewer than 1280 by 720 pixels, which cost the
  processor little. A stream already on the card stays there when it gets
  smaller, so one that goes up and down doesn't go back and forth.
- dav1d keeps what the card isn't given: other than 8 bits, 4:2:0 and Main
  profile, several spatial layers, a side over 8192, and film grain, which
  FFmpeg has the card write into the picture the next ones are built on.
  Streams deeper than 8 bits don't show on dav1d either.
- A keyframe with another size or sequence opens a new decoder on the card,
  as FFmpeg keeps the textures it made for the first.

Whichever decoder starts does so with that very keyframe, so no picture is
lost, nor when the card has no AV1 decoder or no room for one more, which
shows at the keyframe too: NVIDIA's take none under 128 by 128, for one. One
that fails between keyframes is as below.

A process's decoders share one Direct3D device (`Card::shared`), let go of
with the last of them. Each stream and each video plays in a worker process
of its own, so each of those still has its own device: sharing one would take
one worker for all of them, and one stream's crash would then end the others.

Each picture is copied back to memory as I420 and goes on as the
processor's do, so what the card saves is the decoding, not the copy or the
scaling to RGBA. The thread that waits for the copy sleeps half a millisecond
between looks (`Card::map`), and the driver is told to start no thread of its
own: left to wait, NVIDIA's spun on a core for all of it, about 2.4 ms of
processor time a 1080p frame at 60 a second rather than 0.1 to 0.4, for a
picture that came at most 0.5 ms sooner (RTX 4080 SUPER). The scaling
(`picture_scale.rs`) makes eight pixels at a time on processors with AVX2
(`picture_scale/wide.rs`), the same to the byte, in a quarter to just over half
of the processor time; it runs on one thread, or up to three from 4K. H265 also
needs Windows' HEVC extension; AV1 needs none. Media Foundation loads when a decoder first opens, since Windows N has none.

The processor decodes a stream or camera instead when the card's decoder
doesn't open, fails, takes more than 8 frames without a picture, or gives more
than 30 in a row 3 frames late or too slowly (40 ms for a stream, 8 for a
camera). The frames since the last keyframe are kept for it, up to 60 of them
or 4 MB (`decode.rs`'s `Kept`): it decodes them again and goes on with the
frame at hand, with no picture missing or shown twice. Later than that it takes
over at a keyframe, the frame at hand if it is one; until then the last
picture stays, and the streamer is asked for one, as after any frame that
wouldn't decode. No live decoder tries the card again in that process for a
minute. A file goes on from the keyframe before, wherever the card failed, and
leaves out the pictures and sound given already (`Video::go_on_without_card`);
one that can't move is opened again and goes on from its start in the same way.

Two tests run by hand on Windows, from the test program alone:
`the_card_decodes_as_the_processor_does` prints the time and processor time a
frame takes on the card and on the processor, what each decoder adds in
memory, and the largest difference between their pictures;
`the_card_plays_files_as_the_processor_does` compares files' pictures and
times, moving in them too, and at half their size. A third,
`the_card_passes_its_check`, makes the check BACKCORD makes by itself.

### Showing frames without the copy

Not built. A frame now goes from the card to memory, to RGBA, and back to the
card as iced's image. It could stay there:

1. The worker has the card's video processor turn the NV12 picture into one of
   three or so BGRA textures shared by handle (`SHARED_NTHANDLE`), at the
   tile's size, and signals a shared fence.
2. It duplicates the handles into BACKCORD's process, and its reports say which
   texture is ready and the fence's value, in place of a slot in the mapping.
3. BACKCORD opens them on wgpu's Direct3D 12 device
   (`ID3D12Device::OpenSharedHandle`), wraps each as a wgpu texture through
   wgpu-hal, and a primitive in `vendor/iced_wgpu` draws it after the queue
   waits for the fence. The texture isn't written again until BACKCORD hands it
   back.

It isn't contained: both sides must be on the same card (compare the
adapters' LUIDs), and memory frames must stay for the software renderer,
Vulkan and another card, and for what reads pixels (clips, screenshots,
Upscale, AI Smoothness). wgpu-hal 27 also uses `windows` 0.58 while the core
uses 0.62, so interfaces cross only as raw pointers. Measure the copy first:
it's worth building if it's a good part of what a stream still costs with the
card decoding.

## Encoding on the GPU

With "Encode streams with the GPU" in Settings, Advanced, on unless turned off,
a stream's H264 goes to the graphics card's encoder where it has one:
`native/hwenc.c` opens FFmpeg's NVENC encoder, then on Windows its AMF one
(AMD) and on Linux its VA-API one (AMD and Intel), and x264 when none opens.
It's on by default because it takes almost no processor time and looks better
than x264 at low bitrates. Intel graphics encode with x264 on Windows so far.
The setting lives in `layout.json` and reaches the worker with each
`Job::Share`; the camera stays on x264. When the GPU's H264 encoder fails
during a stream, x264 takes over from that frame with a keyframe. The worker
logs which encoder each stream got ("encoding the stream", `engine` and
`codec`), and for each codec none opened for, why each GPU encoder failed
("no GPU encoder opened"). The call's Stream tab shows the encoder and the
codec Discord chose ([Voice](voice.md)).

When a frame fails, "the GPU's encoder failed; encoding with x264" names the
FFmpeg call that failed and gives FFmpeg's error. On Windows, with a card of
NVIDIA's, `nvenc_encodes_every_codec_without_falling_back` fails with the same
words where a stream would go over to x264 (`scripts\windows-tests.ps1 -Only
nvenc`, [Windows](../windows-beta.md)).

FFmpeg is built from `vendor/ffmpeg-src` into the one binary, with only its
hardware encoders and every symbol prefixed so it can't meet the FFmpeg
inside libwebrtc. NVIDIA's driver, AMD's AMF runtime and libva load only
when an encoder opens: the binary starts without any of them, and needs
NVIDIA's driver 520 or newer for NVENC, and for AMF an AMD driver with AMF
1.5.2 or newer, from about May 2026 on; an older one fails to open, and x264
encodes.

VA-API tries each render node (`/dev/dri/renderD128` on) with the libva
driver its kernel driver calls for: radeonsi for amdgpu, iHD then i965 for
Intel's. Naming it overrides `LIBVA_DRIVER_NAME`, which NixOS and others set
to `nvidia` for browsers, and which would otherwise load NVIDIA's decoding-only
driver for every GPU, AMD's and Intel's too. NVIDIA's nodes are skipped:
NVENC encodes there. NixOS keeps libva itself off the library path, so the
Nix package's wrapper and the dev shell put it there (`runtimeLibraries` in
`nix/native.nix`); it's no build input, or webrtc-sys would build LiveKit's
own VA-API encoder into libwebrtc. The AppImage takes the system's libva,
and the Arch package lists it as optional.

The settings match x264's where they can: low-latency tuning (NVENC's p4
preset, `ll`; AMF's `lowlatency` usage and balanced preset), no B-frames, a
frame out for each frame in, Main profile, keyframes as x264's come and when
asked, and variable bitrate capped at the target over half a second, which
leaves a calm screen below the cap rather than padding it. NVENC, AMF and
VA-API change their bitrate as they run, without the IDR frame FFmpeg would
insert, with a patch to FFmpeg for each (AMF's sets the target, peak and buffer
on the running encoder). "Higher quality" changes nothing on the GPU: NVENC's
slowest preset looked no better than p4.

Where the GPU's encoder encodes AV1 or H265, the stream offers them too,
first, AV1 before H265, as Discord's client orders them: each looks better
than the one after it at the same bitrate. While Discord names the
stream's server, from the second frame captured on, the
worker opens each to see that it opens, and keeps the first
(`Sink::prepared`), so the stream needn't wait for them: an encoder
FFmpeg has isn't enough, the GPU and its driver must encode the codec. There
is no AV1 encoder on the processor, so with "Encode streams with the GPU"
off, the stream offers H264 alone. Discord picks the codec BACKCORD offers
first that every viewer's client decodes (op 4's `video_codec`), and when
someone who can't decode it starts watching, switches the stream with op
14; BACKCORD then opens the other encoder and starts it with a keyframe,
dropping frames still in the old codec. When AV1 or H265 fails mid-stream,
or doesn't open again for a new size or after a switch, BACKCORD withdraws
it with its own op 14 `codecs`, marking it not to encode, and goes on in the
next codec offered, H264 last. Another BACKCORD watching keeps the stream in
AV1 or H265. Which of Discord's own clients decode H265 and AV1 isn't
checked yet.

AV1 encodes on NVIDIA's RTX 40 series and newer (`av1_nvenc`), on AMD's
RX 7000 series and newer and the Radeon 700M graphics, through AMF on
Windows (`av1_amf`) and through Mesa's radeonsi on Linux (`av1_vaapi`), and
on Intel's Arc and Core Ultra graphics through VA-API (iHD) on Linux. GPUs
before those have no AV1 encoder, so the stream offers H265 and H264. On an
RX 7900 XTX with AMD's driver 32.0.31041.1004 on Windows, `native/hwenc.c`,
built on its own with FFmpeg's Windows build, encoded with `av1_amf`,
`h264_amf` and `hevc_amf`, forced keyframes and a bitrate change included,
and dav1d decoded the AV1; a whole BACKCORD hasn't run there yet, nor AV1 on
Linux, NVIDIA's or Intel's. The packetizer was checked against libaom's AV1
of the test recording, which dav1d decodes to the same pictures after the
packets are put back together, and against DAVE, which decrypts it.

AMD's RX 7000 series codes AV1 in blocks of 64 by 16 pixels, and the
picture's size rounds up: 320x180 came out as 320x192, and AMD gives
1920x1080 as 1920x1082. FFmpeg hands the crop on beside the stream, which
RTP can't carry, so viewers may see the extra rows at the bottom; sizes
such as 1280x720 fit the blocks. See AMD's [alignment
documentation](https://github.com/GPUOpen-LibrariesAndSDKs/AMF/wiki/AV1-Encoder#av1-specific-api)
and [the issue about it](https://github.com/GPUOpen-LibrariesAndSDKs/AMF/issues/423).
The Stream tab gives the size BACKCORD encodes, before the rounding.

Wine has no AMF runtime, so there AMF fails to open and x264 encodes.

## Clips

Clipping keeps the stream's last seconds in the stream worker that sends
or receives it, as the encoded packets they already are, nothing encoded
again (`backcord_core::clips::Recorder`). Sharing, each frame the encoder
makes and each Opus packet of the shared sound goes in; watching, each
frame received and each Opus packet of the stream's sound, before it's
decoded. The ring starts at a keyframe and keeps what a clip of its length
needs back to the keyframe before; a codec or size change starts it again.
With no keyframe for twice the length, the worker asks for one (the
encoder's next frame, or a PLI to the streamer), at most every half
length. It's bounded to 768 MiB. Length 0 (clipping off) keeps nothing.

The length goes to workers in the `Job` (`clips`) and changes with
`Control::ClipLength`; `voice::Command::Clip(path)` sends `Control::Clip` to
the stream watched last, else the one shared, and the worker writes the
file on a thread of its own, answering `Report::Clipped`, which
`voice::State::clip` (`ClipNote`) tells the window. A stream that stops
while a clip is saved finishes it first: the worker ends once it's written,
within two minutes, and the call goes on meanwhile. The file is MP4, written by
BACKCORD (`clips/mp4.rs`, as libwebrtc's FFmpeg has no muxers): the video
as it came (H264 and H265 as length-prefixed units with their parameter
sets in avcC or hvcC, AV1 with av1C from its sequence header, VP8 with
vpcC), timed by RTP, and the Opus sound in 20 ms steps from the first
frame, silence where none came.

Settings' Clip Resolution, Clip Frame Rate and Clip Quality reach the core
as `clips::set_quality` (`Quality`: the most lines and frames a second, 0
for the stream's own, and a share of its bitrate), read when a clip is
saved: `Control::ClipWith` hands it to the worker just before the clip. Asking nothing less than the stream gives (a resolution or frame
rate at or over its own, 100%), the frames go in as they came. Else the
save thread decodes them (one thread, so each picture comes at once),
drops frames to the rate chosen, scales them to fit the lines chosen, and
encodes them again with x264 (light effort, a keyframe every 2 s) at the
stream's bitrate over the clip times the share chosen times the share of
its pixels a second kept, at least 150 kbit/s; the sound is kept as it
came. If that fails, the clip keeps the stream's frames. `moov` goes first, so it plays while
it's still copied; the file is written as `.mp4.part` and renamed once
whole.

Audio tracks. A file holds the stream's sound (track "Stream Audio") and,
when the account allows it, its own voice (track "Speaker"): the
microphone thread hands each 10 ms block it sends to `clips::voice`, which
makes Opus frames of two (48 kbit/s) and keeps a clip's length of them,
only while clipping is on, a stream is up and the setting allows; what the
gate or push to talk keeps out is left out. It's kept in BACKCORD's own
process, where the microphone is, and goes to the worker with the quality. The setting is Discord's
"Allow my voice to be recorded in Clips", the `clips` field (19) of
`PreloadedUserSettings` with its `allow_voice_recording` (1), a
`BoolValue` that is on unless the settings say otherwise; BACKCORD reads it
from the settings (`Snapshot::clips_voice_allowed`) and writes it whole,
as `GET` then `PATCH /users/@me/settings-proto/1` do for the other
fields it keeps. On Discord it says whether others' clips may carry this
account's voice; BACKCORD can't make their clients obey, and has no way to
know whether anyone else agrees, so it never records the other voices of
a call: only this account's own, in its own clips, when allowed.

Screenshot. A `Command::Clip` whose path ends in `.png` saves a still: the
recorder takes the frames since its last keyframe, the save thread decodes
them and writes the last picture as PNG.

Auto Clips. Discord's Auto & Manual mode saves moments found from the
game's events and from voice (a laughter model, and voice activity signals
shared among the call's clients). BACKCORD has no game events and no
model, so its Auto & Manual (`clips::Lively`) uses voice activity alone:
when at least three voices speak at once (those heard, and this account's
own while its microphone sends) for a second and a half, and a stream is
shared or watched, a clip named `Auto Clip ....mp4` is saved in the folder,
at most one in a clip's length (and no less than a minute). The check runs
in the call loop (`discord_voice`) where it already looks at who speaks.

Editing (`clips/edit.rs`, `mp4::read`). A clip BACKCORD wrote is read back
(its picture track in H264, H265, AV1 or VP8, its Opus tracks of 20 ms
frames, found from the index's tables) and written again: trimmed at the
keyframe at or before the start chosen, with the audio tracks kept, without
decoding anything. A crop or an overlay (text drawn by the window's font
system, a picture file) decodes every picture from that keyframe, crops
it around the middle, lays the overlays by their alpha, and encodes it
again with x264 (the `encoded` path's settings: light effort, a keyframe
every 2 s) at the part's own bitrate, so the cut is at the very frame. Not done: dragging on a timeline, an image's shadow, a
soundboard track (BACKCORD doesn't keep one) and overlays that start or end
inside the clip.
