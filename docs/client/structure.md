# How the client is built

## How it's built

The client is two crates. `crates/backcord-iced-kit` knows nothing of the
core or the app: the theme's struct, styles, fonts, icons and the
widgets (see [the kit](kit.md)). `crates/backcord-iced` is the app: what
knows the core, and every screen.

The app is one `App` (`app/mod.rs`) and one `Message` type. `App` holds
the shell (the window, the tray, the desktop's parts: `shell::Shell`),
what lives only as long as the window (`app::Window`), a struct for each
of the window's main areas, a `Slot` for each screen the core opens, and
what every update works through: the core (`Client`), what
`layout.json` keeps, the themes and the theme shown, and the requests
made of the root. Those are plain fields of `App`, which `ctx::cx!`
borrows apart from the rest, so a screen's slot and the `Cx` its update
takes are held at once. A message goes through `App::update`:
`handle_message` hands it to its area or screen by one arm each, then
`App::settle` does what the update asked (closes, preferences, the
focus) and syncs if anything changed (see Screens). The view is
built again from the top after each message (`app/view.rs`): the window's
layers stacked, each area and screen drawn from its own state and a
`ctx::Ctx`, which `App::ctx` makes once per view.

iced builds the whole view again after every message and lays it out, so
what costs is kept out of the view:

- The backend's events come on its receiver, batched, as messages
  (`app::batches`); nothing polls. The first after a quiet while comes at
  once; what follows goes together every 32 ms, as each message builds the
  whole window again, and so do the pictures the fitter made
  (`Message::Fitted`). Snapshots that say no more than what friends are up
  to, or who came and went in voice channels this account isn't in, gather
  for 150 ms, or until anything else comes (`app/unhurried.rs`), and so do
  the member list's rows while it's closed; with the window behind others, minimized
  or out of sight they gather for 500 ms, or until it's in front again. While something in the window moves
  (`perf::moving`), a batch is taken in for about 2 ms at a time and the
  rest after a frame (`App::take_left`), in order. Each batch says which backend it's from
  (`backend_generation`), and `App::take_in` drops one from a backend since
  replaced and, once the account is switched or signed out, everything the
  old one still answers but why it ended and the logins kept: its email,
  payment methods or people never show in the next account's window. Fonts the shaper wants, the control file and
  the window's size as it opens and is resized come as subscriptions.
- After each batch of the backend's events, `sync.rs` takes in only what
  changed, by what the core gives to tell: the core counts changes to its
  rooms and servers (`list_changes`), to the people lists (friends,
  requests, those blocked, pinned DMs: `people_changes`, or
  `people_set_changes` without what friends are up to) and to the
  profile editor (`profile_editor_changes`), and shares messages and the
  profiles shown by `Arc`, so what's made of them is kept while those
  stay the same. When only rooms or servers changed, the rail and the
  sidebar are each made again only if something they show did
  (`lists_seen.rs`, which compares the `Arc`s in scope and the unread
  rooms' marks, and for the Favorites their names, order and folds and
  their forums' unread posts; only DMs with Last Online or Streaks on are
  made each time), and what the title, the tray and the taskbar count over
  every room is counted once per change (`ListsSeen::totals`).
- Lists are virtualized by hand: `widgets::Rows` holds only the rows near
  its viewport, each keyed by its id, so its widget state follows it as
  rows come and go. A message's text is laid out once, when it comes, and
  kept with its row. The scroll reports of the timeline, the thread beside,
  the sidebar and the member list
  go on only when they matter (`widgets::Settle`): a step well inside the
  rows built beyond the edges, an end reached or left, a new size, and the
  last a moment after the list stops (and, under a server's banner, each
  that fades it); a scrolling list reports on every
  frame it moves, and each report builds the view again. So does each row
  that passes under a still pointer, by saying it's pointed at: that waits
  until the list has been still for 100 ms, or a press, and a row that only
  passed says nothing. The member list keeps the
  look of each member who didn't change as the roster changes. The
  sidebar's list comes back where it was left in each place (a server, the
  DMs, the Favorites), as Discord's does, at its top in one not seen yet,
  and builds its rows for
  an offset no further than its end, as the scrollable shows it: an offset
  kept from a longer list would otherwise build only rows out of view.
