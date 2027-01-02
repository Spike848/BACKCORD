# Calls

The call's views and what they do are in `call/`.

- A voice channel this account isn't in shows its name, who is there (as
  many faces as fit, up to eight, the rest counted: `dm::faces`, which a
  DM's call uses too), whether it's full, and Join voice (Switch voice channel while in another call), or why it can't
  be joined; with Call Timer on, how long its call has gone on too
  (`dock::call_clock`). A click on the channel in the sidebar joins it without
  showing it, as Discord's client does; a second click, or the dock's
  channel line, shows the call. A stage's view opens at once.
- The stage (`call/stage/`; `layout.rs` places the tiles with no window
  in it)
  lays the tiles out as Discord Phoenix's even grid: every tile, a
  stream's too, the same 16:9 size, 8 px apart and 24 px in from the
  stage's edge (`style::GLOW_REACH`, room for a speaking tile's glow to
  fade out before it), in the columns that make
  them largest within the stage's width and height, centred, a last row
  that isn't full too; or one large with the rest in rows under it. A click on a tile makes it large, and a
  click beside it the grid again. Watch Stream shows its stream large
  once it's watched (`Call::watch_large`); one watched with the eye stays
  in its tile until it's clicked. The tiles scroll when they'd be under 160 px wide, in as
  many columns as fit; those beyond `sync::MARGIN` of what's in view aren't
  built then, but while they glide or the keys are on a button, and the scroll
  is told only every so far and as a tile comes into sight or leaves it
  (`stage::sight_edges`, `Settle::at_edges`). With two streams or more watched, Streams Side by Side
  in a stream's menu (`stage/side.rs`) has them fill the stage in a row, or a
  column where it's narrower than tall, with everyone else in rows beneath.
  Each is at least 160 px wide, and a row 160 px tall however many are
  beneath: then it all scrolls. A bar between two moves the room from one to
  the other: the tiles follow it at once, their videos keeping the size they
  were made at until it's let go; a double click makes them equal, and they
  glide there, as when one comes or goes, which also ends a drag going on. The shares are kept by how many
  streams there are (`stream_shares`); the choice lasts the call. A tile made
  large, or back from full screen, is large as in the grid until a click
  beside it. An avatar's tile shows it in its middle, 44% of the
  tile's height (at most 160 px; `stage::layout::face`), a moving one playing,
  wearing their decoration (`Participant::decoration`, the one set for the
  call's server first), 1.2 times as large and playing for as long as the
  call shows (`stage::decorations` asks for it; Reduce motion shows its
  still). One player serves everyone who wears the same: the avatars of
  tiles beside each other are one size. From 10 tiles on, they play
  thriftily (`Players::thrifty`), every frame, from their kept frames. Full Avatar Tiles' avatars wear none. Each tile is a
  `tile::Tile`: a camera, a stream or the avatar (a camera keeps its last
  frame if frames stop; like a stream it shows whole, black bars beside it
  where its shape isn't the tile's, upright or wide alike, and only the
  mouse wheel zooms it in), a green ring while the
  person speaks, their name and marks, LIVE and how many watch. A tile
  showing the avatar is one plain colour, as Phoenix's: their Discord
  profile's own colour when it has one (`AppState::profile_accents`),
  else the colour most of the avatar is (`dominant_colour::common`: the
  average of the biggest of 64 colour boxes, kept between 13% and 90%
  lightness, as measured beside Phoenix), worked out once per avatar and
  kept with its picture (`Pictures::grounds`, a colour each, gone with
  the picture); until the avatar comes, the theme's raised ground.
  Someone whose Discord profile has a theme (Nitro's two colours) gets
  Phoenix's gradient instead, from the first colour at the top to the
  second at the foot, both darkened as Phoenix darkens them
  (`dominant_colour::tile_theme`: saturation at most 81%, lightness 2%
  plus half of it and at most 16.6%, the foot taking a tenth of the top), once a profile of theirs BACKCORD fetched has said
  so (`AppState::profile_themes`). Joining a call, a server's or a DM's, and as
  people join it, BACKCORD asks Discord for each new person's profile once,
  and again as they change, at least 10 seconds apart
  (`DiscordCommand::CallProfiles`: one at a time, 1.5 s apart, using the
  kept profiles, the one on disk colouring the tile meanwhile, a 429 waiting and trying again up to three times), and the
  tile takes its colours as each comes (`Event::ProfileColours`). In a DM's
  call that's their main profile, as there is no server's own. With Themes' Speaking lights in profile
  colours on, a speaking tile's ring and glow take the same person's
  colours instead of green, lit as neon, the ring running from their
  profile theme's top colour down to its second (`call::lights`,
  `tile::Ring`, see
  [themes](../themes.md#speaking-lights-in-profile-colours)). A speaking
  tile's glow fades out to nothing within 24 px, never cut: the stage
  draws it in a layer above all its tiles (`tile::Glows`), outside the
  tile only (the tile draws it within, round its corners:
  `Tile::glow_within`), so it fades out over the tiles beside it. Who speaks
  is a light each person of the call has (`voice::Light`), not part of the
  state a call publishes: the ring, the glow and the voice rows read it as
  they're drawn (`call::lights::lamp`), so a change only redraws the windows
  that showed it (`call::lights::follow`), with no view built; with the GPU
  only the rings (in two colours too), glows and names are painted again, in
  Room mode's popup and the overlay as well, unless the window also shows the
  camera of someone it lights, whose picture's corners are cut another way
  while it's lit, which has it drawn whole: patches over the corners would
  have every frame of every camera draw eight pictures more, to save a few
  whole draws a second. The tile keeps
  the theme's corners. At its foot, as Phoenix's, the name sits in a pill
  of dark glass as wide as it (`tile::chip`: 32 px high, its words 16 px, 12 px in
  from the tile's edges, 8 px on one under 160 px tall), on every tile, camera and
  stream too: first the marks, muted and deafened in light grey (red when
  a server's moderator chose them, which wins when both did, each named in
  its tooltip as the voice channel's list's are: `stage::person_marks`,
  `call::voice_marks`), a phone while Discord's presences say
  they're only on mobile, a gamepad on a console or a VR headset, the
  camera turned off here; then the name, their server nickname, in the
  font of their display name style when styles show, and (Guest) after a
  Discord guest's (`Application::discord_guest`). Beside it, a second
  pill says the game they play (`stage::game`: this account's own
  activities, else theirs in the open channel's member list, the friends
  list or a DM), with the game's icon. While the pointer is on someone's
  tile a "..." at its bottom right opens their voice menu, as a right
  click does. Someone's
  stream is always a tile of its own beside theirs, as Discord's. One not
  watched shows Discord's preview of it, stretched from a small picture and
  darkened, behind Watch Stream, which watches it alone, and an eye that
  watches it beside the others (`call::ask_previews` asks for the previews
  every four minutes). On a tile under 260 px wide Watch Stream is smaller
  and cut with "…" to the room the eye leaves; on one under 160 px tall
  both sit above the name's pill. The pill gives its marks, LIVE and its
  note their room first and the name what's left, cut with "…"
  (`Elide::reserve`), so LIVE follows the name whole at any tile size;
  the pill cuts what hangs below it. A watched one shows the quality its streamer chose
  (`720P 30FPS`, `SOURCE 60FPS`: the stream server's `max_resolution` and
  `max_framerate`, the highest said, at Discord's preset that holds them)
  and LIVE; on the large tile, or under the pointer, its sound on or off,
  its menu (Stop Watching, Mute, its volume) and the full-screen button,
  which comes left of the others, so none moves under the pointer.
  On a small tile (`NOTES_ROOM`) its size and codec aren't written, and the
  notices below are one sign that says them under the pointer.
  Phoenix's notices sit in its top left corner: "{name} minimised the
  app" while STREAM_UPDATE's `paused` says its streamer paused it, and
  "Reduced quality" on it, or on someone's camera, while the picture comes
  a quarter smaller, by its shorter side, than the largest it has had
  since watched or since the received quality limit changed (the
  details' incoming video, `call::details::incoming_info`). This
  account's live screen says "Your network is reducing the stream's
  quality" while the uplink's estimate is under 80% of the bitrate aimed
  for, and "Hardware encoding unavailable" while it's encoded on the CPU
  though Settings choose the GPU's encoder (`sending_info`). With Show what
  limits my stream (`stream_limit_line`, Settings › Voice & Video, off
  unless turned on) it also says, in white, what holds its quality back now
  (`backcord_core::stream_limit`, from figures the details have anyway):
  the processor or the graphics card, when converting and encoding a frame
  take 90% of the time until the next; the connection, when the bitrate is
  held under 90% of its cap, the picture uses it, and the uplink backed off
  or was estimated so low, in place of the network's notice; or a viewer's
  device, when someone watches and Discord chose a lesser codec than the
  best offered. Under the
  pointer, each says its size, frame rate and codec, as the details
  measure them; the details are read each second while a stream is
  watched or shared, or a tile is under the pointer. With no tile under it,
  the window is built again only when what the tiles draw of them changed
  (`call::details::seconds`).
  A double click on any tile takes it full screen, large or in the grid: the
  first press acts at once, and a second within the system's double-click
  time, on the same tile or at the same spot, takes the first's tile full
  screen (`stage::press_tile`), a third there doing nothing. That's the stage over the whole window and the window
  full screen on the desktop until Escape, the button, a double click, or
  the tile or the call going (`call::fit_screen`, after every update): the
  next tile made large isn't full screen, but for the stream Watch Stream
  puts in the place of the one there, unless Discord refuses that one,
  which is then forgotten (`voice::State::unwatched`). A
  window the desktop had full screen already stays so after. Closed to
  the tray meanwhile, the tile is back in the call and the next window
  opens as a window; brought forward while full screen, it stays so. With
  Phoenix animations on, and Reduce motion off, it goes there in one move
  (`call/flight.rs`, kit `widgets/flight.rs`): the window is drawn once more
  and that drawing kept; the window takes the screen, the drawing and the
  tile staying where they were on it; the tile then grows from where it's drawn
  at that moment, gliding perhaps (`stage::large_place`), in 260 ms, eased
  out, its picture whole and never stretched, its corners going square, the
  rest fading to black. Going back
  it shrinks to its place over black, then the window goes back, then the
  rest comes back in 140 ms. Turned midway, it goes back from where it is.
  No video is asked for at another size until it's over
  (`flight::holds`, `video::Shared::hold`), a part whose frame or window
  doesn't come is over after 900 ms, and at rest nothing asks for a frame.
  On Windows a maximized window takes its monitor in one jump, not restored
  first, and a still picture of the monitor covers the few frames about each
  jump (`src/full_screen.rs`), but where BACKCORD is left out of captures.
  Going there from the monitor's corner only the taskbar is covered: the rest
  doesn't jump. Once Windows shows the window at its new size the picture
  fades out in 160 ms, on a thread of its own, so the desktop around the
  window goes and comes back softly; going there, the window's own place is
  cut out of it first. It covers the window before that leaves the top, or the
  taskbar would show over it. Where it fades, the 140 ms from black above are
  left out (`Flight::uncovered`). While Stream Proof hides the chats captures
  leave the picture out, also as it fades, or it goes (`full_screen::hide`):
  it may show them as they were. App Lock takes it away at once, and there's
  none until it's opened (`full_screen::shut`). The wait before
  it moves: one frame that keeps the drawing, then none where the window's size
  stays, one frame at the new size from the corner, two from elsewhere. A
  desktop that tells nothing of the screen is given three frames, a size that
  doesn't come 250 ms. The debug log says how long it was.
  The call full screen, below, and a video popped out do the same. A
  right click opens the person's voice menu.
- How the tiles move, as Discord's Phoenix client (kit
  `widgets/tile_motion.rs`): a camera whose first frame hasn't come is a
  placeholder in the theme's raised ground with two accent cubes going
  round its middle, a turn every 1.2 s, redrawn with every frame of the
  screen, alone and only while it shows; its
  first frame fades in over it in 155 ms, eased out (`Video::fade_from`,
  each image's own alpha).
  The fade and the wheel's zoom are kept by the video's source
  (`video::Shared`), not by its tile's widget: a tile moved when someone
  comes or goes, a grid that starts or stops scrolling, or a tile made
  large keeps its picture as it was, rather than fading it in again.
  With Phoenix animations on, the placeholder fades in over 60 ms as it
  first shows, and when people come or go or another tile is made large
  the tiles slide and grow from where they were drawn to their new places
  and sizes over 200 ms, eased out (`call::Glides`, kept by what each tile
  shows, streams and this account's screen too), and
  the tile of someone who joins, or of a stream that starts, grows from 90%
  as it fades in over the same time. One gone shrinks to 85% and fades out
  where it was, under the others: its last drawing, taken as it's drawn and
  at most every 100 ms once it has settled (`tile_motion::Leaving`; a
  video drawn by the GPU's upscaling or smoothing isn't in it, only its
  ground). Nothing of it is kept while the stage doesn't show. A
  window resized, or the stage going over the whole window and back, lays
  them out again at once. Off, or with Reduce motion on, all of it
  is at once. Filming, the dock says Video connected.
- A video's corners are cut by drawing what's behind the tile over them
  (`video::Video::corners`), as round as the tile's own and its speaking
  ring at Themes' corner roundness, and no rounder than half its
  short side. They go on a layer of their own after the picture's: a
  covering camera or a zoomed picture is drawn on a layer, and what's
  drawn after a layer ends goes under it.
- Someone's voice menu (their tile, their row in the call's list or in a
  voice channel in the sidebar) has Disable Video under Mute Soundboard,
  in a DM's call too: their tile shows their picture with a camera-off
  mark at their name, their camera isn't made, so the call stops asking
  for it (op 15 wants 0 for its SSRC) and nothing of it is decoded, and the
  corner skips it. The row then reads Enable Video. It's kept by their
  Discord or Matrix id as `video_off_people` in `layout.json`, across
  calls (`call::popups::person::show_video`). Disable Cameras
  (`disable_cameras`), switched in Settings, does the same to everyone at
  once in the call that's open, but for those in `video_on_people`.
- The call grid's choices, at the foot of the voice menu of anyone in
  the call this account is in, as Phoenix's call menus have them
  (`call::popups::person::grid_choice`, `MenuAct::Grid`): in one's own,
  Show My Own Camera, unticked taking this account's tile off the stage
  while it films (the camera still goes out); then Show Non-Video
  Participants, unticked leaving only the tiles whose camera shows (a
  camera turned off here counts as none; streams keep their tiles); and
  Hide Names, which takes the name's pill (and the game's) off people's
  tiles, a stream's keeping its own with LIVE. `Stage::people` leaves
  them out, but never all of them: a stage that would have no tile at all
  shows everyone. Kept in `layout.json` as `show_self_video`,
  `show_non_video` and `hide_tile_names`; only this window changes.
- Turning the camera on in a call (the camera's menu, the dock's, the
  Toggle Camera keybind) first asks Discord's "Ready to video chat?"
  (`call/camera_preview.rs`, the layer `CameraPreview`): the camera
  filming in a 16:9 preview (`camera:call-preview` among the window's
  video sources, at the preview's size, opened off the window's thread;
  or why it couldn't start), the
  camera to use once the cameras are listed (asked for as it opens; a
  choice is the call's camera too), Always preview video, and Cancel and
  Turn On Camera. Enter turns it on, Escape or a click outside cancels;
  the preview's camera is let go before the call's opens, and the call
  ending closes it. Always preview video off (`camera_preview` in
  `layout.json`, also in Settings › Voice & Video under the camera),
  the camera goes on at once. Turning it off never asks.
- On a Discord stage (`call/stage_channel.rs`) a bar over the tiles holds
  its topic, or that nobody started it, and what this account may do there,
  its topic and End Stage's question in dialogs (`server_dialogs/stage.rs`);
  the tiles are its speakers, and a grid under them its audience, raised
  hands first, in one page that scrolls (`stage_channel::page`): the tiles
  take 45 to 60% of it (`tiles_tall`), nothing while nobody speaks. Each
  listener is a 52 px avatar with its decoration, both playing, and their
  name under it; a moderator's Invite to Speak is a round button on the
  avatar's corner under the pointer or with the keys, and in their menu,
  where a speaker is moved to the audience. Over the grid its count, the
  requests to speak waiting (a moderator's button that lists them,
  `Call::stage_requests`), Search audience (`Call::audience_search`)
  and a moderator's Allow requests to speak from @everyone; the first time
  in an audience, Welcome to Stages! is a card over it until Got it!
  (`stage_welcomed` in `layout.json`). What's over the grid goes on one to
  three lines as its words measure, the search never under 120 px
  (`stage_channel::head_lines`). The bar never cuts its words
  (`stage_channel::form`): its buttons are words, then icons, then on a line
  under them. Only the faces near those in view
  are built (`Grid::near`) and have their pictures asked for
  (`audience_near`; the core asks by itself for a call's first 150 alone,
  `CALL_PICTURES`), as thousands may listen; the grid tells where it's
  scrolled only as it nears their end (`NearEnd`), and starts anew once it
  was out of view; the tiles tell while they scroll away (`TilesSeen`), for
  the cameras in sight. See
  [stages](../discord/voice.md#stages).
- The controls under the stage, in this order: mute and
  deafen (each with its device menu), the camera (its menu, from this button
  and the one under the call alike: the camera, its quality, on or off), Go Live, the soundboard,
  in a Discord call "Send an emoji" (`Event::Effects`, the expression
  picker for `picker::Target::VoiceEffect`),
  Room mode's square while that's on (see [settings](settings.md)), and
  while sharing "Blur stream" (`Command::BlurStream`: the worker blurs each
  frame whole, scaled down and back up, before its preview and the
  encoder, so viewers see it hidden while the stream goes on; amber with
  "Stream blurred" while on, off each time sharing starts) with "Pause
  stream" before it, and leave.
  Pausing (`call/on_air.rs`, `Command::PauseStream`) sends a still picture in
  place of what's shared: the one chosen in the stream's menu
  (`stream_pause_picture`), or a plain card with a pause sign. The stream's
  sound pauses too unless "Pause its sound too" is off
  (`stream_pause_heard`); the microphone stays as it is. The button is amber
  and the tile says "Stream paused" meanwhile. A camera shared keeps filming,
  its pictures dropped, and a video file plays on unseen. "Zoom for viewers"
  in the same menu has the wheel and a drag over this account's own tile
  (`call/stage/aim.rs`) choose the part of it viewers see, up to 4 times
  larger, in place of this window's own zoom, which is the wheel's while it's
  off; the tile says how much larger. Both are off each time a stream starts.
  "Draw on the stream", before "Pause stream" (`call/stage/draw.rs`,
  `Command::StreamInk`; the keybind Toggle Drawing on the Stream), makes this
  account's tile large and has a drag over it draw: everyone who watches sees
  it, on any client, as it's in the picture. Its tools are the whiteboard's
  (`board::tools`, `stage/pad.rs`: the stroke under way goes to the stream
  with no message, `Straight`, and the window takes it in before anything else
  is done to the sheet), with a clock, lit while what's drawn fades
  5 seconds after the last stroke, and an X that puts the pen away and takes
  all of it off. The tool but the eraser, the colour, the width and the fade
  are kept (`stream_ink_tool`, `stream_ink_colour`, `stream_ink_width`,
  `stream_ink_stays`); no stroke is, though a clip has those it shows. Another
  tile made large, or none, puts the pen away and takes all of it off too, and
  something else shared starts with nothing on it, the pen still out. While
  the stream is paused or blurred nothing can be drawn and none of it shows;
  a stream that starts has none.
  "Hide parts of the stream" in the stream's menu (`call/stage/areas.rs`,
  `Command::StreamAreas`) makes this account's tile large and has a drag over
  it draw boxes, 8 at most, over what nobody should see: a drag inside one
  moves it, one on its sides or corners sizes it, a right click removes it,
  and the bar over it removes the last or all. What's in them goes out
  blurred, in the preview, the stream and its clips, as the tile shows. They
  hide until removed, also once done drawing them, with another tile large or
  something else shared, and end with the stream; the menu says how many there
  are. The pen and the boxes are never out together.
  "Show over my stream" in the camera's menu (`stream_camera`, off by default)
  has this account's camera, while it's on, in a corner of the stream it
  shares, at the corner and size picked there (`stream_camera_corner`,
  `stream_camera_size`, in percent of the picture's height). It never turns the
  camera on, and doesn't show while the stream is paused or blurred.
  "Pause while the PC is locked" in the stream's menu
  (`stream_pause_locked`, off by default; Windows, `Heard::Locked`) pauses a
  stream as the PC locks and has it go on once it's unlocked; one paused by
  hand, before or meanwhile, stays paused.
  The flag, "Mark this moment", is under Clips.
  Going on while another window or screen is still taking over waits for it:
  what was shared before doesn't show again.
  "Whiteboard" in the share menu's Devices (`call/board.rs`) shares a page
  this account draws on, for everyone in the call to watch in any client.
  The call opens with its tile large and the tools over it: pen, line, arrow, rectangle,
  ellipse, eraser, seven colours, three widths, undo, redo, clear, pages and
  "Save as picture", a PNG of the page; one button folds them away. All are
  always there, greyed while they have nothing to do, so none moves; the
  chosen one is washed in white, whatever the theme's accent. Ctrl+Z undoes,
  Ctrl+Shift+Z or Ctrl+Y redoes (`board::key`), over a stream too, while no
  field has the keys. The quality's line goes while the tools show, and the
  other notes stand in a row above them. Sharing a whiteboard or a video file
  alone (`StreamShowing.apart`) doesn't turn on Auto Stream Proof; a screen
  picked in its place does, before its first picture: every order to go live
  with a screen, a window or a camera, or to switch to one, passes
  `App::share_hidden` (`stream_proof.rs`), which waits until the chats are
  hidden in each window (see Stream Proof in [Settings](settings.md)). The
  hand is `call/stage/pad.rs`, the strokes `backcord_core`'s `ink.rs`. The
  pages stay in memory until BACKCORD closes, and are written nowhere else.
  The worker's side is in [Go Live](../discord/go-live.md).
  A narrow stage takes them in (`call/stage/buttons.rs`, `Fit`): the blur
  button its glyph alone and the buttons closer, then Stop Watching round,
  then all of them smaller (44 px), then the full-screen button at the right
  and the less used ones behind More, a list over it (`Popup::More`), which
  closes once they all fit or the call no longer shows (`popups::follow_more`). The
  button that leaves keeps its 76 by 52 px at every width.
  Over the call full screen (the theatre and the large tile alike) the
  same blur button, leave and exit sit at the bottom right, and the
  Dynamic Island hides, so nothing covers the stream's top.
  The controls rise in as the pointer moves, or Tab is pressed, and go three
  seconds after it stops, unless the keys are on one, the pointer and the tile's own buttons with them
  (`call/awake.rs`, `stage::controls_away`); while they show, a move only
  notes when it was (`Stirs`, `Moves`), and builds no view; the large tile's buttons stay
  away under the controls, which offer the same.
  At their right, in a voice channel or a DM, Full screen call (`Event::Theatre`)
  puts the call over the whole screen (`theatre_view`, a layer of
  `call_layers`): its tiles alone, no rail, sidebar, header or controls,
  the window full screen on the desktop as for the large tile. Its ground is
  solid, whatever the theme lets through, but for Black Glass's, and with
  several tiles they end above the controls, which show over its foot. The same
  button at the tiles' bottom right, Escape (its layer is the last, so a
  reply or the picker in its chat goes first), leaving the call or opening
  another view go back. While its chat is closed, a button at the tiles'
  top right opens it, beside them, the tiles narrowing to make room: a
  Discord voice channel's as beside its call, a DM's its messages
  (`Event::TheatreChat`, kept only while full screen).
- The device menus (`call/popups/`: the device menus, the share menu,
  the soundboard and someone's voice menu each a file): the device to use (one chosen that
  went away shows as not connected), its volume, which plays while it's
  dragged and is kept in `layout.json` when let go, and on the input side
  the microphone's level, measured only while the menu shows and read
  as it's drawn, and the
  noise suppression kind. For a Discord account, the microphone's has
  Fake Mute and the speaker's Fake Deafen (`Event::Fake`), each ticked
  while on: see [voice](../discord/voice.md#fake-mute-and-fake-deafen).
- Go Live's menu lists the screens and the windows with a live picture of
  each in the tab shown (from a stream worker that goes with the tab or the
  menu, `share::glance_tab`: each looked at again every second and a half
  at the most, less often when many or slow, and sent only when it
  changed; before Windows 11, which frames in yellow what's captured, once
  alone), the
  system's own dialog where the portal picks, and the cameras, then the
  Game, Film and Text presets and Try the encoder (see
  [Go Live](../discord/go-live.md)), then the
  stream's mode and its gear, whose compact quality picker
  (`call/popups/quality.rs`, the camera menu's too) shows the resolutions,
  144p to 1080p and the source, as two rows of small buttons and the frame
  rates, 15, 30 and 60, as a third, and the encoding; it fits a short window by
  scrolling, keeping its button in view. It opens once they're listed (on
  a thread of their own); meanwhile Escape, a second click, another popup
  or leaving the call cancels it, and a listing cancelled opens nothing. While live, the same menu
  switches what's shared; where the system's dialog is its only choice
  (the portal picks and no camera is connected), Switch screen or window
  opens the dialog with no menu. A stream that ended while it was open goes
  live anew.
- Two fields in Go Live's window take a title and a note for the stream
  (`call/stream_words.rs`), which Discord's streams don't have. Nothing sends
  them by itself: while live, the stream's menu has "Post title and note in
  chat", which posts them once as one message, the title in bold, in the call's
  own chat, as a notification's reply is sent (`Action::ReplyFromNotification`),
  Secret Guard's look included. Where this account can't write there the line
  says so. They're in memory alone and go as the stream ends; in a window too
  low for them the fields scroll with the choices.
- Show cursor, in the gear, in the live menu and in Settings › Voice &
  video › Screen share, draws the pointer into what's shared, or leaves it
  out; it's on until turned off and remembered with the stream's quality
  (`devices.json`). The capturers follow it: on Windows libwebrtc's
  composer draws the pointer over Windows Graphics Capture's and the
  DirectX capturer's frames, or nothing does; on Wayland the portal's
  cursor mode is embedded, or metadata, which leaves it out. X11's
  capturers never draw it, so there it only ever hides. A
  change while live captures the same screen or window again, the old
  capture going on until the new one gives a picture, so the stream
  doesn't stop; where the portal picks, that would open its dialog again,
  so the change waits for the next stream. A camera has no cursor.
- The soundboard's button opens Suggested Sounds (`Popup::QuickSounds`,
  `soundboard::quick_sounds`), the board's buttons for the sounds
  `soundboard::suggested` picks, with See All opening the soundboard; its
  keybinds open the soundboard itself. A right click on a sound in either
  opens its menu (`sound_menu`, under it, `Call::board_menu`); closing
  the popup closes it. The sounds played lately (`soundboard::echoes`)
  show over the foot of the stage in `call_panel`, pills of the sound,
  its players' faces and its count, with `played_by` as their tooltip and
  under it where the sound is from (`soundboard::origin`).
- The emoji sent in a call (`voice::State::reactions`) rise over their
  sender's tile (`stage::reactions_over`), each drawn by the kit's
  `tile_motion::rise`, which asks for redraws only while it rises; the
  core takes each away once it has risen.
- The soundboard (`call/popups/soundboard.rs`) lists the favourites,
  in a server's call "Top Sounds in {server}" (`voice::TOP_SOUNDS`, on
  the rail a rising line), the call's server's sounds, other servers' and
  the defaults, two to a
  row, each played on a click (its file had as the button is pressed,
  `Event::PlayPressed`), previewed from its speaker under the
  pointer and starred as a favourite; its rail shows one group alone. Its
  search, the expression picker's field ("Find the perfect sound", as
  Discord's), has the keys as it opens, and opens empty. Typing lists, in
  every group, the sounds whose name or emoji's name or short code holds
  what's typed, whatever its case or accents (`voice::search_fold`); a
  group with none goes, from the rail too (each sound's words are folded once,
  while the popup is open: `matching_kept`), and with no match the board
  says `No sounds match "…".` The magnifier at the field's end turns
  into Clear once something's typed. Enter plays the first sound listed,
  the soundboard staying open; Escape empties the search first, then
  closes the soundboard. The arrows go among the sounds
  (`soundboard::step`), the one chosen ringed and kept in sight: Down from
  the search to the first, Up from the first row back to it, Left and Right
  moving the search's caret until one is chosen; Enter then plays that one.
  Typing or another group lets go of it. Only the rows in view, and
  `sync::MARGIN` beyond, are built, here and where Settings chooses an
  entrance sound: `lines` gives each its place, a name's height being
  measured once (`name_height`) until the fonts change. Beside its volume, Upload a Sound, where
  this account may add sounds to a server; a sound's menu has Edit Sound
  where it may change it. Both open the core's `state.call_sound` in
  `server_dialogs/call_sound.rs`. With the soundboard's volume at 0, a
  sound's preview button says "Increase your Soundboard volume setting to
  preview" and plays nothing. While muted, the sounds Soundboard Everywhere
  plays through the microphone (`SoundGroup::through_mic`) are faded and
  don't play, and a line over them says to unmute, as in Suggested Sounds.
- Someone's voice menu (`menus.rs` with the person's choices) has their
  user and stream volumes above its rows, which keep the core's order
  (the person menu's sorts them), and checkboxes for muting them
  for this account, muting their soundboard, and on Discord the server's
  mute and deafen; one's own has mute and deafen. Move to opens the voice
  channels they may be moved to (this account moves by joining). Volumes
  play while dragged and are kept when let go, or as the menu or BACKCORD
  closes meanwhile, as are those muted; so are its other sliders, the input
  menu's and Room mode's reverb (`call::keep_left_slider`). One moved by the
  arrows and never let go of is kept as another moves.
- The dock (`call/dock.rs`), the top of the account's card at the
  sidebar's foot, laid out as Discord Phoenix's: the signal on a 32 px
  tile of its own, the connection's state in green over the channel and
  its server (`Lounge / Friends`, underlined under the pointer), which
  shows the call, its tooltip how the call is secured and the call's
  time (with Themes' Avatar neon, the round avatars on the call's tiles
  glow softly in their own colours, see
  [themes](../themes.md#avatar-neon); with Themes' Neon icons and text,
  the status and every icon of
  the card, of the call's control bar, header and tile buttons, and the
  joined channel's speaker in the list glow softly in their colours,
  see [themes](../themes.md#neon-icons-and-text)); with Flaming buttons,
  Backy, the mascot (`call/backy.rs`, see
  [themes](../themes.md#flaming-buttons)); noise suppression's toggle, which turns back on the kind last
  used, and leave; while sharing, its state with a stop; then a row of
  equal buttons, a step lighter than the card and lighter again while on
  (`controls::dock_button`; with Themes' Flaming buttons dark in pixel-art
  fire, golden while on, see [themes](../themes.md#flaming-buttons)): the camera, Go Live, the received
  quality limit (`call/popups/limit.rs`, lit while one is set): the most
  lines (every resolution the quality pickers send at, 2160p for the
  source's 4K down to 144p) and frames a second (60, 30, 15) taken from the
  call's cameras and the streams watched, kept in `layout.json` as
  `receive_height` and `receive_fps` (`voice::set_receive_limit`).
  Data Saver asks for cameras at 360 lines at most, over it.
  Cameras are asked for (op 15) at the ladder's highest step within it, so
  their senders film smaller; streams come at their streamer's quality and
  are shown no larger and no oftener (`Control::Limit`), every frame
  still decoded; and the soundboard. Then an error, with Dismiss; when the
  call's server has this account timed out, under the error the timeout's
  line as the composer says it (`composer::timed_out_line`): for how much
  longer and until when, since Discord takes a timed-out account out of voice.
  With Call Timer on (Plugins, on unless turned off), the call's time
  shows beside the status too, a `LiveText` read each second
  (`dock::clock`). With VC Panel Settings on (Plugins, off unless turned
  on), the dock shows, under the channel's line, the microphone and then
  the speakers: the device in use, which opens its device menu as the
  account card's arrows do, and its volume's slider, the device menus' own
  (`popups::device::volume_slider`, kept as the drag lets go).
- The dock says why the call's microphone gives nothing, or that noise
  suppression is too much for the computer, or, where that's turned on, that
  the voice sent distorts (`call/microphone_notice.rs`, see
  [Voice](../voice.md#microphone-test)). Unmuting while a server mutes or
  deafens this account says so in the window's notice.
- The dock says once for each Bluetooth headset, as a call that uses its
  microphone is joined, that it then plays everything in call quality
  (`call/headset_notice.rs`), with Another Microphone, which opens the
  microphone's menu, while there's one that isn't such a headset's, and Keep
  It. No sound, no pop-up; the headsets told of are kept by id in
  `layout.json` as `headsets_told`. It goes with the call, or as another
  microphone is chosen.
- Pause Camera, Mic and Stream (`call/pause_all.rs`), a keybind, and a
  button in the dock's row with the Pause Everything Button plug-in: the
  camera and the microphone off and the stream paused as its own button
  pauses it, with no sound of muting or unmuting, off or back
  (`Action::MuteQuietly`). Pressed again, only what it
  changed goes back; what was off before, or was turned on by hand since,
  is left alone, and nothing is remembered past the call. The camera comes
  back without its preview. Deafened since, the microphone stays off.
- Call Summary (`call_summary.rs`), a plug-in off unless turned on, in the
  main window: as a call ends, a card at the top of the account's says its
  length, its line (good, fair with a tenth of the time under good, poor with
  a tenth of it bad, by the call's own grades), the average ping and the
  packets lost as last measured, and how often it dropped and came back; one
  Anti-Disconnect joins again is the same call. It folds away after 12
  seconds. The last 30 are in `layout.json` as `call_summaries`, never in a
  settings backup, listed in the plug-in's settings with Clear the List. It
  has no clock during a call.
- A new audio device (`call/new_device.rs`): over the dock, at the top
  of the account's card, Discord Phoenix's suggestion as a headset or a
  microphone is plugged in while BACKCORD runs: "Switch audio to
  **Arctis 7**?" (input or output alone, "Switch audio input to" and
  "Switch audio output to") with Switch Input + Output, Switch Input and
  Switch Output as fit what came, which choose it as the device menus
  do; "Don't suggest Arctis 7 again", kept in `layout.json` as
  `ignored_devices`; and a cross that puts it away. Several at once
  read "New audio devices detected", a button for each picking the one
  asked about. The core lists the devices as they change
  (`watch_devices`, see [voice](../voice.md#devices-plugged-in)): those
  there at the start, the one already chosen and those not to suggest
  aren't offered; a microphone and speakers on one sound card (Windows'
  adapter, PulseAudio's card) come as one, named by the card on Windows
  and by the words their names share on Linux; an offer whose device is
  unplugged goes. The device menus, once listed, list again. With an order of
  devices in Voice & Video, the best one connected is taken instead, and
  nothing is asked of that kind (see [voice](../voice.md#devices-plugged-in)).
- The connection's details (`call/details.rs`): once the call measures
  its connection, its signal (the
  dock's, and the header's in the call's conversation) shows the last ping
  as its tooltip, and a click on it or the dock's status opens the details
  under it, or above without room: Connection, a graph of the last five
  minutes of pings with its top and middle marked, the average and last
  ping and the packets lost; Privacy, while the call is end-to-end
  encrypted with someone else in it, the voice privacy code in groups of
  five with Copy, then the Stream Privacy Code of this account's stream
  and of each one watched, then Verify People: each other person's verification
  code (45 digits) with Mark as Verified, which `layout.json`'s
  `dave_verified` keeps by their user id with their key, then Verified
  and Unverify, or Key changed and a warning when their key isn't the
  one verified (the person's call menu's Verify End-to-End Encryption
  opens it there), and anyone in the encryption's group who isn't shown in
  the call, or shown and still waited for in a new group; Stream, while this account's screen is live, its
  encoder, codec, size, bitrate sent and aimed for, keyframes asked for and
  packets resent; and how the call is secured. What they show is copied
  out of the call only while they or the tooltip show, again each second.
  Their words and graph are the core's `call_details`.
- While the connection comes back the dock and the line over the stage say
  "Reconnecting voice..." and everyone stays on the stage
  ([Discord's voice](../discord/voice.md)).
- The dock's warning also says when the call's end-to-end encryption stopped,
  is starting again, or has someone in it the call doesn't show
  ([Discord's voice](../discord/voice.md)).
- A DM's call (`call/dm.rs`) shows above its messages, taking more room
  while a tile is large: the stage and controls while in it, else who is
  in it, their avatars and the decorations round them playing, with Join the
  call, or Decline, Accept and Video, which answers with the camera on, while it
  rings. A call
  ringing in a DM that isn't open, or is under Settings, a server's or a
  channel's settings or a tile full screen, shows a card at the window's
  top, over all of them, its
  ring round the caller pulsing once a second (`call::dm::Pulse`, drawn
  anew 30 times a second only while it rings, and standing still where
  moving pictures do), and
  switching calls asks first (Escape cancels, Enter confirms). The ring, and
  the ringback of a call made, outlast speakers that are unplugged and move to
  others chosen meanwhile (`backcord_core::ring`). The DM's
  header starts a call or a video call, its buttons greyed while the call
  can't be joined (Discord offline, another call joining or leaving).
- While the call isn't on screen, the stream watched, this account's
  screen or a camera floats over the window (`call/corner.rs`), at first
  in the top right, its title and stop under the pointer; a click returns
  to the call, a drag moves it anywhere right of the channel list and
  under the header, and its edges and corners resize it, keeping its
  shape. A drag only redraws it (`corner::Carry`): a view is built as it
  begins and as it's let go, not at each of the mouse's moves. Let go over
  a voice channel's Join and who is in it, it moves the least way clear of
  them.
- Pop Out Stream (a watched stream's menu, and someone's voice menu while
  their stream shows) and Pop Out User (their voice menu while their
  camera shows) put that video in a window of its own
  (`call/popout.rs`), as Discord's: a second window of the desktop's,
  first 640 by 360 and at least 256 by 144, moved and resized as any, its
  video fitted on black and made at its size, in the pixels of the display
  it's on (`place_videos`, `App::scale_in`), or at its tile's while that's
  in sight and shows it larger: one size for both. Under the
  pointer it shows the name, Stay on Top, which floats it above other apps'
  windows (`window::set_level`, AlwaysOnTop) and then reads Remove From
  Top, Full screen, and Return to BACKCORD. Full screen, or a double click,
  takes it over the whole screen as the large tile goes, until the button, a
  double click or Escape (`Event::PopoutFull`); what's behind it is the
  desktop, so black is there at once. On Windows the first one out opens
  where the last was left, at its size and on its monitor
  (`video_windows.rs`; [the window](window.md)), and with two monitors Move
  to other monitor takes it to the next, to the same part of it. Over the
  whole screen it's over other apps only while
  it's in front, or with Stay on Top, and Escape is for the one in front. Its close button, Return, the stream ending
  or no longer watched, the camera going off or the call ending close it
  and the video is the call's tile alone again. As many can be out as there
  are videos, each in its own window; popping out one already out brings its
  window to the front. While any is out the corner picture shows
  nothing, and they stay open with the main window closed to the tray.
- Sounds play as the core says (joining, leaving, muting, someone
  streaming), and a DM's call rings while it's incoming.
- Push to talk and the other keybinds (the root `src/keybinds.rs`,
  started by `keybinds.rs`, which runs with Settings closed): the
  keybinds kept in `layout.json` are watched through the
  desktop portal's global shortcuts, X11 or Windows' hooks, beside the
  window. In a call, unmuted, the last key of a push to talk keybind
  (told by its scan code) types nothing into the composer it would go
  to; every other key types as ever, held or not. The call's own
  keybinds (camera, Go Live, the soundboard, the voice channel's chat,
  leaving) run in `keybinds::toggled`, as their buttons do; see
  [keybinds](../keybinds.md). Ctrl+Shift+Alt+V shows the call.

Only what shows takes frames: a tile's video is mapped while its tile is
in view or in the corner, at the size it shows in the window's pixels
(the display's scale, as the window says it as it opens and moves, times
the zoom), as a message's video and the camera's preview in Settings
are; `Video` lays a frame out in those pixels, so one made at its tile's
size is copied one to one. The stage's scroll is taken as no further than its
tiles now reach (none once they fit, or off screen), so tiles still in
sight when people leave keep their frames.

Upscale, ticked in a watched stream's right-click menu (Upscale) or in
someone's voice menu while their camera or stream shows (Upscale Camera,
Upscale Stream), is kept by the video's key (`Call::upscaled`, with
which Upscale it is, `upscale::Kind`) for that one viewing of that video
only, wherever it shows: its tile on the stage, full screen, the call's
corner and its Pop Out window all draw through `stage::frame_in`.

Upscale, AI Upscale and AI Smoothness are chosen once per stream or
camera, so none is left on for videos no one picked it for
(`call::viewing`). Each is for one video, a person's camera (its key
their participant id) or a watched Go Live stream (`stream:` and the
streamer's id), and for that viewing of it: `Call::viewings` keeps what
was shown when it was ticked, the camera's `Feed` or the stream watched
since it opened. At each sync (`call_sync`, `viewing::follow`) a video
whose camera turned off or came back with another feed, whose stream ended,
stopped being watched or is opening again, or every video once the call is
left, has all three forgotten, an open menu's rows unticked, so the next
camera or stream always starts with all three off. Turning one on for a
video changes no other tile. Nothing is saved, so a restart starts with
all off; the Sharpness and AI Strength sliders are kept as preferences.
When a video's options go off, the GPU lets go of what it kept for it at
the next frame drawn (`upscale::gpu::let_go`), its textures once neither
Upscale nor AI Smoothness draws it, its frames once it's not smoothed, a
point in the window (`upscale::gpu::Releaser`) drawing the
`Release` primitive for it while no upscaled video is drawn. While it's upscaled the core makes its frames no
larger than they come (`Feed::grow` off), so the picture is grown from
the frame as it was sent, not from one already stretched. Both menus have
a Sharpness slider over their rows (Nitidezza, 75% unless moved, up to
200%: `upscale::MOST_SHARPNESS`), one for every upscaled video, followed
as it's dragged and kept once let go (`upscale_sharpness`;
`upscale::set_sharpness`). Up to 100% it's how far RCAS sharpens (the
CPU's unsharp mask 1.5 times the detail); past it the GPU adds clarity,
each pixel's detail against its neighbours out to two pixels pushed up
to 2.5 times further at 200%, kept within its nearest ring's range widened
by a quarter so edges stand out without wide halos, and the CPU's mask
goes to three times. It stopped at 100%, RCAS at its most, and the
owner found a 720p video upscaled hardly changed.

On the GPU (`upscale::gpu`) the frame is drawn by a wgpu primitive
through AMD FidelityFX Super Resolution 1.0 (`upscale/fsr.wgsl`): drawn
larger than it comes, it's uploaded as it is, smoothed by a 3 by 3
bilateral pass that takes out a compressed frame's blocks and keeps its
edges (differences within about 7 levels of 255 averaged in; it was 12,
and took skin, hair and grass's fine detail with the blocks), grown to the size drawn by EASU, which follows the local edge, and
sharpened by RCAS as it's drawn, cut round at a glowing tile's corners
and faded with the picture. Drawn at its size or smaller, RCAS alone
sharpens it. The picture covers exactly the pixels the frame would as an
image, upscaled or not: the rectangle the video widget lays out, moved and
scaled with its layer as the renderer moves the image (the stage's
scrolled grid, a tile gliding), its corners on whole pixels as the image's
are (`upscale::gpu::place`, from the bounds `prepare` is given). Earlier
the primitive drew at the rectangle as laid out, so in the scrolled
grid an upscaled picture moved up or down by the scroll against its tile.
Each pass maps pixel centres to pixel centres, so a spot of light grown
twice, by 1.5 or by 2.6 lands within a tenth of a pixel of where bilinear
growing puts it, through Upscale's passes and through AI Upscale's network
(`upscaling_moves_nothing_on_the_picture`; measured 0.03 px at most on the
RTX 4080 SUPER under Direct3D 12). Each source keeps its textures for the size it's drawn at
until it hasn't been drawn for two seconds; uploads and the passes run
once per frame, RCAS at each redraw. On the CPU (`upscale::cpu`) it's cheaper:
sharpened at its own size by an unsharp mask kept within each pixel's 3
by 3 neighbourhood, so it draws no halo, and, drawn larger, grown to the
size drawn, at most 2560 by 1440, by Lanczos 3 kept between each
sample's two nearest so edges don't ring, on the processor's threads in
bands, in the window's BGRA; it's drawn one to one, each frame made once.
The log says once which passes are in use. A source no longer upscaled lets its picture go.

AI Upscale is the menus' other choice, beside each Upscale row (AI
Upscale, AI Upscale Camera, AI Upscale Stream; Upscale IA), off unless
ticked: one of the two at a time, so ticking one takes the other off, in
the open menu too (`person::choose_upscale`). It runs on the GPU only: on
the CPU renderer its row is greyed, with "Requires the graphics card"
under it. On the GPU both menus also have an AI Strength slider (Intensità IA,
100% unless moved; `ai_upscale_strength`; `upscale::ai::set_strength`).
Drawn at its size or smaller, the frame is only sharpened by RCAS, as
Upscale's. Drawn larger, it's deblocked as Upscale's, then doubled by
ArtCNN C4F16 (`upscale::ai`, `upscale/cnn.wgsl`), a convolutional
network of about 12 thousand weights made for real-time video, which
come with the app (`upscale/artcnn_c4f16.bin`, written from ArtCNN's
ONNX model by `scripts/artcnn-weights`). Its seven 3 by 3 convolutions
run as wgpu compute passes over the frame's luma (BT.709), keeping 16
channels a pixel as half floats in two textures in turn (about 30 MB each
for a 720p frame); the colour is the frame's grown bilinearly, its luma
moved to the network's by the AI Strength. The network's picture, twice
the frame's size, is taken to the size drawn by EASU (unless that is
twice the frame's size) and sharpened by RCAS as it's drawn, by the
Sharpness slider. The first time a source's frames come at a size, the
network is timed over a frame of it on a thread of its own, the window
not waiting, its frames going through Upscale's passes for that moment
(waited for in the window, the timing held it up a tenth of a second or
more at each new size, and a camera whose sender changes its size every
few seconds jerked each time); if it takes more than
4 ms (`ai::BUDGET`), or the frame is too large for its textures (more
than 128 MB of channels), frames of that size go through Upscale's
passes, and the log says so. Where the GPU runs no compute passes, the
same. The network's passes are built the first time a frame asks for AI
Upscale, on a thread of their own, never by plain Upscale; until they're
built (under two seconds with Direct3D 12's compiler), its frames go
through Upscale's passes. They're compiled without zeroing their
workgroup memory, which each pass fills whole before reading it.

The GPU's errors in these passes are caught (`upscale::gpu::caught`),
not left to the device's handler: one with AI Upscale's network leaves
that network out from then on, FSR's passes drawing instead; another
validation error stops Upscale on the GPU for the run
(`upscale::gpu::failed`), and video is drawn as it is without it. Out of
memory (or the GPU's own error) lets go of every source's textures and
pauses Upscale 2 s (4, 8... up to 64 s after more), video drawn without it
meanwhile; it used to stop Upscale, or AI Upscale, for the run. The log
says which, with the error. Without it means as it comes, also while the
passes are first compiled: the CPU's Upscale never stands in on the GPU
(`video::upscaled_on_cpu`), its picture being BGRA, which showed the video
with its red and blue swapped. A source drawn at a new size lets go of its
textures at the window's last one (`upscale::gpu::stays`), keeping
those another window drew in the last 250 ms or this frame drew: a tile
zoomed or resized frame by frame used to keep a set per size it passed
through for 250 ms, with AI Upscale a network each, up to ~180 MB, some
fifteen at once, until the GPU ran out of memory.

AI Smoothness (Fluidità IA) is a third choice beside them in the same
menus (AI Smoothness, AI Smoothness Camera, AI Smoothness Stream), off
unless ticked, and with either Upscale or alone: kept by the video's key
for that viewing of it, as Upscale (`Call::smoothed`;
`person::choose_smooth`). It runs on the
GPU only (greyed on the CPU renderer, "Requires the graphics card"). It
makes pictures between a camera's or stream's frames so a source filmed
at any rate (5, 15, 24, 25, 30, 50, 55, 60 a second...) moves at 60
pictures a second, always, on any screen of 60 Hz or more: RIFE v4.6 (`smooth::rife`, about 5.3 million
weights in `smooth/rife_v4_6.bin`, written by `scripts/rife-weights`
from rife-ncnn-vulkan's model; MIT, see THIRD_PARTY.md), its four flow
blocks run as wgpu compute passes (`smooth/rife.wgsl`, `smooth::gpu`),
no ONNX runtime. From 1280 pixels across each block works at half the
model's scale, from 1600 at a quarter, as RIFE's own players do for large
frames (`rife::scale_for`); any size is padded with its edge pixels to
what the blocks need at that scale and the picture cut back to the frame
(`rife::padded`): 1366×768, 720×1280 upright, 1179×661 as a tile cuts it.

Each smoothed source is paced by its frames' times (`smooth::Pacer`). A
camera's frames are stamped by their RTP time (`picture::Stamp`, set by
the decoding thread with `Feed::stamp_next`), and a watched stream's by
theirs too: the stream's worker writes each picture's RTP time, past
wrapping, in microseconds, with the frame (`frames::filmed`,
`Writer::write_filmed`; a threaded decoder's pictures each take the
oldest time waiting, `stream_worker::Film`), and the window puts it on a
line of its own clock drawn by the earliest any frame came
(`video::filmed_by`), coming forward every 10 s by half the least any
came after it, so a source whose clock runs slower isn't shown later and
later; a jump in the source's clock (back, or more than a second) starts
it over. A stamped frame is where its stamp says, so frames the source
never sent (a game streamed at "60" that makes 40) leave their gap, and
the pictures across it move as the film did. Frames with no stamp (this
account's own screen) are evened out on a steady clock of their own: each
a usual gap after the one before, pulled a sixteenth of the way to when
it came, the gap following slowly; one more than a gap and a half late, or
two early, is taken as it came.

Each frame shows at its clock time plus a delay. What frames need is the
latest any came, over the last minute (`smooth::REMEMBERED`), after the
frame before it by the clock, with 3 ms and a quarter of the usual gap, so
the next frame is there before the pictures towards it start; a minute, so
a network that stalls every half a minute finds the delay still there. It
was ten seconds: a camera whose frames came up to 350 ms late every 20 to
30 s had the delay come down between, and each next stall held the video
10 to 22 times in ten seconds (`starved` in the log). The delay moves
towards that evenly, never by a jump: up by a tenth of the time going by
(the video plays a tenth slower meanwhile), down by a two-hundredth
(`smooth::FALL`; at a fiftieth it went from 219 to 18 ms in twenty seconds,
and the next stall held the video). How late frames came is kept when a
frame shows at once (a camera turned, its decoder starting over), so the
frames after start at the delay the network needed; it was cleared, and
a camera turned started at 30 ms, its next stall holding the video 1.7 s. While no
later frame has come the newest is held, the delay growing by the time
held, and the video goes on from it: it used to rise at once to what a
late frame needed, so the video stepped back by as much, and frames held
back by the network then let go together were shown at once, a jump. It's
the latency added (the log says it once per source and every ten seconds);
sound isn't delayed. Up to fourteen frames are held (`smooth::HELD`), as
many as a fifth of a second's delay spans at 60 a second. On the GPU a
source keeps the frames still to show and one or two more, fifteen at most: a
frame shown past gives its texture to the next that comes, and textures
none took for two seconds go (`smooth::gpu::Source::settle`,
`a_source_keeps_only_the_frames_still_to_show`). At 1080p each takes 8 MB
of the card's memory, and as much of the process's on NVIDIA's driver: a
camera at 30 frames a second, each up to 25 ms late, keeps three (24 MB, by
the process's memory on Mesa's software Vulkan), where fifteen were kept
whatever the delay (119 MB).

While a source is smoothed and a later frame's time is still to come, it's
drawn at every frame of the screen (its picture alone, without the rest of
the window, paced by the swap chain's vsync), and each draw is taken for the screen's frame
it's nearest (`smooth::Cadence`: a clock at the screen's rate that follows
the draws by a sixteenth of how far off each is). While it's smoothed it's drawn at every frame of the screen whether or
not a frame is still to come (`smooth::paced`), so each tick shows.
Pictures tick on a
steady clock of exactly 60 a second (`smooth::MOST_RATE`, frames that
came and pictures made together, so the GPU isn't worked hard for little
to see), on any screen of 60 Hz or more (60, 75, 120, 144, 165, 240): a
draw shows the picture of the last tick by its frame's time, between
the frames around it at whatever fraction of the gap it falls (within 2%
of a frame, the frame). On a screen that isn't a multiple of 60 a
picture stays two or three of its frames, but each picture is the same
1/60 s on in the film, and an unevenly arriving frame moves nothing: fed
frames 25 to 40 ms late and drawn up to 2 ms off the screen's frames, the
time shown steps by 16.67 ms at 60, 75, 144 and 165 Hz with a spread of
0.1 to 0.3 ms (`frames_come_unevenly_and_the_pictures_move_evenly`).
It was a picture every whole number of the screen's frames (48 a second
at 144 Hz, 55 at 165 Hz). Never fewer than 60 (`smooth::picture_rate`):
it used to drop to 30 or 20 while the pictures of every smoothed source
would cost more than three quarters of each second; now the network
works coarser instead (below). Each picture is made once,
however many times it's drawn, and shows the same at each draw though a
frame came or the delay eased between them (`Cadence` gives each draw
of it the same time, and what that time showed is kept). The usual gap is
the middle of the last gaps each taken with the next, so frames that come
in bursts (two close together, then none for two gaps) are paced by the
gap they average, a frame early by up to two gaps keeping its place on
the clock. A frame more
than 600 ms after the last (`smooth::LONGEST_GAP`: a source at 2 a
second is still smoothed), out of order, of a new shape (a phone turned), first from a
camera's new decoder (a keyframe after a loss) or where a stream's clock
started over shows at once, nothing made before it, and is held on the
ticks until the next frame: the 60 a second goes on. Frames lost or late
short of that are smoothed across, the newest held while none comes. A
new size of the same shape, within 2% (`smooth::same_shape`: a sender
filming smaller or larger as its network allows, as Discord's cameras do
from 416×234 to 1280×720 within seconds), is smoothed across too: the
frames kept are made over at the new size on the GPU, bilinear
(`smooth::gpu::RESIZE`), and the pictures go on between the frame before
and the one at the new size; it used to start over at each, a frame held
and the next shown at once. Sources
at 55 or 60 a second (or more) are made over onto the 60 a second's
ticks too, pictures between their frames where a tick falls between
them; they used to show as they came, 55 a second at 55. While a video
is smoothed a camera's frames are made as they come, and a stream's up
to a large screen's size (`stage::zoomed_bounds`), whatever its tile's
size: they used to be made at the tile's, so a tile moved or resized
started the pictures over at every new size, and a stream in a tile of
1180×662 was smoothed at the network's full scale. Each picture's two warped frames are compared: far apart on
average (more than 0.1 a channel: a cut; `smooth::gpu::MOST_ERROR`) or
moved far (more than an eighth of the width on average), the nearer real
frame shows instead. Every ten seconds the log says how each smoothed
source showed (`AI Smoothness: how the video showed`): pictures and
frames a second, the draws' mean gap and its spread, the delay, draws
with no later frame come yet (`starved`), frames shown at once, and how
many pictures a second it ticks at (`pictures`), and the ticks drawn
(`output_fps`, 60). While a video is smoothed, the frame rate its tile
shows (as the stats' "672×378 · 17 FPS · H264") counts the ticks of the
pictures' clock drawn in the last second: the frames that came and the
pictures shown besides, "60 FPS (17 + 43 AI)", 60 steady on any screen
(`a_smoothed_tile_says_sixty_a_second`) (`smooth::rates`; "IA" in
Italian), a tick on which a frame is held (the passes still being built,
a frame late, a cut) counted as one of the pictures. A source at 60 a
second says "60 FPS". A source over a network that stalls now and then, or streamed at "60" and
sending 35 to 45, stamped by its clock, steps 1/60 s at every tick on a
screen of 144 or 160 Hz with a few draws missed, held only while the first
stall outlasts the delay (`bad_networks_and_uneven_sources_move_evenly`). Tests drive sources at 5 to 60 a second, at
1366×768, 720×1280, 2560×1440 and 3840×2160, on screens of 60, 144 and
165 Hz, stamped or as they came, jittery, in bursts, with frames lost, a
second's pause, sizes changing, decoders starting over: 60 ticks each
second within half a picture and the tile saying 60 at every draw
(`every_source_shows_sixty_a_second`,
`late_bursty_lost_and_new_frames_keep_sixty_a_second`). The
window's own lines (`backcord_iced`, `backcord_iced_kit`) reach the log
too, Upscale's and AI Smoothness's among them; the log used to keep only
the core's and Discord's, so none of theirs was ever written.

The frames go up to the GPU once each, fifteen at most kept by source, each as it's
drawn whether or not the picture shown changed (`Smoother::hold`): one
that came while the same picture showed used to stay off the GPU, and the
picture between it and the frame before showed the newest frame instead,
the video jumping ahead and back. A frame asked for that isn't held
leaves the last picture in place (the held one of a picture's two where
one is); it used to show the newest frame, up to the delay ahead. The
picture or frame shown is copied into the source's texture, then drawn as
Upscale's are (deblocked and grown with Upscale, through AI Upscale's
network with AI Upscale), or with neither drawn as it is: smoothed at
the frames' size, upscaled after. The first time frames come at a size
the network is timed at its scale (`smooth::gpu::marginal`, which AI Upscale's timing
uses too): five pictures in one submission against one, each the least of
four, the difference over four. It's timed on a thread of its own, the
window never waiting (`smooth::gpu::Scales::time`): waited for in the
window, it held the window up a tenth of a second or more at each new size
and every 30 s while a size was over its budget, and the video jerked.
Until it's timed, frames of that size are made at their own scale, or
twice as coarse where a size no larger was over the budget there. Timed whole in the window, a submission
waited for also waits for the window's own work and the screen's next
frame: a 3.5 ms picture came out at 19 to 20 ms at 160 Hz, every size was
refused, and AI Smoothness never made a picture (the owner's log of 16
December 2026). Past 6 ms (`smooth::gpu::BUDGET`; with several
sources smoothed, less, so all of them take at most three quarters of
each second; never more than half of one of the screen's frames,
`smooth::gpu::budget_on`, 3.1 ms at 160 Hz), or past 256 MB of the GPU's
memory (`MOST_BYTES`), the network works twice as coarse, then four
times..., up to a sixteenth of the model's scale
(`smooth::gpu::choose_scale`, `rife::MOST_SCALE`), the first within;
at the coarsest it's used whatever it costs. A size is never refused:
the owner's log of 16 December 2026 had streams at 1178×662 and 1180×662
timed at 6.5 to 6.6 ms at the network's full scale, shown unsmoothed and
timed again every 30 s, still over (the tile said the stream's own
rate); 1179×661 costs 6.3 ms at full scale and 3.1 ms at half. A size
made coarser than its own is timed at its own again 30 s later, twice as
long after each time it's still over, whatever smaller sizes cost there
(`smooth::gpu::known_cost`): it used to take a smaller size's cost over
the budget, never time again, and stay coarse until restart. A size
no larger than one timed within the budget at a scale isn't timed there
again, nor one no smaller than one timed over it, which costs no less:
a camera filming larger and smaller as its network allows came at
720×1280, 696×1240, 606×1080 and 626×1114 within a minute in full
screen, each timed on the GPU beside the window's frames, a jerk each.
The half frame: a picture is made on the same GPU queue as the window's
frame, before it; at 5.8 ms a picture on a 160 Hz screen (6.25 ms a
frame) the window's frame missed the screen's and the video jerked, in
full screen most, where cameras come largest (the owner's log of 19
December 2026). The log says each size's scale and cost. Its passes are built the
first time a source is smoothed, on a thread of their own, the nearer
frame showing on each tick meanwhile; a minute after the last smoothed
source went their weights go, about 21 MB, and are made again on that
thread as the next one comes, the compiled passes kept; an error the GPU reports in them,
or passes that couldn't be built, lets them go with every source's
frames and builds them again 2 s later (4, 8... up to 64 s after more
errors), the log saying why; it used to stop AI Smoothness for the run.
Only a GPU that can't run the passes at all leaves video unsmoothed. On
the RTX 4080 SUPER under Direct3D 12 a picture costs (its own scale; at
an eighth; at a sixteenth): 1280×720 3.1 ms, 1366×768 3.4 ms, 720×1280
3.2 ms, 1920×1080 2.9 ms, 2560×1440 3.3 ms (2.6, 2.4), 3840×2160 5.4 ms
with 199 MB (3.2 ms, 2.7 ms), well within 60 a second (`smooth_cost`,
`the_gpu_smooths_every_size_and_comes_back_after_an_error`).

## Clips

Clips, as Discord's, keep the last seconds of a stream and save them on
the computer (`clips.rs`; recording is the core's, see [Go
Live](../discord/go-live.md#clips)). Settings → Clips (`settings/pages/clips.rs`)
has the capture mode, as Discord's redesigned page: Clips Off (the
default, as keeping the stream takes memory), Manual (the keybind) and
Auto & Manual (`ClipsPrefs::auto`, which also saves the call's lively
moments, below); under Capture Settings, Clip Length (30 Seconds, 1 Minute or 2 Minutes); Discord's Clip
Resolution (Source, 480p, 720p, 1080p, 1440p), Clip Frame Rate (Source, 15,
30 or 60 FPS) and Clip Quality (a slider from 25% to 100% of the stream's
bitrate), all the stream's own (Source, 100%) unless chosen, with a note
that a clip is never sharper or smoother than its stream; the Storage Location
(`BACKCORD Clips` in the videos folder unless Edit Location picks another);
Allow my voice to be recorded in Clips, which is Discord's own setting
(`clips.allow_voice_recording` of the account's settings, kept by Discord and
read back into `State::clips_voice_allowed`; `Action::ClipsVoice`); the
Clipping Keybind and the Screenshot Keybind (an action of Keybinds, with no
keys until set); Enable Reminders; and the Clips Gallery, the MP4 files and
PNG screenshots in the folder, newest first, each with Share Clip (or Share
Screenshot), Edit Clip, Show in folder (the file selected in its folder:
Explorer's `/select`, the desktop's `FileManager1.ShowItems`, or only the
folder where neither answers) and Delete, which asks
first on the clip's own row. Kept in `layout.json`
under `clips`.

While clipping is on and a stream is shared or watched, the dock has Save
Clip, its keybind in its tooltip; it and the keybind save the stream
watched last, else this account's own, named for the time
(`Clip 2026-12-02 21-04-05.mp4`). Under the call's controls, Saving clip
shows, then the clip saved with Share Clip, which stages the file in the
open channel's composer as Discord's Share Clip attaches it, or Unable to
save clip and why (Stream to Start Clipping with no stream). A clip holds
the stream's picture and sound, and, when Allow my voice is on, this
account's own voice as a second audio track (Speaker); never the other
voices in the call.

While this account is live, the flag among the call's controls, with how many
were marked, and the Mark a Moment keybind (no keys until set) mark the moment
(`call/moments.rs`): when it was and how far into the stream, and with
clipping on a clip of this account's own stream (`Command::ClipOwn`). Marked
Moments on the Clips page lists the last 100, with Show clip in folder while
the clip is there and Remove, which leaves the clip. They're in `layout.json`
as `stream_moments`, never in a settings backup.

A stream you watch can be frozen on the picture it shows, here alone and with
its sound going on, to read something: Freeze Picture on its tile (or, over the
whole window, in the call's bar) and in its menu. Back to Live takes LIVE's
place on the tile meanwhile, one click away. The stream's worker holds it
(`Command::Freeze`, `Control::Freeze`, `playout.rs`): it keeps the whole picture
decoded, makes it again only when its tile or its zoom asks for another size,
and goes on decoding what comes without making it, so going back is at once.
`voice::Watching::frozen` says so; a stream asked for again (Discord moved it,
the gateway came back) shows live. Neither Discord nor the streamer is told.

Save Screenshot on the same tile, bar and menu (`clips::still`,
`Command::Still`) saves what that stream shows, the frozen picture while it's
frozen, at the stream's own size, from the picture already decoded: it needs no
clipping. It goes in `BACKCORD Screenshots` in the Pictures folder with clipping
off; with it on, among the clips, unless Screenshots in the Pictures Folder
(Settings → Clips, `ClipsPrefs::pictures`, off) is on. The Save Screenshot
keybind, whenever screenshots go in the Pictures folder, saves the stream shown
large, else the first watched; otherwise it does as the dock's button, below.

Save Screenshot, beside Save Clip in the dock (its keybind in its tooltip),
does the same for one picture: a PNG named `Screenshot ....png` in the clips'
folder, with the same notes (Saving screenshot, Screenshot saved with Share
Screenshot, Unable to save screenshot). It goes the clip's way
(`voice::Command::Clip` with a `.png` path), so it needs clipping on, and
takes the stream's newest picture, decoded from the frames kept since the
last keyframe.

Edit Clip (`settings/pages/clip_editor.rs`) opens a clip of the gallery
in place of the page's list, as Discord's editor does, with a picture of
the clip at its start as the edit makes it. Crop Start and Crop End (the
trim) are sliders in tenths of a second; Audio has a switch for each audio
track the file holds (Stream Audio, Speaker); Customize has the crop
(Original, 16:9, 9:16, around the middle), Add text (its text, Color, Size,
Stroke width, Stroke color, and where it lies) and Add image (a PNG, JPEG
or WebP of at most 10 MB, with its size and place). Export saves a new file
beside the clip, named `... (edited).mp4`, on a thread of its own, and then
offers Share Clip. What the editor can't do, and why, is in [Go
Live](../discord/go-live.md#clips): no drag on the picture or timeline, no
image shadow, no soundboard track, and overlays last the whole clip.

## Game overlay

Discord's overlay draws inside the game, injected into it. BACKCORD has
no injection: its overlay (`overlay.rs`) is a window of its own, as
Discord's newer overlay out of the game is, transparent and undecorated,
above every other, out of the taskbar and, on Windows, out of screen
captures, that the pointer goes through while it's locked. Only its
pills, avatars and notifications show; the rest of it is see-through, on
the GPU too ([the window](window.md#building-and-running)); on the CPU, what
Windows keeps behind it is hidden again every second. What's asked
of its window waits until iced has made it, as iced drops what's asked of
a window not there yet. It shows over games in a window or borderless full
screen, not over exclusive full screen, which hides every other window; on
Wayland the compositor may not keep it above or let the pointer through.

On Windows (`src/overlay_window.rs`) it's also out of Alt+Tab and never
activated by a click (`WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`, kept when
winit sets its styles again), and since a game in front may be a topmost
window too, it's raised above the others again every second and as soon as
another app comes to the front (`EVENT_SYSTEM_FOREGROUND`), when it also
moves to its corner of that app's monitor, unless that's the desktop or
the taskbar. While Windows says a game holds the screen in exclusive full
screen (`QUNS_RUNNING_D3D_FULL_SCREEN`, as Discord checks) it isn't
raised, which could throw the game out of it, and Game Overlay then says,
as Discord does: You must run this game in borderless windowed mode to use
the Overlay.

Settings → Game Overlay (`settings/pages/overlay.rs`) has Enable Overlay,
off unless turned on; with it on, the voice widget's Avatar Size (Large or
Small), Display Names (Always, Only While Speaking, Never) and Display
Users (Always, Only While Speaking), its corner of the screen, its
opacity, and Show text chat notifications. Kept under `overlay`. A message's
notification shows there only where the desktop's would: Focus Mode, Stream
Proof's Hold Back Notifications, Quiet Hours, No DM While Streaming and App
Lock hold it back too, and it comes translated as the desktop's. One of
Questify's shows only with its notification on, not with its sound alone.
Per-game settings can show the overlay or take it away while a game runs,
whatever Enable Overlay says; hidden by Toggle Overlay before, it comes back
hidden, unless the game's rule turned to showing it or Enable Overlay was
turned off meanwhile.

With it on, the overlay opens as a call starts and closes as it ends. It
lists who is in the call, a ring round whoever speaks (read as it's drawn;
with Only While Speaking the window is laid out again as they start and stop,
`overlay/lit.rs`, and the view built only at someone's first word), mute and deafen
marks, and new messages' notifications for eight seconds, three at most.
Toggle Overlay hides it and shows it again; Toggle Overlay Lock lets the
pointer onto it (Overlay unlocked, with Lock, and a drag moves it) and
back through it. Its window gets a theme named `BACKCORD Overlay`, which
gives it a transparent ground (`App::window_style`). Opening it may take
the focus; BACKCORD's window gets it back if it had it.

## Activities

An Activity going on in a Discord voice channel shows under the channel in
the sidebar, by its icon and name once Discord has given them (An Activity
until then), how many are in it and the faces of the first four of them
BACKCORD knows (from who is in the channel, else the open conversation's
member list), with Join Activity, which joins the channel and opens the
Activity in a window of its own where the desktop has a web view (Windows),
and elsewhere opens the channel in Discord in the browser. Over the faces, as Discord's popout,
"Participants - N", their names and "Up to N participants" where Discord
gave the application's limit (`activities.rs`). Where this account may
invite, the invite button beside it opens the invite dialog as "Invite
friends to" the Activity (see [dialogs](dialogs.md)). Where it can't use
the Activity, Join says why in the notice instead, in Discord's words. One
that didn't start says so in the Activities menu while that's open, else in
the notice.

Where the desktop has a web view, a Discord call's dock has an Activities
button (`call/activities.rs`): those Discord offers in the channel, with a
search, a click starting one there or joining the one going on. Its page
runs in the root crate's `activity_window.rs`, one at a time, and speaks
with BACKCORD through `backcord_core::activity_host`. See [Discord's voice](../discord/voice.md#activities).

A message that tells of an Activity started in its conversation shows its
card (`message/activity.rs`), as Discord's: the Activity's icon and name,
who is playing ("Anna is playing", "Anna & 3 others") with their faces and
the same popout over them, and Join Activity; once nobody is in it, "This
activity has ended".

## Keep Awake in Calls

A plugin card under Voice and calls, on unless turned off
(`sysplus_awake.rs`). While the account is in a voice call, where it also
watches and sends streams, the desktop is asked to keep the system from
sleeping while idle and, unless its gear's "Also keep the display on" is
off, the display on; it lets go as the call ends. The root crate's
`sysplus_awake.rs` holds the request on a thread of its own: on Windows
`SetThreadExecutionState`, on Linux logind's `sleep:idle` inhibitor and
`org.freedesktop.ScreenSaver.Inhibit` over D-Bus, with `systemd-inhibit`
where logind doesn't answer.

## The sound_extras plug-ins

- Stream Crop (Plugins, off unless on): a watched stream's tile shows the
  middle of the picture at the shape chosen (4:3, 16:10, 16:9, 21:9, 1:1 or
  the tile's own), the rest cut (`video::Video::crop`, asked by
  `sound_extras::crop`); cameras too where its dialog says. The wheel zooms and
  the drag moves the picture within the part shown.
- Camera Image: exposure and saturation are tables applied to each camera
  picture's planes before it's shown and sent
  (`backcord_core::camera_image::adjusting`, wrapped round the sink in
  `Camera::open_at`); at rest a picture passes through with no copy. Its crop
  takes a part of the picture, up to three times larger, and libyuv scales it
  back to the picture's size, so the size sent never changes. Each camera keeps
  its own five numbers (`mq7_text`'s `camera:` and the camera's id, which
  Settings Backup leaves on this PC); the dialog's sliders are for the camera
  that films (`camera::filming`), by its name, and Reset is for it alone. A
  camera with none has the `exposure` and `saturation` kept before each had its
  own, which the sliders still write while no camera is known.
- Taskbar Call Buttons: on Windows, Mute, Deafen, Camera and Disconnect
  under the taskbar's preview while in a call (`src/taskbar_call_buttons.rs`,
  told by `sound_extras::thumbar` through `Desktop::thumbar`); a click comes back
  as `Heard::Thumbar`.
- Place Sounds and Trophies are in `sound_extras.rs` too: a notification plays the
  sound of the first word its message says that has one, whole and in any
  case (`sound_extras::play_word`), else the one kept for its author
  (`backcord_core::last_notified`), else its channel's, else its server's;
  trophies count in `mq7_text`. The words are written in Place Sounds'
  dialog, 100 at most, and kept in `word_sounds_secret`, which its name has
  sealed: they stay out of packs and backups, and under App Lock, which hides
  what messages say, the usual sound plays. A person's Join
  Sound is kept there too, as `sound:join:<user>`: a file, or one of
  BACKCORD's sounds (`=mention`). `sound_extras::joined` follows who's in the
  call while someone has one, and it plays in place of the usual join sound,
  at its volume and only where that one would play.

## The web_extras plug-ins

All four are off unless turned on; `settings::web_extras_page::apply` hands
the core their switches at the start and after each change.

- Hide My Eyes: `backcord_core::hide_eyes::hiding`, wrapped round the
  sink in `Camera::open_at`, looks for faces in every picture it sends with
  pico's built-in `facefinder` cascade on a grey copy at most 320 pixels
  wide, and fills a band over each face's eyes with squares of noise. A
  look takes a third of a processor at most: on a slow one, pictures that
  come before the next look are left out rather than sent unsearched. Each
  face is followed on its own: one missed is looked for closer where it was,
  and its band grows for three pictures; not found by then, the whole
  picture is the mark until it's found again, or for three seconds, when it
  has left. One found in fewer than three pictures in a row may be no face:
  it's covered at once and its band stays those three seconds, but losing it
  brings no mark while another face is in view. With no face at all it's the mark too: BACKCORD's own or the
  picture chosen, which is read from its file as a
  camera first shows it and kept at the camera's size alone. Off, a picture passes through
  with no copy. A stream worker sharing a camera hears it through
  `BACKCORD_MR2_EYES` as it starts, and each change at once
  (`Control::Eyes`).
- Share to a Browser: `backcord_core::browser_share`. The window sets the
  configuration (port, the link's key, an optional password, pictures a
  second); a stream worker started for a share gets it as
  `BACKCORD_MR2_WEB` and serves `http://<address>:<port>/s/<key>`: a page,
  and the picture as Motion JPEG to at most three watchers, HTTP Basic
  for the password. A request's head has five seconds in all to come, so
  slow ones can't hold every place. An address that sent ten wrong
  passwords in a minute gets 429 until the minute is over, for a right one
  too. `Sink::frame` makes a copy at most 1280×720 only
  while someone watches and a picture is due; a thread of its own makes
  the JPEG, and the server stops with the share. Chat windows leave it off.
- YouTube Ad Block: `backcord_core::youtube_ad_block`. Both web views (a
  card's video in `src/web_video.rs`, Activities such as Watch Together
  in `src/activity_window.rs`) add its frame script, which acts only in
  YouTube's frames: ad fields pruned from the player's JSON, ad requests
  answered empty, ad overlays hidden, an ad that plays muted and skipped.
  When the player can't play the video it tells the card's page, whose
  script (`page_script`, added by `WebVideo::frame_page`) moves the frame
  to an Invidious instance, else opens the video's page in the browser.
- Page Preview: `web_extras.rs` puts a Preview Page button under a message's web
  links and HTML files; the page is fetched with `plugin_fetch` (HTTPS, no
  cookies, only from the internet, 1 MB at most) and read by `backcord_core::page_preview` as text
  alone: title, site, description, first paragraphs and the picture,
  never running anything of it. With Show pages beside the chat, in its
  settings (off at first), the button and Preview Page in the link's menu
  open the page in a panel in the thread's place and at its width
  (`web_extras::beside_view`), with up to 40 paragraphs. It lies over a
  search or a thread already open; Escape or its X closes it, and it goes
  with its room, or as a search or a thread opens (`web_extras::settle`).
