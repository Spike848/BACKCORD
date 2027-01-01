# Persistent voice channels

BACKCORD can join one encrypted voice channel at a time, wait alone, and keep
the connection while browsing text channels, other servers and DMs. Each join
starts muted and turns the microphone on as the call connects, unless the
account was last left muted or deafened (by the Discord account, or with none
linked the Matrix one: [Discord voice](discord/voice.md)). The dock under the rail and sidebar exposes
mute, deafen, audio devices and Leave. A caret beside mute and beside deafen
opens a menu, as Vesktop's: the input or output device chosen, which a click
opens into the list of devices in place, the microphone or speaker volume
(the same as Settings › Voice & Video, saved as the slider is let go), and a
way into the voice settings. The input menu adds the microphone's level, and
with Discord linked, its noise suppression. Deafen also mutes the microphone,
and undeafening leaves the mute as it was before, as Discord's client does:
the microphone comes back unless you had muted it yourself. Unmuting when
deafened undeafens too. While deafened, one packet in three of each voice is
decoded, enough for who speaks and how loud (`Listener::listens`); the
decoder starts afresh as it listens again. Muted for ten minutes, the call
lets go of the noise suppressor, which loads again in about 30 ms. A call
joined deafened, by the account card's
toggle out of a call, undeafens to the microphone its other toggle asks for.
The voice view shows the participants and their mute, deafen and speaking state:
the channel list and their tile in the call both show the crossed-out
microphone when Discord's voice state says muted, and the crossed-out
headphones when it says deafened, so only muted, only deafened and both tell
apart. Deafening in BACKCORD or Discord's client also mutes, so it shows both.
Each mark is grey when the person set it (`self_mute`, `self_deaf`) and red
when a server's moderator did (`mute`, `deaf`), which wins when both are, with
Phoenix's tooltip (Muted, Server Muted, Deafened, Server Deafened). MatrixRTC doesn't share deafening, so in
BACKCORD calls only your own shows. Clicking a voice channel joins it and leaves
what's on screen as it was, as Discord's client does: the call shows in the
dock, and clicking the channel again, or the channel's line in the dock, opens
it. A stage channel opens as you join it, as in Discord. A voice channel whose
chat mentions you opens on its chat as it joins, as in Discord, and one you can't join opens without joining. Clicking another one
during a call opens a dialog that asks before leaving the current one, and
confirming joins it the same way. Coming back to a server that had a voice
channel selected shows it without joining.

