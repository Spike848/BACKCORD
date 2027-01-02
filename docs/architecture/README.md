# BACKCORD internal architecture

![The overview of section 2: the ten steps of one action, from the window to Discord and back](../../docs/images/readme/schema.png)

Version 2.0.0, commit 48a267d1, 2 January 2027. The same on one large sheet: [PDF](backcord-architecture.pdf), or
[HTML](backcord-architecture.html), which has a search: download it and open it in a browser. How each part works in detail is in
[the docs](../../docs/architecture.md). Made by [source/refresh.py](../../docs/architecture/source/refresh.py): don't edit it here.


## 1. In plain words

What happens at one click, and why it stays light. The same ten steps are in section 2, with their code.

- **You click or type.** In the window, or with a keybind that works in any app.
- **The window turns it into an action.** The press goes to the one screen it belongs to, and that screen says what you want done.
- **The brain decides.** It changes what it knows at once, and asks for what it needs from outside.
- **The connection sends it.** As a web request, on the live line, or to the call.
- **Discord takes it.** Messages, edits, reactions and settings are web requests.
- **Discord tells everyone.** One live line stays open, and all news comes down it.
- **The connection keeps count.** It notes each event, then hands on one picture of the account.
- **The brain takes in the news.** What did not change is shared, not made again.
- **The window draws the news.** It takes in only what changed and builds the view.
- **You see it.** What you did shows at once where step 3 already changed it.

### What keeps it fast

- It sleeps until something happens.
- Only the rows near your screen exist.
- Moving pictures run on a clock of their own.
- What something solid covers is not painted.
- Minimized or in the tray, small news waits and comes together.
- Pictures are asked for as their row comes into view, and let go when far from it.
- Settings and small files are written by other threads.
- If the window ever stops for 2 seconds, it notes what it was doing.

### What stays private

- Your login is in the system’s own safe, never in a plain file.
- Kept messages and drafts are encrypted on this PC.
- Calls are locked end to end, except on a Stage: Discord’s servers pass them on.
- PDF, Office and ZIP previews, and videos in messages, open in a helper. On Windows it can’t change your files.
- After a dropped call you stay muted or not, as you left it. After a sleep of a minute or more you come back muted.
- What you said while muted never goes out later.

## 2. System overview

One user action, followed from input to Discord and back. Steps 1 to 5 go out, 6 to 10 return.

- **1 Input**: Mouse, keyboard, touchpad, touch screen, global keybinds, the tray, replies from notifications, backcord: links, a controller with its plugin. (`keybinds.rs, tray.rs, notify.rs, protocol.rs, controller.rs, widgets/near.rs`)
- **2 Window update**: App::update hands each Message to the area that owns it. The area’s update function turns its Event into an Action. (`app/message.rs, app/mod.rs, client.rs`)
- **3 Application::dispatch**: Routes the Action to its module, changes AppState at once, and returns Effects for what must happen outside. (`application/dispatch.rs, application/*`)
- **4 Chat actor**: Receives every Command through Backend::send and routes it by the room’s network, or to voice. (`backend.rs, chat.rs, chat/*, discord.rs, discord_text.rs`)
- **5 HTTP API**: Messages, edits, reactions, settings, uploads. HTTP/2 over TLS (rustls). (`backcord-discord/src/api`)
- **Desktop services**: What the operating system lends the window, behind one Desktop trait. Shell: tray, taskbar badge; jump list on Windows; Alerts: toasts with Reply; Session: sign-in start; lock and sleep on Windows; Clipboard: files, pictures, drag and drop. (`desktop.rs`)
- **Rendering**: The view is built from state after each message. Lists hold only the rows near the viewport. On the GPU, what a solid box covers isn’t painted. GPU: wgpu, Direct3D 12 on Windows, on by default; CPU: tiny-skia, if the GPU fails or is turned off; Text: cosmic-text, cryoglyph; Motion: on the GPU, pictures, video, rings, meters and a blinking caret go on without a view built again. (`widgets, pictures.rs, swaps.rs`)
- **AppState**: The single source of truth. The window reads it and never writes it. Rows and rooms are shared by Arc. Holds: rooms, servers, timelines, drafts, people, call; Plugins: Luau, a sandbox each, all on one thread, 64 MiB, 250 ms a call. (`application/state.rs, plugins.rs`)
- **Media and caches**: Fetches pictures in batches as rows come into view and decodes them into the renderer’s own pixel format. Previews: LRU, 8 to 48 MiB; Downloads: 8 at once, 4 kept for what shows; Animations: at most 8 decoder threads; Long GIFs: sealed temporary file, 384 MiB in all. (`backcord-iced/src/pictures.rs, spill.rs, cache.rs`)
- **CDN**: Avatars, attachments, emoji, stickers, embeds and proxied media.
- **6 Gateway**: Live events on one connection, zstd-stream compressed. (`backcord-discord/src/gateway.rs`)
- **7 Tracker and publisher**: The tracker keeps the account current from gateway events. The publisher shares one Arc<Snapshot>. (`service/tracker.rs, service/publisher.rs`)
- **8 Application::apply**: Applies backend Events to AppState. What did not change keeps its identity, so nothing downstream redoes it. (`application/apply_event.rs, application/discord_account.rs`)
- **9 Sync, view, draw**: sync.rs takes in only what changed. The view is rebuilt, laid out and handed to the renderer. (`sync.rs, app/view.rs`)
- **10 Display**: CPU: only what changed. GPU: only the places where pictures, video, moving parts, rings and meters moved. A view built again, scrolling or a big change: the whole frame.

## 3. Processes

Work that is risky or heavy runs in BACKCORD’s own child processes, and its memory goes with them.


| Process | Role | Limits | Talks through |
|---|---|---|---|
| BACKCORD | Window, core, services, calls | One per data folder, unless Advanced allows more | Direct |
| --stream-worker | One process a job: sharing, a watched stream, a video file, share-menu pictures, encoder and decoder checks | Windows: 4 GB playing or watching, 12 GB sharing or trying the encoder. Video files at low integrity | JSON lines, frames in a mapped triple buffer |
| --preview-worker | PDF, Office, ZIP, SVG, BMP, ICO, TIFF previews | 2 GB, one file, 30 s at most. Low integrity on Windows | A JSON line each way, then raw bytes |
| Chat window | One popped-out conversation | Own session, no tray | Pipes on its standard input and output |
| Account window | A second account, side by side | Own data folder and settings. Follows the main window’s App Lock unless it has its own | Command line and environment. A pipe for App Lock |
| Another BACKCORD, being tried | The program you picked, in this one’s place | Not a child: this one ends first. Same data folder, one at a time | The same command line, and the data folder |
| Bots, Xray | Bot Manager’s bots, VLESS Tunnel | Only if you use them. End with BACKCORD | Command line |

## 4. Data at rest

Where each thing is kept, and how it is protected.


| Data | Place | Protection |
|---|---|---|
| Discord token, cache key | System credential store | No plain-file fallback. Key missing: files wait in memory, asked again every 5 to 60 s |
| Account, recent messages, profiles, previews | Encrypted cache files | XChaCha20-Poly1305. 300 channels of 100 messages at most |
| Public pictures, videos played lately | Cache files, or a folder on another disk | Plain, as on Discord’s CDN. Clear empties the list at once, a thread deletes the files, at the next start if cut short. That disk missing at start: the data folder is used until it’s back |
| Drafts, waiting messages | discord-drafts.json, discord-waiting.json | Encrypted for the login |
| To do, saved searches | discord-to-do.json | Encrypted for the login. 100 chats, 500 tasks, 50 searches at most |
| Bookmark Folders, birthdays, saved places | discord-bookmark-shelf.json, discord-birthdays.json, discord-saved-places.json | Encrypted for the login. Places are ids only, 20 a server, and up to 20 plans of 50 steps |
| Alert History, when on | discord-alert-history.json and its latest | Encrypted for the login. 7, 30 or 90 days, 5,000 at most. A deleted message loses its text, unless Message Logger is on |
| Preferences and layout | layout.json | Plain, secrets sealed, muted topics and words with a sound too. Written 1 s after a change, off the window’s thread. Damaged: last start’s copy |
| Settings copies | settings-copies folder | One a day and one before a restore or Reset, last 7 of each. Before trying another BACKCORD: last 2, and the first. No secrets in them |
| Settings sync, when on | backcord-settings-ID.json in the folder you chose, settings-sync.json | Plain. No logins, passwords, keys, message logs, paths or sealed text. Each PC writes only its own file |
| Call Summary, marked moments | layout.json | Plain. Last 30 calls, last 100 moments. Never in a settings copy |
| Portable BACKCORD | BACKCORD-data folder beside the program | As the data folder. Logins and keys stay on the PC where you signed in |
| App Lock password | layout.json | PBKDF2-SHA256, 600,000 rounds, hash only. Other data folders follow it. The command line refuses while it’s on |
| Long GIFs, moving backgrounds | Temporary folder | GIFs AES-256-GCM, key in memory. Backgrounds plain |
| Themes, plugins, clips | layout.json, plugins folder, videos folder | Plain, yours to edit. Servers’ wallpapers: a copy in the data folder |
| Stalking logs, when on | Data folder, Stalking | Each entry sealed, one key for all accounts. Log Out leaves them. Export Logs writes them plain |
| Message deletion under way | A file for each account and job | Servers’ sealed, DMs’ plain. Goes on at the next start, one run a job |
| Accounts left | discord-logins folder | Switched: set aside, comes back. Log Out: deleted, with kept messages and pictures |
| Crash reports | Data folder | Plain, secrets taken out. Last 5 kept |
| Server Backup | A file where you save it | Plain JSON. Settings, roles, channels and permissions. No messages, members or invites |
| Hang reports | Data folder, hang-DATE-TIME.txt | Plain: build, time and what the window was doing. No text, names or ids. Last 5 kept |
| Slow frames, when on | slow-frames.json | Plain: for each day, how many frames came late and what held them up. No text, names, ids or time of day. 7 days, never in a settings copy |
| Chat windows | chatwin.json | Plain: their places by conversation id, and which are open. One thread writes it. chatwin.lock lets one BACKCORD change it at a time |
| What Discord changed | discord-changes.json | Plain: technical names and types, never a value. 200 at most |
| Whiteboard, strokes, moderation to undo | Memory only | Gone when BACKCORD closes. Joins and leaves seen, the stream’s title and note too |

## 5. Limits and timings

The numbers that keep it light.


| What | Value |
|---|---|
| Snapshots published | at most one each 16 ms, 250 ms when hidden and minor |
| Backend event batches | first at once, then 32 ms apart, up to 64 events |
| Friends’ activity | gathered 150 ms, 500 ms behind other windows |
| Visible rows reported | at most every 50 ms |
| Picture downloads | 8 at once. Moving pictures and those fetched ahead take 4 at most, those ahead 2: the other 4 are kept for still pictures on screen |
| Idle window | no network polling but the 6-hour update check. Usage readout: 1 s in front, 5 s behind |
| GPU, part of the frame | what moved, on a kept copy of the window: made after 3 small frames in a row, let go 3 s after the last. A lone caret has none made |
| GPU, whole frame | a key, a message or a hover that changes something, scrolling, opening, over a third of the window changed, and once a second while anything moves |
| Watched stream out of sight | decoded, one picture a second made. On the graphics card it is read back only when asked for, and once every 2 s |
| AV1 at 720p, a frame | 1.4 ms on the graphics card, 5.6 ms on the processor. Measured on an RTX 4080 SUPER |
| Minimized 10 s | GPU textures released, cameras rested |
| Resting animation | kept 30 s, 32 MiB in all |
| Voice playback | starts with 60 ms buffered, up to 200 ms on bad lines |
| Voice lost again and again | asks after 8 s, then 16, 32 and 60 s at most. Starts over after two quiet minutes |
| Clip recorder | 768 MB a stream at most, then it starts again |
| Moving a group | 4 people at once until Discord tells its limit, then as many as it lets go, 16 at most. No pause between |
| Discord says wait (429) | all the group’s moves wait as long as it asks. Nothing is dropped unless you press Stop |
| A move with no answer | goes again after 15 s |
| Other bulk jobs | one at a time: deletions 350 to 600 ms apart, channels’ permissions 500 to 750, the rest 300 to 450 ms |
| Full screen | 260 ms to grow, 140 ms for the rest to come back. No wait where the window’s size stays |
| Paused stream | a still picture every 500 ms |
| Whiteboard | a frame only when it changes or one is asked for |
| Watch for a hang | every 2 s, only while the window has work. Noted from 2 s |
| Waiting for a time | birthdays, server hours, a break, grouped alerts, people to bring back: one timer each, none when nothing waits |
| Waiting for a moment | the end of a slowmode or a permission, a lyrics line: slept to by the clock, a minute at a time at most |
| What only shows | DevTools, plugin dialogs, an update’s download: timers of 200 ms to 10 s, only while open and the window shows. Read at once as it comes back |
| A picture closed | leaves the graphics card within about 8 s, with nothing moving too. Free memory goes back after 5 s |
| Member lists | channels with the same readers share one |
| Memory in Settings | counted every 10 s, only while it and the window show |
| Join Rush Warning | 10 joins in a minute unless changed, 3 to 100. Then quiet for 10 minutes |
| New conversation | the one before stays drawn until it’s ready, 120 ms at most |
| What Discord changed | written once a minute at most |

## 6. Voice and camera

One connection per call: voice gateway version 8, media over UDP, DAVE end-to-end encryption except on Stages. Audio in 10 ms blocks, sent as 20 ms packets.


### Join a call

- **Ask**: One message names the channel and says already if you are muted or deafened (`service/calls.rs, discord_audio.rs`)
- **Say once**: What Discord was told already isn’t said again: it would name the first channel once more (`service/voice_join.rs`)
- **Moved while connecting**: As by a bot that makes rooms. The old server cuts the line: the call waits 5 s for the new one (`backcord-discord/src/voice.rs, discord_voice.rs`)
- **In the new room**: Mute and deafen are said again only if they changed meanwhile (`discord_voice.rs, service/voice_join.rs`)

### Send

- **Capture**: WASAPI shared, PulseAudio on Linux, mono (`audio_io/wasapi.rs, audio_io/pulse.rs`)
- **Noise suppression**: DeepFilterNet 3, RNNoise or off. Its networks written out, in AVX2 where there is (`noise.rs, vendor/deep_filter, vendor/nnnoiseless`)
- **Echo cancellation**: WebRTC AEC3 and high-pass, then the echo left is turned down. Off skips it all (`discord_audio.rs`)
- **Volume and gate**: Pitch, VST, volume, then gate with 100 ms pre-roll, longer right after unmuting. Or push to talk (`discord_audio.rs, mic_gain.rs, microphone_vst.rs`)
- **Stereo and sounds**: Mono until here. Widened, on by default, and panned. SoundPad and spoken text mixed in (`spatial.rs, soundpad.rs, call_connection.rs`)
- **Opus encoder**: 48 kHz, 128 kbit/s, 64 on loss. Studio mode 320 unless changed, 510 at most (`call_connection.rs, opus.rs`)
- **DAVE encryption**: MLS group keys, per sender (`dave.rs, vendor/davey`)
- **Transport encryption**: AES-256-GCM, else XChaCha20-Poly1305 (`rtp.rs`)
- **Voice server**: UDP, relays only

### Muted or key up

- **Mute**: Closes the microphone. The noise suppressor stays loaded ten minutes for the unmute (`discord_audio.rs, discord_voice.rs`)
- **Key up**: The sound stops after noise and echo. Pitch, VST and gate get silence (`discord_audio.rs`)
- **Open again**: Suppressor, echo canceller and plug-ins first forget what they held (`noise.rs, microphone_vst.rs`)
- **Out**: Only what is said from then on (`discord_audio.rs`)
- **After a Stage**: Out of the audience you stay muted until you unmute (`discord_voice.rs`)

### Receive

- **Playback**: WASAPI, PulseAudio on Linux, the chosen device. 60 ms queued. On Windows it fills up again when run dry, as after undeafening (`audio_io/wasapi.rs, audio_io/pulse.rs`)
- **Mix**: All voices, up to 8 soundboard sounds, held at full scale. Then Room mode’s echo and Force Mono (`discord_audio.rs, voice_limiter.rs`)
- **Personal volume**: Per person, bots included, after the effects (`discord_audio.rs`)
- **Voice effects**: Off by default, never on bots. Noise, high-pass, expander, gate, compressor, de-esser, levelling, limiter. One noise network hears both ears and treats them alike (`discord_audio.rs, voice_filters.rs, noise.rs`)
- **Pitch and Room mode**: Off by default, bots too. Room mode places each voice and keeps its stereo (`pitch.rs, room.rs`)
- **Opus decoder**: Loss concealment and forward error correction (`call_connection.rs, opus.rs`)
- **Jitter buffer**: One per speaker, 60 to 200 ms, 400 at most (`call_connection.rs`)
- **Decryption**: Transport, then DAVE (`rtp.rs, dave.rs`)
- **Voice server**: UDP, relays only

### Sound apart

- **Choose**: The call’s speakers, unless others are chosen for the soundboard (`discord_audio/sound_output.rs`)
- **Open**: As a sound plays. Closed 2 s after the last one (`discord_audio/sound_output.rs`)
- **Play**: Without Room mode’s echo. The echo canceller hears the call’s speakers only (`discord_audio.rs`)
- **If it fails**: Missing, or not open in 2 s: the sound plays on the call’s (`discord_audio/sound_output.rs`)
- **Each microphone’s own settings**: Off by default. Input profile, noise, echo and sensitivity come back with the microphone, 16 kept (`layout/microphone_noise.rs`)
- **Make a sound**: 8 notes by 8 steps in 4 timbres, or 5 s of the microphone, cut and kept as Ogg Opus (`sound_maker.rs, settings/pages/sound_maker.rs`)

### Around a call

- **Bluetooth headset**: Said once for each, in the voice dock: with its microphone in use, all plays in call quality (`call/headset_notice.rs`)
- **Pause everything**: A keybind, or a button off by default. Camera and mic off, stream paused. Again: only what it changed comes back (`call/pause_all.rs`)
- **Call Summary**: Off by default. After a call: how long, how good the line was, how often it dropped (`call_summary.rs`)

### Camera

- **Camera**: 144p to the camera’s own, 4K at most. 720p30 by default (`camera.rs, native/camera.cc`)
- **Camera Image, Hide My Eyes**: Exposure, saturation and crop, kept for each camera. On your own view too. Hide My Eyes is off by default: with no face found, it covers the whole picture (`camera_image.rs, hide_eyes.rs`)
- **Degrade**: Before encoding: each side down to a quarter, never under 180p, while the uplink is weak (`discord_video.rs`)
- **H264 encoder**: x264 to 720p30, GPU above or when the CPU is busy. 2.5 Mbit/s at 720p30, less on a weak uplink (`encode.rs, native/h264.c`)
- **DAVE encryption**: Same connection as the voice, big frames paced
- **Call tiles**: Drawn by the window at the stream’s pace, from a whole keyframe on
- **Others’ cameras**: Reordered, resent on NACK, DAVE, then H264 or VP8. Asked for at 1080p, more for a larger tile, 360 lines with Data Saver (`call_video.rs, decode.rs`)
- **Transport decryption**: Sound and pictures part here (`call_connection.rs`)

## 7. Go Live and watching

Runs in --stream-worker on a connection of its own, outside the window’s process. If it can’t start, BACKCORD does the work itself.


### Before a share

- **Ask**: Go live or a switch, to a screen or a window. A whiteboard or a video file needs none of this (`stream_proof.rs`)
- **Hide**: With Auto Stream Proof on, chats hide in every BACKCORD window, other accounts’ too. Each answers once hidden (`stream_proof.rs, chatwin.rs, account_lock.rs`)
- **Prove**: Each window shows a frame with them hidden. On Windows, one that hasn’t after 400 ms is left out of captures (`stream_proof.rs`)
- **Send**: 100 ms later the order goes. No proof after 2 s: nothing is shared, with a notice (`stream_proof.rs`)

### Share

- **Source**: Screen, window, camera, video file or whiteboard (`stream_worker/job.rs, stream_worker/capture.rs`)
- **Scale**: BT.709 above 360 lines. On Windows a still screen isn’t converted again, unless zoomed in or with a hidden part (`picture.rs, native/picture.c`)
- **Blur**: Before the preview and the encoder alike (`stream_worker/sink.rs`)
- **Encoder**: GPU by NVENC, AMF or VA-API: AV1, H265, H264. Else x264 (`encode.rs, native/hwenc.c, native/h264.c`)
- **DAVE encryption**: On whole frames (`stream_connection.rs, dave.rs`)
- **Pacing**: Follows the uplink, resends lost packets, each sealed as it leaves. 3.5 Mbit/s to 720p, 9 above, or your Stream Bitrate (`stream_connection.rs, congestion.rs, transport_cc.rs`)
- **Stream server**: UDP, relays only

### On air

- **Pause**: A still picture instead, yours or a plain card. The stream’s sound stops too, unless you keep it (`call/on_air.rs, stream_worker/showing.rs`)
- **Zoom for viewers**: The part they see, up to 4 times larger, cut before Scale (`call/stage/aim.rs, stream_worker/showing.rs`)
- **Draw**: Only you draw. Laid into the picture, so any client shows it. Fades after 5 s, or stays. Never under a pause or a blur (`call/stage/draw.rs, stream_worker/over.rs`)
- **Whiteboard**: Only you draw. 2560 by 1440, drawn in the worker, 50 pages at most, saved as a picture if you want (`call/board.rs, stream_worker/board.rs, ink.rs`)
- **Share something else**: The stream goes on. Once the new source takes over, nothing of the old one leaves (`stream_worker/sink.rs`)

### On the stream

- **Hide parts**: Up to 8 boxes, blurred for everyone, in the preview and clips too. They stay until removed (`call/stage/areas.rs, stream_worker/areas.rs`)
- **Your camera**: Off by default. In a corner of the stream while it films. Never turned on by this (`stream_camera.rs, stream_worker/inset.rs`)
- **PC locked**: Off by default, Windows. Pauses with the PC and goes on after (`call/on_air.rs`)
- **Title and note**: Written in Go Live’s window. Posted in the call’s chat only on a click (`call/stream_words.rs`)
- **Mark a moment**: Kept with its time on the Clips page, with a clip if clips are on (`call/moments.rs`)

### Its sound

- **Sound**: One app, or all but Discord clients. A shared window: its own app (Windows) (`stream_audio.rs`)
- **BACKCORD’s own media**: Videos and voice messages you play join in. The call never does (`stream_media.rs`)
- **Opus encoder**: Stereo, 64 kbit/s (`stream_audio.rs`)
- **DAVE and server**: Same connection as the picture
- **Encoder trial**: Two seconds of a test picture in a worker of its own, nothing sent (`stream_worker/rehearse.rs`)
- **What limits it**: Processor, graphics card, connection or a viewer. Off by default (`stream_limit.rs`)

### Watch

- **Display**: Grid, large, side by side, corner, popped out, full screen (`call/stage, call/stage/side.rs, call/corner.rs, call/popout.rs`)
- **Enhance**: Off by default, per viewing. RIFE v4.6 frames, FSR 1.0 or ArtCNN upscaling (`smooth, upscale`)
- **Shared frames**: Triple buffer in a mapped file (`frames.rs`)
- **Decoder**: dav1d, FFmpeg, libvpx. On Windows the GPU for H264, H265 and AV1, once it passed a check in a worker. AV1 goes there only from 1280 by 720 up (`decode.rs, decode/gpu_av1.rs, native/av1_card.c, native/av1.c, native/hevc.c`)
- **Even pace**: Held 80 ms, then shown at the pace they were filmed (`stream_worker/playout.rs`)
- **Decryption**: DAVE, on whole frames (`dave.rs`)
- **Assembly**: Transport opened, order, NACK, whole frames (`stream_connection.rs, rtp.rs`)
- **Receive**: Its own voice connection. Four streams at most, a fifth replaces the oldest (`stream_connection.rs`)
- **Stream server**: UDP, relays only

### Several videos

- **Side by side**: Two streams or more in a row. A bar between two gives one more room, a double click makes them equal (`call/stage/side.rs`)
- **Volume**: Each person’s stream keeps its own (`layout/voice.rs`)
- **Popped out**: Windows: opens where the last was, at its size, on its monitor. One place for each kind (`video_windows.rs`)
- **Other monitor**: Windows: a button moves it to the next one (`video_windows.rs`)
- **Freeze Picture**: Only for you. The sound goes on, and Back to Live is at once (`stream_worker/playout.rs`)
- **Save Screenshot**: What the stream shows, at its own size, also with clips off (`backcord-core/src/clips.rs`)

### Full screen

- **Ask**: Button, double click or Escape: a tile, the call or a popped-out video (`call/flight.rs, call/stage`)
- **Keep**: The window’s last drawing and the tile’s place at that instant are kept. Videos stay at the size they had (`backcord-iced-kit/src/widgets/flight.rs`)
- **Take the screen**: Only if the window’s size changes. Windows: a still picture hides the jump, then fades out in 160 ms (`src/full_screen.rs`)
- **Grow**: From the tile’s place over the whole screen in 260 ms, the rest to black (`backcord-iced-kit/src/widgets/flight.rs`)
- **Settle**: Videos are asked for at the new size (`call/flight.rs`)
- **Back**: Shrinks to its place, the rest returns in 140 ms. Turned midway, it goes back from there (`call/flight.rs`)

### Clips

- **Keep**: Off by default. The last 30 s, 1, 2, 3 or 5 min of a stream (`clips.rs`)
- **Save**: A keybind or the call’s button, by hand or also on its own (`backcord-iced/src/clips.rs, discord_voice.rs`)
- **Write**: MP4, your own voice on a second track if allowed, never the others (`clips/mp4.rs, clips/voice.rs`)
- **Gallery**: Clips and PNG screenshots in one folder (`settings/pages/clips.rs`)
- **Edit**: Trim, crop, text, picture, saved as a new file (`settings/pages/clip_editor.rs`)

### Overlay

- **Own window**: Off by default. See-through, nothing injected in the game (`overlay.rs`)
- **On top**: Windows: raised every second and when the app in front changes (`overlay_window.rs`)
- **Pass through**: The pointer goes to the game while it’s locked (`overlay.rs`)
- **Hidden**: Out of Alt+Tab, the taskbar and captures (Windows) (`overlay_window.rs, src/desktop.rs`)
- **Limit**: Borderless or windowed games, not exclusive full screen (`overlay_window.rs`)

## 8. Lifecycles

What happens, in order.


### Start

- **Claim folder**: A second start hands over its link and ends, unless Advanced allows more
- **Read settings**: layout.json, read once for the whole start. With Settings sync on, the shared folder first, 1.5 s at most (`layout/disk.rs`)
- **Start GPU**: On Windows, driver and device early on a thread of their own. Shaders are made side by side. Not when starting in the tray
- **Read cache**: Token first, then the sealed account and chats, beside the window
- **Connect**: Held until proxy, DNS and firewall are set, or VLESS Tunnel is open (`backcord-discord/src/net.rs`)
- **Open window**: Or stay in the tray without one

### Update

- **Look**: GitHub at start and every 6 hours, if allowed
- **Press**: Update and restart. Nothing is downloaded before it
- **Verify sums**: minisign signature of SHA256SUMS.txt
- **Download**: Portable: from 1.9.9 the smaller .update file. Missing, wrong or not unpacking: the ZIP. Each checked against its SHA-256 (`update/packed.rs`)
- **Try it**: The new program runs its start-up check, 60 s at most. Not for the installer (`update/install.rs`)
- **Swap**: After any call ends. Portable: program swapped. Installed: the installer runs. If it won’t start, the old one is put back
- **Restart**: By itself. BACKCORD can go back one version (`update/go_back.rs`)

### Update that fails

- **Keep**: Off by default. The program that ran stays beside the new one, its SHA-256 noted (`src/update/trial.rs`)
- **Trial**: A start counts as good after 3 min with its window drawn, or when closed as usual (`src/update/trial.rs`)
- **Go back**: After 3 failed starts in a row, the next one puts the old program back, if its sum matches (`src/update/trial.rs, update/install.rs`)
- **Only once**: That version isn’t offered again. A newer one is (`src/update/trial.rs`)

### Settings sync

- **Choose**: Off by default. A folder that a cloud disk, Syncthing or a USB stick carries (`settings/backup/shared.rs`)
- **Write**: One file for each PC. What suits one PC only stays out (`settings/backup/shared.rs`)
- **Read**: At start and close, on Sync now, and as its page shows. Nothing watches the folder (`settings/backup/shared.rs`)
- **Both changed**: Each PC keeps its own, and the page asks which to use (`settings/backup/shared.rs`)

### Call dropped

- **Resume**: The connection’s own tries
- **Wait**: 5 s for a new server, 60 s if the gateway is away
- **Return**: To the server it had
- **Ask again**: When it refuses, stays silent or the call moved. After 8 s, then longer, 60 s at most
- **After a sleep**: Apart from the rest: joined again, always muted, camera and share off, with a notice

### Call moved or ended

- **Moved by a moderator**: The call and what you see follow. A live share ends, with a notice (`discord_voice.rs`)
- **Mute on the way**: Said again only if it changed, never for a channel you were moved out of (`service/voice_join.rs`)
- **Disconnected by a moderator**: Ends at once. Anti-Disconnect, off by default, joins again
- **Joined on another client**: That one takes the call, this one ends
- **Left on purpose**: Never joined again by itself

### GPU lost

- **Stop drawing**: The process and the call go on
- **Close windows**: 1 s after, so the driver lets go of the card
- **Look for a card**: For up to a minute, on Windows
- **Reopen**: The main window as it was, pop-outs at their size, the first one centred
- **Fall back**: Restarts on the CPU and joins the call again, muted as it was. Also after 3 losses in 5 minutes

### App Lock

- **Trigger**: Off by default. Start, 5 min idle, Lock Now, Windows lock or sleep. “Never” keeps start and Lock Now
- **Cover**: Only the lock and the title bar buttons are drawn. Its chat and account windows shut too
- **Stop devices**: Recording, mic test, camera preview
- **Refuse**: Most keybinds. The call goes on: mute, deafen and leave still work. Links wait, notifications only show the lock
- **Unlock**: Hash compared in constant time. 4 wrong tries free, then 15 s, doubling to 15 min

### Slash command

