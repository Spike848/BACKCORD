# BACKCORD's iced_wgpu

This is iced_wgpu 0.14.0 from crates.io under its original MIT licence (as
the crate's manifest declares; the published crate ships no licence file).
The iced client draws with it when its GPU setting is on
(docs/iced-client.md); the root `Cargo.toml` patches it in through
`[patch.crates-io]`.

Changes, marked `BACKCORD port` in the source:

- `src/shader/image.wgsl`: an image's rounded edge at `0.5 - d`, as the quad
  shader and tiny-skia have it. Stock, `1.0 - d` put the edge half a pixel
  outside the box, and round avatars came out with flat sides.
- `src/shader/image.wgsl`: the offset passed to `rounded_box_sdf` negated,
  as the quad shader does. Stock, each corner took the opposite corner's
  radius, so a banner round at the top was round at the bottom.
- `src/image/atlas.rs` `upload_allocation`: each picture's pixels start in
  the staging belt at a multiple of 512 bytes (`UPLOAD_ALIGNMENT`), where
  DX12 copies a buffer to a texture from. Stock, at a multiple of 32, wgpu-hal
  made a new GPU buffer to copy each picture through, and panicked when it
  couldn't ("failed to allocate intermediate buffer for offset alignment:
  OutOfMemory"), which ended BACKCORD on Windows.
- `src/errors.rs` (new), `src/window/compositor.rs` `request`, `src/lib.rs`
  `Headless::new`: the device's uncaught errors and its loss go to the app's
  log (`set_error_report`; the first ten, then one in a thousand) rather than
  wgpu's default, a panic: the frame an error spoiled is dropped and the next
  one drawn.
- `src/errors.rs`, `src/window/compositor.rs` `present` and
  `configure_surface`: once the windows' device is lost (`device_lost`)
  nothing is asked of it, and the app hears (`on_device_lost`), to close
  its windows and open them on a new device. Stock, wgpu panicked presenting
  the frame, or iced asked for another one for ever.
- `src/errors.rs` `guarded`, `src/window/compositor.rs` `present` and
  `screenshot`: a panic of wgpu's as the device is lost or out of memory in
  the middle of a frame is caught, and out of memory counts as lost.
  `panic_is_the_devices` tells the app's panic hook which those are;
  `pretend_device_lost` is the test display's.
- `src/ahead.rs` `wait_for_card`: after a loss, waits until an adapter that
  isn't WARP is there, and keeps it for the next window.
- `src/window/compositor.rs` `screenshot`, `src/lib.rs` `Renderer::release`:
  a screenshot of a window without pixels, a minimized one, gives back its
  renderer's pictures, layers, buffers and staging belt, and comes back
  empty. `give_back` then sends the card commands that do nothing, once a
  second for four seconds: NVIDIA's driver keeps what was let go of, in the
  process's memory too, until some come. `src/primitive.rs`
  `Pipeline::rest`: before each, the primitives' pipelines let go of what
  nothing draws any more, as `trim` has them do only when a frame ends, and
  the commands go on until four seconds after the last of it went. The same
  begins with the first frame that lacks a video, or a shader's box, the last
  one had (`Resting`, one thread for each window): a still window brought no
  commands, and kept a stream's memory until something moved in it.
- `src/settle.rs` (new), `waits` in `src/belt.rs`, `src/image/cache.rs`,
  `raster.rs`, `frames.rs` and `atlas/pages.rs`: pictures, empty textures and
  large upload buffers no frame uses go as a frame ends, two to five seconds
  later, so in a window that then stood still they stayed until something
  moved. A frame now says until when it keeps 1 MiB or more of them, and the
  client is asked for one more frame by then (`on_waiting`, `next`), if none
  came by itself; at most two until nothing waits, and none, nor a timer, in a
  window that keeps nothing. Nothing goes sooner than before, but for a large
  upload buffer, counted from its last use rather than from when it came back.
- `src/swap.rs` `draw_part`, `next_parts`: a widget's own quads, gradients
  and pictures that move by themselves are noted in their layer
  (`src/layer.rs` `Part`: where they are, their transformation and fade),
  and new ones, as many of the same kinds, take their places before the
  layers are presented again. A quad of such a part that shows nothing keeps
  its place. A recording (`src/ghost.rs`) holds the part, and goes on from
  what it showed last. A part may have laid out words too (`Shape::Text`,
  which holds its paragraph, `ghost::Held`): `Layer::text` is a `RefCell`
  for them, and a presented frame with new words prepares the letters again,
  those that stayed kept.
- `src/canvas.rs` (new), `draw` and `present` in `src/lib.rs`: a window
  whose frames only swap pictures or parts (`src/swap.rs`) three times in a
  row is drawn on a texture of its size that stays, only where they changed
  (`swap::apply` says where; a shader's own box too, unless it says it's the
  picture it drew last, `Primitive::drawn`; neither under a solid card,
  `covered::shown`), and copied to the
  screen's, whose textures hold nothing once shown. Drawn whole on the
  screen, as without it: a frame that changes over a third of the window, one
  with meshes, a window drawn anew but for the first time after a frame on
  the canvas, and every frame while there's no canvas. The texture takes four
  bytes a pixel and goes three seconds after the last frame on it, or as the
  window is minimized or closes; frames further apart than that never ask
  for one, nor does a caret that blinks with nothing else moving
  (`Pace::blinks`), which doesn't keep it either. A thread (`backcord-gpu-canvas`) makes it
  and its shader and lets go of it; one that can't be made spoils no frame
  (`errors::tried`), and is asked for again after a minute. A screen that
  can't be copied to has none. Where but one small frame comes between two
  large ones, it goes to the screen too (`Pace::short`). Its ground is filled by a shader
  (`src/shader/ground.wgsl`), as a pass clears all or nothing.
  `BACKCORD_CANVAS=0` as the client starts has it off.
  `cargo test -p iced_wgpu -- --ignored canvas` compares the pixels with
  whole frames' on the graphics card.
- `src/canvas.rs` `rests`, `src/window/compositor.rs` `present`: a frame
  whose changed pictures and parts are all wholly under solid boxes (the
  window under Settings' card) isn't drawn or presented, on Windows, which
  keeps what a window showed. What changed is put in the layers all the same,
  so the next frame drawn has it. Round corners, shadows and see-through
  cards hide nothing. Never with a shader in the window, a picture or letter
  still to come, a copy asked for the glass, or anything else than such
  changes since the frame on the screen. With `BACKCORD_CANVAS=0`, never.
- `src/quad.rs`, `src/text.rs` and `src/image/mod.rs` `render`: boxes,
  letters and pictures that don't reach the place being drawn are left out.
  `src/text.rs` `stays`: while nothing was drawn in the window's layers since
  the last frame, its letters aren't compared with that frame's.
- `src/window/compositor.rs` `MEMORY_BLOCK`: the card's memory is asked for
  4 MiB at a time, not 8, so less of it waits half empty. Measured on NVIDIA's
  driver, each byte of the card's a process holds is also a byte of its own
  private memory.
- `src/image/frames.rs` (new), `src/image/cache.rs`, `src/image/raster.rs`
  `trim`, `src/image/atlas.rs` `exactly` and `clear`: a picture of 640 by
  360 or more, or larger than an atlas layer, has a texture of its exact
  size, written over by the next of that size once it's drawn no more. A
  video's next frame, known by its place among the large pictures drawn, is
  written over the last one in the frame that draws it: one texture for a
  video, where two or three took turns.
  Stock, each video frame took room in the shared atlas, which grew and
  copied itself for it, and a 4K one was cut into pieces.
  `Pool::ended`: a video that ends lets go of its texture in the first
  frame without it, not at the next sweep.
- `src/covered.rs` (new), `render` in `src/lib.rs` and `src/quad.rs`,
  `src/canvas.rs`: a layer behind solid boxes of the layers over it is drawn
  only where it shows, in six places at most (the window round Settings'
  card), and not at all wholly behind them (a wallpaper or the chat under a
  full page); so is a large box behind others of its own layer. All of it is
  prepared, so nothing is uploaded again as it shows. The scissor cuts, so
  the pixels are the same. Stock filled those hidden, to be painted over.
- `src/tally.rs` (new): what a frame had the card draw, counted while the
  client asks (`crates/backcord-iced/src/perf.rs`).
- `src/image/atlas/pages.rs` (new), `src/image/atlas.rs` `DEFAULT_SIZE`:
  small pictures share pages of 1024 by 1024, 4 MiB, each a texture of its
  own, made as a picture needs one; one empty for three seconds goes, but
  the first while the others are more than three quarters full. Every ten
  seconds a page less than a quarter full is emptied where the others have
  four times that free (`Shelf::sparse`): its pictures are uploaded again on
  those, from their handles, in the next frame. Stock had one texture with layers of 2048, 16 MiB, taken by
  every window at once, and made it again, copying every layer, for each
  layer more, in the middle of a frame.
- `src/image/cache.rs` `CHUNK_SIZE`, `src/lib.rs` `submit`: pictures are
  uploaded through a staging belt of their own with chunks of 1 MiB. In the
  frame's, of 100 KB, each moving avatar of 128 by 128 took a chunk alone,
  a GPU buffer mapped and given back for each, each frame.
- `src/image/cache.rs` `Instance::upload`: the image worker looks each
  millisecond whether the GPU has its picture. Stock, it waited in wgpu's
  `poll`, which holds the locks a frame needs to be submitted and shown
  (`fence` and `snatchable_lock` in wgpu-core 27), so the window stood
  still meanwhile.
- `src/buffer.rs` `Gathered`, `Kept`, `src/quad.rs`, `src/image/mod.rs`: the
  quads of every layer are in one buffer, their gradients in another and the
  pictures' places in a third, and all layers read the same uniforms. Only
  what differs from the last frame is written, or all of it after an error of
  the device's. Stock had buffers of its own for each layer, at least 64 KiB
  each on Direct3D 12, and wrote them all each frame.
- `src/layer.rs` `draws_nothing`: a quad with no colour, border or shadow to
  see, a button's at rest, isn't drawn. Stock blended each of its pixels with
  nothing.
- `src/image/raster.rs` `trim`: once a new picture came, those that very
  frame didn't draw go. Stock kept any drawn since it last looked, so each
  moving picture had three places on the card. `SWEEP`: they're looked for every
  two seconds too. Stock looked only once a new one had come, and kept a
  closed picture's texture until two more did.
- `src/text.rs` `prepare`: glyphs go through the frame's staging belt, not one
  for each group of text (`vendor/cryoglyph`, change 4).
- `src/window/compositor.rs` `FRAMES_AHEAD`: two frames may wait to be
  shown, not one, so one that takes more than a refresh, processor and card
  together, isn't missed on the screen. It costs a third buffer of the
  window's size.
- `src/primitive.rs` `ready`, `can_wait`, `Windows`: a primitive's pipeline
  can be made on a thread (`backcord-gpu-shaders`) while the app draws
  something else, or nothing, in its place; stock compiled its shaders in
  the first frame that drew it. And pipelines are kept by their own type:
  stock kept them by the primitive's, so two primitives with the same
  `Pipeline` each had one.
- `src/ahead.rs`, `src/window/compositor.rs`: on Windows, WARP, which
  draws on the processor, isn't taken unless `WGPU_BACKEND` is set: without
  another adapter the compositor fails, and the app draws with tiny-skia.
- `src/image/raster.rs` `set_packed`, `src/image/cache.rs`: a
  `Handle::Bytes` may hold a picture the app keeps packed, which it says how
  to read: measured from its start alone, and unpacked in the frame that
  uploads it. Stock keeps a large picture's pixels in memory for as long as
  it's drawn, though the card has them.
- `src/image/cache.rs`: pictures up to 4K (`MAX_SYNC_SIZE`) are uploaded in
  the frame that draws them. A 1080p video frame comes as a new handle each
  frame; uploaded on the worker, it was never ready before the next one
  replaced it, and the stream never showed.
- `src/enabled.rs` (new), `src/window/compositor.rs` `with_backend`,
  `src/lib.rs` `Headless::new`: the renderer starts only once
  `set_enabled(true)` says it may, as the app does when its GPU setting is
  on. The client's build has both renderers, and iced's choice between
  them reads only `ICED_BACKEND`; off by default, a CPU start and the
  tests never start a GPU.

- `src/ahead.rs` (new), `src/window/compositor.rs` `request_from`: on
  Windows the instance is Direct3D 12's alone, and it and its adapters are
  found once: on a thread of their own (`start_ahead`,
  `backcord-gpu-start`) when the app asks before its window is made, or as
  the window needs them. That thread also makes the device and pipelines of
  the card the window most likely draws with (`compositor.rs` `make`), used
  when the window's surface takes that card; the pipelines are made again
  if its format or antialiasing differ, and all of it if the card does.
  `start_ahead` takes what to call after each step (`Step`), for the log's
  `startup:` line, and starts nothing while what it found before waits;
  `let_go_ahead` drops that when no window opened. With no such adapter, an instance of every backend is made, as stock does.
- `src/engine.rs` `Engine::new`, `src/quad.rs` `Pipeline::new`,
  `src/text.rs` `Pipeline::new`: the plain and the gradient quads', the
  pictures' and the text's pipelines are made at once, on four threads, as
  compiling their shaders is most of the work and the window waits for all of
  them. wgpu-hal's Direct3D 12 keeps no lock while it compiles. The text's was
  made in the first frame, on the window's thread. The meshes' are made with the first mesh drawn
  (`Engine::triangles`): BACKCORD draws none.
- `src/memory.rs` (new), `src/window/compositor.rs` `present`: what the
  renderer's buffers and textures take on the GPU, by name (`gpu_memory`,
  and every label's count and bytes, `last_gpu_memory`), read in the next
  frame when the app asks.
- `src/image/cache.rs`: the image worker's thread has a name,
  `backcord-gpu-images`.
- `src/text.rs` `State`: one scaler context (`swash`) for every glyph drawn,
  so its fonts and hinting instances stay between texts and frames, as
  iced_tiny_skia's patch 16. Stock made one for each layer's text each frame.
- `src/text.rs` `Slot`, `Upkeep`, `same`, `src/errors.rs` `count`: a group's
  text is drawn again as it was prepared while its words (by identity, not
  `==`), places, colours, clip, transformation, scale and window size stay.
  Preparing marks its glyphs in use in the atlas the windows share, and only
  `TextAtlas::trim` takes the marks away, so a kept text's glyphs can't be
  evicted before one; a trim is a new version, after which every window
  prepares all its text once. It comes after a frame that prepared some text,
  when four frames' worth of words changed, after 120 such frames, or when
  the atlas is full. Growing moves no glyph. An error of the device's has
  everything prepared again. `text_layers` counts the groups prepared and
  kept. Stock prepared every text each frame, for a spinner's turn too, and
  trimmed after each; and a text that found no room shifted those after it
  onto each other's layers. The pixels are compared with a new renderer's by
  `kept_text_looks_as_text_prepared_anew`, ignored as it starts the graphics
  card.
- `src/text.rs` `plan`, `follow`, `split`, `Slot::shift`: a group that only
  moved, as a scrolled list does, by whole pixels, is drawn as prepared with
  the render pass's viewport moved, and its scissor, which stays, cuts it at
  the layer's edges. Preparing looks up and writes every glyph the list
  shows. Only the texts that came since, or that the edges cut when the rest
  were prepared, are prepared, in a renderer of their own (`Slot::edge`); all
  are again once those are more than a third, or when a text in view changed,
  went or moved otherwise. Texts that overlap stay together, in their order;
  one that changes under a text drawn as prepared has that one prepared with
  it (`under`), as the edges' renderer is drawn last.
  A step that isn't whole pixels prepares all, as before. A text the last
  frame didn't draw the same is prepared with those at the edges, so a label
  whose colour changes on each frame is prepared alone, whether its list
  moves or not. Tests count the texts prepared over a scroll.
- `src/text.rs` `Mark::reaches`, `band`, `Slot::lowered`, `State::roomy`: a
  text more than a quarter of its layer's height that the layer's top or
  bottom cuts (a long message) is prepared a quarter of that height past
  them, for a scroll to move it too, and again once the scroll used that up;
  before, all its lines in view were prepared on each frame. The part above
  the window's top needs a place below 0, which cryoglyph cuts away: these
  texts are prepared lower, for a viewport twice as tall, and drawn higher by
  as much. A card with no room for that viewport has them at the edges.
- `src/text.rs` `settled`, `whole_down`: a text's place loses what f32's
  arithmetic added (1/64 of a pixel at most), and above the window's top is
  rounded away from it as it is below. Stock cut its fraction off, so at 125%
  or 150% a row a hair under a whole pixel was drawn one higher than on the
  frame before.
- `src/text.rs` `State::find_slot`: a group finds its own slot by its words
  when layers before it came or went (a picture scrolled into view, a bar
  under the pointer), rather than take its neighbour's and prepare again.
- `src/fade.rs` (new), the `draw_*` methods in `src/layer.rs`: `set_fade`,
  a part of its alpha that every quad, text and picture drawn keeps, for a
  group fading in.
- `src/ghost.rs` (new), the drawing methods in `src/lib.rs`: `record` notes
  the layers, quads, words and pictures drawn, and `replay` draws them again
  once what drew them is gone. Text fields, meshes and primitives aren't
  noted.
- `src/swap.rs` (new), `present` in `src/lib.rs`, `Layer::images` (now a
  `RefCell`): new frames of moving pictures take the last ones' places in the
  layers of a window already drawn, which are drawn again as they are. A
  recording (`src/ghost.rs`) drawn again shows its moving pictures' newest
  frames.
- `src/corners.rs` (new), `fill_quad` in `src/lib.rs`: Appearance's corner
  roundness, `set_corner_scale`, scales every quad's corners, and
  `set_round_scale` circles and pills (corners at least half the short
  side); `draw_raster` in `src/layer.rs` scales pictures' corners the same.
- `src/window/compositor.rs` `request`: on Windows, DX12 presents through
  DirectComposition (`Dx12SwapchainKind::DxgiFromVisual`, unless
  `WGPU_DX12_PRESENTATION_SYSTEM` says otherwise), a DX12 adapter is taken
  before wgpu's own pick, Vulkan, and the surface's alpha is premultiplied.
  Stock, the swap chain was made on the window's handle, or on Vulkan,
  both opaque, and the transparent game overlay came out black.
- `src/text.rs` `STRETCHED`: a text in something that grows or shrinks is
  drawn from its letters at rest, stretched (`vendor/cryoglyph`), between
  half and one and a half times its size. Stock made every letter again at
  each frame's size.
- `src/timing.rs` (new): how long each part of a frame's drawing took, which
  the client writes to its log for a late one.
- `src/glass.rs` (new), `draw` and `submit` in `src/lib.rs`: a small copy of
  the window for the frosted glass over it, drawn with a frame it presents
  and read on a thread. `screenshot` made the window's thread wait for the
  GPU and copy every pixel.
- `src/lib.rs` `LETTERS_A_FRAME`, `on_unfinished`: while frames follow one
  another, letters never drawn before take at most 1.5 ms of each and the
  others come in the next, which the client is asked for, also when the frame
  that left them out trims the atlas (`Upkeep::due` in `src/text.rs`).