A Matrix call isn't joined while BACKCORD goes through a proxy or tunnel or
looks names up over the encrypted DNS, as LiveKit's library takes neither
([What each connection obeys](client/settings.md#what-each-connection-obeys)).

The native LiveKit audio engine captures and plays audio through system
devices. Settings › Voice & Video selects the microphone and speakers too.
BACKCORD remembers the choice in `devices.json` in its data folder; it never
leaves the machine. Each choice changes that one alone in the file, which is
read again as a call is joined, so a chat window calls with the devices
chosen in the main one. A remembered device that is unplugged gives way to the
system default until it returns. A device plugged in while BACKCORD runs is
offered to switch to (see [Devices plugged in](#devices-plugged-in)). No microphone track is created until Unmute. Leaving releases the
audio handle, and restarting BACKCORD requires joining again. Preview calls are
simulated, but the preview lists and chooses real devices without remembering
them.

## Devices plugged in

`audio_io::watch_devices` lists the system's microphones and speakers on a
thread of its own, without LiveKit, by the ids calls choose devices by:
WASAPI's endpoint ids and names on Windows, listed again a second after
Windows says an endpoint came, went or changed state
(`IMMNotificationClient`); PulseAudio's sources and sinks, `name:` and
their description, listed every three seconds on Linux. Each listing that
differs from the last goes to the window, whose account card offers the
devices new since the one before, as Discord Phoenix does (see
[calls](client/calls.md)); the first listing is what was there at the
start. Each device says the sound card it's on (Windows' adapter name,
PulseAudio's card index), so a headset's microphone and speakers come as
one. Each microphone says whether it's a Bluetooth headset's hands-free one
(`Endpoint::hands_free`: Windows' device enumerator `BTHHFENUM`, PulseAudio's
`device.bus`), and on Windows the listing says which microphone is the
default, listed again as that changes. Tests list nothing.

With an order of devices (Voice & Video in Advanced mode, Device order:
`microphone_order` and `speaker_order` in `layout.json`, each device's id
and name, empty unless set, and never in a settings backup, as they're this
computer's), nothing is asked for that kind: at the first listing, and as one
of the kind comes or goes, the first of the order that's connected is taken
(`call::new_device::taken`), known by its id or else by its name, as another
USB port gives another id. A device chosen by hand stays until then, and so
does the one in use where none of the order is connected.

## Microphone test

Settings › Voice & Video has Discord's mic test, wherever Discord voice
runs (`discord_audio::AVAILABLE`), without a call or a linked account:
Let's check plays the chosen microphone back through the chosen speakers
until Stop testing, Voice & Video is left, Settings close, a call is
joined or the account undeafens. Choosing
another microphone or speakers restarts it on them. Wear headphones, or it
echoes.

It plays the microphone as a Discord call's processing leaves it (noise
suppression and its strength, the microphone's volume) before the gate, so it plays without holding push to talk, and at
the speakers' volume. The gate's meter (`GateMeter`) runs it: started with
playback, it sends each processed block to a playback thread through a
channel four blocks deep, dropping blocks rather than falling behind.
Tests open no device.

As in Discord's client, a meter of notches lights to the microphone's
level while it plays, under "Playing back your beautiful voice"; after two
seconds with nothing at all from the device it says why, with Discord's
notices: once a second while it stays silent the meter asks Windows
whether the microphone is muted or at zero volume in its sound settings
(`IAudioEndpointVolume`'s `GetMute` and `GetMasterVolumeLevelScalar`),
which it says with Visit Windows settings opening `ms-settings:sound`
(the window looks every half second while the test runs); a microphone
that gave sound earlier in the test and then nothing at all, which
Windows doesn't mute, has its hardware mute switch on, named by the
microphone's name; otherwise it isn't detecting any input from your mic.
Linux says only the last two. Before it starts in a call, a note says the call
will be muted and deafened. Started in a call that isn't deafened, it
deafens it (and so mutes it), and as it ends it undeafens it and puts its
mute back as it was. The call undeafened while it plays, or joined
undeafened, ends it, as Discord's does; the change ends it, not the state,
since a deafening asked for shows only once the backend says so.

Stopped after a second of speech or more, the test says what it heard
(`GateMeter::check`): the voice comes through, distorts, is quiet, or has loud
noise behind it with no suppression on, with a button that sets the
microphone's volume or turns noise suppression on.

Under it, in Advanced mode, Hear the difference (`noise_trial.rs`) records 5
seconds of the microphone as it comes, on a click alone, and plays them
through DeepFilterNet, RNNoise or neither, each at the strength chosen and
the speakers' volume, cleaned as it plays. The recording (480 KB) stays in
memory and goes with Delete recording, as the page or Settings are left, as
BACKCORD locks and as a call begins: it works outside calls. Echo reduction,
the gate and the effects aren't in it.

In a call the microphone's thread looks for the same causes: 5 seconds of
nothing at all and Windows is asked, every 3 seconds, whether it mutes the
microphone; where it doesn't, 15 seconds count as a hardware switch or no
input. A microphone that came back by itself from a silence of 0.2 to 5
seconds has a noise gate of its own, and isn't taken for a switched-off one for
the rest of the call, muted meanwhile or not. The dock says why (`call/microphone_notice.rs`) until the microphone gives something
or Dismiss is pressed.

With Tell me when my voice distorts (`clip_hint`, Advanced mode, off unless
turned on) the dock also says when the voice sent keeps reaching full scale,
as it comes from the microphone or once turned up: about 0.12 s of 10 ms
blocks within some 4 s, only while the gate sends, and for 20 s after. It
never plays a sound, isn't said while muted, and Dismiss puts it away for the
call. Off, nothing is looked at.

## Attenuation

While people talk in a Discord call, other applications (on Windows) and the
streams watched play quieter, by the percentages in Settings › Voice & Video,
both 0 unless changed (`attenuation.rs`; `attenuation` and
`stream_attenuation` in `layout.json`). When others speak (on) and When I
speak (off) choose whose talking counts; music bots' doesn't, nor that of
someone not heard here. The sound goes
down in 0.15 s, stays down half a second after the last word, and comes back
over 0.8 s. A watched stream plays in its worker's process, which the call
tells how far down to go (`Control::Lower`).

Applications are turned down in Windows' volume mixer, on the default output
and the call's, but for BACKCORD and virtual mixers it may play through. One moved
by hand meanwhile keeps where it was put, or, moved lower than the others go,
comes back up from there. A thread does it, started when
someone first talks and asleep between, only while it's on. The
volumes come back as the call ends; were BACKCORD killed, the next start puts them
back from `attenuated-<process>.json` in the data folder, a file for each
BACKCORD running. Choose applications lists those playing, with a switch each:
those turned off keep their volume (`attenuation_spares`). An application that ended while it was low, whose low volume
Windows keeps, is put back once it plays again. Sharing sound with a stream
shares the applications as they play, so viewers hear them go down too. Linux
attenuates streams only.

## Cameras

Settings › Voice & Video chooses the camera, beside the microphone and
speakers, and remembers it in `devices.json`. "Test video" films with it in a
preview there until stopped, or until settings close. An unplugged camera
gives way to the first one listed until it returns, as audio devices do.
In a Discord call, a camera that gives no picture for 5 s counts as unplugged
(`Filming::stalled`): it's opened again, or the first one listed in its place,
and with none the camera turns off and the call says why.
`--audio-devices` lists cameras too.

BACKCORD films through libwebrtc's own capture module, which its libwebrtc
archive already holds (`crates/backcord-core/native/camera.cc`), through V4L2 on
Linux and DirectShow on Windows. The module reads the device on a thread of its
own. BACKCORD registers for the device's raw frames, so the module hands over
the driver's buffer without converting it, and libyuv converts each one (YUY2,
MJPEG, NV12, RGB and the rest) into the same I420 buffer, frame after frame. It
asks for the camera quality chosen (`voice::CameraQuality`, kept in
`devices.json`): 1280×720 at 30 frames a second unless chosen, as Discord's
client films without Nitro and as LiveKit's default camera does. Of the
device's modes it films with the smallest at least as tall as chosen at the
rate chosen, a raw format before MJPEG at the same size, and scales it down
to fit, so what goes out has the lines chosen rather than the nearest mode's
fewer; a device that can't film so tall gives its tallest. Only the pixels
change with the quality, not the colours: webcams send their larger sizes as
MJPEG, whose full range BT.601 `camera.cc` brings into the limited range of
every other format, the one the encoders announce in the stream. The resolutions are those of a
stream, 144p to 1080p and the source (up to 4K, the camera's own largest),
at 15, 30 or 60 frames a second. A Discord call is told the size, and the
picture goes at a bitrate that follows it (`CameraQuality::bitrate`):
2.5 Mbit/s at 720p and 30 a second, growing with the pixels and, less, the
frames. Up to 720p30 x264 encodes it (`encode::X264::choose`): medium on 8
cores or more, faster on fewer, with adaptive quantization. Above 720p30's
pixels a second (1080p, 720p60, the source), and at 720p30 once x264 has
taken over half the time between frames for three seconds
(`encode::EncodeLoad`, a processor shared with a game), the GPU's encoder
takes it (`encode::camera_on_gpu`): NVENC at preset p5 with spatial
adaptive quantization (strength 8), AMF at its balanced preset with VBAQ,
VA-API on Linux; each with low-latency tuning, no B-frames, and VBR capped at
the target over a second's buffer. Where none opens, or one fails mid-call,
x264 takes over with a keyframe. "encoding the camera" logs the engine,
whether the GPU was asked for and whether x264 was busy.

Keyframes come when someone asks (a PLI or FIR: a new viewer, or one who lost
a packet) and otherwise as often as the voice server's `keyframe_interval`
says (op 4 or 14, in milliseconds, `encode::keyframe_interval`); until a
server names one, every 3000 frames, libwebrtc's default, which Discord's
client keeps, as Go Live does. The fixed keyframe every 6 s is gone. A
keyframe is quantized as finely as the frames around it (x264's ipratio 1.0,
`encode::KEYFRAME_IP_PERCENT`), not x264's 1.4 finer, so one asked for
mid-call doesn't starve those after it.

Measured on a synthetic 720p camera (a panning textured wall, a face-sized
ellipse crossing it, sensor noise; `cargo test -p backcord-core --lib
measure_camera -- --ignored --nocapture`), luma PSNR against the source:

| x264 at 720p30, keyframe asked at frame 90 | keyframe | PSNR of the 15 frames after (lowest) |
|---|---|---|
| 2.5 Mbit/s, ipratio 1.4 (x264's) | 136 kB | 40.92 dB (40.13) |
| 2.5 Mbit/s, ipratio 1.0 | 58 kB | 41.21 dB (40.91) |
| 800 kbit/s, ipratio 1.4 | 38 kB | 40.37 dB (40.30) |
| 800 kbit/s, ipratio 1.0 | 35 kB | 40.25 dB (40.05) |

Over 13 s at 2.5 Mbit/s, a keyframe every 6 s gave 41.29 dB in the half
second after each and 2475 kbit/s; the long interval 41.40 dB and
2461 kbit/s. On an RTX 4080 SUPER (Windows, release build), five seconds of
the same camera at its `CameraQuality::bitrate`:

| | engine | ms a frame | PSNR | kbit/s |
|---|---|---|---|---|
| 720p30 | x264 medium | 7.7–12.0 | 41.21 dB | 2391 |
| 720p30 | h264_nvenc p5 | 1.9 | 41.52 dB | 2704 |
| 1080p30 | x264 faster | 7.0–7.4 | 41.24 dB | 4394 |
| 1080p30 | h264_nvenc p5 | 3.7 | 41.50 dB | 4753 |

x264's milliseconds are wall time on four threads; NVENC's are mostly the
frame's copy to the GPU. NVENC let peak a quarter above the target went
1.3 times over it, so its VBR is capped at the target.

The receiver reports about the camera drive the same uplink
control as a stream's (`backcord_discord::congestion`), starting at the
camera's own bitrate: lost packets or a growing round trip lower the
encoder's bitrate, so the picture softens rather than smears, and it comes
back as the uplink clears. A camera received is drawn in the matrix its
stream says (BT.709 from an HD phone), BT.601 when it says none.

A picture on screen, such as the preview, is a `picture::Feed`: whoever makes
the frames converts each straight to RGBA at the size it shows, in one of at
most four buffers the feed reuses, which the window makes
(`picture::set_frame_buffers`) and draws straight from. Off screen, a feed
converts nothing and lets go of its buffers.

In a call that carries video, the camera button in the call's controls opens
the camera's menu, as Go Live's does a stream's: the camera, when there's
more than one, the compact quality picker (resolutions in two rows of small
buttons, then the frame rates) and Turn on or Turn off camera, which closes
it. A quality chosen while filming applies at once: the camera opens again
at the new size, and a Discord call is told it with op 12 while its packets
keep their numbering (`Sending::replace`), so the others' picture goes on
from the first keyframe at the new size. Each participant whose camera is on has a feed of
their own, and their tile in the grid shows it in place of their avatar; the
people list beside the channel marks them with a camera. Your own camera shows
mirrored, as a mirror would. Up to four people take the columns that make
their tiles largest within both the grid's width and height, so a call
above a DM's messages shows both people side by side without scrolling;
more take tiles at least 240px wide, and scroll. A click on a tile shows it
large, as Discord's focus does, with the others in rows of small tiles
beneath; a click beside it shows the grid again. The large tile goes full
screen from its button or a double click, over the whole window, until
Escape. The window keeps which tile is large (`Focus` in
`crates/backcord-iced/src/call/stage/layout.rs`), by whose it is, so it stays
as people come and go. Whenever the tiles, their size, the scroll or the
large tile change, `call::stage::place_videos` tells each feed where its
tile shows, so each feed is made at its tile's size in physical pixels, and
only while the tile is in view. A tile scrolled away, or a call whose window
is closed to the tray, makes no pictures and keeps no buffers. A camera the
window hasn't drawn for a second (minimised, or covered by Settings) is still
decoded, but made into a picture once a second (`Feed::unseen`), and redraws
nothing until it's drawn again. With the window minimized for ten seconds
(`Shell::rested`) cameras aren't asked for at all, but for those popped out,
and their last pictures stay until new ones come as it's back. While the
call is off screen, one camera shows in the corner (`call/corner.rs`), made
at the corner's size: the large tile's, or else, with no stream to show
there, the first of someone else's. The others make none. The CPU renderer
copies or scales each frame from the feed's buffer into the window with
libyuv, and the GPU uploads it as any picture (`video.rs`; see
[calls](client/calls.md)). Preview, Matrix and Discord calls carry video.

A camera takes a moment to open, and longer to send its first picture, so it
opens on a blocking thread (`Camera::start`) while the call goes on. Until
the first picture, the call says the camera is starting: its buttons pulse
with "Starting camera...", and your own tile says so too. Clicking the button
then stops it. Only then does Discord's voice state say `self_video`, and a
Matrix call publish or unmute the track; a camera that fails to open turns
off again with the reason. On Windows, one that didn't open is said to be
refused by Windows' privacy settings when they're what refuses it (the
`webcam` consent in the registry, for the device, the person's apps or their
desktop apps), and maybe in use by another app otherwise. Choosing another camera while filming opens it the
same way, after the old one closes. Listing the cameras looks at the devices
once, rather than once for each camera listed.

After the computer slept for a minute or more, a Matrix call that goes on is
muted, as a [Discord one](discord/voice.md), with the camera off and deafened
left as it was (`clock::SleepWatch`, looked at on each turn of the call, so
within five seconds of waking), and the dock says so for a minute or until
unmuted. One that ended meanwhile starts muted when joined again
(`call::mute_after_sleep`).

In a Matrix call, BACKCORD publishes the camera to LiveKit as a simulcast VP8
track, asking for 1280×720, so each receiver can take the layer its tile needs.
Each picture goes to WebRTC through `capture_i420`, a BACKCORD patch to
`webrtc-sys` that copies it into one of four pooled buffers rather than a new
one each frame (`vendor/webrtc-sys/README.backcord.md`). Turning the camera off
mutes the track and closes the camera, as Element does. Unpublishing would
leave the track's sender and encoder in LiveKit's connection each time. The
track goes when the call ends.

Each remote camera arrives as WebRTC's decoded I420 frame, and its feed
scales and converts it straight into the tile's buffer, with no copy in
between. The tile's size goes to LiveKit (`set_constraints`), so the server
sends the smallest layer that fills it, and a camera whose tile is out of
sight, or muted, is paused at the server: nothing arrives to decode, and its
buffers go. `testing/measure_cameras.py` measures a five-person call as the
others' cameras and then Alice's turn on.

In a Discord call, BACKCORD encodes the camera in H264 itself and sends it over
the call's own voice connection, and decodes each remote camera on one
thread, into its tile's feed; [Camera video](discord/voice.md#camera-video)
has the details.

libwebrtc's module was chosen over V4L2 directly, PipeWire's camera portal
and nokhwa: it adds no dependency, converts once into a reused buffer where
nokhwa makes a new one each frame, and films on Windows too.

The portal is in the same module: `VideoCaptureOptions` with PipeWire allowed
asks it over D-Bus, as screen sharing asks its own portal. BACKCORD will turn it
on when it ships in a sandbox; until then V4L2 needs no dialog.

On Windows the same module films through DirectShow (`VideoCaptureDS`), from
the Windows libwebrtc archive, and libyuv flips DirectShow's bottom-up RGB in
the same conversion. The module's device list joins COM's multithreaded
apartment on the thread that opens a camera, and leaves it on the thread that
closes it. A camera there is opened, kept and closed by a thread of its own,
`backcord-camera`, so no other thread's apartment is joined or left by mistake;
it's one thread more than on Linux, parked while the camera films. A camera's
id is its device path (`\\?\usb#vid_…&pid_…#…`), which stays the same across
restarts; a camera without a serial number may get a new one in another USB
port, and the first camera stands in until it's chosen again. A camera
without a device path, such as a virtual one, goes by its name. Cameras that
only Media Foundation lists, such as some laptops' built-in MIPI cameras,
aren't listed. [Windows beta](windows-beta.md#cameras-on-windows) has what
was checked under Wine.

`BACKCORD_CAMERA_TEST_PATTERN=1` adds a "Test pattern" camera that films moving
bars, for tests and machines without a camera. `cargo test -p backcord-core
films_a_real_camera -- --ignored` films the first real camera for a second,
or the first whose name holds `BACKCORD_TEST_CAMERA`; a V4L2 loopback device fed
by `ffmpeg -re -f lavfi -i testsrc2=size=1280x720:rate=30 -pix_fmt yuyv422 -f
v4l2 /dev/videoN` works as one.

## Sounds

BACKCORD plays its own short sounds when this account joins or leaves a call, and
when others connect or go while it's there. It also plays them on mute, unmute,
deafen and undeafen, and for messages that notify, with a brighter one for
mentions. People arriving together make one sound. Reconnecting makes none, and
someone a DM call is ringing makes one only once they answer. Muting sounds as
it's asked for, rather than once the call confirms it. Turning the microphone
on as a call connects, for the unmute-on-join preference, makes no sound, since
joining already did. While deafened, only deafening's own sounds play. A message
in the conversation in front of you makes no sound, and nor does any on Do Not
Disturb. Someone else starting or stopping watching this account's stream, or
the one it watches, plays the call's join or leave an octave higher, quicker
and quieter, as Discord's client sounds a stream's viewers; a call sound at the
same moment wins, and a stream starting or ending makes no viewer sound.

The sounds are Discord's own: user_join, user_leave, mute, unmute, deafen,
undeafen, message1, mention1, stream_user_joined, stream_user_left,
stream_started and stream_ended, as Discord's web client loads them from
`discord.com/assets/` (`Sound::discord_file` names each file by its hash).
BACKCORD bundles none: `sounds.rs` downloads each the first time it plays,
through `Api::client_asset`, and keeps it in the data folder's `sounds/` as
`discord-<file>`. Tests download nothing.

Eight more are BACKCORD's own, a few soft notes `fun_sounds::notes` makes as
they play (`Sound::notes`), rising as something starts and falling as it ends:
push to talk's key pressed and let go, this account's camera going on and off,
being moved to another channel, the call disconnecting (it ended by itself, or
someone ended it, where leaving keeps user_leave), and an Activity starting or
ending in the call's channel. Push to talk's two are off unless turned on
(`Sound::default_percent`), and play from the thread that hears the key
(`sounds::talk`), only in a call, unmuted and undeafened.

A sound is read and decoded as the
soundboard's are, MP3 or Ogg at 48 kHz stereo, and played on the call's
speakers through `audio_io.rs`, on Linux and Windows, like ringing.

Settings › Notifications holds the sounds. A preset plays files chosen in
place of some of Discord's: choosing a file for a sound while Discord's play
makes a new preset, named Preset 1 and so on, and New preset copies the one
playing. A file chosen, MP3, Ogg or WAV up to 4 MB that BACKCORD can decode, is
copied into `sounds/` as `chosen-<time>`, so moving the original changes
nothing; a copy neither a preset nor Place Sounds (join sounds included) chooses any more, after a preset is deleted or a
sound goes back to Discord's, is deleted; one no change let go of, which an
import or a save going on may just have written, only once it's ten minutes
old. A chosen file that won't play falls
back to Discord's. A sound can also be made there (`core/sound_maker.rs`,
`settings/pages/sound_maker.rs`): on a grid of eight steps by eight notes,
C5 to C6, with one of four timbres and 60 to 400 ms to a step, an empty step
letting the note before it ring; or from the microphone, up to 5 seconds,
its two ends cut to no less than 100 ms and faded. The microphone is open
only from Record to Stop: it closes with the page, Settings and App Lock, as
a call begins, and it can't be opened in one. What's recorded stays in memory
until it's saved; silence isn't saved. A made sound is mono Ogg Opus, named as
a chosen file, and its grid is kept with it (`made`) to open again. A preset
is shared as one file, Place Sounds' JSON pack marked 2 in place of 1
(`settings/pages/sound_pack.rs`): its name and for each sound its file in
base64 and its grid; one read makes a new preset, with one file at most for
each sound and without those too large or that don't play. A pack with more
than 20 sounds (2000 for Place Sounds) is refused as it's read. A made sound
goes in the preset that played as Save was clicked, or in a new one if that
one is gone or was renamed meanwhile.
`layout.json` keeps the presets (`sound_presets`, each a
name and its files with the names they had) and the one playing
(`sound_preset`, none for Discord's). The volume goes from 0% to 200%; a
slider's percentage becomes a gain by its square, which spreads the quiet
settings along more of it, and 100%, the default, plays a file as it is. Each
sound also has its own volume up to 100%, as a share of that one, and a
button before it that turns the sound off (0%) and on again. Desktop notifications ask the desktop to stay quiet, since BACKCORD sounds
itself; someone who had turned the desktop's sound off starts with messages and
mentions at 0%.

WebRTC's PulseAudio devices report no GUID, and LiveKit selects devices only by
GUID, which would always choose the first device. BACKCORD names such devices
`name:` and their reported name, and selects them by their current index
instead.

A call's own speakers and microphone, and a watched stream's sound, outlast
their device (`audio_io::LastingOutput` and `LastingInput`). Bluetooth
headphones that drop out end the stream on Windows, and on PulseAudio the
server moves it to another device and leaves it there when they return.
So a stream that fails opens again, on its device or on the default while
that's gone, and every 2 s it checks which endpoint it would open now and
moves there if that's another one. A chosen device that's there but won't
open (another application holding it alone) isn't tried again every 2 s,
which cut the call's sound each time: the default plays meanwhile and the
chosen one is tried again 30 s on, twice as long after each failure, up to
8 minutes (`audio_io::lasting`). On PulseAudio that endpoint is the
sink's or source's name with its index, which a device gets anew each time
it comes back, so even a short gap brings the stream back. On Windows it's
the endpoint id, the default's while the chosen device is gone, so the
default also follows Windows when it changes. Windows lists only real
devices, so BACKCORD puts "Default (…)", with the default's name now, first
in its lists (`voice::default_first`); choosing it goes back to following
the default. Speakers chosen in a call play the watched streams' sound too,
at once. While nothing opens, the
stream keeps time with silence and tries again every half second, a watched
stream begun before any opened too (`LastingOutput::open_or_wait`). Settings
show a chosen device that isn't connected last in its list, as "(not
connected)", by the name it was last listed with; the call plays on the
default meanwhile. Each picker's selection is bound both ways, since a
ComboBox sets its own index as it's used, which undoes a one-way binding
and left it showing another device once the list changed. BACKCORD calls'
own audio goes through WebRTC's device module, which these don't cover.

Right-clicking someone in a call, in the sidebar or on their tile, sets how
loud they sound from 0% to 400%, past Discord's 200%, and their stream's
sound too while they're live; the percentage can also be typed in the field
beside its label. It plays as it moves and is saved once it's left there: as
a drag ends, a moment after the wheel, the arrows or typing stop, on Enter or
as the field loses the keys, and as the menu closes. A drag snaps to 100%
near it, and a double click or a right click on the track puts the default
back. The
sliders follow Discord's, read from its web client: below 100% the gain is
`(slider / 100)^2.8`, so 50% is about −17 dB and 40% a gain of 0.077; from
100% to 200% each 100% adds 6 dB; past 200%, where Discord's sliders stop,
the gain grows with the percentage, so 400% is about four times as loud
(`volume::from_slider`, `volume::MOST`).
A linear slider had a music bot at 4% to sound as Discord's 40% did. A
stream's sound plays at Discord's default gain of 0.18, about 54% on the
slider, and voices at 1.0. BACKCORD remembers the gains by Discord or Matrix
user id in `layout.json`, so they hold in every call and after a restart. Discord
voice scales each person as it mixes the call, going from one gain to the
next over 15 ms so a change makes no click (`Ramp` in `discord_audio.rs`);
someone who starts talking starts at their gain, so turned to 0 while quiet
they're silent from the first word. Where the sum goes past full scale, as
someone turned up over 100% or many at once can take it, all of it is turned
down together until it fits, over 2 ms, and comes back up in about 200 ms
(`voice_limiter::Peaks`), rather than each loud sample cut flat, which sounded
harsh. It adds no delay, and leaves what fits as it is. A music bot plays near
full scale already, where that would give all of a volume over 100% straight
back: over 100% its loudest samples bend towards full scale instead
(`voice_limiter::driven`), so it gets louder up to 400%. A watched stream's
worker scales its sound, going to a new gain over one packet, and bends it
over 100% as a music bot's, a stream's music or game being as loud. BACKCORD
calls play remote audio inside WebRTC, which LiveKit's
Rust API can't adjust per track, so BACKCORD's patch to `webrtc-sys` sets each
track's volume through WebRTC's `SetVolume` by track id.

Settings › Voice & Video has a volume under each device, as Discord's
does: "Microphone volume" sets how loud every call sends you, and "Speaker
volume" how loud every call plays, on the same curve as a person's volume,
with 100% marked: the microphone from 0% to 400%, its percentage also typed
in the field beside its label there and in the call's microphone menu, the
speakers the same. Dragging plays each step at once,
and letting go saves the value in `layout.json` (`microphone_volume`,
`speaker_volume`). Everyone in a call, and their stream's sound, plays at
their own volume times the speakers' (`volume::heard`), so BACKCORD calls
set it on each track as above and Discord voice mixes with it. The
microphone's volume (`mic_gain.rs`) is one gain ramped across each 10 ms
block that never pushes a peak past 90% of full scale, so a boosted
microphone doesn't clip on a shout. In Discord calls a word that starts loud
brings the gain down over the samples before its first such peak, at least
1 ms, rather than between two samples, which would click. BACKCORD calls apply it inside LiveKit's
WebRTC, through a capture hook in BACKCORD's patch to `webrtc-sys`; Discord
voice in its own microphone thread, after the gate has heard the level.
BACKCORD's own sounds keep their volume in Settings › Notifications.

BACKCORD calls suppress noise with WebRTC's own suppressor, inside LiveKit's
WebRTC. Discord calls use DeepFilterNet, which also takes out typing; see the
Microphone section of [Discord](discord/voice.md#microphone). BACKCORD calls could share
it through the capture hook, which now only returns a gain for each block.

The input menu's level meter reads the chosen microphone locally through
`audio_io.rs`, raw and before any processing, only while the menu is open. It
works while muted, outside calls and in the preview, and it never touches the
call: muted, nothing is published or sent. It shows as "Input level" in the
system's recording streams on Linux. On Windows it reads the microphone
through WASAPI.

## Run the local demo

For testing with a friend on another machine, use two accounts on a
homeserver that offers MatrixRTC voice (the requirements are listed below),
in an encrypted space with a text channel and a voice channel.

To test on one machine, from the project folder, enter the development shell and start the services:

```sh
nix develop path:./nix
scripts/test-stack up
cargo run --locked --features matrix -- --voice-demo
```

The demo creates two disposable cross-signed accounts, a Matrix Space, an
encrypted text channel and an encrypted voice channel. It prints two commands
with separate data directories. Run each in a separate terminal. Select
**BACKCORD voice test** in the server rail, then **Lounge → Join voice**. Both
accounts join with the microphone on, as BACKCORD does unless Settings → Voice &
video turns that off, so mute one. Select devices from the carets beside mute
and deafen. Use separate machines or headphones for a conversation; two windows
on one computer share its audio.

List native devices without publishing a microphone:

```sh
cargo run --locked -- --audio-devices
```

Normal accounts require password sign-in, a verified device, an encrypted joined
room of type `org.matrix.msc3417.call`, an `m.rtc.slot` at `m.call#ROOM` with
`m.per_member` encryption, a homeserver supporting the pinned SDK's sticky events,
and a reachable MatrixRTC LiveKit service. BACKCORD refuses missing or unencrypted
slots. Room creation is currently provided by the demo or another client.
There is no fallback to unencrypted media.

The local stack has an automatic authorization fallback at localhost:16080.
Other homeservers use SDK discovery. To configure a fallback in fish:

```fish
set -x BACKCORD_RTC_AUTHORIZATION_URL https://your-calling-service.example
cargo run --locked
```

The URL requires HTTPS except for loopback development addresses. A remote tester
needs a TLS deployment with reachable LiveKit media ports; the local Compose
stack binds to loopback. This slice does not establish a production SFU admission
policy.

## Validation and remaining checks

With the stack running, `scripts/test-voice` exercises encrypted native audio
using isolated Linux virtual devices and a generated signal. It does not record
the physical microphone or change the system's default devices. It covers a
30-second wait alone, a muted late join, native encrypted audio in both
directions, mute, deafen, undeafen staying muted and clean leave. It also
stalls authorization after membership publication, cancels with Leave, checks
membership removal and then joins again. The two clients run in separate
processes because LiveKit shares its audio engine within a process. The [pinned
dependency patch](../vendor/matrix-rtc-livekit/README.backcord.md) reuses the
SDK's active-index handling, so native tracks first published after a key
rotation don't carry stale key indices. The call experiment
(`--call-experiment`) separately covers recovery, invalid keys and departure
key rotation. Release performance remains unverified.

Continue manual checks with the [Windows package](windows-beta.md) and two verified
accounts in the same encrypted channel:

1. Join alone and wait at least ten minutes. Join from the other machine; both
   users should appear.
2. Talk in both directions. Mute and deafen, then undeafen; the microphone
   should stay muted. Change both devices and confirm sound follows the
   selection.
3. Browse text channels and DMs during the call. Return to voice and leave;
   check that the other participant disappears.
4. Interrupt and restore the connection. Record whether voice resumes, or shows
   a useful failure and permits a fresh join. Close BACKCORD during a call and check
   departure and the microphone indicator.
5. Record OS, GPU, device models, resource measurements and any audible glitches.

The controller shows reconnecting and allows up to 60 seconds before ending a
degraded connection. A joining request has a 35-second deadline. Leave cancels
a pending join immediately and waits up to ten seconds for membership cleanup;
normal leaving has the same cleanup deadline. Crash membership expiry uses a
five-minute sticky lifetime. Ringing DM/group calls and screen sharing are
later slices. Push-to-talk and the other [keybinds](keybinds.md) work as in
Discord calls; see [Discord's microphone](discord/voice.md#push-to-talk). A call goes
on with the window closed to the [tray](tray.md), whose menu can disconnect it.

## Reliability

BACKCORD reports call problems instead of leaving them in the log:

- A participant whose device is unverified, unknown, or violates their verified
  identity is labelled in the voice view. BACKCORD can't send them its audio key and
  refuses theirs, so the sidebar also shows a warning.
- A participant whose audio key hasn't arrived after ten seconds, or whose audio
  can't be decrypted, is labelled. Only a failure of BACKCORD's own key mutes the
  microphone with an error.
- A participant who stops sending audio after having connected is shown as
  "Connection lost" until their membership ends.
- If BACKCORD was killed during a call, the next start removes the sticky membership
  this device left, instead of others seeing it for up to five minutes.
- After a full LiveKit reconnect, BACKCORD restores the microphone's key index, so
  others keep hearing it after a key rotation.
- Join failures name the cause users can act on: a homeserver without sticky
  events (MSC4354), a missing MatrixRTC transport, or a calling service that
  refused the connection.

`testing/test_voice_reliability.py` checks these with separate processes, the
local stack and private PulseAudio null devices; no physical microphone is
recorded. Bob runs in a pasta network namespace, so stopping pasta simulates a
network loss for Bob only. Run it from the development shell after
`scripts/test-stack up`:

```sh
python3 testing/test_voice_reliability.py --report .local/voice-reliability.json
```

BACKCORD keeps the homeserver address the user entered, so a login response
can't move it to another address, such as an unchecked plain-HTTP one.