- **Type /**: The room’s commands are asked for once and kept. A thread beside has its own list, command and files (`application/commands.rs, thread.rs`)
- **List**: 5 frequent first, then by app with a rail of icons, built-in last (`application/slash.rs`)
- **Pick**: Name and options become pills in the composer’s own line (`backcord-iced-kit/src/field/inline.rs`)
- **Fill in**: Tab goes to the next. An app is asked for choices only where it offers them (`application/slash.rs`)
- **Enter**: Checked here: a wrong or missing option says so. Then sent once, with its files (`application/slash.rs`)
- **Answer**: From the gateway, matched by its nonce. Nothing is sent again by itself (`discord_text/interactions.rs`)

### Stage

- **Join**: The page opens. You are in the audience, microphone closed (`call/stage_channel.rs`)
- **Page**: Topic bar, speakers’ tiles, then the audience, raised hands first (`call/stage_channel.rs`)
- **Ask**: Request to Speak. Moderators see the list, invite or dismiss (`application/stage.rs`)
- **Invitation**: Raises an alert, gone once answered. Accept or Decline, on the page or in the dock (`call/dock.rs`)
- **Speak**: Muted until you unmute. Camera and share end when you go back to the audience (`discord_voice.rs`)
- **Moderators**: Start Stage, Edit Topic, End Stage, each in a dialog. From 15 min before, Start Stage offers the event due, and End Stage ends it (`server_dialogs/stage.rs`)

### Move a group

- **Pick**: Ctrl+click people of one server, Shift+click a range, or Pick everyone here. Any number (`picks.rs`)
- **Drag**: The group is fixed as the drag starts, and stays picked until it has moved (`arrange.rs`)
- **Drop**: Each is found where they are now. Who may not go is named (`application/picks.rs`)
- **Send**: 4 at once, then as many as Discord lets go, up to 16. Moves wait only for other moves, the other bulk jobs wait for each other (`discord_text/paced.rs, limits.rs`)
- **Finish or Stop**: A banner after 1 s, with the time left. Stop drops what isn’t sent yet. A notice names what failed (`unsent.rs, application/paced.rs`)

### Try another BACKCORD

- **Pick**: A program on this PC. It must look like BACKCORD, and nothing of it runs yet (`updates/other.rs`)
- **Ask**: Says that nobody knows who made it. Then its version and start-up check, 60 s at most (`updates/other.rs, src/other_program.rs`)
- **Copy settings**: Only the settings. Messages and drafts are shared (`settings/backup/copies.rs`)
- **Start**: Same file by its SHA-256, or it doesn’t start. This one ends first (`src/other_program.rs`)
- **Come back**: One press there. If it can’t start, this one opens again (`updates/other.rs`)

### Panel in its own window

- **Open**: Members, Search or Profile, from its icon or its menu (`panel_windows.rs`)
- **Draw**: A second window of the same process, from the same state. Moves in it redraw only it (`panel_windows.rs`)
- **Hide**: App Lock closes it and opens it again. Stream Proof covers it as the main window (`panel_windows.rs, stream_proof.rs`)

### Minimize, maximize, back

- **Ask**: The title bar’s buttons, the taskbar or its menu (`window_bar.rs, src/window_minimize.rs`)
- **Animate**: Windows’ own animation. Off for the whole PC, it’s on for this one call, unless Reduce motion is on (`src/window_minimize.rs`)
- **Show**: The last frame stays until the next: at the same size the surface isn’t made again

### Unused parts

- **Look**: Every 5 minutes while BACKCORD is in use, then no more (`sleep_parts.rs`)
- **Let go**: After 10 minutes unused: emoji pictures, styled names, previews off screen. Avatars only once nobody uses BACKCORD (`sleep_parts.rs`)
- **Back**: From disk or drawn again. Drafts, calls and open chats stay (`sleep_parts.rs`)

### Slow frames

- **Turn on**: Off by default. Note slow frames for a week, in Performance (`settings/pages/slow_frames_page.rs`)
- **Count**: Frames drawn while something moves, late ones, and work of 100 ms to 2 s (`perf.rs, backcord-core/src/slow_frames.rs`)
- **Cause**: For those over 33 ms: the longest part of the frame. The program’s own words only (`backcord-core/src/slow_frames.rs`)
- **Write**: By a thread, 10 min apart at least, and as BACKCORD ends. The last 7 days, 20 causes a day (`backcord-core/src/slow_frames.rs`)
- **Show**: There, to copy or delete. Its sums join a problem report while it’s on (`settings/pages/slow_frames_page.rs`)

### Window stuck

- **Watch**: The window’s thread says each step it takes (`hangs.rs, backcord-core/src/hang_watch.rs`)
- **Note**: Stuck for 2 s: a file is written while it still is (`backcord-core/src/hang_watch.rs`)
- **Show**: Under Memory in Performance, with Copy report. Sent nowhere (`settings/pages/usage.rs`)

## 9. Protection

What stands between you and the rest.


| Feature | What it does |
|---|---|
| App Lock | Off by default. Password over the window, its chat and account windows. Command line and headless refuse. Alert History and the taskbar’s count hidden too |
| Stream Proof | Hides messages while on, or by itself while live, in every BACKCORD window. Can also block capture (Windows, off by default) |
| Hidden parts of a stream | Blurred before the preview, the clips and the encoder. If one can’t be laid on, that picture isn’t sent |
| Advanced protection | Unsafe links, suspicious files, device switches. Unknown embeds if turned on |
| Proxy, VLESS Tunnel | Off by default. If it fails, nothing connects. Calls’ sound and video still go direct unless Voice Relay is on |
| Worker confinement | Memory limits. On Windows, previews and message videos can’t write to your files |
| Plugin permissions | Each custom Luau plugin declares what it may do. Asking for more later turns it off |
| DAVE checks | Malformed groups refused, alarm when encryption stops |
| Safe Mode | Plugins and themes off, also after 3 failed starts |
| Shared themes | A code is read to 16 KB, 64 KB unpacked. No path or picture in it is taken |
| Another program | Try another BACKCORD runs nothing before your yes, and only the very file it looked at |
| Going back by itself | Only the program that ran on this PC, checked by its SHA-256, and never below the lowest safe version |
| Near misses | What deletes, leaves or bans is never pressed by a click beside it |
| Wrong passwords | App Lock: 4 free, then 15 s doubling to 15 min, kept across restarts |
| Request firewall and log | Off by default. In Advanced protection |
| Hide My Eyes | Off by default. With no face found, the whole camera picture is covered |
| Services & Privacy | Lists each outside service, what it is sent and its switch |
| Problem report | Made when you ask, cleaned, shown first, sent nowhere |
| What Discord changed | Unknown events, missing fields, new refusals. Technical names and types only, never a value. Asks Discord nothing |
| Secrets in settings | Sealed. Never written plain while the credential store hasn’t answered |

## 10. Platforms

Same code, different system parts.


| Part | Windows | Linux |
|---|---|---|
| Sound | WASAPI | PulseAudio, PipeWire’s server |
| Graphics | Direct3D 12 | Vulkan, or OpenGL |
| GPU encoder | NVENC, AMF | NVENC, VA-API |
| GPU video decoding | H264, H265, AV1 by Direct3D 11 | No, the processor |
| Screen choice | BACKCORD’s own menu | Portal on Wayland, menu on X11 |
| Login | Credential Manager | Secret Service |
| Worker limits | Memory, low integrity | Preview memory only |
| Lock on sleep, battery | Yes | No |
| Packages | Installer, portable ZIP | AppImage, Arch, Nix |

## 11. Networks

Discord ships. Matrix is built only when asked for.


|  | Discord | Matrix (feature flag) |
|---|---|---|
| Library | backcord-discord | matrix-sdk |
| Live events | Gateway | Sync service |
| History | Encrypted cache files | Encrypted SQLite |
| Calls | Own voice connection | LiveKit |
| Encryption | DAVE in calls, not on Stages | End to end, device trust |
| In releases | Yes | Only as a separate preview |

## 12. Settings

39 pages for the app and the account, 25 sections for a server, 4 for a channel.


### App and account

- Account Info
- Password & Security
- Account Status
- Devices
- Family Center
- Nitro
- Subscriptions
- Billing
- Voice & Video
- Chat
- Notifications
- Streamer Mode
- Accessibility
- Blocked accounts
- Advanced
- Security
- Themes
- Performance
- Services & Privacy
- What Discord changed
- Registered Games
- Content & Social
- Data & Privacy
- Activity Privacy
- Clips
- Game Overlay
- Keybinds
- Language
- Updates
- Help
- Plugins
- Tools
- Backy Scanner
- Backy Presence Lab
- Backy Send Trail
- Stalking
- Connections
- Server Boost
- Gift Inventory

### Server

- Server Profile
- Server Tag
- Engagement
- Boost Perks
- Emoji
- Stickers
- Members
- Roles
- Invites
- Access
- Safety Setup
- AutoMod
- Audit Log
- Bans
- Integrations
- Soundboard
- Member Applications
- Community Overview
- Onboarding
- Welcome Screen
- Server Template
- Official Messages
- Server Insights
- Moderator Board
- Server Backup

### Channel

- Overview
- Permissions
- Invites
- Integrations

## 13. Feature flows

What a feature does, in order. Boxes without an arrow stand alone.


### Move People

- **Open**: From a voice channel’s menu or the picked people’s, for who may move members (`crowd.rs`)
- **Choose**: Everyone with a role, teams by chance, 25 at most, places saved before, or a plan of them step by step (`application/crowd.rs`)
- **See**: Who goes where, before anything moves. A click leaves someone out. Preview Group Moves, off by default, asks this for every group (`crowd.rs`)
- **Move**: As a dragged group does (`picks.rs, discord_text/paced.rs`)
- **Bring back**: If asked: all to one channel after 5 to 120 min. A banner counts down. More than a minute late, it asks first (`application/crowd.rs`)

### Undo a mod action

- **Note**: Off by default. What this account did to members or channels’ permissions, once Discord took it (`application/mod_undo.rs`)
- **Offer**: A bar for 10 s, then the server’s menu for the last one. 20 kept, in memory (`mod_undo.rs`)
- **Look again**: Someone changed since is left as they are, and the notice says why (`application/mod_undo.rs`)
- **Put back**: At the pace of bulk jobs. Not a kick, a prune or a disconnect (`discord_text/paced.rs`)

### Roles and rights

- **Who loses what**: Before a role is saved, deleted or taken: who loses or gains each permission, and which channels (`role_check.rs, server_settings/roles/check.rs`)
- **Ask**: Discord is asked only on the click. 100 holders at most (`role_check.rs`)
- **Copy to Other Channels**: Pick channels; each says first what would change (`channel_settings/copy.rs, channel_settings/copy_rights.rs`)
- **Send**: One request a channel, none where nothing changes. Stop at any time (`discord_text/paced.rs`)

### Role lists

- **Members from a list**: Up to 200 ids or names pasted. It shows who they are, then gives or takes the role (`many_members.rs, server_settings/roles/many.rs`)
- **Send**: One member at a time. Stop at any time. Who was refused is named, with why (`discord_text/paced.rs`)
- **Compare Roles**: Two roles side by side: what differs first, then what is the same (`role_compare.rs, server_settings/roles/compare.rs`)
- **Power and unused**: Roles that can do a lot, roles nobody uses. Only lists, and says what it can’t know (`role_report.rs, server_settings/roles/report.rs`)

### Moderator Board

- **Ask**: Audit log and newest members, one request at a time (`application/server_settings/mod_board.rs`)
- **Live**: Joins, leaves and actions come on top by themselves. Leaves only while BACKCORD ran (`application/server_watch.rs`)
- **Show**: One list, newest first, or one kind. Nothing is done from here (`server_settings/mod_board.rs`)
- **Join Rush Warning**: Off by default. One quiet line when many join within a minute (`application/server_watch.rs`)

### Server Backup

- **Read**: The server, then its channels: two requests (`discord_text/server_backup.rs`)
- **Save**: To a file you choose. The older one stays whole if it can’t be written (`backcord-discord/src/server_backup.rs`)
- **Compare**: What was added, removed, moved or changed since. Another server’s file is refused (`backcord-discord/src/server_backup.rs`)
- **No restore**: Nothing is ever sent to Discord (`server_settings/backup.rs`)

### Channel tools

- **Channel Templates**: Off by default. One channel a line, kept on this PC, or copied from the server (`channel_templates.rs`)
- **Preview**: What would be made, and what goes over the server’s limits (`application/room_template.rs`)
- **Create**: 500 to 750 ms apart, a category before its own. Without permissions (`discord_text/room_template.rs`)
- **Channel Health**: Off by default. Quiet text channels, and when each voice channel was last seen in use. Asks Discord nothing (`channel_health.rs`)

### Alert

- **Message**: Muted conversations and words stay quiet. Mentions still come, unless chosen otherwise (`backcord-discord/src/quiet_topics.rs, service/tracker/notifying.rs`)
- **Break**: Off by default. 15, 25 or 50 min of silence, then one alert with the count. Calls and reminders pass (`alert_extras.rs`)
- **Group**: Off by default. Chosen servers tell once each 15 min. Mentions come at once (`alert_extras.rs`)
- **History**: Off by default. Notes it, also when kept quiet (`backcord-core/src/alert_history.rs`)
- **Tell**: Toast, sound, badge. The sound of a word, a person, a channel or a server first (`notify.rs, sound_extras.rs`)

### To do in the Inbox

- **Lists**: Today, Read Later, tasks, drafts and Waiting for You. Each off by default (`inbox_to_do.rs, inbox_to_do/today.rs`)
- **Add**: From a chat’s or a message’s menu, or typed (`application/to_do.rs`)
- **Keep**: On this PC, encrypted. Discord hears nothing (`cache/to_do.rs`)
- **Continue**: The chat opens at the message you had reached (`inbox_to_do.rs`)

### Saved reply with blanks

- **/name**: Off by default. The text goes in the composer, its first blank selected (`saved_replies.rs`)
- **Fill in**: Tab goes to the next. Date, time, server, channel and names fill themselves (`backcord-core/src/saved_replies.rs`)
- **Enter**: With a blank left it selects that one and sends nothing (`saved_replies.rs`)

### My channel order

- **Arrange**: Off by default. From the server’s menu: channels and categories dragged on springs (`sidebar/own_order.rs`)
- **Keep**: Ids only, in layout.json. Never sent to Discord (`own_order.rs`)
- **Meanwhile**: Rights, mutes and categories stay the server’s. Real moves wait until its order is back (`arrange.rs`)
- **Go back**: One click shows the server’s order again (`own_order.rs`)

### Theme

- **From a picture**: Up to 5 of its colours make a whole theme, each text moved until it reads (`theme/from_picture.rs, settings/theme_reads.rs`)
- **Share**: A code, or a picture with a QR code. No background or pictures in it (`theme/share.rs, settings/share_theme.rs`)
- **Try**: Read within limits, then shown in the editor. Kept only by Save (`settings/share_theme.rs`)
- **Theme here**: A server’s own colours and icons while you are in it. Wallpaper here gives it a picture, a GIF or a video (`server_themes.rs, server_wallpapers.rs`)

### Command palette

- **Open**: Ctrl+Shift+K, or a keybind of yours from any app (`palette.rs`)
- **Find**: Actions, menus of the open chat, settings, plugins, themes, accounts (`palette.rs, settings/search.rs`)
- **Run**: A switch flips at once, the rest opens in its place. What deletes or leaves asks first (`palette.rs`)

### Writing helpers

- **Split a long message**: The counter opens the text by lines. Drag where each message ends (`split_cuts.rs, backcord-core/src/split.rs`)
- **Paste Tables**: Off by default. Cells become a code block or a Markdown table (`table_paste.rs`)
- **Answer Tray**: Off by default. Up to 20 messages, one answer each, sent as one. The quotes notify nobody (`answer_tray.rs`)
- **Picture**: Size and format before it goes. Draw and Reply marks a chat’s picture and answers with it (`modify_attachment.rs, clips/shrink.rs, image_markup.rs`)

### Reading helpers

- **Channel Peek**: Off by default. Alt over a channel shows its last 15 messages. Nothing is marked read (`ways_around.rs`)
- **Reply Chain**: Off by default. The whole chain in order beside the chat. Missing ones asked one by one, 50 at most (`reply_chain.rs, application/reply_chain.rs`)
- **Page beside the chat**: Off by default. A link read in a panel. Nothing loads before the click (`web_extras.rs, page_preview.rs`)
- **Save messages**: Those picked with Ctrl, as a picture or a PDF. Drawn on this PC (`message_page.rs, page_pdf.rs`)
- **Vim Keys, Mouse Gestures**: Off by default. Letters or right-button strokes to move (`timeline/vim.rs, ways_around.rs`)

### Look

- **Reading mode**: F9. Only the conversation, 1.3 times larger. Off again at each start (`reading.rs`)
- **Dim Around the Chat**: Off by default. What the pointer is over lights up again (`backcord-iced-kit/src/widgets/aside.rs`)
- **Seasonal looks**: Off by default. Snow, petals, fireflies and more on the days you choose (`seasons.rs`)
- **Follow the music**: Off by default. Animated Background moves with sound BACKCORD plays or streams. Never a microphone (`music_level.rs, shader_background.rs`)
- **Shapes and themes**: Compact, normal or airy in a click. A folder of themes shown as small windows (`settings/shape_presets.rs, settings/theme_gallery.rs`)

### Shop pictures

- **In view**: Still pictures first, then what moves, then a screen away (`application/shop.rs`)
- **Turns**: 4 of the 8 downloads are kept for stills on screen (`backcord-core/src/discord.rs`)
- **Ahead**: The next 48 stills go to the disk, not the whole catalog (`application/shop.rs`)
- **Late**: After 4 s: asked once more, and a picture of what’s inside stands in (`backcord-iced/src/shop.rs`)

### Boost ends

- **Know**: Each Boost says if it renews or ends, and from when it can move (`boosts_page.rs, inventory.rs`)
- **Warn**: 7 days and 1 day before one ends, once each. On by default (`boost_ends.rs`)

## 14. Code map

Packages of the workspace with their largest modules, in lines of Rust, tests included.


### backcord

23,640 lines 43 files

- update 5,267
- keybinds 2,554
- desktop 1,502
- main 1,332
- notify 1,158
- tray 958
- instance 809
- paste 794
- protocol 728
- full_screen 666
- web_video 637
- flicker 596
- autostart 541
- window_place 400
- crash 385
- drop 384
- taskbar_badge 381
- other_program 377

### backcord-iced

483,922 lines 742 files

- tests 88,939
- settings 73,829
- call 25,237
- server_settings 23,701
- profile 15,730
- app 9,197
- sidebar 7,660
- server_dialogs 7,526
- message 6,953
- timeline 5,812
- pictures 5,651
- backy 5,501
- picker 5,438
- layout 4,737
- smooth 4,607
- upscale 3,532
- markdown 3,529
- signin 3,456

### backcord-iced-kit

51,074 lines 78 files

- widgets 28,794
- field 3,872
- icons 2,477
- controls 2,040
- piece 1,729
- i18n 1,508
- form 1,498
- fonts 1,344
- tile 1,282
- elide 1,069
- sheet 597
- reorder 559
- popover 488
- tag_badges 402
- theme 395
- style 339
- field_markdown 323
- bidi 322

### backcord-core

366,235 lines 587 files

- application 150,676
- discord_text 43,201
- chat 15,209
- stream_worker 9,488
- discord_voice 5,644
- matrix_chat 5,333
- discord_audio 5,078
- discord 4,494
- audio_io 4,480
- decode 4,407
- clips 4,185
- plugins 2,962
- theme 2,913
- emoji 2,865
- voice 2,195
- video_player 2,160
- stalking 2,025
- matrix_voice 1,939

### backcord-discord

158,924 lines 263 files

- service 33,435
- cache 13,005
- api 9,013
- message 7,007
- ready 3,915
- call_connection 2,959
- gateway 2,914
- rtp 2,902
- rpc 2,754
- game_detection 2,670
- stream_connection 2,168
- net 2,014
- spotify 1,620
- settings 1,594
- call_video 1,561
- alt_viewer 1,550
- voice_connection 1,545
- changes 1,544

### Vendored and native

- iced_wgpu, iced_tiny_skia
- iced_winit, iced_runtime, iced_futures
- cosmic-text, cryoglyph
- webrtc-sys, matrix-rtc-livekit
- davey (DAVE)
- deep_filter (DeepFilterNet)
- nnnoiseless (RNNoise)
- tungstenite (WebSocket)
- x264, FFmpeg (C source): H265, and AV1 on the GPU
- twemoji (pictures)

### Checks before a release

- Formatting, links in the docs
- Clippy with warnings denied
- Known faults in the libraries
- 7,758 tests in the workspace
- 229 tests against a fake Discord
- Windows build made on Linux with Nix
- Smoke test of the Linux build, without a window
- Rust 1.97.1 everywhere, pinned in rust-toolchain.toml
- Signed sums on GitHub

## 15. Window areas

The places a person sees, by where they are.


### Frame

- Title bar
- Tabs
- Server bar
- Sidebar
- Account card
- Voice dock
- Call Summary card
- Quest bar
- Dynamic Island
- Notices
- Workspaces
- Quiet chats folder
- Undo bar
- Tunnel banner

### Conversation

- Header
- Timeline
- Message
- Composer
- Typing line
- Emoji, GIF and sticker picker
- Commands and suggestions
- App Launcher
- Threads
- Forums
- Polls
- Member list
- Side by Side
- Pin for Me
- Commands beside
- Reply Chain
- Page beside the chat
- Channel Peek
- Answer Tray
- Profile panel

### Finding

- Quick switcher
- Command palette
- Search
- Inbox
- Mentions
- Bookmarks
- Bookmark Folders
- To do
- Today
- Alert History
- All Events
- What did I miss
- Reminders

### People

- Friends
- Message requests
- Active Now
- Profile card
- Full profile
- Right-click menus
- Report
- Permissions Viewer
- Birthdays
- Move People

### Calls

- Call tiles
- Full screen
- Stage channel
- Theatre
- Corner picture
- Popped-out videos
- Streams side by side
- Whiteboard
- Drawing on the stream
- Hidden parts of the stream
- Call details
- Camera preview
- Soundboard
- Activities

### Discover

- Quests
- Shop
- App Directory
- Explore servers
- Browse channels
- Boosts page
- Events

### Viewers

- Picture viewer
- File viewer
- Channel Gallery
- Media Wall
- Icon viewer
- Message log
- Changes and comparison
- Messages as a picture or PDF

### Other windows

- Pop Out Chat
- Account window
- Picture in Picture
- Game overlay
- Captcha (Windows)
- Activity (Windows)
- Web video (Windows)

### Tools

- Settings
- Server settings
- Channel settings
- DevTools
- Mod View
- Moderator Board
- Server Backup
- Compare Roles
- Channel Health
- Channel Templates
- Theme maker
- Theme folder
- Sound maker
- What Discord changed
- Memory
- Slow frames
- Floating notes
- App Lock screen
- Sign-in
- Export Chat
- Loquendo panel

## 16. Working on it

Where a change goes, in order, and the commands that check it. Docs change in the same commit.


### Discord feature

- **Request**: Wrapped by a method on Discord (`backcord-discord/src/api.rs, service.rs`)
- **State**: A Snapshot field, filled from gateway events (`service.rs, service/tracker.rs`)
- **Fake**: Route and event in Discord’s shape, and its test (`testing/fake_discord.ts, tests/fake_server`)
- **Command**: A DiscordCommand and its Event (`chat.rs, discord_text/commands.rs`)
- **Application**: Action, AppState, handling, test (`application.rs, application/tests`)
- **Window**: Event, update, view, test (`backcord-iced/src/tests`)
- **Docs**: Area page and status table (`docs/discord/README.md`)

### Screen

- **Module**: State, Event, open, update, escape, view
- **Message**: One variant, one arm, and its glue (`app/message.rs, app/mod.rs, app/screens.rs`)
- **Slot**: A field of Window and a ctx::Screen. On the App if the core opens it (`app/window.rs, slot.rs, ctx.rs`)
- **Layer**: A line in LAYERS and in the view’s stack (`app/layers.rs, app/view.rs`)
- **Look**: Theme colours, style helpers, named sizes (`backcord-iced-kit/src/style.rs`)
- **Labels**: tr, t or tf, English and Italian. Also the form for exactly one, and the name a screen reader says (`i18n.tsv, i18n.one.tsv, tests/labels.rs`)
- **Test**: Opened and clicked through App::update. Key screens and a frame’s cost have tests too (`tests/key_screens.rs, tests/frame_guard.rs`)

### Built-in plugin

- **List**: A line in plugin_batches!, or a plugin in the batch it fits (`plugin_batches.rs`)
- **Page**: Its name, words, switch and dialog (`settings/pages, settings/pages/batches.rs`)
- **Work**: The batch’s module: Event, update, view (`docs/client/plugins.md`)
- **Labels**: English and Italian; search finds it by both (`i18n.tsv`)
- **Test**: Starts off unless its is_on says so. On, off, kept after a restart (`tests/plugin_audit.rs`)
- **Backup**: Whether its settings go in a copy (`settings/backup/rules.rs`)
- **List of features**: A row in docs/FUNZIONI.md, then its picture (`tests/feature_list.rs, scripts/feature-pictures.py`)

### Setting

- **Key**: A field with its default (`layout.rs`)
- **Place**: Found by the test that visits every setting (`tests/every_setting.rs`)
- **Backup**: Copied, or left out with a reason (`settings/backup/every_setting.rs`)
- **Old name**: Settings files of earlier versions still open (`layout/disk.rs, tests/old_layouts.rs`)

### Desktop part

- **Module**: One for each part of the system (`src/`)
- **Trait**: What the window may ask of it (`backcord-iced/src/desktop.rs`)
- **Hand over**: The binary gives it to the window (`src/desktop.rs`)
- **Check**: Compiled only in the Windows build. Its own tests run on Windows (`scripts/build-windows-tests, scripts/windows-tests.ps1`)

| Command | What it is for |
|---|---|
| nix develop path:./nix --command cargo build --profile fast | Everyday build |
| scripts/warm-worktree | Once in a new worktree, before the first build. Needs btrfs or alike |
| cargo test --profile fast -p backcord-core NAME | Tests of the part being changed, in the dev shell |
| scripts/test-fake-discord [FILTER] | Discord service against the fake, about 30 s in full |
| scripts/test-fake-discord hundred_times | A call and its streams cut a hundred times, about 4 minutes |
| scripts/check --fast | Format, links, small script tests, library faults, Clippy, tests, build, smoke test. --fake adds the Discord service’s |
| scripts/ui-session --help | See the app on a private display |
| cargo run --locked --profile fast -- --preview | The window with made-up content, no account |
| scripts/check-weight.ps1 | Whether a new Windows build is heavier or slower to start than the last accepted: memory, graphics memory, threads, first frame. About 16 minutes |
| scripts/weak-pc.ps1 -Exe BACKCORD.exe | How a Windows build does on four slow cores, with and without a graphics card. About 22 minutes |
| scripts/compare-clients.ps1 | BACKCORD beside another client, both already running, on Windows |
| scripts/weight-history.ps1 -Id PID -Build NAME | Each build’s weight, kept and compared with the one before |
| scripts/long-run.ps1 -Id PID | Whether a running BACKCORD grows, over 8 hours |
| scripts/practice-call [MINUTES] | A long made-up call over bad lines, with a report |
| scripts/windows-tests.ps1 | The tests only Windows compiles, one at a time |
| scripts/night-tests.ps1 | The same, unattended, with what changed since the last run. With -Weigh it checks a build’s weight too. It makes no scheduled task |
| scripts/translation-coverage | How much of each language is there |
| scripts/build-windows discord --no-installer | Windows ZIP, the smaller update file and sums, from Linux, in the shell ./nix#windows |

| Rule | Why |
|---|---|
| Discord runs only against the fake in tests | No real account is touched |
| Changes under vendor/iced_*, cosmic-text or cryoglyph come in few builds | They recompile the whole window |
| A view only reads state | It is rebuilt after every message |
| The window’s thread waits for no disk | A slow disk would stop the window. Start with threads::on_its_own |
| A reader of outside bytes gets a broken_data_ test | Damaged files must not end BACKCORD |
| Every allow gives a reason, every unsafe a SAFETY line | Clippy refuses the rest |
| No timer polls the network or redraws an idle window | Memory is a product goal |
| Docs describe how it works now | History belongs in the commit message |

## 17. Function index

786 functions.

