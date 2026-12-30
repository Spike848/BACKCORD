# The kit

Screens build from shared pieces rather than styling their own, and take
every colour from the theme and every repeated size from a named constant.
When a second screen needs what a first one built, it moves: to the kit
if it draws with the theme and the icons alone, or to a module of the
app both use if it draws the core's data. The list below is both, each
by its module: `controls`, `form`, `style`, `dialog`, `sheet`, `tile`,
`viewer`, `popover`, `reorder`, `elide`, `widgets` and `Look` are the
kit's, and `pictures`, `people`, `looks`, `markdown`, `media`, `found`,
`info_cards`, `picker::kit`, `menus`, `thread` and `Ctx` the app's. The
kit is a crate of its own, `crates/backcord-iced-kit`, which knows nothing
of the core or of the app: the theme (`theme`, which the app fills in
`themes.rs`), `style`, `fonts`, `icons` and `canvas`, `controls`, `form`,
`sheet`, `dialog`, `tile`, `viewer`, `field`, `piece`, `popover`,
`reorder`, `elide`, `timer`, `frames` and `widgets`. The client uses each
module under its own name (`crate::widgets::Rows`), and what the kit
can't know it's handed: the messages to send, the palette, a zoom wheel's
steps. A piece
that draws with the theme and the icons alone takes a `look::Look`, the two
borrowed (`App::look`), not the window's whole state. One that draws the
core's pictures (avatars, faces, shots, emoji, someone's status) takes a
`ctx::Ctx`: the look, the pictures made to draw, the core and its state,
and whether moving pictures play, borrowed and passed by value
(`App::ctx`). The kit's pieces name no message of the app's: each is
generic over the message it sends (`controls::action`,
`Look::icon_button`, `form::Switch`, `sheet::Sheet`, `dialog::dialog`),
and the app uses them with its one `Message`, so nothing is mapped:

- `controls::action`: the button of dialogs and forms, by kind: primary,
  plain, ghost, danger. Its ground fades to the lit one under the pointer
  and a press shows (`widgets::motion::lit`); a strong colour its words
  wouldn't read on is deepened (`theme::faces`). A label too long for its
  room ends in "…"; so do a menu row's, a dropdown's and a choice's, and a
  row of choices breaks into the lines its column has room for.
