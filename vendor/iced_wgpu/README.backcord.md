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