- **Selecting many at once** (16): People in voice, Server members, Move everyone together, Messages, Clear all, Delete all DMs, Delete my messages in servers, Drag into voice, Move by role, Split into teams, Save who sits where, Voice room plans, Preview Group Moves, Bring everyone back in…, Reliable bulk actions, Selection that scrolls
- **Quests and Questify** (7): Auto-complete quests, Auto-enrol, Quests page, Captcha in a window, Questify, Claim rewards, Orbs balance
- **Plugins outside the rules** (60): Fake Nitro, Badge Spoofer, Local Decoration, Emulate Platforms, Auto Unmute, Anti-Disconnect, Anti Nickname Change, Anti Group Call, Auto-bump, Show Hidden Channels, No Push To Talk, Free Voice Activity, Soundboard Everywhere, Message Logger, Anti Antilog, Silent Typing, Fake Typing, Hidden Flags, Unlock Embeds, Virtual Camera, Silent Calls, Stream Bitrate, Custom Stream Preview, SoundPad, Bulk Actions, Auto ZIP, Split Large Files, Compress Large Files, Long Messages as Files, Split Long Messages, Stream Peek, Follow, Voice Watch, Name History, Send Queue, Auto Delete, Timed Messages, Custom Activity, Auto Voice Status, Status Cycler, Account Windows, Better God Mode, Permission Free Will, Fake Profile Themes, LarpCord, Context Larp, Silent Edit, No Onboarding, Fake Camera, Fake Connections, Local Fakes, Fake Messages, Giveaway Joiner, Bot Accounts, BadgeFarmer, Stream spectator, Summon Henchmen, Henchmen profiles, Random identity, Henchmen reactions
- **More plugins** (33): Rejoin Voice, Room mode, Clickable Roles, Permissions Viewer, Original Images, Reverse Image Search, Save All Attachments, ZIP Preview, Picture in Picture, Video on the other monitor, Panels in their own windows, Link Check, PDF Preview, Role Colors Everywhere, Quote as Image, Messages as a picture or PDF, Reveal Links, Voice Narrator, Voice Stats, External Upload, View Icons, Stream Proof, Message Link Previews, Play videos in messages, Relationship Notifier, Screen Share Alert, Local Nicknames, Mark user, New Channel Alerts, Video Download, Copy Anything, Typing Friends, Platform Indicators
- **Privacy and security** (45): Use a proxy, Invisible Characters, OpSec Autocorrect, Clean Delete, Suspicious Files, Scam Links, Encrypted Messages, Encrypted Archives, Private Bookmarks, Image Metadata, Anonymous File Names, Anon.li Drop, App Lock, Protected token, Desktop identity, Encrypted DNS, Links without tracking, Account and devices, Connections and authorized apps, Guided sign-in, Passkey sign-in, Password Protect, Invisible Chat, Login With QR, Metadata Scanner, timeAlog, Client Side Block, Impersonation Alert, Mass Mention Shield, Authenticator, Hide Personal Info, Startup Integrity Check, VLESS Tunnel, Secret Guard, Hardening, Request firewall, Camera and microphone, Safe links, Services & Privacy, Problem report, What Discord changed, HTTPS proxy for everything, Register a passkey, Recording, Age verification
- **Messages and chat** (29): Full chat, Text formatting, Message Preview, Voice messages, Voice message from a file, Export chat, Translation, Spellcheck, Bookmarks and reminders, Search on This PC, Search Inside Files, Pin for Me, Bookmark Folders, Today Page, Read later, Message Tasks, Drafts Page, Waiting for you, Saved searches, Recent mentions, Invite cards, Commands and apps, Quick switcher, Command palette, Show seconds, Code block colours, Markdown tables, Pop Out Chat, Side by Side
- **Voice, video and streams** (66): Voice and video calls, Streams on the graphics card, Sound of one app, Pause stream, Draw on the stream, Hide parts of the stream, Camera on the stream, Mark a Moment, Pause while the PC is locked, Zoom for viewers, Whiteboard, Stream a video file, Freeze a stream’s picture, Screenshot of a stream, Clips, Stage, Soundboard, Soundboard speakers, Studio microphone, Device order, Each microphone, its own noise settings, Hear the difference, Distorting voice notice, Other people’s voices, Fake mute and deafen, Global keybinds, Game Overlay, Mini call window, Activity, Spotify, Game detection, Stereo widener, Stream while muted, Who watches your stream, Streams Side by Side, Call Summary, Pause Everything Button, Bluetooth headset notice, Call Sleep Timer, Camera Image, Controller Navigation, Input Mode per Channel, Keep Awake in Calls, Muted microphone warning, Soundboard Log, Stream Deck, Taskbar Call Buttons, Voice Priority Ducking, Voice State Export, Speak with Loquendo, Keybinds by window and account, Follow Me, Anchor, Auto Claim, Recent Ban, Camera like Discord, Upscale, AI Upscale, AI Smoothness, Camera on the graphics card, Stream and camera alerts, Game, Film and Text, Try the encoder, Stream title and note, What limits the stream, Verify People
- **People and profiles** (45): Full profiles, Live roles, Edit Profile, Friends, Where someone is online, Multiple accounts, Always Expand Roles, Always Expand Profiles, Better Joined Date, Friendship Ranks, No Profile Themes, Mutual Group DMs, Relationship Indicators, User Notes, User Flags, Better Role Dot, Last Online, Show Connections, User PFP, Edit Users, Disguise, Friend Tags, Streaks, User Messages Pronouns, Message Listening Cover, Server Profiles Toolbox, Account Panel Server Profile, I Remember You, Better Image Editor, Unlocked Avatar Zoom, Birthdays, Fast PFP, Profile Sets, Custom User Colors, Timezones, New User Indicator, DM by User ID, Date Viewer, Saved Groups, Sort Friends by Date, Change HypeSquad, Local Roles, Profile Music, Wishlist and Board in order, Family Center, subscriptions and billing
- **Server management** (31): Server settings, View as role, Events and channels, Explore Italian servers, Bans and timeouts, Role to a list of people, Roles with a lot of power, Roles and channels nobody uses, Server Info, Boost Counts, Mutual Server Members, Icon Export, All Events, Invite Defaults, Pause Invites Forever, Server Copier, Punishment Commands, Better Ban Reasons, Undo Moderation Actions, Fast Delete Channels, Voice Chat Utilities, Staff Scanner, Share Ban Permission, Share Permissions, Safe exit from server settings, Server Insights, Moderator Board, Compare Roles, Server Backup, Join Rush Warning, Your plan
- **Look** (77): Themes, Default Discord themes, Color themes, Background, Moving backgrounds, Phoenix animations, Reduce motion, Animation speed, Speaking lights in profile colours, Flaming buttons, Neon icons and text, Avatar neon, Use the system title bar, Dynamic Island, Performance bar, Reading mode, Shapes and zoom, Spacing and corners in one click, Themes in a folder, Tray and notifications, Collapsible settings, Settings search, Help, First-start guide, Everything by keyboard, Color-blind mode, Easy-reading font, Bigger click areas, Rows for touch, Read new messages to a screen reader, Keyboard shortcuts, Storage, Smaller pictures on disk, Reset this page, Custom Folder Icons, Plain Folder Icon, Font Loader, Living Accent, Smooth Messages, Typing Settings, Panel Layout, Hide Chat Buttons, IRC Colors, macOS Buttons, Window Title, Loading Quotes, Quick Theme Switcher, Theme from a picture, Share theme, Auto Theme Switcher, Seasonal looks, Server themes, Server wallpapers, No Nitro Upsell, Chat Bubbles, Dim Around the Chat, High Contrast Focus, Nitro Client Themes, No Minimum Window Size, Settings Theme, Wallpaper Colours, Window Material, Zoom per Account, Free layout, Custom icons, Icon weight, 8-bit icons, Animated Background, Messenger Skin, Animated shop, Background that follows the music, Retro Discord, Terminal theme, Retro themes, Black Glass, Adjustable glass, Panel blur
- **Writing and sending** (51): Custom Commands, Drag attachments, Chat Buttons, Blanks in Saved Replies, Signature, Word Guard, Plus Reacts, Sed Edit, Message Burst, Repeat Message, Compose Mode, GIF Paste, Better Upload Button, Keep Picker Open, Favorite Emoji First, No Server Emojis, Quick Reply, Message Click Actions, Reply Ping Control, Silent Message Toggle, Text Replace, Scheduled Messages, Quick Delete, Send Timestamps, Embedded URLs, Quick Mention, Compact Compose, Auto Code Block, Paste Tables, Paste Size, Answer Tray, Auto-Spoiler Uploads, Colour Text, Confirm Mass Mentions, Custom Menu, Custom Quote, Double Send Guard, External Editor, Image Commands, Modify Attachment, Image Markup, Draw and Reply, Reply with Quote, Soften Messages, Sticker Preview, Text to Speech File, Undo Send, Upload Details, User Embeds, Wrong Channel Guard, Word Suggestions
- **Reading messages** (62): Show Me Your Name, Fold long code and quotes, Show Roles in Chat, Staff Tags, Block Keywords, No Edited Timestamp, Pin Icon, Word Count, Reply Timestamp, Tone Indicators, Rich Magnet Links, Song Link, Sort Reactions, Custom Quick Reactions, Show All Message Buttons, Export Message, Find Reply, Hide Messages, Last Active, Content Warning, URL Highlighter, Unindent, More Jumbo Emoji, Message Colors, Don't Round My Timestamps, ImageLink, Whitelisted Emojis, Auto Translate, Who Reacted, Show Badges in Chat, Dead Members, Reaction Tracker, Custom Timestamps, ANSI Colours, Better Backreading, Bridge Names, Channel Preview, Channel Peek, Collapse Repeated Messages, Conversation Summaries, Edit Messages Locally, Emoji Packs, Game Mentions, Greentext, Hidden Emoji, Hide Embed Links, Hide Unusable Expressions, Highlight Words, JSON Tree, LaTeX Preview, Mermaid Diagrams, Remember Reading Position, Reply from Search, Script Badge, Sticker Size, Twitch Emotes, Zalgo Filter, Page Preview, Page beside the chat, Italian dates, Super reactions, Replies to activities and Checkpoint
- **Servers, channels and lists** (33): Hide Server, Server Pinner, Unread Count Badge, Message Peek, User Voice Show, Mute All Servers, Channel Badges, Clean Channel Names, Cleaner Channel Groups, No Role Headers, Member Count, No Pending Count, Home Typing, Online Friends Count, Better Invites, Context Menu Select Fix, Freeze Presence, AutoMod Context, Channel Health, Channel Templates, Channel Statistics, Colour Labels, Workspaces, Server Hours, My Channel Order, Direct message folders, Boosts page, Quiet Chats Folder, Forum New First, Local Edits, Server Hub, Server Labels, Channel list where you left it
- **Notifications and alerts** (21): One Ping per DM, Message Notifier, Silence Users, Mute Topics, Bypass Do Not Disturb, Quiet Hours, Keyword Notify, Anti Ping, Voice Alerts, Anti Mod, Typing Alerts, No DM While Streaming, XSOverlay, Muted Badges, Place Sounds, Break Timer, Bundle Alerts, Alert History, Status Alerts, When Boosts end, Reply from notifications
- **Calls and streams** (33): Call Timer, Voice Channel Search, Friends in Voice, VC Panel Settings, Instant Screenshare, Force Mono, Solo Audio, Universal Volume, Stereo Guard, Ignore Calls, Entrance sound for a friend, Camera Sounds, Make a sound, Fake Mute Detector, Disable Cameras, Voice Double Click, Full Avatar Tiles, Click to Unmute, Voice Buttons, Random Voice, Mic Test Button, Record My Mic, Bigger Stream Preview, Network Diagnostic, Stream Crop, Unmirrored Camera, Double Call, Microphone VST Plugins, Quiet Call, Voice Relay, Hide My Eyes, Share to a Browser, Navigate to current call
- **Media and files** (40): Favorite Media, GIF Collections, Better GIF Picker, GIF Transfer, Save User GIFs, Office Preview, Copy File Contents, Voice Download, Fix File Extensions, Image Filename, No Mosaic, Hide Media, Sticker Blocker, Media content warning, Blur NSFW, Open in App, Channel Gallery, Media Wall, What did I miss, DeArrow, Audio Scope, GIF Converter, GIF Frame Viewer, GIF Provider, Image Colour Picker, Image Compare, Message Compare, Vim Keys, Reply Chain, Changed Words, Go to a date by typing it, Image Folder, Image Lens, Image Text (OCR), Invidious Embeds, More Image Formats, Music Previews, Save Tenor GIFs as GIFs, YouTube Ad Block, Image name
- **Status and rich presence** (20): Music Rich Presence, Media Status, Navidrome Rich Presence, SoundCloud Rich Presence, Rich Presence, RPC Editor, RPC Mirror, Better Activities, Spotify Activity Toggle, Steam Status Sync, Game Activity Toggle, Status while playing, Per-game settings, Status Presets, Modes, Custom Idle, No RPC, Copy Spotify Song, Spotify Lyrics Status, System Media Controls
- **Automations** (30): Auto React, Auto Reply, DM Away, Auto Language Block, Multi-Server Autoban, Voice Auto Ban, Rejoin Guard, Lock Group, Clan Switcher, Ask Me To Mute, Auto Disconnect, Auto Mute, Exit Sounds, Follow Majority, Status While Active, Anti Group, Hop On, Rotator Suite, Auto Jump to Message, Friends Remover, Relationship Pruner, Group Kicker, Purge Messages, Server Pruner, Import Tokens, Identity, Auto-Save Files, Channel Bridge, Gift Auto Redeem, Media only and Text only
- **Tools and integrations** (65): Webhook Send, Embed Builder, Calendar, Member Export, Backy Scanner, Backy Presence Lab, Backy Send Trail, Stalking, Message Fetch Timer, Message Statistics, Wellbeing, OBS Remote Control, Socket, Surveillance, Search Utility, Mouse Gestures, Recent DM Switcher, Floating Notes, View Raw, Decode Base64, Unit Converter, Search Selection, Plugin Stars, Plugins on by default, Plugins in the right pages, Plugins Shortcut, Safe Mode, Anime and Manga Search, Aurora RGB Lighting, Bot API Explorer, Bot Stats, Command-Line Actions, Confirm First, Discord Status, Import from Other Mods, MCP Server, Memory Ceiling, Regex Tester, Server Archive, Share Setup, Skip Confirmations, World Clock, Plugin Playground, Scriptable Mode, Headless Mode, IRC Bridge, Folder Mirror, Bot Manager, Developer Portal, Performance page, Startup report, Slow Frames, Data Saver, Battery mode, Nightly updates, Go back one version, Update that goes back by itself, Try another BACKCORD, Checking the copies, Settings sync, Picture cache on another disk, Portable BACKCORD, Plugins in their own pages, App Directory, In-app purchases
- **Fun plugins** (18): Fun Commands, More Commands, Auto Vaporwave, Sent From My Uname, Keyboard Sounds, Moyai, Sound Triggers, Animalese, Husk, Snowfall, Cursor Buddy, Ghosted, BUZZ!, Confetti, Trophies, Animated Messages, GIF Roulette, Idle Games
- **Your own plugins** (4): Luau plugins, Plugin from URL, Tight plugin permissions, New permissions to approve

## 18. Module index

730 modules, with their lines of Rust.


### backcord

| Module | Lines | What it is |
|---|---|---|
| [activity_window](../../src/activity_window.rs) | 346 | A Discord Activity's window on Windows (backcord-iced's call/activities.rs): WebView2, through wry, filling a window of its own that moves, resizes and closes as any other. |
| [autostart](../../src/autostart.rs) | 541 | Starting BACKCORD when the person signs in to their computer: a value in the registry's Run key on Windows, an XDG autostart entry on Linux. |
| [build_info](../../src/build_info.rs) | 220 | Which build of BACKCORD this is: its version, its channel, and the commit it was built from. |
| [captcha_window](../../src/captcha_window.rs) | 274 | Discord's captchas in a small window of BACKCORD's own on Windows: WebView2, through wry, showing the captcha's page that backcord_discord::captcha serves on the loopback address, rather than the browser. |
| [command_line_actions](../../src/command_line_actions.rs) | 184 | Command-Line Actions' flags (Settings → Plugins), --minimized, --demo, --repair and --peak-mb, read off the arguments before the rest of them are. |
| [copy](../../src/copy.rs) | 104 | What Copy Image puts on the clipboard: a picture's first frame, which arboard offers as a PNG. |
| [crash](../../src/crash.rs) | 385 | What's left behind when BACKCORD closes unexpectedly: a panic on the window's thread ends the program, and the release, a Windows program without a console, would end without a word. |
| [desktop](../../src/desktop.rs) | 1,502 | The window's desktop (backcord_iced::Desktop), made of this crate's desktop modules: the tray (tray), notifications (notify), the single instance (instance), starting at sign-in (autostart), Discord's links (protocol), copied pictures (copy), pasted files and pictures (paste), keybinds (keybinds), the window's icon (icon), the taskbar's unread badge (taskbar_badge), files dragged over it on Wayland (drop), its place on Windows (window_place) and updates (update). |
| [desktop_entry](../../src/desktop_entry.rs) | 247 | Desktop entries on Linux: the one that starts BACKCORD at sign-in (crate::autostart), and the one an AppImage installs for itself. |
| [drop](../../src/drop.rs) | 384 | Files dragged onto the window from a file manager. winit reports them on X11 and Windows; on Wayland, where winit has no drag and drop, a data device of BACKCORD's own on winit's connection does. |
| [flicker](../../src/flicker.rs) | 596 | The hunt for flicker: a window going full screen, maximized, minimized and back, its place filmed, and every frame looked at. |
| [full_screen](../../src/full_screen.rs) | 666 | The window over its whole monitor and back on Windows, in one jump each way, for what grows over the screen from its place in the window (the kit's flight). |
| [icon](../../src/icon.rs) | 153 | BACKCORD's icon on its window, and its pictures drawn from SVG. |
| [instance](../../src/instance.rs) | 809 | One BACKCORD for each data folder, unless Settings → Advanced allows more: starting it again brings the running one's window forward and ends. |
| [jump_list](../../src/jump_list.rs) | 240 | The menu of BACKCORD's taskbar button on Windows, its jump list: the places opened last, then Mute, Deafen and the statuses (ICustomDestinationList). |
| [keybinds](../../src/keybinds.rs) | 2,554 | Keybinds, as Discord's: keys held together that do something in any app, such as push to talk or toggling mute. |
| [main](../../src/main.rs) | 1,332 | The program's start: its command line, the workers' modes, the data folder's lock, then the window. |
| [notify](../../src/notify.rs) | 1,158 | Desktop notifications. |
| [other_program](../../src/other_program.rs) | 377 | Another BACKCORD tried in this one's place, from Settings' Updates page (backcord-iced/src/updates/other.rs): whether the file picked is one, and, once the person said yes, which version and whether it starts here. main starts it once the window closed (Exit::Other), on the same data folder. |
| [overlay_window](../../src/overlay_window.rs) | 350 | The game overlay's window on Windows: kept above the others, games in a window or borderless full screen too, out of Alt+Tab, never activated by a click, on the monitor of the app in front. |
| [paste](../../src/paste.rs) | 794 | What Ctrl+V in the composer finds on the clipboard: files copied in a file manager, a picture copied from a browser or a screenshot tool, or else text, which the composer pastes itself. |
| [power](../../src/power.rs) | 112 | Whether this computer runs on its battery, or Windows' Energy saver is on, for Battery mode (backcord_iced's pictures::battery_mode). |
| [protocol](../../src/protocol.rs) | 728 | Opening Discord's own protocol links in BACKCORD: a current-user protocol registration on Windows, and the person's default applications on Linux. |
| [screen_reader](../../src/screen_reader.rs) | 61 | What BACKCORD says to the screen reader running (Narrator, NVDA, JAWS), through a UI Automation notification from its window: the reader speaks it in its own voice, at its own speed, or shows it in braille. |
| [session_end](../../src/session_end.rs) | 173 | Windows signing out, restarting or shutting down (WM_ENDSESSION): it ends BACKCORD without closing its window, so what changed last was lost, up to two minutes of it. |
| [sysplus_awake](../../src/sysplus_awake.rs) | 209 | Keep Awake in Calls, the desktop's part: while a call is on, the system isn't put to sleep for being idle and, when asked, the display stays on. |
| [system_settings](../../src/system_settings.rs) | 59 | Windows tells every window when one of its settings changes (WM_SETTINGCHANGE): its animations, a contrast theme, the text's size, light or dark apps. |
| [taskbar_badge](../../src/taskbar_badge.rs) | 381 | The number on BACKCORD's taskbar or dock icon, as Discord's unread badge (Settings › Notifications' Enable Unread Message Badge): the mentions and unread DMs waiting. |
| [taskbar_call_buttons](../../src/taskbar_call_buttons.rs) | 311 | Taskbar Call Buttons (Plugins): Mute, Deafen, Camera and Disconnect under the window's preview in Windows' taskbar, while in a call (ITaskbarList3::ThumbBarAddButtons). |
| [tray](../../src/tray.rs) | 958 | BACKCORD's icon in the system tray, which keeps BACKCORD running with its window closed: a StatusNotifierItem on Linux, on the session bus BACKCORD is given, and a notification-area icon on Windows. |
| [uninstall](../../src/uninstall.rs) | 259 | Quitting the BACKCORD that's being uninstalled: the uninstaller runs backcord.exe --close-installed before the files go. |
| [update](../../src/update.rs) | 5,267 | Whether a newer BACKCORD has been released, and how this one was installed. Parts: install 2,680, trial 731, packed 629, go_back 296, signature 151 |
| [web_video](../../src/web_video.rs) | 637 | The web view a card's YouTube, TikTok or Instagram video plays in on Windows (backcord-iced's web_video.rs): WebView2, through wry, in a borderless window of its own that BACKCORD's window owns, put over the card's picture and cut to the part of it the list shows. |
| [window_corners](../../src/window_corners.rs) | 155 | The window's corners on Windows while BACKCORD draws its own title bar: cut round to Appearance's radius by a window region, as the window changes size, monitor or state. |
| [window_material](../../src/window_material.rs) | 179 | Window Material on Windows 11: the system backdrop (Mica, Acrylic or Tabbed) behind the window, which BACKCORD made see-through as it started (backcord-iced/src/look_extras.rs), with the frame stretched over all of it so the backdrop fills the client area too. |
| [window_minimize](../../src/window_minimize.rs) | 163 | Windows' own animation of a window going to the taskbar and back, and taking the whole work area and back, for BACKCORD's windows, where it's turned off for the whole PC ("Animate windows when minimizing and maximizing", as "best performance" leaves it): without it the window goes and comes back in one frame. |
| [window_place](../../src/window_place.rs) | 400 | Where the window's frame is on the desktop, and putting the next window there, on Windows, which tells where the monitors are, and the size of the windows of BACKCORD's own that iced doesn't make. |
| [window_unseen](../../src/window_unseen.rs) | 372 | Whether BACKCORD's window can be seen, as Windows says while it's neither minimized nor in the tray: on a virtual desktop that isn't shown Windows "cloaks" it, and behind the lock screen or with the display off nobody sees any window. |

### backcord-iced