- Pictures are the core's own buffers in tiny-skia's format, premultiplied
  BGRA (`pictures.rs`, `chat::set_pixel_buffers`), handed to iced without a
  copy. Pixels the window decodes itself (straight RGBA) go through
  `paint::straight_handle`, or the CPU draws them with red and blue swapped.
  Copies at other sizes are made once and go when the core lets go of
  the picture (`Converted`). A copy for a box of another shape (`paint::fitted`)
  either covers the box, cut about its middle (avatars, banners), or fits
  inside it keeping its shape, see-through around it, as a tall custom
  emoji or role icon does in its square.
- Moving pictures (`animated::Animated`) advance inside their widget on the
  window's redraws, all on one clock, so a frame costs no message and no
  rebuild of the view; with the GPU, one that nothing but pictures asked for
  updates and draws no widget either (`swaps.rs`, see
  [the toolkit](toolkit.md)). Their players (`animated::Players`) are one for each
  picture and size however many places show it, start on the first redraw
  that finds the picture in view, and rest after each view that no longer
  shows it, to go on from their frame if it's back within 30 seconds. However
  many play, they ask for no redraw before the screen's next frame
  (`Players::paced`), and all show every frame while the threads that
  decode keep up (`pictures/budget.rs`); the window's are `Pictures::players`, and the emoji picker's
  tab holds its own, so they go with the tab before the heap is given
  back. A piece of text plays the custom emoji over its spans through the
  kit's `piece::Moving`, which `Animated` implements. One rule says
  whether they play, wherever they show (`when_animated::everywhere`, asked
  through `pictures::plays`): always, unless Messages' Animate says
  otherwise, Reduce motion is on or the window is minimized; held
  still, each shows its first frame. Only a server's icon in the rail waits
  for the pointer. `App::pictures_shown` asks for the moving version of
  each still it names (`looks::moving_face`), so a new place that shows an
  avatar (`Ctx::avatar`, `Ctx::face`) needs nothing more to play it. What's
  out of view, or under a screen over the whole window (`Players::cover`),
  asks for no frame. Each picture began when it happened to, so left alone a
  few of them fall due at every frame of the screen, and each redraws the
  whole window: they're brought onto one beat instead (`animated::beat`),
  each frame moved by a sixteenth of its time at the most, so those as fast
  as each other share their redraws. A budget covers them all
  (`pictures/budget.rs`), looked at once a second: 16 MiB of kept frames and
  half a second of decoding a second. Past it the small ones (up to 96
  pixels a side) all show one frame in two, three or four at the same speed,
  rather than some of them freezing.
