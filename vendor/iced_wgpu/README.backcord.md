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
  renderer's pictures and staging belt, and comes back empty.
- `src/image/frames.rs` (new), `src/image/cache.rs`, `src/image/raster.rs`
  `trim`, `src/image/atlas.rs` `exactly` and `clear`: a picture of 640 by
  360 or more, or larger than an atlas layer, has a texture of its exact
  size, written over by the next of that size once it's drawn no more.
  Stock, each video frame took room in the shared atlas, which grew and
  copied itself for it, and a 4K one was cut into pieces.
- `src/image/atlas.rs` `DEFAULT_SIZE`: the shared atlas's layers are 1024 by
  1024, 4 MiB, rather than 2048, 16 MiB, which every window took at once.
- `src/ahead.rs`, `src/window/compositor.rs`: on Windows, WARP, which
  draws on the processor, isn't taken unless `WGPU_BACKEND` is set: without
  another adapter the compositor fails, and the app draws with tiny-skia.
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
  the window needs them. With no such adapter, an instance of every backend
  is made, as stock does.
- `src/engine.rs` `Engine::new`: the quads', triangles' and pictures'
  pipelines are made at once, on three threads, as compiling their shaders
  is most of the work and the window waits for all of them.
- `src/memory.rs` (new), `src/window/compositor.rs` `present`: what the
  renderer's buffers and textures take on the GPU, by name (`gpu_memory`),
  read in the next frame when the app asks.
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
- `src/fade.rs` (new), the `draw_*` methods in `src/layer.rs`: `set_fade`,
  a part of its alpha that every quad, text and picture drawn keeps, for a
  group fading in.
- `src/ghost.rs` (new), the drawing methods in `src/lib.rs`: `record` notes
  the layers, quads, words and pictures drawn, and `replay` draws them again
  once what drew them is gone. Text fields, meshes and primitives aren't
  noted.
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