| Module | Lines | What it is |
|---|---|---|
| [access](../../crates/backcord-iced/src/access.rs) | 468 | What Settings' Accessibility keeps, applied: reduced motion and high contrast (the system's own choice until one is made here), the colours' saturation, Colour-blind mode, the easy-reading face, where role colours show, underlined links, marks on the switches and the space between groups of messages. |
| [account](../../crates/backcord-iced/src/account.rs) | 874 | The account's card at the foot of the rail and the sidebar: one card holding the call's dock while there's a call, then the account's row: the avatar with its presence, the name and what the account is up to (its username under the pointer), then the mic, the headphones and Settings. |
| [account_keys](../../crates/backcord-iced/src/account_keys.rs) | 61 | The keybinds that switch accounts (keybinds.rs): Switch to Next Account and Switch to Previous Account go round the Discord accounts whose login BACKCORD keeps, by ID, the one in use among them. |
| [account_lock](../../crates/backcord-iced/src/account_lock.rs) | 1,157 | App Lock over the windows of other accounts. |
| [active_now](../../crates/backcord-iced/src/active_now.rs) | 847 | Discord's Active Now beside the friends list: friends together in a server's voice channel, or in one game party, or each on their own doing something Discord can name, a card each, with how long they've been at it. |
| [activities](../../crates/backcord-iced/src/activities.rs) | 119 | An Activity going on in a conversation, as Discord's client shows it under a voice channel and on a message that tells of it: who is in it by their faces, "Anna & 3 others", and its popout's "Participants - N" with how many may be in it. |
| [age_gate](../../crates/backcord-iced/src/age_gate.rs) | 229 | Discord's gate before an age-restricted channel: in place of its messages and the composer, "Age-Restricted Channel" asks whether to go on. |
| [alert_extras](../../crates/backcord-iced/src/alert_extras.rs) | 910 | What the plug-ins of settings/pages/alert_extras_page.rs do with the notifications the core raises, which all pass by passes on their way to App::alert: Break Timer holds them for a while and Bundle Alerts a chosen server's, each counting its messages by chat to tell of them once, and Alert History records them (backcord_core::alert_history) for the inbox's History. |
| [all_events](../../crates/backcord-iced/src/all_events.rs) | 453 | The All Events page, a screen of the DM list: every server's scheduled events in one list, those under way first and the rest under their day, with a search, what to show, and the ones shown saved as a calendar file. |
| [animated](../../crates/backcord-iced/src/animated.rs) | 1,541 | A moving picture drawn one to one (Animated): on each of the window's redraws while it's in view, the frame of the core's picture that has fallen due, from its Player. |
| [anonli](../../crates/backcord-iced/src/anonli.rs) | 132 | Anon.li Drop, in Settings › Security: the composer's + offers Upload with Anon.li Drop, which uploads the chosen file encrypted end to end (backcord_discord::anonli) and writes its link in the message, the key after its #. |
| [answer_tray](../../crates/backcord-iced/src/answer_tray.rs) | 613 | Answer Tray, in Plugins: Add to Answer Tray in a message's menu gathers it over its conversation's composer, where each message gathered has a line for its answer. |
| [app](../../crates/backcord-iced/src/app/mod.rs) | 9,197 | The window's state and what each message does to it. Parts: layers 1,961, focus 1,517, view 1,305, subscription 686, message 535, screens 520, settle 510, unhurried 316, left 270, window 53 |
| [app_directory](../../crates/backcord-iced/src/app_directory.rs) | 457 | Discord's App Directory, a screen of the DM list: a search sent with Enter, the categories as chips, the apps a page at a time as cards (icon, name, short description, how many servers), and an app's page: its description, screenshots, popular commands and links, with Add to Server and Add to My Apps, which open the authorization dialog, or Add App, which opens an app's own install page. |
| [app_launcher](../../crates/backcord-iced/src/app_launcher.rs) | 322 | The App Launcher, the composer's Apps button, as Discord's: the open channel's apps, each with its commands, and the Activities Discord offers there, in one list, searched by name. |
| [app_lock](../../crates/backcord-iced/src/app_lock.rs) | 600 | App Lock, in Settings › Security: with a password set, BACKCORD starts locked, and locks again after the time without use chosen, or at once from Lock Now. |
| [app_purchase](../../crates/backcord-iced/src/app_purchase.rs) | 362 | An app's store's purchase dialog, as a premium button opens it: the SKU with its app, the saved payment methods, Discord's total through the one chosen, and Buy, which only opens a confirmation with that total; its Confirm Purchase is the one thing that buys. |
| [arrange](../../crates/backcord-iced/src/arrange.rs) | 795 | Dragging a Discord server's channels and categories in the sidebar to move them: each category and each channel showing outside a folded one has a place, as Discord's client lists them to drop on (pinned channels and threads stay put). |
| [audio_scope](../../crates/backcord-iced/src/audio_scope.rs) | 187 | Audio Scope (settings/pages/view_extras_page.rs): an oscilloscope over the bar of the voice message or sound file that's playing, drawn from what the speakers are given (backcord_core::audio_scope). |
| [auto_purge](../../crates/backcord-iced/src/auto_purge.rs) | 249 | Solo media and Solo testo in the window (backcord_core::auto_purge): a chat's menu offers each plug-in that's on with how often it runs, and Stop once it runs there; the chat's header says which runs; a tick every so often, while some chat has one, starts the runs due. |
| [automation_extras](../../crates/backcord-iced/src/automation_extras.rs) | 1,225 | What the plugins of settings/pages/automation_extras_page.rs do in the window: Custom Menu's rows, Share Setup's file and its import, Giveaway Joiner's notices, Import from Other Mods' search, and Soften Messages' start. |
| [avatar_neon](../../crates/backcord-iced/src/avatar_neon.rs) | 260 | Themes' Avatar neon: a soft, still neon halo round the round avatars on the call's tiles, in one colour (the theme's accent) or in the avatar's own, taken round its edge so each side glows as that side of the picture is (blue on the left of an avatar blue there, red on its right). |
| [away](../../crates/backcord-iced/src/away.rs) | 144 | Whether someone is using BACKCORD, judged as Discord's web client judges it: a key, a click or the wheel in the window counts, a passing pointer doesn't. |
| [backdrop](../../crates/backcord-iced/src/backdrop.rs) | 2,960 | Appearance's custom background: a picture chosen from disk, copied into BACKCORD's data folder, drawn under the whole window, whose grounds (rail, lists, panels, chat, stage) let it through as its opacity says while text, menus and controls stay solid. |
| [backy](../../crates/backcord-iced/src/backy.rs) | 5,501 | Backy's pages under Settings' PLUGINS (credits in THIRD_PARTY.md), each tool off unless turned on, each working only from what Discord already sends this client and keeping what it finds on this computer alone. Parts: lab 1,549, mutual 1,064, stalking 946, kit 679 |
| [badge_directory](../../crates/backcord-iced/src/badge_directory.rs) | 564 | Discord's badge directory, which a click on a badge of a profile opens: at its left their badges, the one clicked chosen, and View Your Badges, which lists this account's own (those owned, then those it can still unlock) and goes back; at its right the badge chosen, large, its name, what it says of its owner and when it was unlocked, how it's unlocked (with Get Nitro for Nitro's, which opens Discord's page in the browser, for an account without it) and, for one that levels up, every tier with what it takes, a lock on those not reached. |
| [banners](../../crates/backcord-iced/src/banners.rs) | 782 | The lines across the top of the conversation: the preview's note that its data is sample data, and what the core says needs saying (AppState::notice), until dismissed. |
| [birthdays](../../crates/backcord-iced/src/birthdays.rs) | 303 | Birthdays: the ones this account wrote of people (application::Shelf, kept on this computer, encrypted), as the window shows them: a line on the person's profile, the list in the plug-in's settings, and the reminder that comes once, from nine in the morning of its day. |
| [bookmark_shelf](../../crates/backcord-iced/src/bookmark_shelf.rs) | 494 | Two of Chat's settings, both off until turned on. |
| [boost_ends](../../crates/backcord-iced/src/boost_ends.rs) | 488 | Until when each of this account's Server Boosts lasts, in words, and the notice that one is about to end: at seven days and at one day before, once each, however often BACKCORD restarts (Layout::boost_warned). |
| [boosts_page](../../crates/backcord-iced/src/boosts_page.rs) | 817 | Discord's Server Boosts, in place of a server's conversation, which the Boost Goal bar opens: the three levels and what each unlocks, the perks boosts buy one by one, and beside them how many boosts the server has, has spent and has left, Boost This Server, how boosts work, and who gave them or let them expire. |
| [bot_modal](../../crates/backcord-iced/src/bot_modal.rs) | 594 | An app's form (modal): its title, then its parts in order (text to read, a line or a paragraph to write, a select menu, radio buttons, checkboxes, a checkbox of its own, files to upload, or a note for a part BACKCORD can't fill), why it failed, and Cancel and Submit. |
| [bot_select](../../crates/backcord-iced/src/bot_select.rs) | 219 | An app's select menu open: its options in a dropdown under the box that opened it (over it when there's no room below), a search over them for members, roles and channels, a tick by each one picked (a box of ticks for a menu of several). |
| [bot_tools](../../crates/backcord-iced/src/bot_tools.rs) | 216 | Bot Stats and Bot API Explorer (settings/pages/inspect_tools_page.rs). |
| [broken_readers](../../crates/backcord-iced/src/broken_readers.rs) | 83 | Broken data for this crate's readers: settings backups, pictures chosen as icons, GIFs to be cut and other services' answers. layout.json's test is beside its reader. |
| [browse_channels](../../crates/backcord-iced/src/browse_channels.rs) | 241 | Discord's Browse Channels for a Community server, in place of a conversation: a search of the channels' names, then the channels under their categories' headings, each with a box ticked while the channel list follows it and a button that opens it; a category's Follow category switch follows every channel in it, whose boxes then change only with it. |
| [browser](../../crates/backcord-iced/src/browser.rs) | 415 | Opens web pages in the browser people chose (Hardening's Open links in, or the system's), and BACKCORD's folders in the file manager. |
| [call](../../crates/backcord-iced/src/call/mod.rs) | 25,237 | The call this account is in, wherever the window shows it. Parts: stage/mod 2,717, details 2,034, popups/soundboard 1,528, stage_channel 1,432, popups/share 1,417, flight 889, dock 872, popups/person 836, corner 799, stage/layout 763, stage/buttons 739, dm 708, new_device 653, activities 617, stage/areas 594, stage/pad 564 and 23 more |
| [call_extras](../../crates/backcord-iced/src/call_extras.rs) | 378 | What the plugins of settings/pages/call_extras_page.rs do: Soundboard Log keeps the sounds others played in the call, to hear again, save or copy; Voice Priority Ducking tells the call's mixer each person's priority (backcord_core::priority_ducking); Network Diagnostic runs the check of backcord_core::nat_check and keeps its report for the dialog. |
| [call_rules](../../crates/backcord-iced/src/call_rules.rs) | 417 | What the voice plug-ins of settings/pages/call_rules_page.rs do, on a clock of their own while a call is on: Call Sleep Timer leaves the call when its time is up, a notice a minute before; Input Mode per Channel puts calls in push to talk or voice activity by the rule of the call's channel or server. |
| [call_summary](../../crates/backcord-iced/src/call_summary.rs) | 415 | Call Summary, a plug-in of settings/pages/call_rules_page.rs: as a call ends, a small card at the top of the account's says how long it was, how its line held, how often it dropped and was joined again. |
| [call_tools](../../crates/backcord-iced/src/call_tools.rs) | 644 | What the call tools of settings/pages/call_tools_page.rs do: Double Call hands a voice channel to the second account's window, and that window joins it; Microphone VST Plugins keeps the chain of microphone_vst.rs as listed; Quiet Call watches the window during calls (quiet_call.rs); Voice Relay sets voice_relay.rs as Settings say. |
| [channel_extras](../../crates/backcord-iced/src/channel_extras.rs) | 1,568 | What the plug-ins of settings/pages/channel_extras_page.rs do: Channel Statistics counts the loaded messages of a channel; Channel Preview shows a channel's last kept messages beside its row; Conversation Summaries and Server Hub read Discord and show what came in a dialog; Local Roles reads the roles written in Plugins; Profile Music plays a song while the account's own profile is open. |
| [channel_health](../../crates/backcord-iced/src/channel_health.rs) | 215 | Channel Health, a plug-in (settings/pages/channel_extras_page.rs), in a server's menu: which of its text channels nobody writes in any more, and which voice channels were seen in use and when. |
| [channel_settings](../../crates/backcord-iced/src/channel_settings.rs) | 1,937 | A Discord channel's or category's settings: on the settings frame (sheet.rs), the channel's name over Overview and Permissions, with Delete Channel (or Category) after a line where the channel's menu offers it; Overview's name, a text channel's topic, slowmode, content visibility, Announcement Channel and Hide After Inactivity, a voice channel's bitrate, video quality, user limit and region; Permissions' sync with its category, Private Channel, and the overwrites beside the chosen one's permissions, each denied, left to the roles or allowed. |
| [channel_templates](../../crates/backcord-iced/src/channel_templates.rs) | 495 | Channel Templates, a plug-in (settings/pages/channel_extras_page.rs), in a server's menu where this account may create channels: a set of rooms written a line each, kept under a name on this PC, and made in the server in one go. |
| [chat_export](../../crates/backcord-iced/src/chat_export.rs) | 274 | Export Chat's dialog: the format, how much of the history (all of it, the newest so many, or from a day on) and whether files go in as links; Export asks where to save the file, in the Downloads folder with the place's name and the day, then shows how many messages came so far, with Stop. |
| [chat_extras](../../crates/backcord-iced/src/chat_extras.rs) | 1,162 | Fourteen small plug-ins, each off until turned on in Plugins (settings/pages/chat_extras_page.rs): Collapse Repeated Messages, Hide Unusable Expressions, Save Tenor GIFs as GIFs, User Embeds, Animated Messages, Hide Embed Links, Sticker Preview, Sticker Size, Double Send Guard, Wrong Channel Guard, Zalgo Filter, Hidden Emoji, Reply from Search and Auto-Spoiler Uploads. |
| [chatwin](../../crates/backcord-iced/src/chatwin.rs) | 2,724 | Pop Out Chat: a conversation (a channel, a DM, a group, a thread, a forum post) in a window of its own, beside BACKCORD's. "Open in New Window" in the conversation's menu, the header's button, Ctrl+Shift and a click on it in the sidebar, or Shift and a middle click there opens one; asked for again, the one open comes to the front. |
| [client](../../crates/backcord-iced/src/client.rs) | 589 | The application and its backend: actions go to the application, its effects to the backend, and the backend's events back to the application. |
| [clips](../../crates/backcord-iced/src/clips.rs) | 367 | Clips in the window, as Discord's: the settings layout.json keeps under clips, saving a clip from the call's button or the Save Clip keybind, and what became of it under the call's controls, with Share Clip, which attaches it to a message in the open channel. |
| [code_paste](../../crates/backcord-iced/src/code_paste.rs) | 459 | Auto Code Block (settings/pages/compose_extras_page.rs): whether text pasted in the composer is code, and in which language, by what its lines look like. |
| [colour_labels](../../crates/backcord-iced/src/colour_labels.rs) | 164 | Colour Labels (settings/pages/view_extras_page.rs): a colour of your own for a server, a channel or a DM, chosen in its menu. |
| [colour_theme](../../crates/backcord-iced/src/colour_theme.rs) | 455 | Color themes: a blend of a few colours (theme::blend in the core) painted once under the whole window, over any theme. |
| [commands](../../crates/backcord-iced/src/commands.rs) | 1,318 | Apps' commands in the composer: / opens the list of the commands that fit the channel over the composer, by app, with a rail of the apps beside it, or says they're coming or that none match; with a command picked, its name and its options stand on the composer's own line, a pill each, the text in the pill of the one being written, and the list offers the values that option may take. |
| [components](../../crates/backcord-iced/src/components.rs) | 713 | Discord apps' components on a message: a container of components (framed, with a bar of its colour) or those outside one; text beside a thumbnail or a button, galleries and files, gaps and lines, rows of buttons, and menus. |
| [compose_extras](../../crates/backcord-iced/src/compose_extras.rs) | 1,140 | What the plug-ins of settings/pages/compose_extras_page.rs do in the window: Auto Code Block wraps code pasted in the composer (code_paste.rs); Remember Reading Position keeps the message read in each conversation and goes back to it; JSON Tree (json_tree.rs) and LaTeX Preview (latex_preview.rs) draw under a message; BUZZ! sends a buzz and shakes the window at one; Image Folder shows a folder's pictures to attach; GIF Converter makes a picture or a video into a GIF (backcord_core::gif_converter). |
| [composer](../../crates/backcord-iced/src/composer.rs) | 2,884 | The composer under the timeline: the message request's answer in its place, the reply's bar over it (with whether the reply mentions its author), the field (field::Field) between the + and the emoji button, suggestions over it (suggest.rs), and the hint under it. |
| [composing](../../crates/backcord-iced/src/composing.rs) | 616 | The plug-ins for writing and messages in the window (their settings are settings/pages/composing.rs): Quick Reply's steps through the messages, Message Click Actions' double click and click to delete, Silent Message Toggle's bell and Scheduled Messages' calendar beside the composer, Schedule Message's dialog and the question about what came due while BACKCORD was closed; and Add Attachments' files on an edit, which is no plug-in but how an edit of a Discord message works. |
| [confetti](../../crates/backcord-iced/src/confetti.rs) | 287 | Confetti (settings/pages/view_extras_page.rs): a burst of confetti over the window when a new message of the open conversation says one of the words chosen. |
| [control_file](../../crates/backcord-iced/src/control_file.rs) | 269 | For tests: the command file the test display drives the window through: scripts/ui-session appends a line per command to the file named by BACKCORD_UI_TEST_CONTROL, and the window carries out each new one. |
| [controller](../../crates/backcord-iced/src/controller.rs) | 324 | Controller Navigation's controller (look_extras.rs acts on its buttons): read every few hundredths of a second off the UI thread, and only the buttons just pressed come to the window, so nothing runs in the window while none is. |
| [conversation](../../crates/backcord-iced/src/conversation.rs) | 287 | The conversation column: what takes the timeline's place (the friends screens, browsing, the forum, a call) and what stands beside it (search, the thread, the member list, the profile panel). |
| [crop_step](../../crates/backcord-iced/src/crop_step.rs) | 1,463 | The profile editor's cropper: a new avatar or banner is framed here before it goes on, as in Discord. |
| [crowd](../../crates/backcord-iced/src/crowd.rs) | 1,544 | Move People, from a voice channel's menu or the menu of several picked, for who may move members: those of a role to one channel, teams by chance each to their own, and who sat where saved and put back. |
| [ctx](../../crates/backcord-iced/src/ctx.rs) | 323 | What a screen reads and does besides its own state. |
| [custom_icon](../../crates/backcord-iced/src/custom_icon.rs) | 127 | Custom App Icon, in Advanced: a picture of one's own in place of BACKCORD's logo on the window, the taskbar and the tray, from the next start. |
| [data_use](../../crates/backcord-iced/src/data_use.rs) | 130 | What BACKCORD downloaded this month, for Settings' Performance to show beside this session's (backcord_discord::data_use): counted on this computer alone, kept in layout.json as data_month, and written each KEPT_EACH more and as BACKCORD ends, with no timer. |
| [desktop](../../crates/backcord-iced/src/desktop.rs) | 865 | What the window asks of the desktop beyond iced: the tray icon, notifications, a later start of BACKCORD handing over, starting at sign-in, Discord's links, copied pictures, updates, the window's icon and files dragged over it on Wayland. |
| [developer_tools](../../crates/backcord-iced/src/developer_tools.rs) | 869 | What the developer tools of settings/pages/developer_tools_page.rs do: Bot Manager starts, stops and watches the person's bots (backcord_core:: bot_manager), starting those set to start with BACKCORD; Developer Portal asks Discord for the account's applications and teams and changes them on the developer portal's own routes (backcord_discord::developer_portal_paths). |
| [devtools](../../crates/backcord-iced/src/devtools.rs) | 1,116 | DevTools: F12 or Ctrl+Shift+I docks it at the window's right. |
| [dialogs](../../crates/backcord-iced/src/dialogs.rs) | 661 | Dialogs over the dimmed window, drawn in the kit's frame (crate::dialog): Delete's confirmation and the question before following a masked link. |
| [edit](../../crates/backcord-iced/src/edit.rs) | 298 | Editing a message of one's own in its row, as Discord's client does: the text becomes a field there, with "escape to cancel • enter to save" under it and the emoji button beside it. |
| [emoji_font_tables](../../crates/backcord-iced/src/emoji_font_tables.rs) | 623 | A colour bitmap font, which build.rs makes of Twemoji's pictures: each emoji is a PNG in a CBDT table, the format of Noto Color Emoji, at a Private Use Area code point. |
| [emojiplus](../../crates/backcord-iced/src/emojiplus.rs) | 871 | What Emoji Packs and Twitch Emotes do in the window (their switches are among the look plug-ins', settings/pages/look_plugins.rs): the first has the window draw emoji from another set's pictures (emojiplus_packs.rs), the second shows 7TV's, BetterTTV's and FrankerFaceZ's emotes where a message names one, and offers them in the :name suggestions and the emoji picker. |
| [emojiplus_packs](../../crates/backcord-iced/src/emojiplus_packs.rs) | 997 | Emoji Packs' font: the window draws every emoji from one font of the family fonts::TWEMOJI, colour bitmaps at a strike of its own (emoji_font_tables.rs), so another emoji set is shown by making that font again of the set's pictures. |
| [even_clock](../../crates/backcord-iced/src/even_clock.rs) | 123 | The clock the window's animations step by: even, where frames follow one another. |
| [eye_glow](../../crates/backcord-iced/src/eye_glow.rs) | 167 | The soft red glow that flickers on the eyes of BACKDOOR's own background: drawn over the picture and under everything else, from slow waves that never quite repeat. |
| [favorite_dialog](../../crates/backcord-iced/src/favorite_dialog.rs) | 153 | The Favorites' dialogs (sidebar/favorites.rs): a nickname for one of their conversations, shown there alone and kept by Discord with them, and the question before a category of them is deleted, as Discord asks it. |
| [file_dialog](../../crates/backcord-iced/src/file_dialog.rs) | 118 | The system's file dialogs, one at a time: the window goes on taking clicks while one is up, so a second click on its button, or another button, opened a second one over the first, whose answer was then lost or taken twice. |
| [file_hosts](../../crates/backcord-iced/src/file_hosts.rs) | 162 | External Upload, in Plugins: the composer's + offers Upload to Catbox or Litterbox (backcord_discord::file_hosts), which uploads the chosen file and writes its link in the message. |
| [file_view](../../crates/backcord-iced/src/file_view.rs) | 812 | A text file whole, from its card's View whole file: its lines numbered, coloured as a code block in its language is (or in another, chosen here), wrapped or scrolled across, with Find (Ctrl+F), Copy and Save. |
| [first_steps](../../crates/backcord-iced/src/first_steps.rs) | 390 | The first steps: four small ones shown once, after the first sign-in on a new BACKCORD, over the window it opens: the look, what others see, how one speaks in calls, and where every function is found. |
| [floating_notes](../../crates/backcord-iced/src/floating_notes.rs) | 189 | Floating Notes, in Plugins: a notepad over the window for the channel or DM open when it's opened, its pencil on the header turning it on and off, or for any server, channel or DM from its menu. |
| [folder_colour](../../crates/backcord-iced/src/folder_colour.rs) | 367 | Folder colour: a Discord server folder's name and colour, from its menu on the rail, as Discord's Folder Settings has them: the name's field, Discord's preset colours as swatches, the kit's colour pad with the colour's code under it, and Reset, which goes back to Discord's default colour. |
| [form](../../crates/backcord-iced/src/form.rs) | 343 | The form kit's, as BACKCORD's screens use it, with Settings' sections folding: while Settings draws its page (Folding::begin), a group's or a page's heading becomes a header with a chevron that folds what's under it, up to the next heading, and unfolds it again with a click. |
| [format](../../crates/backcord-iced/src/format.rs) | 719 | The text formatting button ("Aa") beside every field Discord reads Markdown in: the composers (a channel's, a voice channel's chat, a thread's, a new thread's and forum post's, a message being edited) and the profile's bio. |
| [forum](../../crates/backcord-iced/src/forum.rs) | 2,309 | A Discord forum in place of a channel's messages: a search of its posts' titles and New Post, then its posts as cards (the active ones, then older ones a page at a time as the list nears its end, or what a search found), a click opening one beside the forum and Shift and a click in its place. |
| [forward](../../crates/backcord-iced/src/forward.rs) | 409 | Forwarding a message: choose up to five conversations (a search finds them and friends with no DM yet, those chosen tick, those that can't take it show greyed with why), add a message if you like, and send. |
| [found](../../crates/backcord-iced/src/found.rs) | 324 | A message found: a pinned message, a search's result, or the message a thread starts from. |
| [frame](../../crates/backcord-iced/src/frame.rs) | 57 | Whether the desktop gives windows a title bar, which decides whether BACKCORD draws its own until the person chooses in Appearance. |
| [free_layout](../../crates/backcord-iced/src/free_layout.rs) | 343 | Free Layout: where the window's parts go, moved without breaking any: the server list (the rail) and the channel list (the sidebar, with the account panel under it) each at the window's left or right, the account panel at the channel list's foot or top, and the call's voice panel in the account panel or apart, floating at the other side of the chat. |
| [friends](../../crates/backcord-iced/src/friends/mod.rs) | 3,306 | The Discord friends list and the requests screen, in place of a conversation on the DM home: the header's Online and All tabs and Add Friend; the friends with their presence, voice channel and status, a message button and their menu; friend and message requests with their answers, those sent, and spam folded away; the dialog that adds a friend by username; and the list's sections (sections.rs) and friend groups (groups.rs). Parts: sections 651, requests 510, lines 229, groups 138 |
| [fun](../../crates/backcord-iced/src/fun.rs) | 958 | The fun plug-ins, each off unless turned on in Settings → Plugins: Fun Commands and Chinese Whispers (/whispers) in the composer, Sent From My Uname's signature, Keyboard Sounds, Moyai, Sound Triggers and Animalese for the open conversation's new messages, Snowfall and Cursor Buddy over the window. |
| [fun_extras](../../crates/backcord-iced/src/fun_extras.rs) | 361 | What the plug-ins of settings/pages/fun_extras_page.rs do, with their modules: Animated Background (shader_background.rs) draws under the window; Messenger Skin (messenger_skin.rs) lists buddies, opens their windows and sends and feels nudges; Retro Discord (retro_discord.rs) adds and chooses its theme; Idle Games (idle_games.rs) and Plugin Playground (plugin_playground.rs) are this dialog's two panels. |
| [gallery](../../crates/backcord-iced/src/gallery.rs) | 129 | Channel Gallery, in Plugins: the pictures and videos of the channel or DM open, from its messages loaded, as a grid over the window; a click shows one in the viewer. |
| [game_mentions](../../crates/backcord-iced/src/game_mentions.rs) | 512 | Game Mentions, in Plugins (settings/pages/reply_extras_page.rs). |
| [game_rules](../../crates/backcord-iced/src/game_rules.rs) | 683 | Per-game settings (Registered Games in Settings): what the person chose for one game holds while that game runs: which notifications come, the overlay, how loud people's voices are, push to talk or voice activity, and the preset Go Live starts with. |
| [graphics](../../crates/backcord-iced/src/graphics.rs) | 158 | Which renderer draws, chosen once as BACKCORD starts: the GPU setting, unless --renderer says otherwise for this start. |
| [hangs](../../crates/backcord-iced/src/hangs.rs) | 100 | Tells backcord_core::hang_watch what the window's thread is at, so that it notes when the window stops answering: the event loop says the steps (iced_runtime::work), the root the kind of each message it takes in. |
| [hardening](../../crates/backcord-iced/src/hardening.rs) | 1,616 | Security's Advanced protection, at the foot of its page in Settings: the switches of Hardening (credits in THIRD_PARTY.md). |
| [header](../../crates/backcord-iced/src/header.rs) | 858 | The conversation's header: a DM's avatar with its presence or a channel's icon, a thread's channel leading back, the name, a channel's topic on one line after a dot, what a DM's person is up to in a bubble; then the room's buttons (call, threads, notifications, pins, add people, the member list, the profile) and the search box. |
| [header_popovers](../../crates/backcord-iced/src/header_popovers.rs) | 1,603 | The header's popovers: the open conversation's Pinned Messages, a channel's Threads, Select Friends to add to a DM, and a channel's topic in full under its line. |
| [henchman_profile](../../crates/backcord-iced/src/henchman_profile.rs) | 261 | Edit Profile for a henchman (Summon Henchmen), from the right click on its row in the henchmen menu: its display name, its nickname in the server of the call, bio, pronouns, avatar and the server tag it wears, each written by its own saved login; or all of it at random. |
| [hide_personal](../../crates/backcord-iced/src/hide_personal.rs) | 70 | Hide Personal Info (settings/pages/guard_extras_page.rs): what Settings shows of this account's sessions (where and when) and linked accounts' names is drawn as dots, and shows in full while the pointer is on it. |
| [highlight](../../crates/backcord-iced/src/highlight.rs) | 925 | Code blocks' colours: a small scanner of its own for the languages people paste most, which marks keywords, strings, comments, numbers and a few more by the language a block's fence names, as Discord colours them. |
| [icon_skins](../../crates/backcord-iced/src/icon_skins.rs) | 687 | Custom Icons, in Themes: a picture of one's own in place of any of the window's icons, one by one. |
| [icon_viewer](../../crates/backcord-iced/src/icon_viewer.rs) | 528 | View Icons: an avatar, a banner or a server's icon shown large over the window, at the format and size Extra Features chose, fitted beside the bars as a message's picture is. |
| [identity](../../crates/backcord-iced/src/identity.rs) | 124 | Identity, the incognito button beside Help on the title bar: a dialog that makes this account's profile over at random (backcord_core::identity): a gamer's username, with the password, and a display name, bio, pronouns, banner colour and an avatar drawn here. |
| [idle_games](../../crates/backcord-iced/src/idle_games.rs) | 1,357 | Idle Games (settings/pages/fun_extras_page.rs): a garden whose plants grow by the clock, relaxed fishing whose catches fill a collection, an aquarium where they swim and a fireplace that burns the logs it's given. |
| [image_compare](../../crates/backcord-iced/src/image_compare.rs) | 416 | Image Compare (settings/pages/inspect_tools_page.rs): two pictures of the chat, one over the other, with a slider between them. |
| [image_extras](../../crates/backcord-iced/src/image_extras.rs) | 758 | What the plug-ins of settings/pages/image_extras_page.rs do in the window: Upload Details times the files a message sends and says how fast they go; Image Lens says how the viewer's lens is set (image_lens.rs draws it); Fake Messages and Image Commands read their commands at Enter; GIF Provider tells the core who to ask and gives the picker its button; Image Markup's dialog is image_markup.rs. |
| [image_lens](../../crates/backcord-iced/src/image_lens.rs) | 319 | Image Lens, in Plugins: with Alt held over the image viewer's picture, a square that shows what's under the pointer enlarged. |
| [image_markup](../../crates/backcord-iced/src/image_markup.rs) | 1,206 | Edit Image: a picture waiting to go with the next message, from Modify Attachment's Crop and Rotate: cut to a part, turned and mirrored, and with Image Markup, in Plugins, parts covered with a mosaic and frames and arrows drawn on it. |
| [image_text](../../crates/backcord-iced/src/image_text.rs) | 120 | Image Text (OCR)'s reading of a picture's text, by what this system has: Windows' own reader (Windows.Media.Ocr, windows_ocr), or the tesseract program elsewhere. |
| [image_viewer](../../crates/backcord-iced/src/image_viewer.rs) | 1,387 | A message's picture shown large over the window: the core's full picture once it comes (its preview until then, at the size it opened at, so the full one only sharpens it), fitted beside the bars, its name and place among the message's pictures above, Save and Close, round buttons either side and the arrow keys stepping through the message's pictures, and a note while the full one loads or why it can't. |
| [impersonation](../../crates/backcord-iced/src/impersonation.rs) | 232 | Impersonation Alert (settings/pages/guard_extras_page.rs): someone who isn't a friend of this account but writes under a name almost the same as a friend's gets a mark by their name in chat, as scammers who pose as a friend do. |
| [inbox_for_you](../../crates/backcord-iced/src/inbox_for_you.rs) | 145 | The inbox's For You: Discord's notification center (friend requests and suggestions, streams, events, reactions), the newest first, each with whom it's about, when, and what the message it's about says. |
| [inbox_to_do](../../crates/backcord-iced/src/inbox_to_do.rs) | 1,500 | The inbox's To do, there while one of its five plug-ins is on (settings/pages/inbox_to_do_page.rs), each a list of its own: what today has (today.rs), the chats to read later, the tasks made from messages or typed, the drafts, and the conversations that wait for an answer. |
| [info_cards](../../crates/backcord-iced/src/info_cards.rs) | 774 | Cards that open over the window at what was clicked: a role mentioned in a message (RoleCard, who BACKCORD knows has it, a click on one opening their card over it), and a mutual server a profile lists (ServerCard, what it is and Go to server), and an emoji in a message's text or a message's sticker (what it is and the server it is from, as backcord_core::emoji::card works it out). |
| [inspect_tools](../../crates/backcord-iced/src/inspect_tools.rs) | 192 | What the plug-ins of settings/pages/inspect_tools_page.rs do, each in a file of its own (inspect_tools_*.rs): this is their events, what they keep while BACKCORD runs, and their clocks. |
| [island](../../crates/backcord-iced/src/island.rs) | 902 | The Dynamic Island: a pill at the top of the window, off unless Appearance turns it on. |
| [json_tree](../../crates/backcord-iced/src/json_tree.rs) | 349 | JSON Tree (settings/pages/compose_extras_page.rs): a message's ```json blocks as a tree under it. |
| [jump_list](../../crates/backcord-iced/src/jump_list.rs) | 191 | The menu of BACKCORD's taskbar button on Windows, its jump list: the conversations opened last this session, filled up with the latest DMs, then Mute, Deafen and the statuses. src/jump_list.rs hands it to Windows. |
| [keybinds](../../crates/backcord-iced/src/keybinds.rs) | 555 | Keybinds: push to talk's key (Voice's) and the Keybinds page's, watched by the root crate's watcher where the desktop lets it watch keys in every app, else in this window only (window_talk_keys). |
| [larpcord](../../crates/backcord-iced/src/larpcord.rs) | 2,038 | LarpCord (credits in THIRD_PARTY.md): one panel, opened by the pencil on the title bar by the Inbox, that edits how this computer shows your own account, for each account signed in or kept: its name, username, avatar and decoration, banner, bio, pronouns, profile colours, badges, creation date, connections, and the email and phone number My Account shows. |
| [latex_preview](../../crates/backcord-iced/src/latex_preview.rs) | 676 | LaTeX Preview (settings/pages/compose_extras_page.rs): the formulas a message writes between $$ and $$, or in a ``latex block, drawn under it as equations. |
| [layout](../../crates/backcord-iced/src/layout.rs) | 4,737 | What the window keeps in the data folder's layout.json: the theme and the person's own themes (theme.rs), the rail's open folders, each server's collapsed channel categories, whether the member list is hidden, whether long messages fold, pinned DMs, the people settings the core is told of as the window opens (Layout::actions), and what the core counts of this device's use (Layout::remember). Parts: disk 1,777, voice 641, microphone_noise 308 |
| [link_check](../../crates/backcord-iced/src/link_check.rs) | 166 | Link Check, in Plugins: a message's menu offers Check Links, which follows its links (backcord_discord::link_check) and shows in a dialog where each really goes. |
| [link_dialogs](../../crates/backcord-iced/src/link_dialogs.rs) | 500 | The dialogs a clicked Discord link opens beside the invite's: a server's scheduled event (EventDialog, with Interested), a gift (GiftDialog, with Redeem Gift or Open in Browser) and an application's authorization (OAuthDialog: what it asks for, the server it's added to, Authorize). |
| [links](../../crates/backcord-iced/src/links.rs) | 237 | Where a link goes, wherever in the window it was clicked: a person's card, a message jumped to, the pins, a Discord link opened in place, or the browser. |
| [lists_seen](../../crates/backcord-iced/src/lists_seen.rs) | 302 | What the rail and the sidebar were made from last, so that a change in one channel makes again only what shows it: an unread message in a server not on screen leaves the sidebar as it is, and one more in a channel already unread leaves the rail. |
| [loading_tips](../../crates/backcord-iced/src/loading_tips.rs) | 72 | The tips on BACKCORD's start-up screen: one, chosen at random as the window opens. |
| [look_extras](../../crates/backcord-iced/src/look_extras.rs) | 1,829 | What the plug-ins of settings/pages/look_extras_page.rs do in the window: High Contrast Focus's ring (drawn by the kit, high_contrast_focus.rs); Nitro Client Themes' gradient under the window and its tint of the theme; Wallpaper Colours' accent and tint, read from a picture off the UI thread; Window Material's see-through grounds and the desktop's backdrop; Settings Theme's gradient behind Settings; and Controller Navigation's buttons (controller.rs reads the controller). |
| [look_more](../../crates/backcord-iced/src/look_more.rs) | 832 | The rest of the look plug-ins' window work (their switches are settings/pages/look_plugins.rs): Smooth Messages' glow, Typing Settings' caret, Invisible Chat's dialogs, Login With QR's reading of a picture and Password Protect's lock. |
| [look_plugins](../../crates/backcord-iced/src/look_plugins.rs) | 1,017 | What the look plug-ins do in the window (their switches are settings/pages/look_plugins.rs): Living Accent's colour, Font Loader's font, Freeze Presence's member list, Custom Folder Icons' pictures and Metadata Scanner's dialog. |
| [looks](../../crates/backcord-iced/src/looks.rs) | 987 | What people wear: the member list's lines with their group headings, display name styles' fonts and colours, and the animated pictures of decorations and nameplates; the chips a name wears beside it (server tag, APP) are at the end. |
| [lyrics_status](../../crates/backcord-iced/src/lyrics_status.rs) | 436 | Spotify Lyrics Status (settings/pages/inspect_tools_page.rs): while the Spotify linked to the Discord account plays a song, the custom status is the line being sung. |
| [markdown](../../crates/backcord-iced/src/markdown.rs) | 3,529 | Message Markdown as Discord's client lays it out, for the timeline and the header's topic: the core's blocks (headings, subtext, quotes, fenced code) apart, and in each the inline styles as runs (inline): bold, italic, underline, strikethrough, inline code, lists, links, mentions in their colour, and spoilers covered until clicked. |
| [mcp_server](../../crates/backcord-iced/src/mcp_server.rs) | 644 | MCP Server (settings/pages/outside_services_page.rs): a Model Context Protocol server on 127.0.0.1 for an AI agent on this PC, over MCP's HTTP transport (a JSON-RPC request a POST to /mcp, its answer as JSON). |
| [media](../../crates/backcord-iced/src/media.rs) | 783 | Pictures in messages: one piece (Shot) that puts a core picture in a box (at its own size, cut to cover a tile, or fitted within), on its ground while it comes, playing while it moves, blurred under a spoiler's cover until revealed; and the gallery that lays a message's pictures out (one at its own size, several in Discord's mosaic). |
| [media_wall](../../crates/backcord-iced/src/media_wall.rs) | 835 | Media Wall, in Plugins: a conversation's pictures, videos and files over the window, by month, found with Discord's own search a page at a time as it's scrolled (application/media_wall.rs). |
| [members](../../crates/backcord-iced/src/members.rs) | 1,507 | The member list beside a server channel's timeline: the Activity panel of Discord's feed over it, then each group's heading and its members with their looks (looks::MemberLook), virtualized. |
| [memory_table](../../crates/backcord-iced/src/memory_table.rs) | 392 | Where BACKCORD's memory is: the table under DevTools' Performance, what Settings' Performance adds up as bars (settings/pages/usage.rs), and the log's memory: lines. |
| [mention_shield](../../crates/backcord-iced/src/mention_shield.rs) | 62 | Mass Mention Shield (settings/pages/guard_extras_page.rs): a message that mentions many people or roles, or @everyone and @here, shows covered, as Content Warning's, until it's clicked. |
| [menu_folds](../../crates/backcord-iced/src/menu_folds.rs) | 466 | Context menus' folded sections: a long menu (more than FLAT rows) keeps its most used rows on top and its destructive one at its foot, and puts the rest under headers (Notifications, Server, Moderation, More…) that unfold in place, their rows indented under them, with a click, Enter or Right, and fold again with a click, Enter or Left. |
| [menus](../../crates/backcord-iced/src/menus.rs) | 2,937 | Context menus (a message's, the composer's, a place's, someone's). |
| [mermaid](../../crates/backcord-iced/src/mermaid.rs) | 523 | Mermaid Diagrams, in Plugins (settings/pages/reply_extras_page.rs): each mermaid code block of the messages loaded is drawn as a picture under its message. |
| [message](../../crates/backcord-iced/src/message/mod.rs) | 6,953 | One message's content in the timeline: the gutter (the author's avatar, a notice's icon, the time beside a grouped message under the pointer, a reply's spine), the line above (the reply it quotes, the command it answers), the author line, the text in its blocks, (edited), picture previews (GIFs playing), and reaction chips with who reacted in their tooltips. Parts: attachments 1,075, embed 629, reaction_chips 476, tc 449, invite 276, linked 268, hover_bar 259, glow 252, upload_bar 227, event 205, quest 180, activity 141, game_invite 130, sounds 121, gift 87 |
| [message_changes](../../crates/backcord-iced/src/message_changes.rs) | 590 | What changed in a message, word by word: Show Changes in the menu of one Message Logger kept the earlier versions of; Compare, for two messages picked together, and Message Compare's Pick to Compare, for two of any conversations; and Changed Words, which marks them in the chat and in the Message Log. |
| [message_log](../../crates/backcord-iced/src/message_log.rs) | 761 | Message Log: Message Logger's log (backcord_core::message_log) in a window, opened from Message Logger's settings: the messages deleted and edited it caught, the newest first, searched by words, people and places, and filtered to the deleted, the edited or the ghost pings. |
| [message_page](../../crates/backcord-iced/src/message_page.rs) | 582 | Messages picked together (timeline/picks.rs) as a clean page: Save as Picture draws them on the dark ground Quote as Image has, Save as PDF in ink on white A4 sheets. |
| [message_tools](../../crates/backcord-iced/src/message_tools.rs) | 151 | Message menu tools: Export Message's file, Find Reply's and Last Active's messages to jump to. |
| [messenger_skin](../../crates/backcord-iced/src/messenger_skin.rs) | 606 | Messenger Skin (settings/pages/fun_extras_page.rs): in Direct Messages the sidebar shows a buddy list, as the old messengers did: the friend groups made in Friends first, then everyone else by status, then the group chats. |
| [mfa](../../crates/backcord-iced/src/mfa.rs) | 344 | Discord's "Multi-Factor Authentication" prompt: for a request Discord holds back until this account confirms, with a code from an authenticator app or a text, the password, or a backup code; then the request goes again. |
| [missed](../../crates/backcord-iced/src/missed.rs) | 437 | What did I miss, in Plugins: from the bar over a channel's unread messages, a panel of those that mention this account, answer it, or have the most reactions. |
| [mod_tools](../../crates/backcord-iced/src/mod_tools.rs) | 438 | The moderation plug-ins, each off unless turned on in Settings → Plugins: Voice Chat Utilities (a voice channel's menu disconnects, mutes, unmutes or moves everyone in it), Punishment Commands (someone's menu writes a moderation bot's command about them in the composer, to send or not), Fast Delete Channels (a trash can on a channel's row, which asks first), Better Ban Reasons (your own reasons in the ban dialog) and Staff Scanner (staff marked in voice lists, and told of as they join your voice channel). |
| [mod_undo](../../crates/backcord-iced/src/mod_undo.rs) | 207 | Undo Moderation Actions' bar and menu row (settings/pages/ channel_extras_page.rs has its switch): once Discord took something this account did to members or to channels' permissions, a bar at the window's foot says it for ten seconds with Undo beside it; the server's menu keeps Undo for the last one. |
| [mod_view](../../crates/backcord-iced/src/mod_view.rs) | 869 | Mod View's window, Discord's panel on a member for a server's moderators: who they are, then Account (when they joined Discord and the server, and how), Discord's signals on them, their roles (taken away by their X and given by Add Role where this account may), the permissions Discord calls elevated that they hold with All opening Permissions Viewer, Server Activity (their newest messages, each jumping to itself, and their messages or links in the search), what moderators did to them lately as Audit Log words it, and the moderation their menu offers as buttons. |
| [modify_attachment](../../crates/backcord-iced/src/modify_attachment.rs) | 575 | Modify Attachment: a file waiting to go with the next message, from its tile's pencil, as Discord's attachment modal has it: its Filename, its Description (Alt Text) for a picture, and Mark as spoiler where the room has spoilers, then Cancel and Save. |
| [moments](../../crates/backcord-iced/src/moments.rs) | 145 | Waiting for a moment, or for news, rather than looking each second whether it came. |
| [moving](../../crates/backcord-iced/src/moving.rs) | 390 | A GIF or a video of the person's own that plays forth and back (Moving): the window's background and the DM home's icon, both chosen in Themes. |
| [music_previews](../../crates/backcord-iced/src/music_previews.rs) | 375 | Music Previews (settings/pages/outside_services_page.rs): under a message with a Spotify, Apple Music, Deezer or Tidal link, a button that plays the song's 30-second preview. |
| [mute_topics](../../crates/backcord-iced/src/mute_topics.rs) | 392 | Mute Topics (settings/pages/mute_topics_page.rs): "Mute This Conversation" in a message's menu keeps it and the replies under it quiet for some hours, and "Mute Words Here" in a chat's menu keeps the messages there with some words quiet. |
| [name_tags](../../crates/backcord-iced/src/name_tags.rs) | 496 | What shows by a person's name with Extra Features' Show Me Your Name, Show Roles in Chat and Staff Tags: their other names, their highest role in its colour, and whether they own, administer or moderate the server. |
| [notices](../../crates/backcord-iced/src/notices.rs) | 600 | In-app notifications: while BACKCORD is in front on another conversation, a message that notifies shows as a card in the window's bottom-right corner, with who wrote and what, as Discord's in-app notifications do; a desktop notification shows only while BACKCORD is behind. |
| [outside_services](../../crates/backcord-iced/src/outside_services.rs) | 973 | What the integrations of settings/pages/outside_services_page.rs do: Anime and Manga Search asks Kitsu or MyAnimeList (through Jikan) for a title and keeps what came for its dialog; Aurora RGB Lighting posts the account's state to Project Aurora on this PC as it changes; DM by User ID opens the DM with whoever has the id written. |
| [outside_window](../../crates/backcord-iced/src/outside_window.rs) | 166 | What the plug-ins of settings/pages/outside_window_page.rs do in the window: IRC Bridge and Folder Mirror run beside it while on, in the main window alone (not in Pop Out Chat's windows, nor in the preview), and stop when turned off. |
| [overlay](../../crates/backcord-iced/src/overlay.rs) | 956 | The game overlay, as Discord's: who is in the call and who speaks, and text chat notifications, over whatever is in front, games included. |
| [own_order](../../crates/backcord-iced/src/own_order.rs) | 829 | My Channel Order (settings/pages/place_tools_page.rs, off unless turned on): an order of a server's channels and categories of one's own, on this computer alone. |
| [paint](../../crates/backcord-iced/src/paint.rs) | 1,281 | Pixels the client makes itself, once, in the renderer's own format, so the renderer takes them as they are: status dots, icons, pictures fitted to the size they show at, Twemoji's pictures, and display names with their style's effects (gradients and strokes, which iced's text can't draw). |
| [palette](../../crates/backcord-iced/src/palette.rs) | 1,140 | The command palette: the quick switcher with a search starting with >, which Ctrl+Shift+K or a keybind opens. |
| [panel_windows](../../crates/backcord-iced/src/panel_windows.rs) | 802 | The member list, the search's results and a DM's profile, each in a window of its own that can go to another screen: a second window of this same BACKCORD, as a video popped out has, drawn from the same state, with no process, connection or copy of its own. |
| [people](../../crates/backcord-iced/src/people.rs) | 400 | The pieces every list of people is built from: a person's row (the avatar with its presence and decoration, the name in its style, the line under it), the name itself, the voice channel someone is in, and the small heading over a list. |
| [people_plus](../../crates/backcord-iced/src/people_plus.rs) | 295 | The people plug-ins' parts in the window (settings/pages/people_plus.rs has their switches): the menus' local looks and their dialogs, Message Listening Cover's album cover, Friend Tags' places in the quick switcher, and Server Profiles Toolbox's buttons in the profile editor. |
| [perf](../../crates/backcord-iced/src/perf.rs) | 1,113 | How long the window's work takes, written to the log every EVERY it works: redraws a second, and building the view, laying it out, stepping its animations and drawing it, on average and at worst, with the moving pictures' frames that weren't decoded in time, and what had the window drawn whole (Cause). |
| [permissions](../../crates/backcord-iced/src/permissions.rs) | 198 | Permissions Viewer's window: whose permissions and where at its top, what gives them all when something does (owning the server, Administrator), then Discord's groups, each permission with a green tick or a red cross and what gives or takes it: a role, a channel's override, a timeout. |
| [person_menu](../../crates/backcord-iced/src/person_menu.rs) | 1,365 | Someone's menu and the dialog it leads to: a right click on a member, a friend or Active Now's card, or a profile's More, lists what the core offers for them (Application::person_choices) in Discord's order, each row with its icon. |
| [person_wall](../../crates/backcord-iced/src/person_wall.rs) | 311 | Media Wall on one person (media_wall.rs): "Their files and links" in someone's menu, while Media Wall is on. |
| [picker](../../crates/backcord-iced/src/picker/mod.rs) | 5,438 | The expression picker: from the composer in a Discord room, a panel of three tabs over the composer (GIFs, Emoji, Stickers, 498 by 486, each grid under the tabs); from the composer elsewhere, the edit or a message's Add Reaction, the emoji alone at its reaction popup's size (408 by 432). Parts: emoji 1,447, gifs 857, kit 845, gif_tags 628, stickers 571 |
| [picks](../../crates/backcord-iced/src/picks.rs) | 386 | Several people picked with Ctrl and a click, in a voice channel's list or the member list, or many at once: Shift and a click picks everyone in voice listed between the last picked and that one, and a voice channel's menu, for its moderators, everyone in it. |
| [pictures](../../crates/backcord-iced/src/pictures.rs) | 5,651 | Pictures in the UI's own buffers, and the pictures the client makes. Parts: decoding 1,372, packing 735, tape 649, packing/wide 398, budget 82 |
| [pip](../../crates/backcord-iced/src/pip.rs) | 228 | Picture in Picture, in Plugins: the message's video playing goes in a small window of its own that floats above other apps, and keeps playing while BACKCORD is minimized. |
| [place_menus](../../crates/backcord-iced/src/place_menus.rs) | 1,669 | The menus of places: a server's (from its name over the channels), a channel's, a category's or a DM's (a right click on its row), built from the core's menu_choices: Discord's wording, each row with its icon, a line between groups, and Copy ID only with Developer Mode on. |
| [place_tools](../../crates/backcord-iced/src/place_tools.rs) | 747 | Workspaces and Server Hours (settings/pages/place_tools_page.rs): which servers the rail leaves out, by the workspace shown or by the clock. |
| [playback](../../crates/backcord-iced/src/playback.rs) | 1,989 | What plays in the timeline. |
| [plugin_batches](../../crates/backcord-iced/src/plugin_batches.rs) | 249 | The batches of plug-ins, in one list, and what's made of it. |
| [plugin_playground](../../crates/backcord-iced/src/plugin_playground.rs) | 411 | Plugin Playground's dialog (settings/pages/fun_extras_page.rs): an editor for a Luau plug-in, its name and permissions, the made-up events and commands to try it with, and the console of what it did; the sandbox it runs in is backcord_core::playground_sandbox. |
| [polls](../../crates/backcord-iced/src/polls.rs) | 716 | Discord polls on messages, shown after Discord's client: the question and its answers to pick, and once this account voted, the poll closed or "Show results" was clicked, each answer's share of the votes, and a click on an answer, or on the votes so far, shows who voted. |
| [predict](../../crates/backcord-iced/src/predict.rs) | 839 | Word Suggestions, in Plugins: as a phone's keyboard does, up to three words over the composer, under Message Preview's box, that finish the word being typed or follow the last one. |
| [profile](../../crates/backcord-iced/src/profile/mod.rs) | 15,730 | Profiles: the card a member's line, a message's author or a friend opens; the same card docked beside a one-to-one DM; and the full profile over the window, the card down its left and tabs of what they do and share. Parts: body 2,496, editor/mod 1,878, name_style 1,204, editor/card 986, wishlist 965, editor/wardrobe 877, full 779, typing_style 693, look 673, editor/board 661, cosmetic 635, editor/styles 592, editor/menus 568, editor/badges 541, activity 424, editor/colour 199 and 1 more |
| [quest_bar](../../crates/backcord-iced/src/quest_bar.rs) | 121 | The Quest bar, as Discord has it over the account's card: one quest (QuestsPage::bar), its game's tile and name, and under it its reward, how far it got or that the reward waits. |
| [questify](../../crates/backcord-iced/src/questify.rs) | 645 | Questify in the window (credits in THIRD_PARTY.md): an entry of Extra Features, on unless turned off. |
| [quick_tools](../../crates/backcord-iced/src/quick_tools.rs) | 307 | Three small plug-ins in the window (their settings are settings/pages/quick_tools.rs): Quick Delete's key, which deletes this account's newest message in the open channel without asking; Send Timestamps' button beside the composer, its dialog that inserts a Discord timestamp (<t:SECONDS:STYLE>) and its key that turns the times written in the draft into timestamps; and Game Activity Toggle's gamepad on the account card, which shares the game played or stops. |
| [quiet_chats](../../crates/backcord-iced/src/quiet_chats.rs) | 86 | Quiet Chats Folder (settings/pages/place_tools_page.rs, off unless turned on): at the end of the direct messages, a folder of those that are muted or had no message for a while. |
| [quote](../../crates/backcord-iced/src/quote.rs) | 269 | Quote as Image: a picture of a message, the author's avatar beside their name and the text, drawn with the interface's font, ready to send. |
| [rail](../../crates/backcord-iced/src/rail.rs) | 3,242 | The server rail down the window's left, with its Discord look: the DM home (the app's logo), a line, the DMs with unread messages, then each server and folder, then the tile that adds a server. Parts: view 967, items 524, home_icon 235 |
| [reactions](../../crates/backcord-iced/src/reactions.rs) | 468 | Who reacted: a message's reactions down the left, the most first, and the people who reacted with the one chosen, a page at a time as the list nears its end; this account's own reaction, or as a moderator anyone's, can be taken off. |
| [reading](../../crates/backcord-iced/src/reading.rs) | 167 | Reading mode: the conversation alone, larger, with no list at its sides, turned on and off by F9 (shortcuts.rs). |
| [regex_tester](../../crates/backcord-iced/src/regex_tester.rs) | 158 | Regex Tester (settings/pages/inspect_tools_page.rs): under a regex code block, a field to try its pattern on a text, and what it found. |
| [reminders](../../crates/backcord-iced/src/reminders.rs) | 181 | Remind Me, as Discord's client has it: a message's menu offers its times (in 30 minutes, an hour or four, tomorrow or next Monday at 9:00, or Custom...), Edit Reminder and Remove Reminder once it has one; the inbox's Reminders offers them again as Snooze Reminder. |
| [reply_chain](../../crates/backcord-iced/src/reply_chain.rs) | 228 | Reply Chain, in Plugins (off at first): a message's menu shows the replies it's one of in order beside the chat, in the member list's place: what it answers back to the first message, then it and the loaded answers to it. |
| [reply_extras](../../crates/backcord-iced/src/reply_extras.rs) | 910 | What the plug-ins of settings/pages/reply_extras_page.rs do. |
| [report](../../crates/backcord-iced/src/report.rs) | 554 | Report Message, Report User and Report User Profile's dialog. |
| [retro_discord](../../crates/backcord-iced/src/retro_discord.rs) | 204 | Retro Discord (settings/pages/fun_extras_page.rs): Discord as it looked from 2015 to 2018, made a theme of the person's own, "Discord 2017 (Retro)", which Themes lists with the others. |
| [risky_tick](../../crates/backcord-iced/src/risky_tick.rs) | 77 | The risky plug-ins' tick, as one needs it: Hop On's pages opened, the voice automations' timers (Exit Sounds, Auto Mute, the second tries of Auto Unmute, Anti-Disconnect and Anchor), each at its moment, and the mass actions' progress shown as it goes. |
| [saved_groups](../../crates/backcord-iced/src/saved_groups.rs) | 504 | Saved Groups, in Plugins (settings/pages/reply_extras_page.rs). |
| [saved_replies](../../crates/backcord-iced/src/saved_replies.rs) | 260 | Saved replies with blanks in the composers (backcord_core::saved_replies): Enter on /name, its Chat Button or its row in the / list puts the text in the composer with its first blank selected, for typing to take its place; Tab and Shift+Tab go round those left, and Enter sends once none is. |
| [search](../../crates/backcord-iced/src/search.rs) | 2,038 | Searching messages: the header's box, Enter searching the DM or the channel's server, and what it found beside the conversation, as Discord's results show it: how many, a Sort menu (Newest, Oldest, Most Relevant), each run of results in one channel under that channel's name, the words searched for highlighted, results from people blocked or ignored behind a row that shows them, and 25 a page with Discord's pages under them. |
| [search_filters](../../crates/backcord-iced/src/search_filters.rs) | 1,128 | Discord's Filters dialog for a search, opened by the popout's More filters or Add search filters, or the results' Filters button. |
| [search_popout](../../crates/backcord-iced/src/search_popout.rs) | 1,511 | The popout under the header's search box, as Discord's opens while the box has the keys. |
| [seasons](../../crates/backcord-iced/src/seasons.rs) | 646 | Auto Theme Switcher's seasonal looks: a few times of the year, each off until turned on, with something drawn that falls or floats over the window (snow, petals, fireflies, leaves, embers, glitter, all quads made here) and, if chosen, a theme of its own. |
| [secret_chat](../../crates/backcord-iced/src/secret_chat.rs) | 230 | Encrypted Messages' dialog, from a Discord chat's menu while it's on in Settings › Security: the chat's password, shown or hidden, and whether what's sent there goes encrypted; Save, Remove Password and Cancel. |
| [sendguard](../../crates/backcord-iced/src/sendguard.rs) | 786 | Secret Guard, Undo Send and Confirm Mass Mentions, in Plugins › Writing and sending. |
| [server_archive](../../crates/backcord-iced/src/server_archive.rs) | 76 | Server Archive (settings/pages/inspect_tools_page.rs): a channel of a server of yours kept as a personal archive. |
| [server_dialogs](../../crates/backcord-iced/src/server_dialogs.rs) | 7,526 | The dialogs a Discord server's, category's or channel's menu opens: the invite link, Join a Server and a clicked invite's, and making, copying or deleting a channel or category, which asks before leaving a server or group too, and whether a channel dragged into a category takes its permissions. Parts: events 1,343, quests 933, membership 701, notifications 375, new_server 305, explore 295, clean_up 246, guide 194, call_sound 168, stage 156, copy_expressions 122 |
| [server_plugins](../../crates/backcord-iced/src/server_plugins.rs) | 666 | Message and server plug-ins, in the window: Auto Jump to Message, Dead Members' and Show Badges in Chat's marks by a name, Reaction Tracker's and Save User GIFs' rows in someone's menu, Boost Counts' and Mutual Server Members' rows in a server's, Server Pruner's figures in Bulk Actions, Better Invites' line on an invite's card, Context Menu Select Fix, and Who Reacted's faces in reaction chips. |
| [server_settings](../../crates/backcord-iced/src/server_settings/mod.rs) | 23,701 | A Discord server's settings: on the settings frame (sheet.rs), the pages this account may change down the left under Discord's groups, headed by the server's name, with Delete Server last for its owner; the open page on the right, and Discord's bar over its foot once its draft differs from what Discord has. Parts: moderation 2,023, profile 1,712, people 1,709, expressions 1,684, community/onboarding 1,300, community 1,283, automod 1,252, roles/editor 1,243, selection 1,176, webhooks 1,157, command_permissions 841, server_tag 773, roles/mod 723, roles/list 671, applications 572, soundboard 535 and 13 more |
| [server_themes](../../crates/backcord-iced/src/server_themes.rs) | 196 | A theme for one server ("Theme here" in its menu): entering it, the window turns to that theme under the veil Auto Theme Switcher uses, and leaving it, back to the one chosen in Themes, which is never written over (Themes::here). |
| [server_wallpapers](../../crates/backcord-iced/src/server_wallpapers.rs) | 200 | A wallpaper for one server ("Wallpaper here" in its menu): entering it, its picture takes the background's place, and leaving it the usual one comes back. |
| [settings](../../crates/backcord-iced/src/settings/mod.rs) | 73,829 | Settings, with its Discord look: a card over the dimmed window, the sections down its left under the account and a search, in the groups and the order of Discord's own settings and BACKCORD's after them (Account folding its three pages under it, as Discord's own sidebar does), which build this is at their foot, and the chosen section's page on the right under its title and the close button. Parts: appearance 3,365, pages/mod 3,219, voice 2,884, search 2,652, pages/tool_plugins 2,247, backup 2,241, backup/copies 1,582, pages/extras/cards 1,496, backup/rules 1,433, events 1,390, pages/account_security 1,323, theme_preview 1,314, pages/billing 1,255, backup/shared 1,251, pages/extras 1,228, pages/risky_plugins 971 and 105 more |
| [shader_background](../../crates/backcord-iced/src/shader_background.rs) | 1,346 | Animated Background (settings/pages/fun_extras_page.rs): a shader pack drawn by the GPU under the whole window, the window's grounds letting it through. |
| [shell](../../crates/backcord-iced/src/shell.rs) | 2,569 | The window, which closing to the tray drops and opening makes again, and what keeps BACKCORD running meanwhile: the tray icon, notifications, a later start handing over its link, and zooming the window. |
| [shop](../../crates/backcord-iced/src/shop.rs) | 2,482 | Discord's Shop, a screen of the DM list as in Discord's desktop client: a search, filters by kind and Orbs, an order, and the products by category as cards that preview each on this account's own avatar or name, with their price in money and Orbs and whether they're owned. |
| [shortcuts](../../crates/backcord-iced/src/shortcuts.rs) | 1,206 | Discord's keyboard shortcuts in the window (docs/client/navigation.md#keyboard-shortcuts), with Discord's default keys: moving through channels, unread channels, channels with mentions and servers, marking read, the inbox, pins, the member list, the pickers, uploading, a voice message, a thread, and Keyboard Combos, the list of them all (Ctrl+/). |
| [sidebar](../../crates/backcord-iced/src/sidebar/mod.rs) | 7,660 | The sidebar beside the rail, with its Discord look: on the DM home the search field, Friends and Requests, the "Direct Messages" heading and each DM with its person's presence and what they're up to; in a server its name (which opens its menu), then its channels under their categories, which fold, with who is in each voice channel under it. Parts: channels 1,486, rows 1,316, unfold 771, lead 546, voice 488, folders 470, dm_motion 388, dms 364, favorites 258, own_order 257, top 223 |
| [signin](../../crates/backcord-iced/src/signin.rs) | 3,456 | Signing in: a centred card on the theme's ground. Parts: recover 661, register 362 |
| [sleep_parts](../../crates/backcord-iced/src/sleep_parts.rs) | 138 | What wasn't used for ten minutes (UNUSED) goes, where it comes back by itself, from the disk or drawn again: the emoji picker's pictures, styled names nobody saw, the previews of messages of closed chats, and, once nobody used BACKCORD at all for that long, the avatars and icons off screen. |
| [slot](../../crates/backcord-iced/src/slot.rs) | 115 | Where a screen the window opens lives while it's open: a Slot, emptied only through Slot::close, which runs the screen's own close, so nothing it started outlives it. |
| [small_tools](../../crates/backcord-iced/src/small_tools.rs) | 785 | What the small tools of settings/pages/small_tools_page.rs do: Discord Status asks discordstatus.com for Discord's open incidents and says so in the notice over the conversation; World Clock writes the title bar's clock; Voice State Export writes the call to a file as it changes; Copy Spotify Song copies a song and saves its cover; Image Colour Picker reads a point of the viewer's picture. |
| [smooth](../../crates/backcord-iced/src/smooth/mod.rs) | 4,607 | AI Smoothness (Fluidità IA), from a camera's or stream's menu: between each two of its frames, pictures made by a neural network (rife, on the GPU by gpu), so a camera filmed at 20 or 30 frames a second moves at 60 pictures a second. Parts: gpu 1,869, tests 1,566, reference 295, rife 145 |
| [sound_extras](../../crates/backcord-iced/src/sound_extras.rs) | 1,358 | What the plug-ins of settings/pages/sound_extras_page.rs do: Stream Crop says what shape a watched stream is cut to; Place Sounds keeps a notification sound for a person, a server or a channel, plays it and shares them as a pack, and one for a word a message says; Trophies counts what's done in BACKCORD; and Taskbar Call Buttons tells the desktop what its buttons show. |
| [spelling](../../crates/backcord-iced/src/spelling.rs) | 261 | The composer's spellcheck (docs/client/writing.md#spellcheck): the core's speller for the languages chosen, made as the window opens or the choice changes and let go of when it's turned off, which the fields ask what to mark (field::Spelling), and the menu's rows for a misspelled word: its suggestions, Add to Dictionary, and Spellcheck and Languages, as Discord's text menu has them. |
| [split](../../crates/backcord-iced/src/split.rs) | 99 | Side by Side (Plugins): two conversations in one window. "Open beside" in a channel's or DM's menu keeps it at the right of the open one, in the place a thread shows in (thread.rs), with that timeline and composer: its own scroll, draft, reply and files. |
| [split_cuts](../../crates/backcord-iced/src/split_cuts.rs) | 707 | Where a message too long for Discord is cut, chosen by hand: from the composer's counter past the limit, with Plugins' Split Long Messages on, a dialog has the text line by line and a bar over each message it goes as. |
| [status](../../crates/backcord-iced/src/status.rs) | 1,659 | The account's popover, with its Discord look, and the custom status's dialog. |
| [status_cycler](../../crates/backcord-iced/src/status_cycler.rs) | 96 | Status Cycler, in Extra Features: one's Discord custom status changes to the next of the statuses listed, every so often (a minute at least), round and round while it's on. |
| [status_plugins](../../crates/backcord-iced/src/status_plugins.rs) | 476 | What the status plug-ins do while the window runs (settings/pages/presence_plugins.rs keeps their switches): Wellbeing's count and break reminder, Steam Status Sync, DeArrow's titles as they come, and Spotify Activity Toggle's button on the account card. |
| [stream_proof](../../crates/backcord-iced/src/stream_proof.rs) | 1,050 | Stream Proof: while on, messages hide on this screen until one is shown with a click (Local Blur), captures leave the window out on Windows (Blackout Stream), and it comes on by itself while this account goes live (Auto Stream Proof) or, where chosen, while OBS or XSplit runs here. |
| [suggest](../../crates/backcord-iced/src/suggest.rs) | 1,165 | Suggestions over the field being written in: the people, roles or channels an @ or # word may mention (the core's mention_suggestions), or the emoji a :name word may be (backcord_core::emoji::suggestions) and, in the composer where Chat's "Show stickers in autocomplete results" is on, the stickers named for it (Application::sticker_suggestions), one of which is sent at once as the word leaves the draft. |
| [swaps](../../crates/backcord-iced/src/swaps.rs) | 1,096 | A window's new pictures without the rest of it: when only moving pictures (avatars, emoji, decorations, GIFs), a call's video, Animated Background or a widget's own moving part (a fire, a glow, the typing dots, a clock's words: widgets::parts) ask for a redraw, no widget is asked anything. |
| [switcher](../../crates/backcord-iced/src/switcher.rs) | 1,591 | Three dialogs over the dimmed window: the quick switcher (Ctrl+K), New message, and Create a Poll. |
| [sync](../../crates/backcord-iced/src/sync.rs) | 2,338 | Taking in what changed in the core's state, and what follows from it: the rows' heights, the member list held while people change, the rows in view reported to the core, and the pictures the built rows want, asked for in batches. |
| [sysplus_awake](../../crates/backcord-iced/src/sysplus_awake.rs) | 23 | Keep Awake in Calls: while this account is in a voice call, where it also watches and sends streams, the desktop is asked to keep the system from sleeping while idle and, unless that's turned off, the display on (Desktop::keep_awake; the root crate's sysplus_awake.rs). |
| [sysplus_safe](../../crates/backcord-iced/src/sysplus_safe.rs) | 446 | Safe Mode and the culprit finder, in the window. |
| [system_theme](../../crates/backcord-iced/src/system_theme.rs) | 137 | Themes' "Match Windows' light or dark": while it's on, a light theme shows while Windows' apps are light and a dark one while they're dark. |
| [system_tools](../../crates/backcord-iced/src/system_tools.rs) | 496 | What the system tools of settings/pages/system_tools_page.rs do: Command-Line Actions runs a keybind's action a later start hands over; Authenticator adds, removes and copies TOTP codes; Memory Ceiling checks BACKCORD's memory against its ceiling; Startup Integrity Check keeps layout.json's checked copy; VLESS Tunnel starts Xray-core before Discord connects (tunnel.rs). |
| [table_paste](../../crates/backcord-iced/src/table_paste.rs) | 519 | Paste Tables, in Plugins: cells copied from a spreadsheet or a web page, which every program puts on the clipboard as lines of cells between tabs, are pasted as they are, and a bar over the composer then offers them as a table: lined up in a code block, or as the Markdown table BACKCORD draws. |
| [tabs](../../crates/backcord-iced/src/tabs.rs) | 825 | Channel tabs, as Discord's: several channels and DMs kept open in tabs across the title bar BACKCORD draws, each a reference to its room and nothing loaded for it until it's chosen. "Open in New Tab" in a channel's or DM's menu, a middle click on one in the sidebar, or Ctrl+T opens one; going somewhere puts it in the tab in front, or in a new tab after it when that one is pinned. |
| [tag_card](../../crates/backcord-iced/src/tag_card.rs) | 503 | A server tag's card, as Discord's: a click on a tag beside a name in a message or on a profile opens the card of the server the tag is from, under the press. |
| [terminal](../../crates/backcord-iced/src/terminal.rs) | 636 | The Terminal theme's layout: a terminal client's look drawn in the window. |
| [tests](../../crates/backcord-iced/src/tests/mod.rs) | 88,939 | The window driven through iced_test's headless simulator, on the core's preview: each test builds the view, clicks and types into it as a person would, and hands the messages that came out to App::update, as iced's runtime does. Parts: writing 3,387, timeline 3,373, people 3,279, server 3,013, shell 2,687, calls 2,364, calls_tiles 2,334, menus 2,264, media 1,863, navigation 1,856, settings_themes 1,628, settings_voice 1,624, header 1,536, editor 1,391, flicker 1,379, calls_menus 1,298 and 141 more |
| [text_extras](../../crates/backcord-iced/src/text_extras.rs) | 874 | The text side of the "text_extras" plug-ins (settings/pages/text_extras_page.rs): ANSI Colours, Greentext, Highlight Words, Script Badge, Bridge Names, Edit Messages Locally, Colour Text's command and Custom Quote's format. |
| [text_tools](../../crates/backcord-iced/src/text_tools.rs) | 185 | View Raw, Decode Base64 and Unit Converter, in Plugins: each adds a row to a message's menu that shows, in a dialog, the message as written, the base64 in it decoded, or its measures in the other system, with Copy. |
| [theme_kits](../../crates/backcord-iced/src/theme_kits.rs) | 950 | The era themes' looks beyond their colours (see "Era themes" in docs/themes.md): Y2K, Frutiger Aero, Windows XP and Windows 7 each lay a wallpaper under the window (a picture of one's own in the wallpapers folder, else the one built in, else one painted here from shapes and gradients) and let it through their grounds as glass; each has its emoji set, made of Twemoji's (emojiplus_packs::Style), and its icon pack (icon_pack). |
| [themes](../../crates/backcord-iced/src/themes.rs) | 313 | The themes the window shows: one of the core's (backcord_core::theme) made the kit's Theme. |
| [thread](../../crates/backcord-iced/src/thread.rs) | 1,606 | A Discord thread beside the open channel, in place of its member list, as Discord opens a thread from a message: its header (More, Open in full view, Close), its timeline, and a composer of its own with the reply's bar and files; and Discord's "New Thread" form in the same place: the message it starts from, its name, whether it's private, and the first message. |
| [timeline](../../crates/backcord-iced/src/timeline/mod.rs) | 5,812 | The conversation and its timeline: messages as virtualized rows grouped as Discord groups them, a new day's date and the "New" divider above the first unread message, the history's edge (earlier messages loading, or the conversation's start and Discord's welcome), a mention's marigold tint, and the bars that jump to the first unread message and back to the present. Parts: view 1,193, rows 991, selection 613, scroll 522, picks 342, keys 342, fresh 205, clocks 195, vim 164, flash 131 |
| [translate](../../crates/backcord-iced/src/translate.rs) | 743 | Translating messages, with a service chosen in Settings' Language (settings/pages/language.rs): a message's menu offers Translate, and the translation shows under the message's text until Revert Translation; with Translate before sending on, Enter in the composer shows what was written translated in a bar over it, and Enter again or Send translation sends that. |
| [tts_panel](../../crates/backcord-iced/src/tts_panel.rs) | 383 | Parla con Loquendo's panel: Ctrl+Shift+L opens it over the window, or a keybind's Toggle Speak with Loquendo from any app, and nothing else does: no menu or button shows it. |
| [tunnel](../../crates/backcord-iced/src/tunnel.rs) | 341 | How BACKCORD connects as it starts: through VLESS Tunnel's Xray or Security's proxy when either is on, and never around one that can't be used. |
| [typed_day](../../crates/backcord-iced/src/typed_day.rs) | 371 | A day written in words, in English or Italian, for Jump to Date: "last Friday", "3 settimane fa", "5 March", "13/10/2026". |
| [typing](../../crates/backcord-iced/src/typing.rs) | 778 | Who else is typing, just above the composer in the room the last message leaves under it: three dots under the avatars that rise and brighten in turn, and "Sam is typing..." in line with the messages' text, whose brightness breathes gently between half and full. |
| [unsent](../../crates/backcord-iced/src/unsent.rs) | 148 | The messages that didn't go, or wait to, in conversations not on screen: a bar over the composer names each with Go to, Send again and Delete, or Cancel while it still waits, so none is forgotten in a channel left behind. |
| [updates](../../crates/backcord-iced/src/updates.rs) | 1,425 | Updates: the desktop's Updates looks at the releases and installs one (desktop.rs); this asks for a look when the check is turned on, on Check now, once at start with the check on and every six hours after, shows what it found, and tells of a newer release once in a notification that opens About. |
| [uploads](../../crates/backcord-iced/src/uploads.rs) | 1,432 | Files that go with the next message: chosen in the system's file dialog (through the desktop's portal on Linux), pasted (files copied in a file manager, or a picture), or dropped on the window. |
| [upscale](../../crates/backcord-iced/src/upscale/mod.rs) | 3,532 | Upscale, from a camera's or stream's menu: its picture drawn sharper, and larger than it comes with more detail than a plain stretch. Parts: gpu 1,356, tests 1,244, ai 516 |
| [user_colors](../../crates/backcord-iced/src/user_colors.rs) | 148 | Custom User Colors, in Plugins: a colour of your own for anyone's name, in chat and in the member list, here only. |
| [vc_tools](../../crates/backcord-iced/src/vc_tools.rs) | 126 | The voice channel tools: their rows in someone's menu, Follow Me where this account may move members, Anchor and Share Ban Permission, each ticked while that person is chosen, the row's key (follow:ID, anchor:ID, shareban:ID) saying what menu_act changes in the risky plug-ins' settings; and Recent Ban's keys. |
| [video](../../crates/backcord-iced/src/video.rs) | 2,216 | Live video: the cameras in a call and a watched Go Live stream. |
| [video_windows](../../crates/backcord-iced/src/video_windows.rs) | 376 | Where the windows a video goes in alone were left (a stream or a camera popped out, Picture in Picture), and those of the panels (panel_windows): the next of its kind opens there, at that size, on that monitor. |
| [view_extras](../../crates/backcord-iced/src/view_extras.rs) | 475 | What the window does for the plug-ins of settings/pages/view_extras_page.rs: No Minimum Window Size's least size, Date Viewer's line under the member list and Zoom per Account's levels. |
| [voice_note](../../crates/backcord-iced/src/voice_note.rs) | 768 | Voice messages from the composer: its microphone button records one (backcord_core::recorder) on the microphone chosen for calls, showing in the field's place how long it has gone and how loud it is, with Stop and Cancel. |
| [ways_around](../../crates/backcord-iced/src/ways_around.rs) | 283 | Channel Peek and Mouse Gestures (settings/pages/ways_around_page.rs), both off unless turned on. |
| [web_extras](../../crates/backcord-iced/src/web_extras.rs) | 558 | What the plugins of settings/pages/web_extras_page.rs do in the window: Share to a Browser's link buttons, and Page Preview's button and card under a message's links, or its panel beside the chat. |
| [web_video](../../crates/backcord-iced/src/web_video.rs) | 828 | A YouTube, TikTok or Instagram video playing in its message's card, as Discord's client plays it: the card's picture gives way to the site's own player (backcord_core::web_video), in the desktop's web view (Desktop::open_web_video, WebView2 on Windows), a window of its own over BACKCORD's that follows the picture's place. |
| [when_animated](../../crates/backcord-iced/src/when_animated.rs) | 94 | When moving pictures play, in one place: avatars, decorations, nameplates, effects, banners, emoji, stickers and GIFs, wherever they show (everywhere, which pictures::plays asks). |
| [window_bar](../../crates/backcord-iced/src/window_bar.rs) | 2,716 | The title bar BACKCORD draws in place of the desktop's, with its Discord look: Back and Forward, where BACKCORD is in the middle, Stream Proof's button (where Extra Features put it), Inbox and Help, then minimize, maximize and close. |
| [word_diff](../../crates/backcord-iced/src/word_diff.rs) | 299 | What changed between two texts, word by word: Changed Words, Show Changes and Compare (message_changes.rs) mark it. |
| [writing_extras](../../crates/backcord-iced/src/writing_extras.rs) | 967 | What the "text_extras" plug-ins do outside a message's text (settings/pages/text_extras_page.rs): Custom Quote's and Edit Messages Locally's rows in a message's menu, External Editor's in the composer's, their dialog, Skip Confirmations' and Confirm First's hold on what the window asks of the core, and Auto-Save Files. |
| [xs_overlay](../../crates/backcord-iced/src/xs_overlay.rs) | 52 | XSOverlay, in Plugins: notifications go to XSOverlay too, the VR overlay, through the notification API it listens for on this PC (UDP port 42069). |