- Popups open with a motion: over 100 ms,
  eased out, the card grows from 80% of its size about its centre and the
  dim under it fades in. How long each animation takes is said in one
  place, `widgets::motion::Kind::timing`, by its kind (a popup, a
  screen such as Settings, a wheel's notch), so
  Themes' Phoenix animations (`motion::set_phoenix`) change them
  all at once; see "Themes and Performance" in `docs/themes.md`. The root keeps which popups are open and when
  each was first drawn (`app::layers::Opening`, compared as a mask of the
  layers, so a message that opens or closes nothing costs nothing more);
  `App::popup` wraps a layer that opens so in a `widgets::motion::Motion`,
  which asks for the window's redraws until it's open and, as it draws,
  says how far open it is to the `grow` round the card (in `dialog`,
  `panel`, `sheet::backdrop` and the placed cards and popovers) and to the
  dim (`controls::dimmed`). No message is sent and no view built for a
  frame of it. Which layers open so is `Layer::moves`; the picker and the
  viewer move only with Phoenix animations, and menus unless Animate
  menus and pages is off.
- The rest that closes is gone from the view, and from the state, at
  once: only its last drawing goes on, the way it came
  (`widgets/ghost.rs`). `App::popup` wraps each layer in `ghost::shuts`,
  which records what's drawn (`Leave::Shut`, over its kind's
  `Timing::close`); `ghost::host`, round the window's content, finds at
  each frame which ones the view no longer has and plays them back fading,
  the cards in them (marked by `grow` and `pop` through
  `renderer::card`) shrinking to the size they opened from, the dim
  staying where it is. `ghost::host_over`, round the whole window, draws
  those over the title bar (`App::popup_over`: the inbox, Recently Closed,
  the speech panel) and what a `Popover` opened in iced's overlay layer.
  A drawing takes no input and holds up nothing: opened again, the popup
  drops it and goes on from as far open as it was (`ghost::still_open`).
  One in another that closes too goes in that one's drawing. Where the time
  is zero (Reduce Motion, menus that don't move, a panel without Phoenix
  animations) nothing is recorded and it closes at once. Once nothing is
  going no frame is asked for.
  A drawing is a copy of all that's in it, so while
  frames follow each other it's taken every 100 ms at most, once more
  120 ms after they stop, and in the frame after a press (`ghost::Turn`).
  App Lock shutting, the window closing and an account left let go of them
  all (`ghost::forget`), so none fades out over what comes next.
- A dialog in something open (a page of Settings or of a server's, the
  profile's editor) is drawn through `dialog::inner`, which opens it by
  itself (`motion::opens`, its start kept in the widget tree) and closes it
  as the popups.
- What comes in on its own (`widgets/come.rs`) is a wrapper too: a card's
  parts (`Arrivals`, kept with the profile shown), a picture first seen
  (`reveal`, asked for with `Shot::comes`), what's new in the timeline
  (`enters`, with `timeline/fresh.rs` finding it), and what mounts
  (`appear`). It asks for redraws only while it moves. The tests turn all
  of it off (`set_arrivals`), as they look at one frame.
- Settings and a server tag's card close the same way backwards: their
  screen says it's drawn going (`Closes::LEAVES`), so its slot keeps it
  once its close has run (`Slot::leaving`), and the view draws it in
  `motion::leave`, which takes neither the pointer nor the keys, hands
  no focus into it and shows no overlay, so a click lands on what's under
  it. A dialog in it goes with it: it hears of no frame there, so nothing
  in it is recorded or drawn going by itself (`ghost::closing`).
  As it's gone it says `Message::PopupGone` and the slot lets go of
  it. Opened again as it goes, or closed as it opens, it goes on from
  where its card and its dim are (`motion::Open`).
- What moves on its own (`widgets/live.rs`): meters are `Gauge`s that
  read the level as they're drawn and clocks (the call's length, an
  activity's time, an invite's countdown) `LiveText`s that read their
  text so, each drawn again on a timer of its own while it shows; a gauge
  asked for more than ten times a second moves, so it's drawn with every
  frame of the screen, as a fire and a flowing name are
  (`widgets::each_frame`). Neither sends a message, so no view is built for
  them.
- What follows the pointer (a selection box, a panel's edge, a slider, a
  seek bar, text being selected) keeps where it is and says it once a
  frame, at the redraw that shows it, and as it's let go: a mouse moves up
  to a thousand times a second, and each message has the view built.
