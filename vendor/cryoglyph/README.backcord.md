# BACKCORD's cryoglyph

This is cryoglyph 0.1.0 from crates.io under its original MIT, Apache-2.0 or
Zlib licence (`LICENSE-MIT`, `LICENSE-APACHE`, `LICENSE-ZLIB`), without its
benchmarks, examples and samples. `vendor/iced_wgpu` draws the iced client's
text with it; the root `Cargo.toml` patches it in through
`[patch.crates-io]`.

Six changes, marked `BACKCORD port` in the source:

1. `src/lib.rs`, `src/text_render.rs`, `src/cache.rs`, `src/shader.wgsl`:
   `TextArea::stretch` draws a text's glyphs larger or smaller than they were
   made, smoothly and between whole pixels. Stock makes every glyph again at
   each size, so a panel that grows as it opens had all its letters drawn by
   the processor and sent to the graphics card in every frame: 10 to 25 ms of
   the 6 a 160 Hz screen gives. `TextArea::rest` says where the text rests,
   so the glyphs stretched are those it's drawn with once it does.
2. `src/text_atlas.rs` `TextAtlas::left`, `left_out`: how long a frame may
   spend making glyphs it doesn't have yet; the others are left out, and the
   renderer asks for another frame to draw them in. Stock makes them all in
   the frame that first needs them: 18 ms for a list of names each in a font
   of its own.
3. `src/text_atlas.rs` `grow`: a texture out of room is copied into a larger
   one by the GPU. Stock made every glyph in it again and sent them all: 14
   to 18 ms on a name list's first showing.
4. `src/text_render.rs` `prepare`, `src/text_atlas.rs` `vertices`: glyphs go
   to a renderer's buffer through what the caller gives it, the frame's own
   staging belt, and are written in room all of an atlas's renderers share.
   Stock, each renderer had a belt and room of its own: a list with its edges
   apart, and each group of text in the window, held several.
5. `src/text_render.rs` `TextRenderer::area`: where all its glyphs are, for a
   frame drawn again only in part to leave out the text that's elsewhere.
6. `src/cache.rs` `Cache::make_pipeline`, `pipelines`: the pipeline can be
   made before the first renderer asks for it, and how many were made. Stock
   compiled its shaders in the first frame, on the window's thread.