### backcord-iced-kit

| Module | Lines | What it is |
|---|---|---|
| [access](../../crates/backcord-iced-kit/src/access.rs) | 88 | What Settings' Accessibility changes in how things are drawn: links always underlined, marks on the switches, colours less saturated, and greens in a colour that's told from red without seeing either. |
| [bidi](../../crates/backcord-iced-kit/src/bidi.rs) | 322 | Where parts of shaped text are when some of it runs right to left, as Arabic and Hebrew do: a selection's boxes and the caret. |
| [canvas](../../crates/backcord-iced-kit/src/canvas.rs) | 191 | Pixels the kit makes itself, in the renderer's own format, so the renderer takes them as they are: a Canvas drawn in premultiplied BGRA, the icons rasterised from SVG, and the handle iced draws. |
| [controls](../../crates/backcord-iced-kit/src/controls.rs) | 2,040 | The controls every screen shares, styled from the theme: the button of dialogs and forms, the single-line field, the style of a button that lights only under the pointer (icon buttons, menu and list rows), a menu's row and panel, the layer that takes a click outside an overlay, and the tooltip. |
| [dialog](../../crates/backcord-iced-kit/src/dialog.rs) | 202 | The frame every dialog is drawn in: over the dimmed window (dialog), or over a server's or channel's settings (panel), with its head, its buttons and the card of what it found. |
| [elide](../../crates/backcord-iced-kit/src/elide.rs) | 1,069 | A line of text cut to the room it has, ending in "…": iced 0.14's text can only wrap or clip. |
| [field](../../crates/backcord-iced-kit/src/field.rs) | 3,872 | The composer's text field, and the picker's search field: a multi-line field that grows with its text up to ten lines, then scrolls to keep the caret in view. |
| [field_emoji](../../crates/backcord-iced-kit/src/field_emoji.rs) | 162 | Custom emoji in a field: shown as their pictures while being written, not as text. |
| [field_markdown](../../crates/backcord-iced-kit/src/field_markdown.rs) | 323 | Discord's Markdown as its message field shows it while you write: the marks stay, greyed, and what they mark takes its style. **bold** is bold between its stars, *italic* and _italic_ italic (*italic * too, as Discord closes a star after a space), ***both*** both, \code\` and fenced blocks in the monospace face, and a heading's line (# , ## , ### `) bold. |
| [fonts](../../crates/backcord-iced-kit/src/fonts.rs) | 1,344 | The fonts the window draws with, in a font system of the client's own. |
| [form](../../crates/backcord-iced-kit/src/form.rs) | 1,498 | The form kit: what Settings' pages, and the editors and server settings after them, are built of. |
| [frames](../../crates/backcord-iced-kit/src/frames.rs) | 50 | The frame trace, off unless BACKCORD_LOG=debug: under the target backcord::frames, each frame the CPU renderer presents (waiting for a buffer, the damage diff, the draw, the present, the area drawn and the area the compositor is told changed, -1 for the whole window) and each step a list's motion takes on a frame (widgets::scroll_view), times in microseconds since the window began, so a frame's lines line up. |
| [high_contrast_focus](../../crates/backcord-iced-kit/src/high_contrast_focus.rs) | 76 | High Contrast Focus: while the window's switch has it on, whatever has the keys (a field, the composer, a dialog's button picked with Tab or the arrows) is ringed in one strong colour and a thick line, in place of the theme's thin accent. |
| [i18n](../../crates/backcord-iced-kit/src/i18n.rs) | 1,508 | The interface's words: every label the screens draw goes through tr, which looks its English text up in the shown language's table and gives back that language's. |
| [icons](../../crates/backcord-iced-kit/src/icons.rs) | 2,477 | The client's icons, from the kit's icons/, and the pictures drawn of them: each at a size and colour drawn once and kept until the window goes or the theme changes. |
| [look](../../crates/backcord-iced-kit/src/look.rs) | 115 | What the kit's pieces draw with: the theme, the icons and the window's room. |
| [paragraph_breaks_tests](../../crates/backcord-iced-kit/src/paragraph_breaks_tests.rs) | 26 | The vendored cosmic-text's patch 7: a line that holds a paragraph's end other than a line break, and two directions, is shaped. |
| [piece](../../crates/backcord-iced-kit/src/piece.rs) | 1,729 | Text in the timeline that can be selected across messages: a press on a message's text starts a selection, dragging over others extends it through every author, time and text between, and Ctrl+C copies it. |
| [pointer_rests_tests](../../crates/backcord-iced-kit/src/pointer_rests_tests.rs) | 139 | The pointer's shape while the window is drawn frame after frame, which the patched iced_runtime asks the widgets for now and then (vendor/iced_runtime/src/user_interface.rs). |
| [popover](../../crates/backcord-iced-kit/src/popover.rs) | 488 | A widget with something that opens from it: suggestions over a field, a dropdown under its button, a menu over the composer's +. |
| [renderer](../../crates/backcord-iced-kit/src/renderer.rs) | 170 | Which renderer draws: tiny-skia on the CPU or wgpu on the GPU, both in the one build, chosen once as BACKCORD starts (choose), before any picture is made, as each takes its pixels in its own format. |
| [reorder](../../crates/backcord-iced-kit/src/reorder.rs) | 559 | A list whose rows are put in another order by dragging, as a server's roles are: a row is taken by its handle (a strip at its left), follows the pointer up or down over the others, lifted on a ground of its own, and where it's let go, rounded to whole rows, is where it moves to. |
| [shared](../../crates/backcord-iced-kit/src/shared.rs) | 98 | A setting the window switches for the whole program, kept in an atomic and read where it acts. |
| [sheet](../../crates/backcord-iced-kit/src/sheet.rs) | 597 | The frame of a server's and a channel's settings, laid out as Discord's: a layer over the whole window, the pages down its left on the sidebar's ground under their groups' headings, the chosen page beside them with the round close button and "ESC" at its right, and an editor's bar over the page's foot. |
| [style](../../crates/backcord-iced-kit/src/style.rs) | 339 | The small style helpers every view uses. |
| [swap_glyphs_tests](../../crates/backcord-iced-kit/src/swap_glyphs_tests.rs) | 103 | The vendored cosmic-text's patch 6: a fallback font's glyphs put in the missing ones' places in one walk are those its own way puts there. |
| [tag_badges](../../crates/backcord-iced-kit/src/tag_badges.rs) | 402 | Server Tag's badges, BACKCORD's own drawings of what each of Discord's badge types is called: two tones on a 32 px view box, filled with the badge's colours as it's drawn. |
| [testing](../../crates/backcord-iced-kit/src/testing.rs) | 75 | What the kit's own tests share: a message to send, and the fonts. |
| [theme](../../crates/backcord-iced-kit/src/theme.rs) | 395 | The window's colours, as every widget reads them, in iced's colour type, with the colours worked out from them. |
| [tile](../../crates/backcord-iced-kit/src/tile.rs) | 1,282 | A video tile, the one piece the call's stage, its large tile full screen, the picture in picture and a DM's call are built of: what fills it (a frame, someone's picture, a note), the speaking ring over it, a name chip at its foot, things at its top corners, and controls that show while the pointer is on it. |
| [timer](../../crates/backcord-iced-kit/src/timer.rs) | 13 | Messages that come later. |
| [typography](../../crates/backcord-iced-kit/src/typography.rs) | 295 | The window's type scale: each text style's size, line height and weight, and the face it's set in. |
| [viewer](../../crates/backcord-iced-kit/src/viewer.rs) | 186 | Something shown large over the whole window, the one piece the call's tile full screen and a message's video full screen are built of: a ground over everything, a bar along its top (a title and its buttons), what it shows fitted in the room left, and what goes under that (a video's controls). |
| [widgets](../../crates/backcord-iced-kit/src/widgets/mod.rs) | 28,794 | The client's own widgets: pictures drawn one to one (still and moving), a virtualized list's rows kept by key, a member row with its nameplate behind it, overlays placed in the window, a long body folded, a colour pad, and the widgets around one child (a layer of its own, the timeline's presses, drags, the wheel with Ctrl, autoscroll). Parts: motion 2,783, ghost 1,483, rail_motion 1,266, live 1,252, flames 1,196, flight 1,028, level 1,005, marquee 1,003, come 1,002, smooth 997, press 985, pointer 969, near 901, sorted 875, drag 816, tile_motion 798 and 26 more |

### backcord-core

| Module | Lines | What it is |
|---|---|---|
| [account_counts](../../crates/backcord-core/src/account_counts.rs) | 267 | What Voice Stats and Message Statistics count, each account's apart: shown and added to in memory, and written off the window's thread to a file of the login's own (backcord_discord::cache::Counts). |
| [activity_host](../../crates/backcord-core/src/activity_host.rs) | 1,318 | Discord's Activities (Putt Party, Watch Together, ...) run in BACKCORD as Discord's desktop client runs them: the shelf lists them, starting one asks Discord to launch it in the voice channel, and its page from {application}.discordsays.com opens in a web view of the desktop's. |
| [alert_history](../../crates/backcord-core/src/alert_history.rs) | 740 | Alert History: while it's on, each notification BACKCORD raised, those it kept quiet too, is kept with when it came, where from and what it said, so the inbox's History can list them. |
| [app_lock_file](../../crates/backcord-core/src/app_lock_file.rs) | 481 | App Lock as the data folders keep it, for the window (backcord-iced's app_lock.rs and account_lock.rs) and for what runs without one (backcord cli, backcord --headless): whose lock a folder is under, and the wrong passwords written. |
| [application](../../crates/backcord-core/src/application.rs) | 150,676 | Shared client behavior. Parts: tests/direct_messages 2,757, places 2,461, server_settings/mod 2,289, slash 2,281, tests/threads 2,252, tests/server_settings 2,206, tests/pickers 2,198, tests/unread 2,154, server_settings/audit_log 2,126, tests/calls 2,093, interactions 2,008, dispatch 1,967, rooms 1,916, discord_account 1,820, tests/links 1,810, tests/profiles 1,801 and 216 more |
| [attenuation](../../crates/backcord-core/src/attenuation.rs) | 639 | Attenuation, as Discord's: while people talk in a Discord call, or this account does, the other applications' sound (APPS, Windows) and the streams watched play lower, by the shares Settings chose (set), and come back once nobody has talked for a moment. |
| [audio_io](../../crates/backcord-core/src/audio_io.rs) | 4,480 | BACKCORD's own sound on this machine, outside LiveKit's calls: Discord voice, the input meter, ringing, BACKCORD's sounds, and a stream's or a video's sound. Parts: wasapi 1,981, pulse 676, lasting 611, silent 106, unsupported 81 |
| [audio_scope](../../crates/backcord-core/src/audio_scope.rs) | 97 | Audio Scope's tap (the window's audio_scope.rs): the last moment of what a voice message or a sound file plays, as a few points the window draws as an oscilloscope. |
| [authenticator](../../crates/backcord-core/src/authenticator.rs) | 377 | Authenticator (Settings → Plugins): the six- or eight-digit codes of TOTP (RFC 6238) for the keys kept, as an authenticator app on a phone shows them. |
| [auto_purge](../../crates/backcord-core/src/auto_purge.rs) | 254 | Solo media and Solo testo, two plug-ins in Settings › Plugins, each off until turned on: in a chat asked for, a run every so often deletes the messages that don't fit what it keeps. |
| [backend](../../crates/backcord-core/src/backend.rs) | 374 | Matrix and voice task ownership shared by native UI adapters. |
| [badge_farm](../../crates/backcord-core/src/badge_farm.rs) | 418 | BadgeFarmer (credits in THIRD_PARTY.md): Discord's Game Time, Game Variety and Streaming badges, their tiers, this account's progress on them, and what the settings ask of Discord to raise it. |
| [badge_spoofer](../../crates/backcord-core/src/badge_spoofer.rs) | 610 | Badge Spoofer, on this screen only: this account's own profile shows the Discord badges chosen in Settings' Extra Features, as if it had them. |
| [blocks](../../crates/backcord-core/src/blocks.rs) | 898 | A message's Markdown as Discord's client lays it out in blocks: headings, subtext, quotes and fenced code apart from the text between them. |
| [boomerang](../../crates/backcord-core/src/boomerang.rs) | 379 | A moving picture kept to be played forth and back (Boomerang): a GIF or a video chosen as the window's background or the DM home's icon. |
| [bot_manager](../../crates/backcord-core/src/bot_manager.rs) | 970 | Bot Manager (Settings → Plugins, developer_tools): the person's own bots, run as local programs from BACKCORD. |
| [botlogin](../../crates/backcord-core/src/botlogin.rs) | 20 | Bot Accounts: a bot's token as an account beside the people's (see backcord_discord::botlogin). |
| [broken_readers](../../crates/backcord-core/src/broken_readers.rs) | 357 | Broken data for this crate's readers that can be reached from outside their modules: pictures, animations, sounds, videos, themes and small files. |
| [browser_share](../../crates/backcord-core/src/browser_share.rs) | 1,006 | Share to a Browser (web_extras, settings/pages/web_extras_page.rs): while BACKCORD shares a screen, a window or a camera with Go Live, the same picture also goes to up to three people who open a link in Chrome, Edge or Firefox, with no account: a small web server of BACKCORD's own in the stream worker serves a page and the picture as Motion JPEG (multipart/x-mixed-replace), which every browser shows in an image. |
| [built_in](../../crates/backcord-core/src/built_in.rs) | 141 | Discord's built-in commands, as its client offers them in the / picker's "Built-In" section: /shrug, /tableflip and /unflip add their faces to the message, /me sends it in italics, /spoiler hides it, /tts sends it read aloud and /nick changes this account's nickname in the server. |
| [calendar](../../crates/backcord-core/src/calendar.rs) | 360 | Calendar, in Plugins: events of one's own with a note, once or again every day, week, month or year, and a reminder as each comes (or the minutes before it chosen). |
| [call_details](../../crates/backcord-core/src/call_details.rs) | 1,078 | The call's connection in words and lines, as the voice details popout shows it: the pings, the loss, the graph's steps, the privacy code's groups and how a shared screen goes out. |
| [calls](../../crates/backcord-core/src/calls.rs) | 463 | MatrixRTC and native media dependencies stay behind this module. |
| [camera](../../crates/backcord-core/src/camera.rs) | 1,267 | Cameras: listing them, and capturing one for a call or a Go Live stream. |
| [camera_image](../../crates/backcord-core/src/camera_image.rs) | 424 | Camera Image: a camera's exposure and saturation, and the part of its picture taken, changed on each picture before it's shown here and sent. |
| [chat](../../crates/backcord-core/src/chat.rs) | 15,209 | The desktop owns presentation; this task owns the networks and voice. Parts: event 1,419, pictures 982, server_settings 960, moving 901, message 863, account 837, profile 690, rooms 561, files 503, shop 395, server_actions 388, scheduled_events 305, sending 292, averaged 283, text 279, joining 273 and 12 more |
| [chat_export](../../crates/backcord-core/src/chat_export.rs) | 796 | Export Chat: a Discord channel's, DM's or group's history saved to a file, as readable text, a simple web page or Discord's own JSON. |
| [cli](../../crates/backcord-core/src/cli.rs) | 174 | Commands without a window: lists the microphones, speakers and cameras, and Matrix sign-in when it's built in. |
| [clip](../../crates/backcord-core/src/clip.rs) | 394 | Favourite GIFs' thumbnails: an animation encoded as VP9 at a constant quality, through native/clip.c and the libvpx inside libwebrtc, in a WebM file of its own. |
| [clips](../../crates/backcord-core/src/clips.rs) | 4,185 | Clips, as Discord's: the last seconds of a Go Live stream, the one this account shares or one it watches, saved as a video file on a keybind or the call's button. Parts: mp4 1,429, shrink 528, edit 511, voice 187 |
| [clock](../../crates/backcord-core/src/clock.rs) | 843 | Message times and days in the local time zone and the chosen date format. |
| [compose_plus](../../crates/backcord-core/src/compose_plus.rs) | 526 | Composer plug-ins, in Plugins › Writing and sending: Custom Commands, More Commands, Auto Vaporwave, Signature, Word Guard, Plus Reacts, Sed Edit, Message Burst and Better GIF Picker; the window reads its own composer switches from its preferences. |
| [confine](../../crates/backcord-core/src/confine.rs) | 320 | The limits a worker process puts on itself before it reads what others sent. |
| [data_package](../../crates/backcord-core/src/data_package.rs) | 124 | Discord's data package, the zip "Request all of my data" mails: which DMs and group DMs this account has written in, open or closed, read from its messages/c<id>/channel.json files, whatever the folder's name in the account's language. |
| [data_saver](../../crates/backcord-core/src/data_saver.rs) | 222 | Data Saver, one switch in Settings' Performance: while it's on, pictures in messages come smaller and moving ones as stills, a GIF or a video only once it's clicked, nothing is fetched ahead, and calls ask for cameras no taller than CAMERA_HEIGHT. |
| [dearrow](../../crates/backcord-core/src/dearrow.rs) | 226 | DeArrow: YouTube links' previews show the title the DeArrow community voted for, less clickbaity than the original. |
| [declick](../../crates/backcord-core/src/declick.rs) | 391 | Takes what DeepFilterNet leaves of a mouse click under speech. |
| [decode](../../crates/backcord-core/src/decode.rs) | 4,407 | Decoding a watched Go Live stream: VP8 with libvpx and H264 with FFmpeg, both inside libwebrtc, through native/decode.c; AV1 with libwebrtc's dav1d, through native/av1.c; and H265 with the HEVC decoder of vendor/ffmpeg-src's FFmpeg, through native/hevc.c, where it's built. Parts: gpu 1,243, av1 452, proof 318, gpu_file 299, gpu_scale 186, gpu_av1 184, annex_b 164 |
| [decode_limits](../../crates/backcord-core/src/decode_limits.rs) | 45 | What a picture may claim before it's decoded, the same for every format: a file of a few hundred bytes can claim any size, and decoding takes that much memory. |
| [dice](../../crates/backcord-core/src/dice.rs) | 97 | Discord's dice roll from the composer: /roll-dice, with how many dice and how many sides, as Discord's new client offers it among its built-in commands, sends an ordinary message saying what came up ("I rolled 2 D6 and got **9**!"). |
| [discord](../../crates/backcord-core/src/discord.rs) | 4,494 | Discord servers, channels and DMs in BACKCORD's lists. |
| [discord_audio](../../crates/backcord-core/src/discord_audio.rs) | 5,078 | Discord voice's audio on this machine. |
| [discord_link](../../crates/backcord-core/src/discord_link.rs) | 1,516 | Linking a Discord account by QR code, or by a token the person pastes, beside the chat backend, so a build without Matrix can link before anything else runs. |
| [discord_text](../../crates/backcord-core/src/discord_text.rs) | 43,201 | A Discord text channel in BACKCORD's conversation view. Parts: tests 5,099, open_channel 4,951, account 3,796, render 2,089, commands 1,838, people 1,381, gifs 1,357, paced 1,163, waiting 1,156, own_profile 1,062, paced/tests 1,011, server_settings 975, expressions 889, unfinished 879, roles 694, badge_farm 673 and 50 more |
| [discord_video](../../crates/backcord-core/src/discord_video.rs) | 1,439 | Camera video in Discord calls, over the call's own voice connection. |
| [discord_voice](../../crates/backcord-core/src/discord_voice.rs) | 5,644 | Discord voice: a call over BACKCORD's voice connection with its own audio, from asking Discord to join until leaving. |
| [dominant_colour](../../crates/backcord-core/src/dominant_colour.rs) | 277 | The colours a picture gives what's around it, as Discord does: the one that stands out most, which a profile without a banner, accent or theme tints its banner with (dominant), and the one most of it is, which a call's tile without a camera takes from the person's avatar (common). |
| [drawer](../../crates/backcord-core/src/drawer.rs) | 232 | The window's thread keeps the small blocks it frees, for its next ones. |
| [emoji](../../crates/backcord-core/src/emoji.rs) | 2,865 | Emoji as the window names and finds them: the :name word being typed and what it suggests, a custom emoji's key and what it puts in a message, a reaction's shortcode, and the names Discord's settings keep favourite and used emoji by (discord_key, discord_name). |
| [emoji_studio](../../crates/backcord-core/src/emoji_studio.rs) | 568 | Emoji Studio's picture work: a picture cropped, zoomed, rotated and flipped into the square an emoji is, 128 pixels across, as Discord's upload dialog does before it sends one. |
| [emojiplus_emotes](../../crates/backcord-core/src/emojiplus_emotes.rs) | 742 | Twitch Emotes, in Plugins: the emotes of 7TV, BetterTTV and FrankerFaceZ (their global sets, and those of the Twitch channels chosen), which a message shows as pictures where it names one. |
| [emojiplus_packs](../../crates/backcord-core/src/emojiplus_packs.rs) | 278 | Emoji Packs, in Plugins: the emoji sets the window can draw in place of Twemoji, each downloaded once from where it is published and kept in BACKCORD's folder. |
| [emoticons](../../crates/backcord-core/src/emoticons.rs) | 231 | Discord's "Automatically convert emoticons in your messages to emoji" (text_and_images.convert_emoticons in the account's settings, on by default): an emoticon typed as a word of its own, such as :), goes as its emoji. |
| [encode](../../crates/backcord-core/src/encode.rs) | 1,400 | Encoding for Go Live and the camera, through native/vp8.c with the libvpx inside libwebrtc, native/h264.c with x264 (vendor/x264-src), and native/hwenc.c with FFmpeg's hardware encoders (vendor/ffmpeg-src) where the GPU has one. |
| [experiment](../../crates/backcord-core/src/experiment.rs) | 221 | Disposable local integration checks. |
| [extras](../../crates/backcord-core/src/extras.rs) | 1,596 | Extra features the core does itself, each switched by the window as Settings' Extra Features say: atomics, read where they act. |
| [fake_nitro](../../crates/backcord-core/src/fake_nitro.rs) | 502 | Fake Nitro: a custom emoji this account may not use where it writes (another server's, or an animated one, without Nitro) goes as a link to its picture, and so does a sticker it may not send. |
| [folder_mirror](../../crates/backcord-core/src/folder_mirror.rs) | 664 | Folder Mirror (outside_window): Discord as a folder. |
| [frames](../../crates/backcord-core/src/frames.rs) | 627 | Video frames from the stream worker to the UI, through a memory-mapped file both processes open. |
| [friend_link](../../crates/backcord-core/src/friend_link.rs) | 140 | Friend links: Discord's friend invites (type 2), a link anyone opens to become this account's friend. |
| [fun_sounds](../../crates/backcord-core/src/fun_sounds.rs) | 500 | Short sounds BACKCORD makes itself, for the fun plug-ins: Keyboard Sounds' key clicks, Moyai's boom, Sound Triggers' chime and Animalese's babble, and some of the call sounds. |
| [fun_text](../../crates/backcord-core/src/fun_text.rs) | 319 | Fun Commands, in Plugins: playful rewrites typed in the composer and done here before the message goes, as Discord's dice roll is: /clap, /ington, /native, /uwu (or /nya), /kitten, /reverse, /ship and /vibe; and Sent From My Uname's signature. |
| [gif_converter](../../crates/backcord-core/src/gif_converter.rs) | 346 | GIF Converter (the window's compose_extras.rs): a picture or a video on this PC made into a GIF that goes with the next message. |
| [gif_files](../../crates/backcord-core/src/gif_files.rs) | 192 | The files of the GIF picker's tiles that nothing keeps on the disk: those of a search and of the trending GIFs, which come straight from Klipy, Tenor or Giphy. |
| [hang_watch](../../crates/backcord-core/src/hang_watch.rs) | 814 | Notes when the window stops answering: what its thread was at when one piece of work took it LIMIT or longer goes to a file of its own in the data folder (hang-YYYYMMDD-HHMMSS.txt, the newest KEPT kept) while it's still stuck, so one ended from the task manager leaves it too. |
| [hardening](../../crates/backcord-core/src/hardening.rs) | 572 | Security's Hardening, as the core does it (credits in THIRD_PARTY.md): embeds from sites not on an allowlist hidden, the camera, microphone and screen sharing each allowed or refused (with permissions for a few minutes), and links BACKCORD won't hand to the system. |
| [headless_mode](../../crates/backcord-core/src/headless_mode.rs) | 517 | Headless Mode (outside_window): backcord --headless runs BACKCORD without a window, for a server that stays on: the saved session connects, custom (Luau) plug-ins and the core's automations run, and so do the IRC Bridge and the Folder Mirror when they're on. |
| [headless_panel](../../crates/backcord-core/src/headless_panel.rs) | 915 | Headless Mode's web panel (outside_window): a small page served by BACKCORD itself, on 127.0.0.1 unless the setting names another address, that shows how the headless BACKCORD is doing (its session, custom plug-ins and their console, IRC Bridge and Folder Mirror), sends a message, and shows and stops Bulk Actions' deletions of the account's own messages, which go on here from where the window left them. |
| [held](../../crates/backcord-core/src/held.rs) | 193 | What BACKCORD's memory is taken by, for DevTools' memory table and the log's memory: lines: the core's part of it, over the rows and tallies of backcord_discord::held. |
| [henchmen](../../crates/backcord-core/src/henchmen.rs) | 436 | Summon Henchmen, in the call's dock: the person's other saved accounts join their voice channel, unmuted, to keep them company. |
| [hide_eyes](../../crates/backcord-core/src/hide_eyes.rs) | 1,210 | Hide My Eyes (web_extras, settings/pages/web_extras_page.rs): the camera's eyes covered with noise before a picture is shown here or sent. |
| [icc](../../crates/backcord-core/src/icc.rs) | 289 | The colour profile (ICC) inside a picture, turned into the screen's sRGB. |
| [identity](../../crates/backcord-core/src/identity.rs) | 658 | Identity, in the title bar: this account's profile made over at random, a press at a time. |
| [image_extras](../../crates/backcord-core/src/image_extras.rs) | 1,200 | What the "image_extras" plug-ins of the window (image_extras.rs there) need of the core, each off until the window turns it on: More Image Formats draws an SVG, BMP, ICO or TIFF attachment for its card; GIF Provider asks Tenor or Giphy for the GIF picker's GIFs, with the person's own key and nothing of the account; Fake Messages keeps messages, reactions and tags that show only here, until BACKCORD closes; Image Markup crops a picture and draws on it before it's sent. |
| [ink](../../crates/backcord-core/src/ink.rs) | 694 | Strokes drawn by hand, for what this account shares: on a whiteboard, or over a screen. |
| [invidious](../../crates/backcord-core/src/invidious.rs) | 225 | Invidious Embeds: a YouTube video's card plays in an Invidious instance's embedded player in place of YouTube's own, which keeps Google's tracking out (web_video.rs frames it). |
| [invisible_chat](../../crates/backcord-core/src/invisible_chat.rs) | 487 | Invisible Chat: a secret message hidden in an ordinary one with characters that take no room, in StegCloak's format (github.com/KuroLabs/stegcloak), which other clients read too. |
| [irc_bridge](../../crates/backcord-core/src/irc_bridge.rs) | 1,510 | IRC Bridge (outside_window): a small IRC server on this PC that shows Discord to any IRC client. |
| [keybinds](../../crates/backcord-core/src/keybinds.rs) | 882 | Keybinds' keys and what they do, as the window keeps, shows and records them: a Shortcut of up to MOST_KEYS keys, the Action it does, the Bindings layout.json keeps, the Recorder that takes a new one from the keys pressed, and the Status of where they work. |
| [last_notified](../../crates/backcord-core/src/last_notified.rs) | 45 | Who wrote the message a conversation last notified of, by Discord user id: Place Sounds plays a person's own sound for it. |
| [layout_file](../../crates/backcord-core/src/layout_file.rs) | 137 | The data folder's layout.json, where the window keeps its arrangement and the settings that are the window's own. |
| [left_account](../../crates/backcord-core/src/left_account.rs) | 293 | Whose turn it is to write one of an account's logs, and what an account left behind of it, still to write. |
| [links](../../crates/backcord-core/src/links.rs) | 869 | Web addresses in message text become links the reader can click. |
| [local_media](../../crates/backcord-core/src/local_media.rs) | 306 | Spotify playing on this PC, as Windows' media controls tell of it (the System Media Transport Controls every player feeds, the ones the volume flyout shows): the song, its artists, its cover and whether it plays, and back, play, pause and next sent to it. |
| [localedit_status](../../crates/backcord-core/src/localedit_status.rs) | 523 | Status Alerts, in Plugins: a notification on this device alone when a person chosen, or any friend, comes online, goes offline, changes status, starts or stops an activity, or changes their custom status. |
| [logging](../../crates/backcord-core/src/logging.rs) | 212 | Where the log goes, to the terminal or to a file, and Detailed Logs. |
| [look_tools](../../crates/backcord-core/src/look_tools.rs) | 247 | Downloads and pictures for the window's look plug-ins: Metadata Scanner's attachments, Living Accent's Spotify cover and Font Loader's Google Fonts. |
| [lottie](../../crates/backcord-core/src/lottie.rs) | 1,604 | Bounded, CPU-rendered Lottie stickers, decoded one frame at a time. |
| [lyrics_status](../../crates/backcord-core/src/lyrics_status.rs) | 181 | Spotify Lyrics Status's reading: a song's words with their times, as lrclib.net gives them (LRC: a line each, its time before it), and the line sung at a point of the song. lrclib is asked for the song by its title, artist and length alone, with nothing of the account. |
| [matrix_chat](../../crates/backcord-core/src/matrix_chat.rs) | 5,333 | Matrix in the chat actor: the signed-in session, its rooms and timelines. |
| [matrix_media](../../crates/backcord-core/src/matrix_media.rs) | 272 | Matrix media downloaded with a size limit. |
| [matrix_video](../../crates/backcord-core/src/matrix_video.rs) | 254 | Camera video in Matrix calls, over LiveKit. |
| [matrix_voice](../../crates/backcord-core/src/matrix_voice.rs) | 1,939 | Matrix voice: a MatrixRTC call over LiveKit, from joining until leaving. |
| [media_sessions](../../crates/backcord-core/src/media_sessions.rs) | 144 | SoundCloud Rich Presence's ears: what the SoundCloud app plays on this PC, or with browsers counted what a browser plays, as Windows' media controls tell of it, handed to backcord_discord::media_presence. |
| [member_collect](../../crates/backcord-core/src/member_collect.rs) | 178 | Member Export's members: every member of a server this account can get, not only the member list's loaded rows, as Backy Scanner's Export and analyse takes them too. |
| [member_profiles](../../crates/backcord-core/src/member_profiles.rs) | 158 | Member Export's Include profiles: each exported member's profile asked of Discord, one after another, through the account's API (which waits out Discord's rate limits), for their bio and badges, and the servers and friends they share with this account that the same answer gives; with how far it got, and Stop. |
| [memory](../../crates/backcord-core/src/memory.rs) | 273 | Trim Memory When Away, in Advanced: once nobody has used BACKCORD for a while, the memory it holds without using goes back to the system. |
| [memory_ceiling](../../crates/backcord-core/src/memory_ceiling.rs) | 180 | Memory Ceiling (Settings → Plugins) and --peak-mb: what BACKCORD's memory is now and was at most, and on Windows a hard ceiling on its working set, past which the system pages the rest out. |
| [mention](../../crates/backcord-core/src/mention.rs) | 785 | Mentioning people, roles and channels from the composer: the @ or # word being typed, who or what it may mean, and the message text that mentions them on its network. |
| [message_log](../../crates/backcord-core/src/message_log.rs) | 1,525 | Message Logger's log: each message deleted or edited that it caught, in any channel, with what it said, its files and whether it mentioned this account (a ghost ping). |
| [message_stats](../../crates/backcord-core/src/message_stats.rs) | 155 | Message Statistics, in Plugins: how many messages this account sends each day, from any of its devices, as the gateway tells of them; today, this week and this month, the days in a row with at least one, and a daily goal with its own run of days. |
| [metadata_scan](../../crates/backcord-core/src/metadata_scan.rs) | 716 | Metadata Scanner, in Plugins: what a received picture says of itself beside its pixels. |
| [meter](../../crates/backcord-core/src/meter.rs) | 126 | The input level meter. |
| [mic_gain](../../crates/backcord-core/src/mic_gain.rs) | 137 | The microphone's volume (crate::volume::microphone) as one gain that never lifts a peak into clipping, ramped across each block so a change doesn't click; in Discord calls and in LiveKit's, which WebRTC captures itself. |
| [microphone_vst](../../crates/backcord-core/src/microphone_vst.rs) | 1,448 | Microphone VST Plugins (the "call_tools" plug-ins): VST 2.4 effects, the .dll files most free effects still come as, hosted on the call microphone's chain (discord_audio.rs, after the pitch, before the gate and the volume). |
| [moving_crop](../../crates/backcord-core/src/moving_crop.rs) | 566 | A moving avatar or banner cut to the part framed before it's sent, as Discord's cropper does: a GIF, an animated PNG or a WebP, made into a GIF of that part with all its frames and their times. |
| [mpris](../../crates/backcord-core/src/mpris.rs) | 241 | System Media Controls' Linux side: what a media player on this PC plays, read over MPRIS (the org.mpris.MediaPlayer2 names on the session bus that players such as Spotify, VLC, mpv, Firefox and Rhythmbox own), and play, pause, next and previous sent to it. |
| [music_level](../../crates/backcord-core/src/music_level.rs) | 164 | How loud the music BACKCORD plays, or captures already for a shared screen, is just now, for Animated Background's Follow the music (the window's shader_background.rs). |
| [music_preview](../../crates/backcord-core/src/music_preview.rs) | 124 | Music Previews: plays a music link's short preview (an MP3 or AAC file the link's service offers) on the speakers, one at a time, until it ends or is stopped. |
| [mutual_scanner](../../crates/backcord-core/src/mutual_scanner.rs) | 1,013 | Backy Scanner's Mutual Scanner, off unless turned on: for the servers chosen, the members BACKCORD already holds who share mutual friends or other servers with this account, from what it already has: the members the gateway and the member lists sent (Names::known_members, which Mutual Server Members reads too), the friends list, and the mutual servers and friends of each profile opened while it's on, and of the profiles BACKCORD kept on disk from before (cache::kept_profiles), read once as it starts. |
| [name_search](../../crates/backcord-core/src/name_search.rs) | 345 | Names as BACKCORD's searches compare them, and how well one matches. |
| [narrator](../../crates/backcord-core/src/narrator.rs) | 300 | Voice Narrator: a Windows voice says who joins and leaves the call, one sentence after another, through PowerShell's System.Speech: Loquendo's Roberto when Windows has it, at about 1.5 times its speed, else the default. |
| [nat_check](../../crates/backcord-core/src/nat_check.rs) | 497 | Network Diagnostic: what kind of NAT this PC is behind, for direct connections such as a stream between two people on different networks. |
| [network](../../crates/backcord-core/src/network.rs) | 97 | Which network a room is on, and what that network lets BACKCORD do there. |
| [new_tags](../../crates/backcord-core/src/new_tags.rs) | 148 | NEW tags: a small mark beside a setting that came with an update, until the person has looked at the page it is on. |
| [noise](../../crates/backcord-core/src/noise.rs) | 1,404 | Noise suppression for Discord voice's microphone, and the voice gate's sensitivity. |
| [noise_trial](../../crates/backcord-core/src/noise_trial.rs) | 352 | Hear the difference: five seconds of the microphone, recorded on the person's click, played back through each noise suppressor. |
| [office](../../crates/backcord-core/src/office.rs) | 425 | Office Preview: the words of a Word, Excel, PowerPoint or OpenDocument file, read out of the ZIP it is, for its card's preview as a text file's. |
| [on_air](../../crates/backcord-core/src/on_air.rs) | 251 | What this account's stream may show in place of the whole of what's shared, as the window and the stream's worker tell each other. |
| [opsec](../../crates/backcord-core/src/opsec.rs) | 397 | OpSec Autocorrect, in Settings › Security: what this account sends is written the same tidy way whoever types it, so its quirks (missing apostrophes and accents, common misspellings, doubled punctuation, stray spaces, lowercase sentence starts) don't tell who wrote it. |
| [outside_window_prefs](../../crates/backcord-core/src/outside_window_prefs.rs) | 304 | The outside_window plug-ins' switches and settings as layout.json keeps them (mr4_on and mr4_text, by key), for what runs without the window: the command line (backcord cli) and headless mode (backcord --headless). |
| [page_pdf](../../crates/backcord-core/src/page_pdf.rs) | 138 | A PDF of drawn pages: each a picture as wide as an A4 sheet, compressed without loss as it comes, so a long file never holds its pages' pixels at once. |
| [page_preview](../../crates/backcord-core/src/page_preview.rs) | 504 | Page Preview (web_extras, settings/pages/web_extras_page.rs): what a web page under a link says, read from its HTML as plain words, as a card under the message. iced has no web view to draw a page in, and BACKCORD runs nothing of it: the page is fetched once, with no cookie or account, and only its title, site, description, first paragraphs and its picture are read out of it. |
| [people_plus](../../crates/backcord-core/src/people_plus.rs) | 134 | The people plug-ins kept on this PC (backcord_discord::people_plus): what people's menus offer for them, and what they keep of what's written there. |
| [perf](../../crates/backcord-core/src/perf.rs) | 497 | What BACKCORD itself uses of the PC, for the title bar's performance readout (Appearance): its processor share (of the whole PC, as Task Manager shows it), its memory (working set) and its share of the graphics card (the busiest engine, as Task Manager's GPU column). |
| [picture](../../crates/backcord-core/src/picture.rs) | 1,092 | Moving pictures shown in the window, such as a camera in a call: each is made at the size it's shown, straight into memory the UI shows without a copy, in a few buffers Feed reuses frame after frame. |
| [picture_scale](../../crates/backcord-core/src/picture_scale.rs) | 1,420 | Pictures drawn at another size: a call's camera or stream shown smaller or larger than it comes. |
| [pitch](../../crates/backcord-core/src/pitch.rs) | 224 | A person's voice raised or lowered in a call, as their menu's Pitch chooses, in semitones: 0 is off and costs nothing. |
| [playback](../../crates/backcord-core/src/playback.rs) | 878 | The video playing in the conversation view: its file downloading to disk, the worker playing it as it does (crate::video_player), and what the UI shows of it. |
| [played](../../crates/backcord-core/src/played.rs) | 444 | The files of the videos, voice messages and sound files played lately, on disk, so playing one again, or on from where it was left, downloads only what isn't there. |
| [playground_sandbox](../../crates/backcord-core/src/playground_sandbox.rs) | 945 | Plugin Playground's sandbox (Plugins → Plugin Playground, in crates/backcord-iced/src/plugin_playground.rs): a Luau plug-in written in the window runs here against a fake BACKCORD before it's installed. |
| [plugin_url](../../crates/backcord-core/src/plugin_url.rs) | 394 | Plug-in from URL, in Plugins: a custom plug-in downloaded from an address, shown in full (its plugin.toml, its main.lua and its files) and installed only once the person says so, off until turned on, as Load Plugin installs one from a file. |
| [plugins](../../crates/backcord-core/src/plugins.rs) | 2,962 | Custom plug-ins: Luau scripts in the data folder's plugins folder, each a folder with its plugin.toml and main.lua, which hear Discord's events and act through what BACKCORD hands them, as their permissions allow. |
| [presence_lab](../../crates/backcord-core/src/presence_lab.rs) | 1,494 | Backy Scanner's Presence Lab, off unless turned on: a list of people this account chose to follow, each with their name, avatar, its notes and an Active/Paused switch, and the sessions BACKCORD logs of them from what Discord already sends it. |
| [preview_worker](../../crates/backcord-core/src/preview_worker.rs) | 316 | Files' previews are read in a process of their own, backcord --preview-worker: a PDF, an Office file, a ZIP or a picture of a rarer format anyone sent. |
| [priority_ducking](../../crates/backcord-core/src/priority_ducking.rs) | 238 | Voice Priority Ducking: each person in a call has a priority, from 0 to HIGHEST, and while someone of a higher one speaks, the voices of those under them play lower, by Config::step for each level between them. |
| [problem_report](../../crates/backcord-core/src/problem_report.rs) | 791 | The report a person copies to say what went wrong: this BACKCORD, the system, the graphics card, the settings that matter, the times the window stopped answering (hang_watch.rs), the week's slow frames while they're noted (slow_frames.rs) and the log's last warnings and errors. |
| [process_memory](../../crates/backcord-core/src/process_memory.rs) | 229 | What the system says BACKCORD's memory is: for DevTools' memory table and the log's memory: lines, beside what its parts say they hold (held.rs). |
| [process_tree](../../crates/backcord-core/src/process_tree.rs) | 175 | Ending a program with what it started, as Bot Manager stops a bot on Windows: found by who started whom and ended by Windows itself, as taskkill /T /F does, without starting it. |
| [profile_music](../../crates/backcord-core/src/profile_music.rs) | 190 | Profile Music: a song that plays while the account's own profile is open, from a start, at a volume, looping or once, fading in and out. |
| [push_to_talk](../../crates/backcord-core/src/push_to_talk.rs) | 445 | Push-to-talk: in this input mode a call sends the microphone only while a key is held, and for a short release delay after, rather than when the voice gate hears speech. |
| [quests](../../crates/backcord-core/src/quests.rs) | 886 | Discord's quests, as its Quest Home shows them: each quest's game and art, its tasks and how far this account got, its rewards, and when it ends. |
| [quick_tools](../../crates/backcord-core/src/quick_tools.rs) | 300 | Three small plug-ins' parts the window shares with the core: Quick Delete's switch (a key deletes this account's newest message in the open channel), Send Timestamps' Discord timestamps (<t:SECONDS:STYLE>) and the times written in a draft it turns into them on a key, and Game Activity Toggle has nothing here (it flips Action::ShowGame). |
| [quiet_call](../../crates/backcord-core/src/quiet_call.rs) | 282 | Quiet Call (the "call_tools" plug-ins): while a call goes on with BACKCORD's window minimized or in the tray, the window's thread, which only draws and handles what nobody sees then, runs at Windows' EcoQoS (efficient cores, a low clock), and the memory nobody uses goes back to the system. |
| [recorder](../../crates/backcord-core/src/recorder.rs) | 664 | Recording from the microphone, for a voice message or dictation: on a thread of its own, the microphone chosen for calls, 48 kHz mono, until stopped. |
| [regex_tester](../../crates/backcord-core/src/regex_tester.rs) | 126 | Regex Tester's work: a pattern as a regex code block writes it, tried on a text. |
| [registry](../../crates/backcord-core/src/registry.rs) | 129 | What BACKCORD reads in Windows' registry about other programs, asked of Windows itself: no reg.exe starts for it. |
| [relationship_alerts](../../crates/backcord-core/src/relationship_alerts.rs) | 574 | Relationship Notifier: what others did to this account's friendships, group DMs and servers: what they took away, and the friend requests they sent or accepted. |
| [ring](../../crates/backcord-core/src/ring.rs) | 158 | The sounds of a DM call ringing: an incoming call's ring, and the ringback heard while ringing someone else. |
| [risky_tools](../../crates/backcord-core/src/risky_tools.rs) | 377 | The risky plug-ins' one-off jobs, each asked for by a click: Import Tokens, Identity and Server Copier. |
| [room](../../crates/backcord-core/src/room.rs) | 614 | Room mode: each voice in a Discord call heard from where it was put on a square around this account, which sits at its middle. |
| [rounding](../../crates/backcord-core/src/rounding.rs) | 62 | roundf, what f32::round calls on Windows, without the detours the C runtime's takes: it looks at the number's class and raises flags nobody reads, and drawing rounds each edge and glyph it places. |
| [runtime](../../crates/backcord-core/src/runtime.rs) | 175 | The two shared network threads, apart from the window's own. |
| [saved_files](../../crates/backcord-core/src/saved_files.rs) | 177 | What BACKCORD does with a file somebody else named or sent as it goes to disk: the name it's given, and Windows' mark that it came from the internet, so that Windows warns before it runs and Office opens it in Protected View. |
| [saved_replies](../../crates/backcord-core/src/saved_replies.rs) | 417 | Blanks in Saved Replies: a Custom Command's text (compose_plus.rs) may hold blanks to fill before it goes, Hi {name}, your order {number} is on its way. |
| [scriptable_mode](../../crates/backcord-core/src/scriptable_mode.rs) | 673 | Scriptable Mode (outside_window): backcord cli ... runs one command against Discord with the saved session, prints JSON (or JSON Lines) on standard output and ends with an exit code a script or cron job can test. |
| [search_words](../../crates/backcord-core/src/search_words.rs) | 440 | The words of a search that its results highlight: the searched text split at anything but letters, digits and _, small letters, 's taken off, common words left out, and each reduced to its stem by Porter's stemmer. |
| [security](../../crates/backcord-core/src/security.rs) | 1,618 | Settings' Security features the core does itself, each switched by the window as its preferences say: atomics, read where they act, each off until the window turns it on. |
| [send_trail](../../crates/backcord-core/src/send_trail.rs) | 881 | Backy Send Trail (credits in THIRD_PARTY.md): while it records, each message this account sends (its own MESSAGE_CREATE, forwards included) is kept with where it went, what it said, its files and a link to it, so the window can search them, group them by where they went and purge a chosen few. |
| [sendguard_secrets](../../crates/backcord-core/src/sendguard_secrets.rs) | 477 | Secret Guard, in Plugins: what in a message about to go looks like a secret. |
| [session](../../crates/backcord-core/src/session/mod.rs) | 916 | The Matrix session. |
| [shared](../../crates/backcord-core/src/shared.rs) | 95 | A setting the window switches for the whole program, kept in an atomic and read where it acts. |
| [slow_frames](../../crates/backcord-core/src/slow_frames.rs) | 690 | What made frames late in the last DAYS days, for Settings' Performance: off unless turned on there (slow_frames). |
| [sound_maker](../../crates/backcord-core/src/sound_maker.rs) | 465 | Sounds made in BACKCORD, for its sound presets: a few notes on a small grid, or a few seconds of the microphone cut to size. |
| [soundboard](../../crates/backcord-core/src/soundboard.rs) | 1,087 | Discord's soundboard in a call: which sounds this account may play, playing one for everyone, hearing it first, its favourites, its join sound, and hearing the sounds others play. |
| [sounds](../../crates/backcord-core/src/sounds.rs) | 536 | BACKCORD's own short sounds for calls and messages: joining and leaving, mute and deafen, a new message or mention, someone starting or stopping a stream, and someone starting or stopping watching one. |
| [spelling](../../crates/backcord-core/src/spelling.rs) | 709 | Spellcheck for what's written, as Discord's text areas have it: the words a dictionary doesn't know are marked, a misspelled word offers the dictionary's suggestions, and words added to this device's own dictionary are never marked again. |
| [spill](../../crates/backcord-core/src/spill.rs) | 330 | Bytes too many to stay in memory, in a file of their own (Spill): what a moving background's pictures (crate::boomerang) and a long GIF's frames as drawn (the window's pictures/tape.rs) go to past their first few. |
| [split](../../crates/backcord-core/src/split.rs) | 504 | Split Long Messages: a message longer than Discord takes goes as several, each cut where the text breaks best: at a blank line, then a line's end, then a space, and only inside a word when nothing else fits. |
| [spoiler](../../crates/backcord-core/src/spoiler.rs) | 141 | Discord's spoilers: text between a pair of //, hidden until clicked. |
| [stalking](../../crates/backcord-core/src/stalking.rs) | 2,025 | Stalking, off unless turned on (credits in THIRD_PARTY.md): what chosen people do, from what Discord already sends, kept on this PC. |
| [startup_integrity](../../crates/backcord-core/src/startup_integrity.rs) | 267 | Startup Integrity Check (Settings → Plugins) and --repair: a copy of a settings file beside it, with its SHA-256, put back when the file is missing, empty or broken as BACKCORD starts. |
| [still](../../crates/backcord-core/src/still.rs) | 452 | A still picture as it's meant to be seen: turned as its EXIF says, as a phone writes a photo taken upright, and in the screen's colours (icc.rs). |
| [stream_audio](../../crates/backcord-core/src/stream_audio.rs) | 901 | Go Live's sound. |
| [stream_camera](../../crates/backcord-core/src/stream_camera.rs) | 160 | This account's camera on its way to a corner of its own stream. |
| [stream_limit](../../crates/backcord-core/src/stream_limit.rs) | 165 | What holds a shared screen's quality back now, told from the figures its worker reports anyway: nothing is measured for it. |
| [stream_media](../../crates/backcord-core/src/stream_media.rs) | 457 | BACKCORD's own media in the sound of a screen it shares: videos and voice messages played in the window reach the stream, while the call's voices, its soundboard and BACKCORD's notification sounds stay out of it. |
| [stream_worker](../../crates/backcord-core/src/stream_worker.rs) | 9,488 | Go Live runs in a worker process, backcord --stream-worker, so screen capture, video codecs and stream connections take memory only while sharing or watching: the process exits when that stops and the memory goes with it. Parts: tests 1,675, capture 1,339, showing 931, worker 889, over 746, sink 704, playout 702, job 648, inset 375, areas 309, board 240, glance 170, rehearse 145, apart_tests 12 |
| [studio](../../crates/backcord-core/src/studio.rs) | 39 | Studio mode: the Discord microphone goes out at Opus's best: 320 kbit/s unless another bit rate is chosen (1 to 510), complexity 10, fullband, in its music mode. |
| [sysplus_safe](../../crates/backcord-core/src/sysplus_safe.rs) | 404 | Safe Mode and the culprit finder, the part that needs no window. |
| [system_program](../../crates/backcord-core/src/system_program.rs) | 217 | Windows' own programs by their whole path, and links handed to Windows without a program between. |
| [text_replace](../../crates/backcord-core/src/text_replace.rs) | 182 | Text Replace, in Extra Features: rules that change what's written before it goes, each a text to find and what to put in its place, or with regex a regular expression whose replacement may name its groups ($1, ${name}). |
| [theme](../../crates/backcord-core/src/theme.rs) | 2,913 | The window's colours as data: a full set of them, the themes BACKCORD comes with, and the person's own as layout.json keeps them. |
| [thumbhash](../../crates/backcord-core/src/thumbhash.rs) | 188 | Thumbhashes: the 25 bytes or so Discord sends with a picture (its placeholder), which decode to a tiny blurred copy of it to show while the picture downloads. |
| [tool_track](../../crates/backcord-core/src/tool_track.rs) | 125 | What two plug-ins in Plugins follow as the window is used, kept only in memory: Message Fetch Timer's time each channel's messages took to come when it was opened, and Recent DM Switcher's conversations, the most recently opened first. |
| [trace_route](../../crates/backcord-core/src/trace_route.rs) | 522 | A trace route to the call's voice server, as Discord's call debug panel offers: Windows' tracert finds the routers on the way, then each is pinged a few times, as mtr does, for its loss and its round trips, the last, the average, the best and the worst. |
| [tts_mic](../../crates/backcord-core/src/tts_mic.rs) | 766 | Parla con Loquendo: what's typed in its panel, said by Loquendo's Roberto at the voice's own speed (not Voice Narrator's quicker one), into the call through the microphone as SoundPad's sounds go, even while the voice gate is closed, and heard here too, as SoundPad's are. |
| [tweaks](../../crates/backcord-core/src/tweaks.rs) | 638 | Small plug-ins: local looks and tools, each off until Plugins turns it on. |
| [udp_health](../../crates/backcord-core/src/udp_health.rs) | 93 | The whole system's UDP receive failures, as the operating system counts them: datagrams dropped on receipt (full buffers, bad checksums) and datagrams to a port nothing listens on, IPv4 and IPv6 together. |
| [video](../../crates/backcord-core/src/video.rs) | 1,918 | Video files, through native/video.c: MP4, MOV, WebM and Matroska, with H264, VP8, VP9 or AV1 pictures, and HEVC where vendor/ffmpeg-src builds its decoder, and AAC, Opus, MP3, Vorbis or FLAC sound. |
| [video_download](../../crates/backcord-core/src/video_download.rs) | 130 | Video Download: a link's video saved into Downloads by yt-dlp, found beside BACKCORD or on the PATH. |
| [video_in](../../crates/backcord-core/src/video_in.rs) | 469 | What comes in of each camera and stream watched: its size as decoded, its frames a second and its kbit/s, measured each second, for the call's details to show beside Discord's. |
| [video_player](../../crates/backcord-core/src/video_player.rs) | 2,160 | Plays a video file in the stream worker (crate::stream_worker::Job::Play), so FFmpeg reads files people sent outside BACKCORD's window, and its memory goes when playing stops. |
| [vless_tunnel](../../crates/backcord-core/src/vless_tunnel.rs) | 519 | VLESS Tunnel (Settings → Plugins): BACKCORD reaches Discord through the person's own VLESS server, where their provider blocks Discord. |
| [voice](../../crates/backcord-core/src/voice.rs) | 2,195 | One persistent voice connection, owned by a native thread rather than the UI. |
| [voice_compressor](../../crates/backcord-core/src/voice_compressor.rs) | 314 | The voice compressor: Voice & video's Voice compressor evens out each person's voice in a Discord call, turning its loud parts down by a 4:1 ratio above -30 dBFS, so loud and quiet people play closer together. |
| [voice_deesser](../../crates/backcord-core/src/voice_deesser.rs) | 363 | The de-esser: Voice & video's De-esser, off unless turned on, takes the harsh "s" and "sh" out of each person's voice in a Discord call, after the compressor. |
| [voice_demo](../../crates/backcord-core/src/voice_demo.rs) | 123 | Disposable local accounts and a persistent server for manual voice testing. |
| [voice_filters](../../crates/backcord-core/src/voice_filters.rs) | 447 | Filters for people's voices in a Discord call, before the compressor and the voice limiter, as Voice & video chooses them: a high-pass at HIGH_PASS that takes out rumble, hum and breath under the voice, and a gate that silences a voice under a level, so the noise in someone's pauses doesn't play. |
| [voice_limiter](../../crates/backcord-core/src/voice_limiter.rs) | 291 | The voice limiter: each person's voice in a Discord call is held under the ceiling Voice & video's Voice limiter sets, so someone shouting or playing loud into their microphone plays no louder than it, while everyone else plays as they come. |
| [voice_message](../../crates/backcord-core/src/voice_message.rs) | 1,294 | The voice message, or sound file, playing in the conversation view. |
| [voice_roster](../../crates/backcord-core/src/voice_roster.rs) | 102 | Who is in a voice channel, summed up for the card its row shows under the pointer: how many are there, and how many share their screen or have their camera on. |
| [voice_stats](../../crates/backcord-core/src/voice_stats.rs) | 440 | Voice Stats: how long this account spends in each voice channel, kept by day in a file of its own (crate::account_counts), only while the plug-in is on. |
| [volume](../../crates/backcord-core/src/volume.rs) | 870 | How loud each person sounds in calls, and their stream's sound, as the gain they play at: 1.0 as they come, 0.0 silent, up to MAX. |
| [wanted](../../crates/backcord-core/src/wanted.rs) | 92 | A switch a reading thread waits on: while it's off the thread sleeps with no wakeups at all, rather than looking again every second. |
| [watch_alerts](../../crates/backcord-core/src/watch_alerts.rs) | 190 | Voice Alerts, Anti Mod and Typing Alerts, in Plugins: notifications BACKCORD raises on this device alone from what Discord already sends it (voice states and typing), each off unless the window turns it on. |
| [web_video](../../crates/backcord-core/src/web_video.rs) | 486 | Videos of YouTube, TikTok and Instagram played in their message's card, as Discord's client plays them: the site's own embedded player, in a web page of BACKCORD's own that holds it in a frame, shown by the desktop's web view over the card's picture (backcord-iced's web_video.rs). |
| [wellbeing](../../crates/backcord-core/src/wellbeing.rs) | 167 | Wellbeing: a private count of the day, kept only on this PC: how long BACKCORD was open and in front, the messages sent, the breaks taken, and when to remind of a break. |
| [windows_ocr](../../crates/backcord-core/src/windows_ocr.rs) | 87 | Windows' own reader of a picture's text (Windows.Media.Ocr), asked directly. |
| [youtube_ad_block](../../crates/backcord-core/src/youtube_ad_block.rs) | 167 | YouTube Ad Block (web_extras, settings/pages/web_extras_page.rs): YouTube's embedded player, as a message's card plays it in the web view (web_video.rs) and as Watch Together shows it in an Activity's window, without its ads, and a video its owner keeps out of other sites' players (as record labels do) played somewhere else. |
| [zoom](../../crates/backcord-core/src/zoom.rs) | 218 | Zooming the whole window, as browsers do: Ctrl with + or -, or with the scroll wheel, steps through LEVELS, and Ctrl+0 returns to 100%. |

### backcord-discord

| Module | Lines | What it is |
|---|---|---|
| [activity](../../crates/backcord-discord/src/activity.rs) | 998 | What someone is doing, from their presence's activities, as their profile shows it: a game, music, a stream or a Hang status, with its pictures and times. |
| [activity_feed](../../crates/backcord-discord/src/activity_feed.rs) | 295 | The feed behind the member list's Activity panel, from GET /content-inventory/users/@me: what people this account knows are doing, marked live, or did lately. |
| [alt_viewer](../../crates/backcord-discord/src/alt_viewer.rs) | 1,550 | BadgeFarmer's stream viewer: a second account of the person's, kept in BACKCORD's saved accounts, signed in on a gateway session of its own. |
| [anonli](../../crates/backcord-discord/src/anonli.rs) | 398 | Anon.li Drop, in Settings › Security: a file too large for Discord, or one Discord shouldn't see, goes to Anon.li encrypted end to end, and its link goes in the message. |
| [api](../../crates/backcord-discord/src/api.rs) | 9,013 | Discord's HTTP API, called the way the web client calls it. Parts: files 1,231, messages 937, sign_in 891, servers 889, failures 675, account 638, apps 439, shopping 390, invites 339, people 333, calls 197, channels 188, client_build 163, billing 100 |
| [app_directory](../../crates/backcord-discord/src/app_directory.rs) | 352 | Discord's App Directory, as its client's App Directory and App Launcher read it: the categories (GET /application-directory-static/categories), a search, by words and category, a page at a time (GET /application-directory-static/search), and an app's own entry (GET /application-directory-static/applications/{id}): its description, screenshots, popular commands, links and how it installs. |
| [app_store](../../crates/backcord-discord/src/app_store.rs) | 132 | An app's store, as a premium button opens it: the SKU it offers, read from Discord's published listing (GET /store/published-listings/skus/{sku}), with its name, summary, app and price. |
| [application_icons](../../crates/backcord-discord/src/application_icons.rs) | 156 | The icons of the applications activities show, whose addresses Discord gives by application. |
| [auto_bump](../../crates/backcord-discord/src/auto_bump.rs) | 199 | Auto-bump, an Extra Feature: DISBOARD's /bump sent as this account in a channel it chose, as Discord's client sends an app's command (see crate::interactions), and what DISBOARD answers read back. |
| [badge_farm](../../crates/backcord-discord/src/badge_farm.rs) | 323 | BadgeFarmer (credits in THIRD_PARTY.md): what it tells Discord so the Game Time and Game Variety badges count. |
| [badges](../../crates/backcord-discord/src/badges.rs) | 206 | This account's badges, as Discord's profile editor shows and arranges them: GET /users/@me/badges lists every badge, those owned in the order the profile shows them, each saying whether it's hidden; PATCH /users/@me/badges/settings saves {display_order, hidden_badges}, each a list of badge ids, and answers with both. |
| [billing](../../crates/backcord-discord/src/billing.rs) | 780 | Nitro, Subscriptions and Billing, as Discord documents them (https://docs.discord.food/resources/subscription, .../billing, .../payment and .../store): the account's subscriptions with what they renew at, the plans Nitro is sold by, the saved payment methods and the payments made; and an Order paid with a saved method, once, at the totals Discord's preview gave (crate::service::Discord::pay). |
| [bin](../../crates/backcord-discord/src/bin) | 375 | Two developer probes, for voice and for game detection. Not part of BACKCORD. |
| [boosts](../../crates/backcord-discord/src/boosts.rs) | 182 | A server's boosts, as Discord's Server Boosts page shows them: each one given, those that ended included (GET /guilds/{id}/premium/subscriptions?include_ended=true), and what they're spent on (GET /guilds/{id}/powerups, entitlements whose sku may say its price in powerup_metadata). |
| [bot_api](../../crates/backcord-discord/src/bot_api.rs) | 200 | Bot API Explorer's requests: one call to Discord's API with a bot's token, as the person wrote it. |
| [botlogin](../../crates/backcord-discord/src/botlogin.rs) | 562 | Bot Accounts: a bot's token as an account beside the people's, as Switch Accounts keeps them. |
| [broken](../../crates/backcord-discord/src/broken.rs) | 437 | Broken data, thrown at everything here that reads bytes other people send or a disk gives back: whole samples with bits turned, numbers made enormous, pieces cut, doubled and swapped. |
| [broken_readers](../../crates/backcord-discord/src/broken_readers.rs) | 244 | Broken data for this crate's readers that can be reached from outside their modules: calls' packets and Discord's settings. |
| [cache](../../crates/backcord-discord/src/cache.rs) | 13,005 | Discord as BACKCORD last saw it, on disk, so the next start shows it at once while BACKCORD connects, and Discord's answers replace it as they come. Parts: media 1,507, tool_logs 879, kept_search 740, pickers 675, account_state 670, logins 641, own_files 624, pictures 521, counts 503, entry_log 494, media/place 476, texts 442, sealed 419, sealed_files 375, soon 314, media/kinds 239 and 5 more |
| [call_connection](../../crates/backcord-discord/src/call_connection.rs) | 2,959 | A call's media connection: this account's microphone out as Opus, and everyone else's in, decoded per speaker for BACKCORD to mix; and cameras both ways (call_video.rs). |
| [call_stats](../../crates/backcord-discord/src/call_stats.rs) | 715 | How a call's connection is doing, as Discord's client shows it in its voice panel: the voice gateway's ping, the share of this account's packets lost on the way to Discord's server, and whether the call is end-to-end encrypted, with its voice privacy code. |
| [call_video](../../crates/backcord-discord/src/call_video.rs) | 1,561 | A call's camera video: this account's camera out, announced with op 12, and everyone else's in, as op 15 asks for it. |
| [captcha](../../crates/backcord-discord/src/captcha.rs) | 461 | Discord's captchas, which it asks for before a risky request such as trading a QR login's ticket: hCaptcha, with a site key and request data that change each time. |
| [changes](../../crates/backcord-discord/src/changes.rs) | 1,544 | What Discord changed, noticed by BACKCORD as it runs: gateway events and opcodes it doesn't know, answers it can't read, fields it needs that are gone or of another type, requests refused in a way not seen before on their route, and kinds (of messages, channels, components, relationships) newer than it. |
| [channel_extras_paths](../../crates/backcord-discord/src/channel_extras_paths.rs) | 54 | The paths the "channel_extras" plug-ins may read with Discord::channel_extras_read: Summaries' /channels/{id}/summaries, and Server Hub's /guilds/{id}/profile, /guilds/{id}/space, its widgets' data and the games it names. |
| [chat_marks](../../crates/backcord-discord/src/chat_marks.rs) | 225 | What a few chat plug-ins learn from the gateway as it goes, kept while BACKCORD runs: Dead Members' people seen leaving each server, Show Badges in Chat's public flags, and Reaction Tracker's count of who reacted to this account's messages with which emoji. |
| [client](../../crates/backcord-discord/src/client.rs) | 787 | How BACKCORD presents itself to Discord. |
| [client_theme](../../crates/backcord-discord/src/client_theme.rs) | 91 | The account's Nitro client theme, as its settings keep it: appearance.client_theme_settings.background_gradient_preset_id, a UInt32Value. |
| [collectibles](../../crates/backcord-discord/src/collectibles.rs) | 261 | What a person equips from Discord's shop, as it reaches BACKCORD on user objects: an avatar decoration, drawn around their avatar, and a nameplate, drawn behind their row in a member list and on their account card. |
| [commands](../../crates/backcord-discord/src/commands.rs) | 1,267 | Apps' commands, as Discord's application command indexes list them: a server's, the DM with a bot's, and those of the apps this account installed for itself. |
| [components](../../crates/backcord-discord/src/components.rs) | 853 | A message's components: the buttons and menus apps put under a message, and the cards of text, pictures and files that make up a message sent with the IS_COMPONENTS_V2 flag, as Discord's own notices are. |
| [congestion](../../crates/backcord-discord/src/congestion.rs) | 1,025 | How fast a Go Live stream sends: a sender-side controller that keeps the uplink's queue short. |
| [connections](../../crates/backcord-discord/src/connections.rs) | 398 | The account's connections and the applications it authorized, as Discord's Connections and Authorized Apps settings show them. |
| [cookies](../../crates/backcord-discord/src/cookies.rs) | 311 | Cookies Discord's servers set, sent back on later requests as any HTTP client that keeps cookies would. |
| [custom_activity](../../crates/backcord-discord/src/custom_activity.rs) | 514 | Custom Activity: a Rich Presence this account shows as it chooses: a game, a stream, music, a show or a match, with its two lines, its times, its pictures, its party and two buttons. |
| [data_privacy](../../crates/backcord-discord/src/data_privacy.rs) | 201 | The account's data, as Discord's Privacy & Safety settings (How Discord Uses My Data) and its email settings read and change it: the data harvest, a copy of everything Discord keeps (GET and POST /users/@me/harvest), the consents to use data to improve Discord and to personalize it (GET and POST /users/@me/consent) and the kinds of email Discord sends (GET and PATCH /users/@me/email-settings). |
| [data_use](../../crates/backcord-discord/src/data_use.rs) | 32 | How many bytes this process downloaded, for Settings' Performance to show: pictures and files, Discord's answers, the gateway's events as they come compressed, and the calls' and streams' media (crate::traffic). |
| [dave](../../crates/backcord-discord/src/dave.rs) | 1,257 | DAVE, Discord's end-to-end encryption, for calls and Go Live streams. |
| [dave_keys](../../crates/backcord-discord/src/dave_keys.rs) | 287 | The key pair this account signs with in end-to-end encrypted calls, which its verification codes come from. |
| [developer_portal_paths](../../crates/backcord-discord/src/developer_portal_paths.rs) | 83 | The requests Developer Portal (Settings → Plugins, developer_tools) may make with Discord::developer_tools_dev: the developer portal's own routes for the account's applications, their bots and its teams, as Discord's client sends them. |
| [devtools](../../crates/backcord-discord/src/devtools.rs) | 1,159 | BACKCORD's own DevTools, kept in memory only: the app's events, what the gateways said and were told, the HTTP requests made and the websockets opened, and the experiments Discord assigned. |
| [embed](../../crates/backcord-discord/src/embed.rs) | 854 | Discord's embeds: the link previews Discord makes from a page's Open Graph tags, and the cards bots post. |
| [emojiplus_hosts](../../crates/backcord-discord/src/emojiplus_hosts.rs) | 44 | Twitch Emotes' pictures: the three services' CDNs, which BACKCORD may download an emote from while the plug-in is on. |
| [event](../../crates/backcord-discord/src/event.rs) | 458 | The gateway's dispatched events by name, parsed once as they arrive so the rest of the crate matches on Event rather than on strings. |
| [explore](../../crates/backcord-discord/src/explore.rs) | 449 | Italian Discord servers listed on DISBOARD, for Explore servers: its pages read as a browser reads them, and the server's public invite, when its widget offers one, to join it in BACKCORD. |
| [family_center](../../crates/backcord-discord/src/family_center.rs) | 463 | Family Center, Discord's link between a parent's account and their teen's: the links with their state, and what the teen did in the last 7 days (GET /family-center/@me), the code a teen shows a parent (GET /family-center/@me/link-code), a parent's request with it (POST /users/@me/linked-users), and a link accepted, declined or removed (PATCH and DELETE there). |
| [favorites](../../crates/backcord-discord/src/favorites.rs) | 264 | The account's Favorites, as Discord's user settings keep them: channels and DMs from any server, and categories of the account's own that they sit in, which Discord's client lists as its Favorites server. |
| [file_fetch](../../crates/backcord-discord/src/file_fetch.rs) | 183 | A file from an HTTPS address for the inspect_tools plug-ins: a picture's own file for Image Compare, a song's words for Spotify Lyrics Status. |
| [file_hosts](../../crates/backcord-discord/src/file_hosts.rs) | 495 | External Upload: a file goes to Catbox (kept) or Litterbox (gone after the time chosen), and its link goes in the message, for files larger than Discord takes. |
| [firewall](../../crates/backcord-discord/src/firewall.rs) | 747 | Security's Hardening for BACKCORD's own HTTP requests: a firewall that blocks by address, and in-memory logs of what it blocked and of the requests it saw. |
| [forum](../../crates/backcord-discord/src/forum.rs) | 518 | Forum channels, whose posts are threads, and what a list of their posts shows of each: see <https://docs.discord.food/resources/channel> and <https://docs.discord.food/topics/threads#forums>. |
| [frecency](../../crates/backcord-discord/src/frecency.rs) | 540 | The servers and channels this account uses, as Discord's client counts them to rank places: FrecencyUserSettings.guild_and_channel_frecency, in the second settings protobuf, a map from a server's or channel's id to a FrecencyItem. |
| [fresh_http](../../crates/backcord-discord/src/fresh_http.rs) | 117 | The HTTP client of the account's requests, made anew once the network changes or the computer wakes. |
| [game_detection](../../crates/backcord-discord/src/game_detection.rs) | 2,670 | Lightweight game detection on Linux, Windows and macOS. |
| [gateway](../../crates/backcord-discord/src/gateway.rs) | 2,914 | Discord's main gateway, as a user client: identify, heartbeats, and dispatched events. |
| [gateway_stats](../../crates/backcord-discord/src/gateway_stats.rs) | 264 | Bot Stats' numbers of the main gateway: when it last connected and how long Discord takes to acknowledge a heartbeat. |
| [gifs](../../crates/backcord-discord/src/gifs.rs) | 336 | GIFs as Discord's picker finds them, and the account's favourites. |
| [gift](../../crates/backcord-discord/src/gift.rs) | 178 | Gifts one Discord account gives another, such as Nitro: the codes in the links people send, what a gift shows before it is redeemed, and redeeming one. |
| [guild](../../crates/backcord-discord/src/guild.rs) | 148 | A server's preview: what its card shows, such as the count of its members who are online and whether Discover lists it. |
| [guild_template](../../crates/backcord-discord/src/guild_template.rs) | 166 | Making a server, as Discord's "Create a server" does it: from nothing, with POST /guilds and the default template's code, or from a server template, looked up with GET /guilds/templates/{code} and used with POST /guilds/templates/{code}; see https://docs.discord.food/resources/guild#create-guild and https://docs.discord.food/resources/guild-template. |
| [held](../../crates/backcord-discord/src/held.rs) | 506 | What BACKCORD's memory is taken by, said by whoever holds it: rows of a name, bytes and a count, which DevTools' memory table and the log's memory: lines show. |
| [hench_react](../../crates/backcord-discord/src/hench_react.rs) | 178 | Summon Henchmen's "react with all": a henchman, one of the person's other saved accounts, adds or takes back every reaction a message has, with its own login. |
| [henchman_profile](../../crates/backcord-discord/src/henchman_profile.rs) | 226 | A henchman's profile (Summon Henchmen), read and changed with its own saved login: its display name, its nickname in the server of the call, its bio, pronouns, avatar and the server tag it wears. |
| [inbound](../../crates/backcord-discord/src/inbound.rs) | 174 | What comes in of one video, a camera or a stream watched, before it's decoded, for the call's details: its packets and bytes, those given up as lost and those recovered by resending, its frames and keyframes, what BACKCORD asked of the sender (NACK, PLI), the frames it dropped and couldn't decrypt, its jitter, and the longest wait between packets. |
| [insights](../../crates/backcord-discord/src/insights.rs) | 661 | Server Insights: what Discord's client shows those with View Server Insights about a server, read from /guilds/{id}/analytics/... over the last 28 days, a day at a time (interval=1). |
| [interactions](../../crates/backcord-discord/src/interactions.rs) | 565 | Using a bot's message components and forms, and apps' commands, as this account, as Discord's client does: the bodies of POST /interactions, which application a bot message's controls belong to, and what a failed interaction's reason says. |
| [inventory](../../crates/backcord-discord/src/inventory.rs) | 380 | Server Boosts and the gifts this account bought, as Discord's Server Boost and Gift Inventory settings show them. |
| [invite](../../crates/backcord-discord/src/invite.rs) | 323 | Invites to a server: the codes in links people send or paste, what an invite shows before joining, and what joining by one answers. |
| [kept_file](../../crates/backcord-discord/src/kept_file.rs) | 399 | The files BACKCORD keeps for itself whole, as JSON or as bytes: read once or before each change, then written over. |
| [kept_secrets](../../crates/backcord-discord/src/kept_secrets.rs) | 662 | The secrets Settings keep in layout.json (services' API keys, a bot's token, webhooks' addresses, the Authenticator's keys, IRC Bridge's password), each encrypted where it stands with the key the cache's files are, which the OS credential store has: the file, a copy of it or a synced folder says none of them. |
| [larp](../../crates/backcord-discord/src/larp.rs) | 247 | LarpCord: the name, username, avatar and decoration this computer shows for one of its own accounts, in place of the real ones, wherever BACKCORD draws that account: its messages, the member list, calls and the account's card. |
| [level](../../crates/backcord-discord/src/level.rs) | 161 | Audio levels in dBFS, as the call's details show them: the RMS and peak of each 20 ms, from samples at full scale ±1, smoothed so a reading holds still long enough to read. |
| [limits](../../crates/backcord-discord/src/limits.rs) | 1,076 | Discord's HTTP rate limits, which its API asks every client to keep. |
| [link](../../crates/backcord-discord/src/link.rs) | 503 | Discord's own links that BACKCORD can open without a browser. |
| [link_check](../../crates/backcord-discord/src/link_check.rs) | 293 | Link Check, in Plugins: a message's links followed one redirect at a time, without opening them, to show where they really go: each hop and its status, the last address, whether it's encrypted and its certificate holds, and whether the Discord AntiScam list names it. |
| [live_watch](../../crates/backcord-discord/src/live_watch.rs) | 394 | Surveillance, in Plugins: a panel of what the people and servers chosen do, as the gateway already tells this account (messages, edits, status, voice, typing, arrivals and departures), newest first, kept only in memory on this PC. |
| [local_look](../../crates/backcord-discord/src/local_look.rs) | 38 | Local Decoration: an avatar decoration this account wears only in BACKCORD's window, which nobody else sees; Discord isn't told. |
| [local_names](../../crates/backcord-discord/src/local_names.rs) | 232 | Local Nicknames: names this account gives anyone, shown only in BACKCORD's window in place of their own and their server nicknames; Discord isn't told. |
| [local_notes](../../crates/backcord-discord/src/local_notes.rs) | 187 | User Notes and User Flags: a note and a short label this account keeps on anyone, shown only in BACKCORD's window; Discord isn't told and the note has no length limit. |
| [localedit](../../crates/backcord-discord/src/localedit.rs) | 751 | Local Edits: the name, icon, banner, colour and emoji this account gives a server, a channel or a role, shown only in BACKCORD's window in place of Discord's; Discord isn't told. |
| [marked](../../crates/backcord-discord/src/marked.rs) | 278 | What a snapshot marks on each server for this account: what it may do in each channel, mutes, unread state and notification settings. |
| [media_presence](../../crates/backcord-discord/src/media_presence.rs) | 1,126 | Media Rich Presence: what the account's own media servers and players say plays now, shown in the music's place of the presence. |
| [member_harvest](../../crates/backcord-discord/src/member_harvest.rs) | 781 | Every member of a server, as Member Export and Backy Scanner's Export and analyse collect them: the way a user account can, within Discord's limits. |
| [member_list](../../crates/backcord-discord/src/member_list.rs) | 1,102 | A channel's member list, as Discord's sidebar shows it: the people who can read the channel, under their highest hoisted role, then online, then offline. |
| [membership](../../crates/backcord-discord/src/membership.rs) | 451 | A server's gate for new members: its rules or form (member verification), which a member waiting on it (pending) fills in before talking, and its onboarding questions, whose answers give roles and channels. |
| [message](../../crates/backcord-discord/src/message.rs) | 7,007 | Discord messages as BACKCORD shows them. Parts: names 2,215, notices 1,017, text 1,010, pictures 608 |
| [message_feed](../../crates/backcord-discord/src/message_feed.rs) | 75 | The gateway's message events for BACKCORD's own listeners beside the window: the IRC bridge and the folder mirror (outside_window plug-ins). |
| [mfa](../../crates/backcord-discord/src/mfa.rs) | 338 | Two-factor authentication for a request Discord holds back until it's confirmed, as Discord's client does it: Discord answers 401 with code 60003 and a ticket; the person confirms with one of the ticket's methods, which POST /mfa/finish turns into a token; the request goes again with the token in X-Discord-MFA-Authorization. |
| [music_presence](../../crates/backcord-discord/src/music_presence.rs) | 569 | Music Rich Presence: the song Last.fm or ListenBrainz says this account listens to now, shown as Listening: its title, artist and album, its cover through Discord's media proxy, a button that opens it, and since when it plays. |
| [name_history](../../crates/backcord-discord/src/name_history.rs) | 407 | Name History: the names and usernames BACKCORD has seen each person go by, oldest first, with when each was first seen. |
| [net](../../crates/backcord-discord/src/net.rs) | 2,014 | How BACKCORD reaches Discord, as Settings' Security page sets it: through a proxy (HTTP, HTTPS or SOCKS5, with a name and password if it asks), and looking names up over encrypted DNS (DNS over HTTPS) instead of the system's. |
| [network](../../crates/backcord-discord/src/network.rs) | 430 | The way to the internet as the system knows it: when it changes (another network, an address given or taken, the computer waking up) and whether there's one at all. |
| [notifications](../../crates/backcord-discord/src/notifications.rs) | 717 | This account's notification settings for one server, or for its DMs, as Discord keeps them in its user guild settings: the server's mute and level, which mentions call on it, whether muted channels hide, and each channel's and category's own mute and level, whether a channel is pinned to the top of the channel list, and which channels and categories the channel list follows when it lists only those. |
| [notify_rules](../../crates/backcord-discord/src/notify_rules.rs) | 421 | Notifications BACKCORD decides on this device alone, as the window's plug-ins hand them over (set); Discord has none of them, and they decide only what BACKCORD tells of |
| [oauth](../../crates/backcord-discord/src/oauth.rs) | 472 | Authorizing a Discord application from its link: adding a bot to a server, installing an app, or letting a site sign someone in. |
| [obs](../../crates/backcord-discord/src/obs.rs) | 254 | OBS Remote Control, in Plugins: asks OBS Studio on this PC, through its obs-websocket (version 5, OBS 28 and later), to start or stop recording and streaming or to show another scene. |
| [opus](../../crates/backcord-discord/src/opus.rs) | 376 | Opus, from the libopus inside BACKCORD's libwebrtc archive, which every BACKCORD build links already. |
| [outside_window_rest](../../crates/backcord-discord/src/outside_window_rest.rs) | 386 | What BACKCORD's command line, IRC bridge, folder mirror and headless panel (outside_window plug-ins) ask of Discord's API beside what the window asks, and the short form they hand messages on in. |
| [own_activity](../../crates/backcord-discord/src/own_activity.rs) | 753 | The game this account shares: the Custom Activity chosen, else what a game says over Rich Presence, or else the game detection finds. |
| [own_filter](../../crates/backcord-discord/src/own_filter.rs) | 208 | What "Delete my messages in servers" looks for: which searches to ask Discord for, and the check each message a search brings must pass here before it's deleted. |
| [peek](../../crates/backcord-discord/src/peek.rs) | 63 | Message Peek: the DM list shows each DM's latest message under its name. |
| [people_plus](../../crates/backcord-discord/src/people_plus.rs) | 777 | People plug-ins, all kept on this PC and shown only in BACKCORD's window: User PFP and Edit Users (an avatar and a banner of your choice for anyone, yourself too), Disguise (someone shows with another person's name and avatar), Friend Tags (your own tags on friends, which the quick switcher finds with &), Streaks (the days in a row you and someone wrote each other in your DM), the pronouns profiles said, for User Messages Pronouns, and I Remember You (everyone and every server this account met, kept in case they're lost). |
| [platforms](../../crates/backcord-discord/src/platforms.rs) | 272 | Where each person is online, as Discord's presences say in client_status: on the desktop app, a phone, the web, a console (embedded) or a VR headset, each with its own status. |
| [plugin_feed](../../crates/backcord-discord/src/plugin_feed.rs) | 108 | Custom plug-ins' view of Discord: each gateway event as it came, handed to the hook BACKCORD's plug-in host sets while a plug-in listens. |
| [plugin_fetch](../../crates/backcord-discord/src/plugin_fetch.rs) | 90 | Plug-in from URL, in Plugins: a custom plug-in's file downloaded from an HTTPS address the person gives, to show them before it's installed. |
| [presence_editor](../../crates/backcord-discord/src/presence_editor.rs) | 454 | RPC Editor changes the type, name, details and state of the activity this account shows, by rules; RPC Mirror shares the game one account shows with the others signed in here. |
| [priority](../../crates/backcord-discord/src/priority.rs) | 127 | Priority Speaker, as Discord's: while Push to Talk (Priority) or Voice Activity Priority holds, and the call's channel gives this account the Priority Speaker permission, its microphone goes out with op 5's priority flag, and everyone else in the call who isn't sending with priority too is turned down, here as in other clients. |
| [privacy](../../crates/backcord-discord/src/privacy.rs) | 834 | The account's privacy and safety settings, as Discord's user settings keep them: who can send it DMs and friend requests, where its activity shows and who can join it, who sees its full profile, and how DMs and servers filter spam and sexual media. |
| [profile](../../crates/backcord-discord/src/profile.rs) | 1,187 | A person's Discord profile: who they are across Discord, and in one server. |
| [profile_effect](../../crates/backcord-discord/src/profile_effect.rs) | 276 | Profile effects: the animation over a profile card that someone equips from Discord's shop. |
| [purge_kind](../../crates/backcord-discord/src/purge_kind.rs) | 165 | Solo media and Solo testo, two plug-ins of BACKCORD's window (the core's auto_purge): which messages of a chat one run deletes, read from Discord's message objects. |
| [qos](../../crates/backcord-discord/src/qos.rs) | 188 | Quality of Service: marks a call's packets as voice, so routers and wireless networks that heed the mark send them ahead of downloads. |
| [quiet_topics](../../crates/backcord-discord/src/quiet_topics.rs) | 455 | Mute Topics: a conversation (a message and the replies under it) and the words of a chat that BACKCORD doesn't tell of, on this device alone, as the window hands them over (set). |
| [ready](../../crates/backcord-discord/src/ready.rs) | 3,915 | The parts of Discord's gateway payloads BACKCORD reads. |
| [recovery](../../crates/backcord-discord/src/recovery.rs) | 164 | The links in the emails Discord sends around signing in and account recovery, and what each carries: the token that goes to its endpoint in api/sign_in.rs. |
| [remote_auth](../../crates/backcord-discord/src/remote_auth.rs) | 454 | Linking an account by QR code, through Discord's remote login gateway, as the login page of Discord's web client does. |
| [reporting](../../crates/backcord-discord/src/reporting.rs) | 63 | Reports to Discord's Trust & Safety, as its client's in-app reports make them: the client asks for a report menu (GET /reporting/menu/{type}), a tree of questions the person walks, and posts the way they went and what they answered to the menu's own postback_url (POST /reporting/{type}). |
| [role_check](../../crates/backcord-discord/src/role_check.rs) | 382 | Who loses what: what a change to a role, or to the roles of some members, takes from its holders and gives them, worked out before it's made with the same Server::explain Permissions Viewer asks. |
| [rpc](../../crates/backcord-discord/src/rpc.rs) | 2,754 | Discord RPC over IPC, for games and tools using discord-rpc/arRPC: a Unix socket on Linux, a named pipe (\\.\pipe\discord-ipc-N) on Windows. |
| [rpc_access](../../crates/backcord-discord/src/rpc_access.rs) | 233 | What the programs and pages on the local RPC server (rpc.rs) may do and who they are: which applications may send game invites from this account, and the clients connected now, each of which can be cut off. |
| [rtp](../../crates/backcord-discord/src/rtp.rs) | 2,902 | RTP for Go Live video: packetizing and reassembling VP8 (RFC 7741), H264 (RFC 6184), H265 (RFC 7798) and AV1 (AOM's RTP payload format) frames, Discord's "rtpsize" transport encryption, and the RTCP that goes with them. |
| [safe_fetch](../../crates/backcord-discord/src/safe_fetch.rs) | 378 | Requests to addresses strangers choose: a link in a message, a picture Unlock Embeds shows, a song's preview, what any of them redirects to. |
| [safety_hub](../../crates/backcord-discord/src/safety_hub.rs) | 145 | The account's standing, as Discord's Account Status settings show it from GET /safety-hub/@me: how much Discord trusts the account, and the violations it found, the account's own and those of servers it owns or is in, each with what Discord did and whether a review can be asked for (PUT /safety-hub/request-review/{id}). |
| [scam_links](../../crates/backcord-discord/src/scam_links.rs) | 291 | Link Scams, in Settings › Security: the domains the Discord AntiScam project lists as scams (https://github.com/Discord-AntiScam/scam-links), read from its public list, kept on disk and read again after FRESH. |
| [scheduled_event](../../crates/backcord-discord/src/scheduled_event.rs) | 633 | A server's scheduled events: what one shows from its link, and being interested in it. |
| [search](../../crates/backcord-discord/src/search.rs) | 886 | A search of messages as Discord's search box reads it: words, and filters such as from:bob, in:general and has:image, which become the query string of GET /guilds/{id}/messages/search or GET /channels/{id}/messages/search. |
| [secret](../../crates/backcord-discord/src/secret.rs) | 525 | Encrypted Messages, in Settings › Security: a chat's messages sent encrypted with a password the people in it share, so Discord carries and keeps only what can't be read. |
| [security](../../crates/backcord-discord/src/security.rs) | 255 | This account's security, as Discord's "Account Info" and "Password & Security" settings show it: what GET /users/@me says of the account (its email, phone, age group and the two-factor methods on), its security keys from GET /users/@me/mfa/webauthn/credentials, the devices signed in to it, from GET /auth/sessions, which POST /auth/sessions/logout signs out; an authenticator app's secret for turning two-factor authentication on, which the person scans or types into their app; and the backup codes Discord gives with it. |
| [server_backup](../../crates/backcord-discord/src/server_backup.rs) | 853 | A server's backup: what Discord says of its settings, roles, categories and channels, kept to read in a file of its own, and what changed between two of them. |
| [server_settings](../../crates/backcord-discord/src/server_settings.rs) | 1,110 | A Discord server's settings, as its Server Settings pages show them, read from Discord's answers. |
| [service](../../crates/backcord-discord/src/service.rs) | 33,435 | BACKCORD's Discord connection: one gateway session kept open while BACKCORD runs. Parts: automate 3,179, session 3,000, tracker/server_events 1,756, tracker 1,371, automations 1,243, member_lists 1,214, servers 1,199, tracker/voice 1,175, tracker/conversations 1,007, tracker/people 953, profiles 831, live 807, purging 782, own_account 732, auto_delete 715, channels 704 and 32 more |
| [settings](../../crates/backcord-discord/src/settings.rs) | 1,594 | The account's status as Discord's user settings keep it: online, idle, do not disturb or invisible, and a custom status; and its server list's order and folders. |
| [shop](../../crates/backcord-discord/src/shop.rs) | 779 | Discord's Shop: the catalog (GET /collectibles-categories/v2), what this account owns (GET /users/@me/collectibles-purchases), its Orbs (GET /users/@me/virtual-currency/balance) and saved payment methods (GET /users/@me/billing/payment-sources); the price Discord would charge, taxes and all (GET /store/skus/{sku}/purchase), the purchase itself (POST /store/skus/{sku}/purchase) and a claim with Orbs (POST /virtual-currency/skus/{sku}/redeem). |
| [sightings](../../crates/backcord-discord/src/sightings.rs) | 239 | What anyone was last seen doing, from every presence the gateway sends: friends', DM people's and server members', so a profile shows someone's game, stream, music, show or match even when nothing else on screen lists them. |
| [soundboard](../../crates/backcord-discord/src/soundboard.rs) | 793 | Soundboard sounds: Discord's own, which every account may play, and each server's. |
| [soundpad](../../crates/backcord-discord/src/soundpad.rs) | 314 | SoundPad, in Extra Features: a sound file played into the call through the microphone, as if spoken, mixed with what the microphone hears. |
| [spatial](../../crates/backcord-discord/src/spatial.rs) | 672 | Where the microphone sounds in the others' ears, as Discord calls send it in stereo: widened, so a voice from one microphone fills the space between their ears, and panned, from the left ear through the middle to the right. |
| [spotify](../../crates/backcord-discord/src/spotify.rs) | 1,620 | Spotify as Discord's client follows it: Discord lends the linked account a Spotify token, Spotify's dealer socket says what that account plays on any device, and this session shares it as "Listening to Spotify". |
| [startup](../../crates/backcord-discord/src/startup.rs) | 560 | When each step of a start happens, for one line in the log once the first snapshot from Discord is out, so starts can be compared |
| [stickers](../../crates/backcord-discord/src/stickers.rs) | 150 | The picker's stickers: a server's own and Discord's default packs, as Discord lists them and as the picker sends them. |
| [stream](../../crates/backcord-discord/src/stream.rs) | 176 | Go Live signalling. |
| [stream_connection](../../crates/backcord-discord/src/stream_connection.rs) | 2,168 | A Go Live stream's media connection, to the server Discord assigned the stream: sending this account's stream, or receiving someone else's. |
| [threads](../../crates/backcord-discord/src/threads.rs) | 30 | Threads with a name, as a crash report, a debugger and the system's tools show them. |
| [timing](../../crates/backcord-discord/src/timing.rs) | 280 | How long BACKCORD's own call work takes, as Discord's call debug panel shows its control thread: for each named task, the turns it took, their total, mean and longest time and how many were slow, and how late the periodic timers fired, over about the last ten seconds. |
| [token](../../crates/backcord-discord/src/token.rs) | 1,269 | The Discord token lives in the OS credential store, next to BACKCORD's Matrix session, and never in Matrix. |
| [traffic](../../crates/backcord-discord/src/traffic.rs) | 235 | The bytes a process's calls and streams send and receive over UDP, all their media together (audio, video, resends and RTCP), for the call's details to show as kbit/s each way, as Discord's call debug panel does. |
| [translate](../../crates/backcord-discord/src/translate.rs) | 602 | Translating text with a service the person chose in Settings' Language: a LibreTranslate server (its address, and a key if it asks for one), DeepL's API or Google Cloud Translation's, each with the person's own key. |
| [transport_cc](../../crates/backcord-discord/src/transport_cc.rs) | 1,060 | Transport-wide congestion control: the feedback Discord's voice server sends a sender (RTCP 205/15, draft-holmer-rmcat-transport-wide-cc- extensions-01) about the packets that carry a transport sequence number (extension 5), and the delay-based detector libwebrtc's congestion control (GCC) runs on it, which Discord's clients use: the trendline filter (trendline_estimator.cc) over packets grouped by when they were sent (inter_arrival_delta.cc), with libwebrtc's constants. |
| [typing_style](../../crates/backcord-discord/src/typing_style.rs) | 252 | Custom Typing Indicator, Discord's Nitro perk (in beta since October 2026): in place of "is typing...", three emojis that move in one of three ways and a word from Discord's list ("is yapping..."), which everyone in the chat sees while its owner is the only one typing. |
| [unread](../../crates/backcord-discord/src/unread.rs) | 1,355 | Which channels have unread messages and mentions, kept the way Discord's clients keep it: Discord stores only the last read message per channel, and clients compare it with each channel's last message themselves. |
| [unsent](../../crates/backcord-discord/src/unsent.rs) | 109 | Work given up before anything of it is sent: a request waiting for Discord's limits, or for the person to confirm it, ends as soon as it's no longer wanted, and one on its way or taken already goes on to its outcome, which is never lost. |
| [upload_progress](../../crates/backcord-discord/src/upload_progress.rs) | 374 | How far a message's files have gone, which BACKCORD shows under the message as Discord's client does: "Processing (2/5)..." while Discord is asked where each file goes, then the share of their bytes sent. |
| [voice](../../crates/backcord-discord/src/voice.rs) | 429 | Discord voice: a call over BACKCORD's own voice connection (call_connection.rs), with DAVE, using the voice server the gateway assigned. |
| [voice_batch](../../crates/backcord-discord/src/voice_batch.rs) | 318 | VOICE_STATE_UPDATE_BATCH, several voice states in one event. |
| [voice_connection](../../crates/backcord-discord/src/voice_connection.rs) | 1,545 | A connection to a Discord voice server, as calls and Go Live streams both make one: the voice gateway, version 8 as Discord's clients use it; UDP with Discord's transport encryption; and DAVE for what's end-to-end encrypted. call_connection.rs and stream_connection.rs run the media. |
| [voice_names](../../crates/backcord-discord/src/voice_names.rs) | 81 | The usernames of the people seen in voice, by user id: Voice Narrator reads them instead of names that may be made of symbols. |
| [voice_regions](../../crates/backcord-discord/src/voice_regions.rs) | 211 | The voice regions nearest this network, and where a voice server is. |
| [voice_relay](../../crates/backcord-discord/src/voice_relay.rs) | 675 | Voice Relay (the "call_tools" plug-ins): a call's UDP sound and video sent through a SOCKS5 proxy's UDP relay (RFC 1928's UDP ASSOCIATE) where a network blocks Discord's voice servers. |
| [wardrobe](../../crates/backcord-discord/src/wardrobe.rs) | 309 | The collectibles this account owns, and the shop's, for the profile editor's choices: avatar decorations, profile effects, nameplates and profile frames. |
| [web_door](../../crates/backcord-discord/src/web_door.rs) | 192 | Who is at the web views' door (crate::net::web_way): a SOCKS5 server on this computer without a login, as Chromium signs in to none. |
| [webauthn](../../crates/backcord-discord/src/webauthn.rs) | 775 | Passkeys and security keys (WebAuthn), as Discord's web client uses them on discord.com: Discord sends the request's options as a JSON string ({"publicKey": {"challenge": ..., "rpId": "discord.com", "allowCredentials": [...]}}), the authenticator signs the challenge, and the answer goes back as the JSON of the PublicKeyCredential, its byte fields in base64url (PublicKeyCredential.toJSON()). |
| [webhook_send](../../crates/backcord-discord/src/webhook_send.rs) | 301 | Webhook Send and Embed Builder, in Plugins: a message, with an embed made of the fields filled in, posted to a Discord webhook's address, and the embed's JSON for a webhook or a bot. |
| [websocket](../../crates/backcord-discord/src/websocket.rs) | 362 | Opening WebSockets to Discord: linking, the gateway and voice. |
| [widgets](../../crates/backcord-discord/src/widgets.rs) | 452 | The widgets on someone's profile board, as widgets in their profile gives them: {id, data: {type, ...}}, the game lists' data holding games: [{game_id, comment, tags}]. |
| [wipe_queue](../../crates/backcord-discord/src/wipe_queue.rs) | 278 | What the big deletions have left, kept beside the cache, a file for each account and job, so a run goes on after BACKCORD closes: Delete all DMs' chats, and Delete my messages in servers' servers and what it looks for, which is encrypted since it holds the person's own words. |
| [wishlist](../../crates/backcord-discord/src/wishlist.rs) | 437 | Someone's wishlist, from GET /wishlists/{id}, which Discord's client asks for both its own account's and others'. wishlist_settings in a profile holds the ids, by which {updated_at, visibility}; POST /users/@me/wishlist/items only adds, so BACKCORD never sends it. |