- Fonts (`fonts.rs`): DM Sans and Figtree with their italics, the packed
  Twemoji (the app's `build.rs` makes it), the system's monospace face for
  code, and the display-name fonts on first use. The window's text asks for
  `BACKCORD Sans` (`fonts::UI`), DM Sans's faces or, in the Discord Phoenix
  theme, Figtree's (`choose_face`, from `App::take_look`), or Font Loader's
  (`choose_custom_face`), of whose downloaded fonts only the one chosen and the
  one before are kept in memory. That face, DM
  Sans, then Twemoji are the fallbacks every text tries. A script DM Sans lacks loads the system's
  font for its language (fontconfig's `:lang=`, on Windows a table of the
  fonts it ships) the first time a script is shaped. A character none of
  those has, whatever its script (𝔟, ⓒ, ⠃, ᐊ, z̷), is handed over by the
  shaper (`vendor/cosmic-text` patch 1); the system's font for that
  character (fontconfig's `:charset=`, on Windows the first of a list of
  symbol and script fonts whose character map has it) is loaded once and
  named for that character from then on, and a face already chosen for a
  character in the same block of
  128 code points is used when it has it. Each character is looked up
  once, found or not. The lookups and loads run on a blocking thread
  (`wakes`), the font system's version moves so iced shapes text again,
  and `Message::FontsLoaded` lays the window out again. The same message draws
  a still window once more to let go of a closed picture's texture
  (`fonts::settled`, over `iced_wgpu::settle`). Fallback faces are
  mapped from their files and kept upright and italic at any weight: the
  shaper takes a family's face at the weight nearest the text's (patch 2),
  so semibold names take DM Sans and Twemoji as regular text does.
  Elided text (`elide.rs`) clips across only, so marks above and below the
  line show.
- Video (`video.rs`, `call/`): cameras' frames are made in the client's
  own memory (`picture::set_frame_buffers`) at their tile's size, and a
  watched stream's frames come from the stream worker's shared mapping.
  The renderer's hook (patch 13 in `vendor/iced_tiny_skia`'s
  `README.backcord.md`, see [the toolkit](toolkit.md)) copies or scales
  them into the window with libyuv. The core wakes the client for each
  frame made
  (`picture::set_frame_wake`): a camera's as it's decoded, and a stream
  worker's as the worker says so on its reports' pipe, a line per frame it
  writes only for a client that asked to be woken. Nothing looks for
  frames on a timer. A new frame only redraws the windows that show its
  source (`video::Shared::behind`), and with the GPU only its picture there,
  upscaled and smoothed too (`video::follows` puts the frame in what's
  drawn), unless it fades in, changes size or shows twice: `Video` reads
  its source's newest frame as it's drawn (`video::Shared::frame`), and
  only a source's first frame (which brings its tile's face) or, once a
  second, a message's video while its bar or a quest shows its time
  (`playback::bar_shown`) builds the view again. Who speaks in a call is followed the same way
  (`call::lights::follow`). What moves by itself (the
  typing dots, a super reaction's glow, the snow, a seek bar) asks for
  the screen's next frame with `video::next_frame`: with the GPU the one
  its vsync gives, on the CPU the next beat at the screen's rate, the same
  for all of them. What moves in the main window steps by an even clock
  (`even_clock.rs`), which a frame begun a few milliseconds late doesn't
  shift.

Each part of the window has its module:

- signing in: `signin`, `mfa`, `first_steps` (shown once after it);
- the sides: `rail`, `sidebar` (with `arrange`), `account`, `members`,
  `browse_channels`, `boosts_page`, `place_menus`;
- the conversation: `conversation` (what takes the timeline's place),
  `header`, `banners`, `age_gate`, `timeline` (with `view`, `keys`, `selection`), `message`, `media`,
  `polls`, `components`, `found`, `header_popovers`, `search`, `thread`, `forum`,
  `composer`, `edit`, `suggest`, `commands`, `typing`, `uploads`,
  `translate` (a message's translation, and the draft's before it goes),
  `playback`, `links` (where a link goes);
- people: `people`, `person_menu`, `profile` (with `editor`), `friends`,
  `active_now`, `reactions`, `info_cards`, `tag_card`, `looks` (what
  people wear);
- what opens over the window: `picker` (with its tabs `emoji`, `gifs`,
  `stickers`), `menus`, `dialogs`, `bot_select`, `forward`,
  `image_viewer`, `server_dialogs`, `link_dialogs`, `status`, `message_log`,
  `switcher` (with `palette`, the command palette's commands), `bot_modal`;
- calls: `call` (with `stage`, `dock`, `details`, `popups`, `dm`,
  `corner`);
- settings: `settings` (with `events`, what each of its events does, `view`,
  its card and column, `pages`, `voice`, `appearance`, `keybinds`,
  `updates`), `server_settings` (with `profile`, `roles`, `people`,
  `moderation`, `expressions`, `ownership`), `channel_settings`;
- the window: `shell`, `window_bar` and `desktop` (the desktop's
  parts), `browser`, and `control_file` (the command file the test display
  drives);
- what runs with no screen open: `keybinds` (the keybinds' watcher),
  `away` (whether someone is using BACKCORD), `updates` (the update
  check).

`themes` makes the kit's theme from the core's palette, and `layout`
holds what's kept in `layout.json` (`layout/voice.rs` Voice's part,
`layout/disk.rs` how the file is read and written).
`app` holds the window's state and what each message does (its
messages in `app::message`, what it listens to in `app::subscription`, the
layers the view stacks in `app::view`); `sync.rs` takes in what changed
in the core's state after each message.
`widgets/`, `field.rs` (the composer's text field), `piece.rs`
(selectable text, whose selection across the timeline `timeline/selection.rs` keeps),
`animated.rs` and `video.rs` are the client's own widgets. Overlays
(the card, suggestions, the picker, menus, a dialog) are layers of one
stack, each over a layer that takes a click outside. A menu's
(`controls::menu_outside`) lets a right press go on to what's under it as
it closes the menu, so a right click on someone else opens their menu at
once; a left press only closes it. A menu or a dialog takes the keys by moving focus to an id nothing has (`app::NOBODY`).
What's open is one list, `app::layers::LAYERS`: the first open layer that takes
the keys has them (a dialog, settings, the menu), Escape that nothing took
closes the first open one that closes on it, and while one with a field
that keeps Escape is open, the window takes a captured Escape too.

Tab and Shift+Tab go among the fields of the topmost dialog, screen of
settings or popup over them, round from the last to the first, and never to
one behind it (`app/focus.rs`): what's topmost is read off the widgets as
they're drawn, each dialog beginning with its dimmed layer. So a dialog made
with `dialog::dialog`, `dialog::panel` or `sheet::backdrop` needs nothing
more than its `Layer` in `field_keeps_escape`; a multi-line `Field` in one
passes Tab on (`focus::passes_tab`).

Buttons, switches, dropdowns, sliders and rows of choices are among those
fields: `widgets::press` wraps each with its words and its `Role`, draws the
ring while the keys are on it, and has Space and Enter press it (the arrows,
in a slider or a row of choices). The kit's own come wrapped; a plain
`button` or `mouse_area` of iced's ends with `.by_keys(words, ring)` in place of
`.into()` (`press::ByKeys`), or Tab passes it by: Enter and Space click it, so
it says its message once and there's no second copy of it to keep. It takes
`.by_keys_as` with a `Role` for a tick or a choice, and off where it can't be
pressed. `press::key_button` and `key_row` are for one whose message isn't its
click's; `Look::choice_item` is a menu's row. `Role::List { open: true }` and
`Role::Option` are a popup's or a dialog's alone: held in the window itself they
give Tab to a dropdown. A widget that draws several
places itself (a `Piece`'s links, a `ColourPad`'s square and strip) keeps them
in `press::Parts`. What opens a card where it's pressed is a `Role::Link`: the
window finds where it shows (`focus::follow`) and its next frame presses the
left button there (`press::ask_press`), so the card opens beside it.
The account's popover, a profile, server, role or expression card, the inbox,
the header's popovers, a forum's Sort & View and the call's are such places
too: each begins with the container `popover::POPUP` names
(`controls::outside` has it), and its `Layer` is in `tabs_fields`; a call full
screen begins with `focus::START`, a video or a picture full screen with its
dimmed ground. A context menu's layer (`controls::MENU`) takes the keys from
what's under it. The mouse never gives one the keys, and a press of it takes
them away. One pressed with a key has them again once what it opened closes: in
a dialog by `focus::back` (a row chosen by key gives them back so too, through
`focus::settled`), anywhere once Escape closed it by `focus::home`, which goes
by the press (`press::last_pressed`, noted with the layer in `note_pressed`).

The Menu key and Shift+F10 on a control find where it shows (`focus::menu`)
and have the window's next frame press the right button there
(`press::ask_menu`), so whatever `RightPress` opens for the mouse opens by
key. What lights its own rows (menus, the picker, the switcher, suggestions,
the soundboard) tells a screen reader the lit one with `focus::tell_lit`.

In the window itself F6 and Shift+F6 (`focus::next_place`) go among its
parts: the servers, the channels, the messages, the composer, the members
and the window's buttons (`Place::Buttons`: every wrapped control outside the
lists, which Tab and the arrows then go round, but not what's in the messages), those that show (`focus::list_shown`: not the servers in Focus
View). The channels' rows are the Terminal theme's top rows and Messenger
Skin's buddies as well. Up and Down step through a list's rows
(`Role::Row`), Home and End go to its ends, Enter opens one and Escape goes back to the composer.
Each message is in a container `focus::MESSAGE` names, the one stepped on in
`focus::KEYED`: from it Tab goes round what's in it alone
(`focus::step_message`, `App::message_key`).

In a screen with a list of pages (Settings, a server's, a channel's, the
profile's) F6 and Shift+F6 go between the page open in the list and the first
control in view of what scrolls beside it (`focus::other_part`); in a dialog
with no pages they do nothing.

`LAYERS` (`app/layers.rs`) says who has the keys and Escape first. What
`app/view.rs` draws over a screen of settings comes before it there, which a
test holds.

## Screens

A screen (Settings, a server's and a channel's settings, the profile
editor, sign-in and the two-factor prompt, the dialogs, the switcher,
the custom status, the picture viewer, the profile and info cards, the
picker, the header's popovers and search, a server tag's card, and the
menus' view) keeps its own state in a type of its own and works on the
app's state only through what it's handed, so its code is its own and
not the app's. The window's main areas keep their state in a struct each
too, which the app holds: the rail (`rail::Rail`), the sidebar
(`sidebar::Sidebar`), the member list (`members::Roster`), the timeline
(`timeline::Timeline`), the composer (`composer::Composer`), the files
waiting (`uploads::Uploads`) and what plays in the timeline
(`playback::Playback`); the rail, the sidebar and the member list are
drawn by a view of their own state and a `Ctx` (`rail::view`,
`sidebar::view`, `members::view`), and the conversation's parts, its
header, timeline, rows, composer, thread, forum, friends and the call's
dock and popups by free functions of a `Ctx` in their own modules
(`header::view`, `composer::view`, `timeline::view::timeline`).

The main areas work on the root itself: what they do reaches across the
window (sending scrolls the timeline, a menu's row acts on any part), so
an area's update is a free function of the app in its own module,
`update(app: &mut App, event) -> Task<Message>` (`composer::update`,
`thread::update`, `call::update`, `rail::update`), with its helpers
beside it, and the views that read where the window lays things out (the
call's stage and corner, the window's bar) are free functions of an
`&App` there too. None is a method of `App`: rustc compiles a method with
its type, so they would all build as one unit, and an edit to any would
build them all again. `App`'s own methods are the root's: what each
message does and the settle pass (`app/`), taking in the core's state
(`sync.rs`) and the window, tray and desktop (`shell.rs`).

- Its state lives in a `slot::Slot` on the app while it's open, and goes
  only through `Slot::close`, which runs its `Closes::close` with why
  (`slot::Why`: the person, the core, or the window going), so nothing it
  started outlives it; one that closes as a popup is kept, closed, while
  it's drawn going (`Slot::leaving`). A screen the core opens (a server's or a channel's
  settings, the profile editor: the core holds what they edit) follows the core with `Slot::follow` as the
  window syncs: made as the core's state appears, closed with `Why::Core`
  as it goes. The root's glue for each screen, its message, Escape and
  follow, is in `app/screens.rs`. What lives only as long as the window
  (the menu, the picker, a tag's card, Settings, the pictures and icons
  made to draw) is `app::Window`, which closing the window tears down in
  one place, `App::forget_window`, naming each field; the title bar's
  switch, which makes the window again from inside Settings, keeps them
  open (`app::Keep`). One whose state is small and kept
  whether it shows or not (sign-in's fields, the two-factor prompt's
  wait) is a plain field of the app instead, its `sync` handed the
  core's state.
- Its update (`Settings::update`, `open`, `show`, `escape`) works through
  a `ctx::Cx`: the core to dispatch to, what `layout.json` keeps, the
  themes, the theme shown, the window's size, which build this is. Dispatching or
  `Cx::touch` marks the window to sync; the update never syncs itself.
  What it needs outside itself it asks for with a `ctx::Request`, the one
  list of what screens may ask: close a screen the window opened
  (`Close(Screen)`), close the menus or the call's popups, someone's menu
  where the pointer was pressed, an emoji picked placed where the picker
  was opened for, the pictures in view as a list scrolls, where the keys go (the
  composer's or nobody's, or a field by its id; the last asked wins), a title bar, a look at the releases,
  and `Changed` with a preference others show (`ctx::Pref`: the clock,
  the timeline's rows, the member list's, the keybinds,
  the theme, noise suppression).
- Its view is a free function of its state and a `ctx::Ctx`
  (`settings::view`), with its parts on a view type of its own
  (`settings::Page`) rather than on the app. A view is never a method
  of `Ctx`: rustc compiles a method with its type, so every view would
  build in one unit, and an edit to any of them would build them all
  again. `Ctx`'s own methods are the few every screen draws with: faces
  and pictures (`pictures.rs`), a person's row and what they're up to
  (`people.rs`), tags (`looks.rs`), a message's picture (`media.rs`),
  message text (`Ctx::body_view`, which reads the rows' looks and the
  selection through `timeline::Lanes`) and the timeline's lookups. `Ctx`
  is references to what views read, made once per view
  (`App::ctx`): the core's state, the theme and pictures, the areas'
  state, what the pointer is on and where it was pressed, the menu and
  picker open, and an `Open` record the root works out of what shows
  beside the conversation (the member list, the thread), so a view
  doesn't decide that from other screens' state. A menu's acts stay the root's: it opens one for whoever asks, and what
  its rows do reaches across the window. What a screen hands back to the root (Ctrl+K over Settings,
  an emoji's button opening the picker, a picture's menu) is decided in
  its glue in `app/screens.rs` before its update runs.
- After each message, `App::settle` (`app/settle.rs`) does what was
  asked, in passes while anything is asked or marked (at most four: a
  sync may close a screen the core closed, whose close asks more), each the requests (a close may ask more), each changed
  preference once (the root's part, such as working the rows out again
  or watching the keybinds again, then each open screen's `changed`),
  the focus, a sync if anything was marked (after the focus, so a field
  what the sync opens focuses takes the keys), the videos placed again if
  the camera Settings try changed, and keybinds resting while one is
  recorded. What the window shows is worked out from
  the screens' state rather than set by them: the theme is the one chosen
  unless Settings' editor previews another (`Settings::preview`), and the
  window's video sources take the camera being tried
  (`Settings::camera_test`). With nothing asked, the pass touches
  nothing.
- Where the keys go stays explicit: a screen asks with
  `Request::Focus`, the last ask wins, and nothing works it out from
  what's open, since a dozen updates refocus with nothing opened or
  closed and some layers leave the keys where they are on purpose. With
  `BACKCORD_LOG=debug`, an update that changed the top layer and asked
  nothing through `Request::Focus` is logged ("the top layer changed with
  no focus asked", with both layers), which finds one that leaves the
  keys in a field that's gone. Updates that focus with a task of their
  own show there too.

## Adding a screen

A screen opened over the window, as Settings, the picker or a tag's card
are, takes these, and the compiler asks for the rest:

1. A module with its state struct (which exists only while it's open),
   its `Event`, and `open`, `update` and `escape` taking a `&mut Cx`, a
   `close` through `slot::Closes`, and a free `view(state, ctx)`. Pages
   or parts in their own files are free functions there, or a view type
   of their own (`settings::Page`), so each compiles in its own unit.
2. One variant in `app::Message`, wrapping its `Event`, and one arm for
   it in `App::handle_message`; its glue (open, the message, Escape) in
   `app/screens.rs`, or `app/settle.rs` for Settings, whom the shell and
   the tray open. If the window opens it, one `Slot` field in
   `app::Window` and one variant in `ctx::Screen`; `App::forget_window`
   and `App::close_screen` then fail to build until they say what
   becomes of it. If the core opens it, a `Slot` on the app that follows
   the core's state in `sync` (`Slot::follow`).
3. If it opens over the window: one `Layer`, one line in `LAYERS` at its
   place in the order (topmost first), and one line in `app/view.rs`'s
   stack. `is_open` and `shut` (what Escape does to it) then ask for its
   arm; `takes_keys`, `field_keeps_escape` and `layer_key` (the keys it
   takes) are lists to add it to when it differs from their default.
4. Its view builds from the kit with `ctx.look`: colours from the theme,
   sizes from named constants, and corners, borders and shadows from
   `style`'s helpers (`style::rounded`, `style::round`, `style::edge`,
   `style::outlined`, `style::panel`), never a literal in the screen.
5. It reaches the core with `cx.dispatch`, keeps what `layout.json` holds
   with `cx.keep`, and asks anything of the rest of the window with
   `cx.request`. A need `Request` doesn't cover is a new variant, never a
   reference back to the app. It never syncs: dispatching or `cx.touch()`
   marks the window, and `App::settle` syncs once after the message.
6. A test in `tests/` that opens it, clicks or types through
   `App::update`, and reads what reached the core (`client.sent`) or what
   it shows.

Keybinds, the first part written to this, shows each of these on a
smaller scale, as a section of Settings rather than a screen of its own
(`settings/keybinds.rs`):

- Its state is Settings', so it goes with them: the keybind being
  recorded (`Settings::record`) and the action menu open. What a keybind
  is and how its keys are recorded is the core's
  (`backcord_core::keybinds`), and the keybinds themselves are kept in
  `layout.json`.
- Its `Event` (Add, Remove, an action chosen) is wrapped as
  `settings::Event::Keybind`, so it adds no `Message` and no arm at the
  root. Settings' `update` hands it to `keybind_event`.
- `keybind_event` changes `cx.layout.keybinds`, keeps them with
  `cx.keep("keybinds", ..)`, and asks
  `cx.request(Request::Changed(Pref::Keybinds))`. It touches nothing
  outside Settings.
- What outlives Settings isn't Settings': the watcher that makes the
  keys work with Settings closed is the root's (`crate::keybinds`, its
  reports as `Message::Keybinds`). `App::settle` hears
  `Pref::Keybinds` and watches the keybinds again, and each open screen's
  `changed` hears it too.
- What the window shows is worked out, not set: keybinds rest while one
  records because `settle` asks `Settings::recording` after every
  message, so closing Settings by any path, the tray included, wakes
  them.
- Its view is `Page::keybinds_page`, built from `form` and `controls`
  with the theme's colours and named widths (`ACTION_WIDTH`,
  `KEYS_WIDTH`).
- `tests/settings_voice.rs`'s `keybinds_are_added_chosen_recorded_and_removed`
  goes through it as a person would and reads what `layout.json` kept.