- `field::Inline`: the composer's `field::Field` on a wrapping line of other
  parts, in a pill of its own as wide as its text, keeping the keys as it
  goes from one place to another (an app command's options);
- `controls::field`: the single-line field, by any id;
  `controls::field_style` its look on a ground of the caller's (a colour
  code's field gone red, a name that shows its ground only when lit).
- `controls::edged`: an edge drawn over what it holds, so a card whose
  parts round their own grounds to its corners keeps its outline.
- `controls::outside` and `controls::dimmed`: the layer under an overlay
  that takes a click outside it, clear or dimmed (dialogs by 60%,
  settings cards by 70%, dialogs over them by 67%).
- `controls::lit_style`: a button with no face, or a fixed one, lit under
  the pointer: icon buttons, list rows, pills (`pressed_style` with a
  shade of its own while held); `controls::outlined_lit_style`
  a card that's a button, in a 1 px edge that may light too;
  `controls::ink_style` a button that is only its text, brightening under
  the pointer.
- `Look::menu_item` with `controls::Item`: a row of a menu or a list of
  choices, lit under the pointer or, in a context menu, where
  the keys put the light (`menu_item_sized` at a height of its own); `controls::menu_panel` and `separator` are the
  menu's ground and the line between its groups.
- Submenus (`menus.rs`): a `MenuRow` with a `submenu` shows a chevron and
  opens it beside itself, its first row level with the row, under the
  pointer, on a click or with Right; on the left when the right has no
  room, and kept in the window. Left or Escape closes it, the pointer onto
  another row too. A row's `click` is what a click on the row itself does
  instead (a mute's "until I turn it back on"); a row's `key` carries what
  it's about (a role, a server, a command, a channel) for `sub_act`. A
  `Check::Box` row ticks in place and keeps the menu open, in the menu or
  a submenu; a `Check::Current` row's tick makes every row of its menu
  leave room for one. A menu or submenu is as wide as its widest row, at
  least its own width, measured once as it first shows. `Place::beside`
  lays the submenu out next to a row found by its path in the menu's
  layout, so the menu never moves.
- Folded sections (`menu_folds.rs`): a menu built with `Menu::folding`
  (a server's, a channel's, category's, thread's or DM's row menu,
  someone's menu and their voice menu in a call, a message's, a picture's
  in the viewer) keeps its rows as they are up to seven; longer, its most
  used rows stay on top (Mark as read and Invite, Profile and Message,
  Add reaction, Reply, Edit, Copy text and Forward, someone's voice rows in
  a call), its destructive one at its foot in red (Leave, Close, Delete),
  and the rest go under headers in this order: Notifications, Manage (a
  server's own: Server), Friends, Voice, Message, Media, Link, Apps,
  Moderation (Open in Mod View, Time out, Kick, Ban, the server's mute and deafen,
  Disconnect), Copy and More (Permissions Viewer, Cancella tutto, Export
  Chat, View Icons, Copy link and ID). A row's section follows from its
  act (`fold_of`), so rows a menu gains while open (a link's, a
  picture's, the apps' commands) go into theirs (`refold`). A section of
  one row shows that row; one of none isn't there. A header (`Check::Fold`,
  a chevron right while folded and down while open) unfolds its rows
  indented under it with a click, Enter, Space or Right, and folds them
  with a click, Enter, Space, or Left on it or on a row in it; the menu
  stays open, the header lit, and keeps the width its folded rows need
  too. Rows inside work as anywhere: their submenus, ticks and keys. The
  sections left open are kept for the session per kind of menu
  (`Window::menu_open`), and open so again. The server header's dropdown,
  the menus of several picked together and the short ones (the composer's,
  the bell's, search's Sort) stay flat.
- `controls::outside`: the full-window layer under an overlay that takes
  a click outside it, clear, or dimmed under a dialog.
- `widgets::Below`: its child laid out, drawn and pointed at in the room
  under the window's own title bar as if that were the whole window, and
  told to operations as a scrollable that can't scroll, so what they find
  is where it shows.
- `menus.rs`: a menu taller than the window scrolls, at most the window's
  height less a margin each side, and `Place` keeps one below the pointer,
  above it, or else pinned to the window's foot, and then on the
  pointer's left near the window's right edge, so it opens with no row
  under the pointer. The arrow keys scroll it, and a submenu, to the row
  they light.
- `dialog::dialog`: the frame of every dialog over the dimmed window;
  `dialog::panel` a dialog of a width (and height) of its own on the
  chat's ground, as Roles' questions and Add members are, a click on the
  dimmed window sending its own message; `dialog::footed` a dialog's parts
  over its foot, which has its height first: in a short window the parts
  scroll and the buttons stay (a column gives its last ones no height).
- `reorder::Reorder`: a list of rows that dragging reorders: a row taken
  by the strip at its left (its handle, for those that may move) follows
  the pointer, lifted on a ground of its own, the rows between pushing
  aside for it, and where it's let go, rounded to whole rows, is sent as
  from and to for its owner to move. A long list gives only the rows in view
  (`part`), and keeps the one `on_lift` names among them.
- `widgets::glide_to`: sends a `scroll_view` with an `id` somewhere over a
  wheel notch's time, at once with Reduce Motion; from further off than the
  rows its owner builds, it jumps near first.
- `widgets::scroll_view`: the one scrollable, built as iced's
  `scrollable` (`id`, sizes, `on_scroll`, `anchor_bottom`; `across` for
  one that scrolls sideways; no bar shows), whose wheel and touchpad move it smoothly
  (`widgets::flick`, the motion, tested alone). A `Smooth` round iced's
  scrollable takes the wheel's events a `Claim` round what it holds
  marks as nobody's, and moves the scrollable on the window's frames
  through an operation (`scroll_by`), so the scrollable's own reports go
  on as they did; `swipe` is a touchpad's move for tests. iced rounds a
  list's place to the view's pixels; as it draws, the `Claim` puts what it
  holds on the window's nearest whole pixel instead (`Hooks::nudge`), so at
  125% or 150% every row moves by the same step and none of their text is
  prepared again. The bar lies over
  what the list holds, so a list whose rows reach its right edge keeps
  12 px there.
- `widgets::Autoscroll`: round the whole window, a middle click's
  autoscroll of the list under it (see Autoscroll in
  [the window](window.md#the-window-and-the-desktop)).
- `widgets::CtrlWheel`: round the whole window, the wheel with Ctrl held
  zooms and scrolls nothing under it; what a turn comes to is the app's
  (`zoom::Wheel`, kept in the widget's state).
- `widgets::Drags`: a row that a press moved 4 px drags and a press let
  go sooner clicks; while a drag is on it says when the pointer comes onto
  it and leaves, a release on it clicks nothing, and it hides the cards of
  what's under it (the sidebar's channels and categories, and the people
  under a voice channel, dragged to another). A press held as the window
  loses the focus starts no drag.
- `widgets::Splitter`: the edge between two panels, which a drag moves:
  a 1 px line taking the pointer 3 px either side, lit 2 px wide under
  the pointer and while held, with the resize pointer; it sends the
  distance dragged, the release and a double click (the thread beside's
  width).
- `Look::icon_button`: every icon button (`controls::IconButton`), built
  up from an icon, its label and its message: 28 px
  with an 18 px glyph in the secondary ink unless `size` says otherwise,
  lit by the overlay's wash under the pointer, its tip above it or
  `below`, or none unless `tipped` (while its menu is open), greyed and faint without a message.
  `fill` puts it on a ground of its own (a tenth of
  the overlay lighter under the pointer) and `radius` rounds it; `danger`
  makes it red on a red wash under the pointer, on a ground or none;
  `Look::face_button` shows a face of its own instead of an icon.
- `elide::elide`: one line of text cut to its room with "…" (iced's
  text only wraps or clips): as wide as its text
  up to the room its row leaves, so what follows it follows the text, or
  `centred` across the room. Names in the lists, channel rows and table
  cells use it. Its text sits on its font's own baseline: cosmic-text
  centres a line on its tallest glyph, so a glyph from a fallback font
  with a taller or deeper box (a decorated name's ꧁ or ⊹) would move the
  whole line; `Elide` draws it back by the difference from a plain line's.
  A plain line's place and the ellipsis' width are worked out once for
  each font and size, so a row that comes into view shapes only its own
  words. Right to left it keeps the text's start too, with the "…" left of
  it. A gradient role's name is one text whose letters have their own
  colours, drawn at once; only while its colours flow, or while what it's
  in fades, is it drawn again for each letter.
  `shade` draws a dark copy a pixel down and right under it, as the call
  tiles' names have; `glow` faint copies round it in its colour, as the
  call's status has with Themes' Neon icons and text.
- `bidi`: where a selection's boxes and the caret are in text that runs
  right to left or mixes both ways (`marked`, `selection`), for `Field`,
  `Piece` and `Selectable`: iced's own take every line to run one way, and
  iced's caret panics before a number that begins a Hebrew line. A one-line
  field shows such text at its right, and its hint ends in "…" where the
  field is too narrow for it.
- `Piece::elided`: the same cut for a line with styles or pictures in it.
  A line people wrote goes through it, never through plain text, so no
  `<:name:id>` or `**` shows: `Ctx::body_line` draws a line that
  `markdown::one_line` laid out (a topic, a voice channel's status), and
  `Ctx::inline_emoji_line` plain words with their custom emoji (a reply's
  quote, a forum post's or thread's card, Message Peek, a topic in Browse
  Channels). Their emoji must be among those `pictures_shown` wants.
- `controls::tip` and `tip_style`: the tooltip.
- `info_cards::frame`: a card over the window at what was clicked (the
  role's, a mutual server's), on its ground with the edge and the raised
  shadow.
- `controls::tab`: a tab with a bar under it while chosen (the full
  profile's, the voice details').
- `controls::bar`: a box of one colour, for lines between parts of the
  window, bars and dots; `controls::placed` puts a layer of a stack at a
  point.
- `controls::count_pill`: a count in a red pill, on a ring or not, with
  the metrics of the rail's or a row's (`Count`).
- `looks::Status` and `Ctx::status_line`: what someone is up to on one
  line, cut with "…" where its row ends, as `people::StatusInk` writes it:
  `under_name` (12 px with the activity's icon, under a name in the member
  list, DMs, the account's card) or `words` (an emoji and words at a size
  of their own: friends, the profile's activity).
- `Look::glyph`: one of the kit's `icons/` at a size, in a colour, drawn
  once
  (by resvg onto a `canvas::Canvas`, in the renderer's own format) and
  kept in `icons::Icons` until the window goes or the theme changes;
  `Pic::boxed`
  centres it (or any picture) in a square, for a button's face or a badge;
  with `Look::neon` set (Themes' Neon icons and text) it comes in a soft
  halo of its colour (or `Look::neon_tint`'s one colour, which
  `Look::neon_ink` gives other glows, as `Elide::glow_ink`),
  `Icons::halo`, drawn once and laid under it out of the layout
  (`Pic::halo`);
  `Look::icon_button` is the icon button.
- `Ctx::avatar` and `Ctx::face`: an avatar, with its decoration and
  presence dot (`paint::status_dot`, offline's and invisible's a faint
  dot with a hole; lists that leave it off for offline people leave it
  out themselves). As someone's presence changes the new dot fades in over
  the last in 180 ms, with Phoenix animations on and Reduce motion off
  (`Ctx::presence_dot`, `widgets::blend`).
- `people::Person` and `Ctx::person`: a person's row, their face, then
  their name over its line; `Ctx::person_name` draws a name in its style
  (`NameInk`), `Ctx::voice_spot` the voice channel someone is in, and
  `Ctx::list_heading` a list's heading.
- `person_menu::open_person_menu` and `person_menu::choose_person`: a person's menu
  and what its choices do, wherever the person shows.
- `members::nameplate`: a nameplate behind a row, as tall as the row and with
  its corners (`PlateRow::radius` where they aren't 8 px).
- `paint::NamePicture`: a display name painted whole in its style
  (gradients, strokes, stacked copies) and handed to the renderer once,
  its strokes past its text box: the profile's name, the Display Name
  Style window's tiles and previews.
- `markdown.rs`: text laid out as Discord's client does (`parse`,
  `plain`, `notice`), and drawn (`Ctx::body_view`, `Ctx::run_span`) as
  selectable pieces (`piece::Piece`), which send the link and
  selection messages they're made with; `Ctx::body_view_of` names the
  item text in no timeline (a bio) selects by.
- `tag_badges.rs`: a server tag's badges, the client's own drawings, in any
  two colours at any size, each made once (`picture`), and the colours
  each has of its own (`own_colours`).
- `style.rs`: container grounds (`fill`, `rounded`, `corners`, and
  `outlined` in a 1 px `edge`), `round` (a border that only rounds its
  corners, for a button's, a field's or a quad's style), a raised panel
  (`panel`: a ground in its
  edge over the raised shadow, as menus, suggestions and the picker are),
  the shadows (cards, raised panels and the
  settings' cards, the Display Name Style window, the timeline's floating
  bars, the hover bar), and the colours drawn the same in
  every theme (`SMOKE`: black at 70%, the ground of marks and notes over
  pictures).
- `pictures::Face::new(url, name, size)` with `key`, `opacity`,
  `decoration` and `dot`: an avatar as `Ctx::face` draws it.
- `widgets/`: `Pic`, `Framed` (a profile frame's layers
  under and over a child, past its sides), `ColourPad` (a colour's
  saturation, brightness and hue, kept as `Hsv`), the virtualized `Rows` (rows across
  the list, or with `Rows::place` boxes of their own), the anchored
  overlays `Place` (at a corner, the pointer, over a point, or with
  `Anchor::Span` under a button or above it) and `Above`, `PlateRow`, `Watch`, `RightPress` and
  `Holds` (a child that keeps the pointer's moves over it from what it floats over; `Rows`
  hands events to its last row first, as a stack does), and `Settle` (a
  scrollable whose scroll reports go on only when they matter; with
  `Settle::with`, what its rows say of the pointer waits until it's still;
  with `Settle::at_edges`, one goes on as soon as the list passes an offset
  that matters, as where a call's tile comes into sight).
- `widgets::flames::flames`: a button in pixel-art fire (Themes' Flaming
  buttons), a "Doom fire" round a cracked and worn ground, its `Flame`
  saying its `Tone` (rest, on, danger), whether it moves, its corners and
  the `seed` its fire, cracks and wear come from; `flames::ink` and
  `flames::ground` its icon's and its ground's colours.
- `widgets::parts`: a widget's own moving shapes, painted again with nothing
  else of the window updated or drawn (a `Key` in its state, `asks` at a
  redraw, `draw`); `widgets::part_gauge` is a `gauge` that is one
  (`gauge_due` says when it's next painted). One that
  changes with something read elsewhere (who speaks) is `told` instead: it
  asks for no frame, reads it each time it's painted, and whoever changes it
  asks the window for its pictures; `drawn_alone` says whether it is painted
  so, or with the whole window. The field's caret is one, that ticks.
  `parts::rehearsal` has the tests see what such a window asks for, with no
  GPU: `take_work` counts what the parts did, `take_whole_asked` says which
  widgets asked for the whole window.
- `widgets::gauge` and `widgets::live_text`: a box painted from what it
  reads as it's drawn (a meter) and a line of text read so (a clock),
  each drawn again every so often while it's in view, with no message; a
  gauge asked for more than ten times a second, with every frame of the
  screen (`widgets::each_frame`; `each_part_frame` moves the fires and a
  flowing name so, each alone).
  `Rows::measured` lays rows out at their content's height and hands the
  heights that differ to the app with no message, apart from those below
  the view of someone reading earlier messages. `Rows::push_gliding` and
  `Rows::since` slide rows to their places over `GLIDE`, each run that
  comes or goes cut to the room between the rows around it, those leaving
  taking no events (`Rows::lasting` gives them longer, `Rows::popping` grows
  and shrinks those that come and leave, and `Passing::Flies` draws one over
  the list on its way from another); `Look::chevron` is what folds' chevron, which turns. `Corner` holds a bar at a
  row's top right over its edge, `Fold` cuts a long child with a link
  under it, and `Scrub` says where along it it's pressed and dragged
  (let go of as the window loses the focus).
  A widget around one child is a `Wrap` with its `Hooks`, which say only
  what it adds (its layout, an event before or after the child, its
  drawing round the child's, a shift of the child's space, an operation
  passed on); the child gets
  everything else, its overlay included, so its tooltips show through.
  The widgets name no message of the app's: each is generic over the
  message it carries (`Rows<'a, M>`, `Hooks<M>`), and the app uses them
  with its one `Message`.
  `widgets::moved_to` reads where a move took the pointer, from the
  cursor as the widget sees it. `gradient_quad` fills a quad with a
  linear gradient.
- `media.rs`: `Shot`, a picture in a box (its own size, cut to cover,
  fitted within, blurred under a cover), and `Gallery`, a message's
  pictures laid out.
- `popover::Popover`: a widget with something that opens from it, above
  or below, in iced's overlay layer, placed by the widget's own bounds
  and kept in the window: suggestions over a field, a dropdown under its
  button. A press outside both can close it, and then goes no further.
- `picker::kit`: what a picker is built of: the tabs, the search field,
  the rail of sections, `Grid` (tiles placed at their own boxes, which
  `Rows::place` builds only near the viewport, with the sections the rail
  jumps to; `known` and `again` find a tile once laid out anew), a section's
  heading, `star` (a favourite's star), both for the keys where they're
  given words,
  `pinned` (a small thing at a tile's corner), the foot and the frame,
  and `Masonry`, the GIFs' columns.
- `tile::Tile`: a video tile, the one piece of the stage, the corner
  picture and a DM's call: its face (a frame, an avatar or a note), a ring
  (`tile::Ring`, in one colour or running from a top one to a foot one,
  which the voice list's speaking avatars use too) and its glow
  (`style::glows`), both shown only while their `tile::Lamp` is lit, which
  is asked as they're drawn, and told whether they're painted again alone
  (`widgets::parts`), as they are where the GPU draws, chips at its corners, `glass_button`s over the video
  and `pill`s.
- `viewer::Viewer`: something shown large over the whole window on a
  ground (a title bar with its buttons and a `subtitle`, the content
  fitted between, a foot under it, layers `over` it), for the stage full
  screen, a message's video full screen and the picture viewer.
- `widgets::Zoomed`: a picture zoomed and panned in its box, drawn larger
  by the renderer from the one already loaded, which says the wheel's
  notches, a click and where a drag left it (or, `live`, has it all along,
  for one that plays under it); `held_pan` keeps it against
  the box's edges.
- `widgets::press`: the keyboard's hold on a control, ringed while Tab is on
  it (see [the structure](structure.md)); `.by_keys(words, ring)` in place of
  `.into()` for a plain button, `press::Parts` for a widget's own places.
- `controls::round_button`, `call_button` and `dock_button`: the call's
  round controls, the DM call's answer buttons and the dock's buttons;
  `controls::live_pill` LIVE; `controls::Slider` a volume slider,
  whose track and typed field are `widgets::level`'s: the handle's middle
  goes under the pointer and over the 100% mark, `on_release` and `typed`
  are sent once when it's left there (a release waits for the view with
  the last move), `resets` is what a double or a right click puts back,
  and `wheels` lets the wheel turn it without Ctrl;
  `controls::heading` a popup's heading; `controls::choices` a row of
  choices, one picked, whose ground slides to the next one picked
  (`widgets::motion::thumb`); `controls::Check` and `Look::checkbox` a menu row's
  tick or checkbox, and `Item::subtitle` a second line under its label.
- `widgets::skeleton`: `bone`, the shape of a picture or a line of words
  on its way, and `face_row`, a face with lines beside it: for a list
  that loads, in place of a blank or a spinner (messages, a profile's
  tabs, the member list). A soft light passes over the bones while they're
  in view, for 20 seconds at most, a new shade in each of the screen's frames
  (a few a second in Game Mode), each bone drawn again alone
  (`widgets::parts`); with Reduce motion they're still.
- `widgets::motion`'s clock: what moves by `motion`, `come`, `ghost`,
  `blend`, `turn`, `skeleton`, `rail_motion`, `tile_motion`, `flames`,
  `Rows`, `marquee`, `Autoscroll` or a list's wheel, a smooth caret and a
  flowing name take their time from
  `frame_time` (at a redraw), `draw_time` (drawing) and `moment` (between
  two frames, for what starts then), never `Instant::now()`. All that's in
  a frame is drawn at one time; a redraw told of a little early or late is
  evened out; and a frame held up (a card's words laid out as it opens, a
  view built) counts for no more than two frames or 50 ms, 17 ms as a
  movement starts, so the movement goes on from where it was rather than
  leaping, and the rest is made up for over the next frames, a tenth faster.
- `form::coming`: what a list or a card shows while it loads, its words over
  the shapes of a few rows.
- `widgets::sorted::Sorted`: tiles in rows that dragging puts in another
  order (a board's games, one's own wishlist), on the rail's springs: the one
  held follows the pointer, the others open its gap, and where it's let go it
  says from where to where; its owner changes the order. With `grip`, a tile
  drags only by its first pixels, as Answer Tray's, which hold a field.
- `widgets::unroll::unroll`: what goes to its new height over 280 ms as it
  opens or closes, uncovered from its top (a profile's roles), and
  `unroll::fold`, what folds away wholly as smoothly (Settings' column and
  its pages' sections); `unroll::eases` a popup's list, to each new height in
  140 ms, its foot staying (the suggestions over a field).
- `widgets::rail_motion`: the springs of the server rail and the DM list
  (whose wide rows give a `Card`, and move less): `drift` (a row to its
  place, or carried by the pointer), `Tile` (hover, press, the open one's
  ring), `stretch` (a folder's ground) and `bounce` (a badge);
  `marquee::edge_scroll` scrolls a list something is carried over.
- `widgets::motion::arrive`: a card that slides in from the right, and back
  out once let go of, as in-app notifications do; `motion::follow` slides
  one of a stack to its new place as those under it come and go.
- `widgets::motion::tick`: a checkbox's box filling as it's ticked, its tick
  growing, only after a press (a list searched shows its rows as they are);
  `motion::underline` a tab's line growing from its middle, and
  `motion::ground` a chosen tab's ground fading. Turned back halfway, each
  goes back from where it is.
- `widgets::come`: how things come in with Phoenix animations: `Arrivals`
  a card's parts one after the other, `reveal` a picture over its
  placeholder, `enters` and `appear` something new, `tint` a card's ground
  changing, `swell` a tile growing under the pointer.
- `renderer::faded`: draws a group at part of its alpha. Where two things
  lie over each other the lower shows through while it fades, words with
  colours of their own don't fade on the GPU, and meshes never do.
- `widgets::motion::pop` and `enter`: a menu opening and a page coming in
  place of another, unless Animate menus and pages is off.
- `widgets::motion::opens` and `dialog::inner`: a dialog inside something
  already open, which opens, and with `inner` closes, by itself;
  `dialog::panel` is one.
- `widgets::ghost`: how things go. `shuts` closes a popup the way its
  `Kind` opened, `shuts_over` one over the title bar, drawn by
  `host_over`, once round the whole window; `renderer::card` marks what
  shrinks of it, which `motion::grow` and `pop` do already, and a
  `Popover` does all of it alone. With Phoenix animations `leaves` keeps
  its child's last drawing (`renderer::record`), and `host`, once round the
  window's content, plays it back fading (`renderer::replay`) for the
  moment after the view no longer has it; `swap` fades the one before in a
  place under the next; `place` marks a picture the viewer goes back to;
  `tip` pops a tooltip, which `controls::tip` already does.
- `widgets::hold::hold`: a list that waits for what it shows keeps the last
  one's drawing in its place for 120 ms at most (the messages, the thread
  beside, the member list), only if the frame before showed it. What it
  keeps is taken anew as `ghost` takes its own.
- `style::good`: the colour of what's well (online, allowed, connected): the
  theme's `live`, orange in BACKDOOR, or Discord's green where `live` is
  another red or a pink. `style::green`: a green that's the same in every
  other theme, orange in BACKDOOR too.
- `style::seen`: a colour that's the same in every theme, deepened on a light
  one as far as it needs to read.
- `widgets::Hover`: a layer shown over its child only under the pointer, or
  while one of its controls has the keys.
- `widgets::Selectable`: text that selects on its own, as a read-only
  field does (a profile's name and username): a press and drag select,
  a double press a word and a triple the line (a drag after either goes
  on by them), Shift with a press runs it from its anchor, and the text
  pointer shows over it. The selection is kept in its tree state, drawn
  on the theme's `selection`; a left press elsewhere clears it, and so
  does a field taking the keys: a press here takes them by the fields'
  own count (`field::take_keys`), so one of the two answers Ctrl+A and
  Ctrl+C. Ctrl+C sends what's selected in the message it's made with,
  for the app to copy, and takes the key; with nothing selected the key
  goes on. `on_press` is sent as a press starts a selection, for another
  one the app keeps (the timeline's) to go; `on_menu` is sent with
  what's selected on a right press over it, for a menu with Copy.
- `found::Found` and `found::found_view`: a message found (pinned, a
  search's result, a thread's start) as a card: avatar, name in its role
  colour, when, eight lines of text, its first pictures, its poll's card
  (not to be voted in) and files; a click or Jump under the pointer shows
  it, and a link in its text opens without showing it.
- `header_popovers::View::frame`: a popover's frame under a header
  button: icon, heading, detail, buttons at its end,
  Close. `search::search_field`: a search box.
- `thread::SideComposer`: a composer beside the chat (the thread's, a new
  thread's or post's first message): its field, reply bar, files, attach
  and send. `thread::leave_question` asks before a form with changes
  closes.
- `form.rs`, the form kit Settings is built of and the editors to come
  will be: `title` (a page's), `heading` (a group's), `note` (what a
  control does, under it), `rule`, `group` and `page` (the spacing of
  each), `buttons`, `beside` (a stretched thing and one at its end, or under it where it would
  leave the first no room: `widgets::beside`) and
  `halves` (two equal columns); `Switch` (a label, what it does, the
  `toggle` at the row's end, its knob sliding over as it's turned, the
  whole row a click; without a message
  greyed, with a lock saying why), `Dropdown` (the chosen option in a box,
  its options in a list under it that its owner opens and closes),
  `readout` (a value set elsewhere in a sunken box), `capture` (a key's
  box, "Press a key..." while recording), `field` (a form's text field),
  `entry` (a single-line field 40 px tall), `area` (a text several
  lines high with what's left of it),
  `colour_row` (a swatch, its name and its hex), `colour_card` (a
  colour's `widgets::ColourPad` over its code) and `card`. Rows of choices
  are `controls::choices` (`choices_within` for a wider row), sliders
  `controls::Slider` with `step`, `shown` (the value in other words) and
  `mark`. The `Unsaved` bar is an editor's bar once something changed, which
  `Shake` shakes red after leaving was refused (`Shake::start` takes the
  core's nudge and `Shake::step` its timer's steps, which the owner
  forwards as one event carrying a `ShakeStep`); `error` is what went
  wrong on a form or a dialog, in the danger's ink; `Dropdown::enabled`
  greys a dropdown and `Dropdown::height` sets its box's. `options` is a
  list of radio choices (`Choice`: a title in its own colour, what it
  means, greyed when not offered), one chosen. `headline`, `label` and
  `divided` are a server settings page's title, a setting's name and the
  lines between its parts, in Discord's sizes. `tri_state` is Discord's
  three-way choice of a permission (`Tri`: deny, pass to the roles,
  allow; the chosen one filled red, grey or green), and `tri_line` a
  permission's row of it: the title (dimmed, with a lock saying why, when
  it can't change), the choice at its end, what it means, and a line.
- `server_settings::moderation::pager`: Previous, "Page 2 of 3" (or "2 of
  3") and Next, for Bans' footer.
- `sheet.rs`: the settings frame of a server's and a channel's settings
  (`Sheet`: the pages' column of `Nav` rows, the page, the close button,
  the bar over the page's foot, a page that fills its height for a list
  of its own); `backdrop`, the card over the dimmed window that Settings
  shares, and `nav_row`, a section's row in either.
- `suggest::emoji_button`: an emoji on a lit square, for quick reactions in
  menus and the hover bar. `controls::action(..).small()` and `.icon()`
  make an app's button; `Kind::Success` is the green one.
