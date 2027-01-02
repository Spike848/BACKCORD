# BACKCORD's iced_tiny_skia

This is iced_tiny_skia 0.14.1 from crates.io under its original MIT licence
(as the crate's manifest declares; the published crate ships no licence
file). The iced client (`crates/backcord-iced`, docs/iced-client.md) draws
with it on the CPU; the root `Cargo.toml` patches it in through
`[patch.crates-io]`, and `crates/backcord-iced` pins iced to 0.14.0 so the
two stay matched.

Stock, it copies and converts every picture on screen, draws pictures,
glyphs and most quads through tiny-skia's f32 pipeline and a window-sized
clip mask, and draws a scaled video frame at a core's whole cost. Changes,
marked `BACKCORD port` in the source and numbered there:

1. `raster.rs`: an `Rgba` handle's pixels are taken to be premultiplied BGRA
   already, as the client decodes pictures (`chat::set_pixel_buffers`), and
   drawn from the handle's bytes. Stock, the raster cache made a converted
   copy of each and kept it only while it was drawn in the last frame's
   damage.
2. `blit.rs`: pictures drawn at their own size, and glyphs, are copied onto
   the frame source-over, clipped to a rectangle, with the corners cut to
   the image's `border_radius` (stock ignores it). Only at scale factor 1
   and whole-pixel positions; anything else takes the stock path.
3. `engine.rs` `draw_quad`: a plain one-colour rectangle is filled inside
   the clip, with no mask and no anti-aliased path.
4. Clip masks are only ever rectangles here, and none is kept: patch 32
   draws inside the rectangle instead.
5. `engine.rs` `draw_text`, `text.rs`: text is clipped by its rectangle in
   the blit, with no mask.
6. `raster.rs`: the one-to-one copy also takes partly transparent pictures
   (offline avatars, nameplates).
7. `blit.rs`, `engine.rs`: each corner its own radius, for a card's banner,
   round at the top only.
8. `blit.rs` `gradient`, from `draw_quad`: a linear-gradient quad on whole
   pixels without border or shadow is filled directly inside the clip, as
   tiny-skia's `SpreadMode::Pad` gradient colours it.
9. `window/compositor.rs` `merged`: any two damaged regions merge when that
   costs no more than drawing both (how it's counted: patch 31), so a
   scrolled list is one region a frame.
10. `raster.rs`: a picture drawn scaled with a `border_radius` is filled as
    its rounded rectangle (`engine::rounded_rectangle`, now `pub(crate)`)
    with the picture as a pattern; stock filled the whole rectangle.
11. `engine.rs` `draw_quad`: a shadow is drawn only inside the clip, and
    only outside the quad's body when the fill is opaque; stock laid the
    whole shadow again over what was drawn for every damaged region.
12. `engine.rs` `draw_quad`, `blit.rs` `gradient`: a one-colour quad with
    round corners on whole pixels, or an opaque border round an opaque
    fill, is filled as patch 8's gradient of one colour; an opaque row clear
    of the corners is one copy.
13. `video.rs` (new), `raster.rs`, `lib.rs`: a hook the app sets once
    (`video::set_hook`) is handed each unrotated picture before the blit,
    with the clip and the target, and may draw it itself. The client's hook
    (`crates/backcord-iced/src/video.rs`) copies or scales its video frames
    with libyuv, which the libwebrtc archive already links in; anything it
    declines draws as before.

14. `window/compositor.rs`: each past frame's layers are kept with the
    background colour they were drawn on, and a buffer whose background
    differs is drawn whole. Stock kept one colour for all of them, so after
    the window's background changed (a new theme), the next buffer, two
    frames old, kept the old background wherever nothing else changed.

15. `layer.rs` `Layer::damage`, `engine.rs` `shadow_reach`: a quad's
    damage takes in its shadow's reach. Stock counted the quad's bounds
    alone, so when a raised panel shrank or moved (the mention suggestions
    narrowing from "@" to "@B"), its old shadow stayed outside the new one.

16. `text.rs` `Pipeline`, `draw`: one `SwashCache`, the scaler context,
    serves every glyph drawn, keeping its fonts and their hinting
    instances. Stock made one for each text drawn, so every glyph missing
    from the glyph cache set its font's hinting up again, running the
    font's programs, at several times the cost of rasterizing it: a busy
    channel's new names and messages spent most of their glyphs' time
    there.

17. `engine.rs` `draw_quad`: a shadow's pixels are worked out once for its
    whole reach and, when it's small (a hover bar's, at most 32 Ki
    pixels), kept (how many: patch 28), by size, place within a pixel, corners,
    blur, offset and colour. Each frame copies the bands it
    needs from them. Stock, and with patch 11, every pixel was worked out
    again each frame, so the hover bar moving with a scroll, or a menu
    over a scrolling list, paid for its shadow in full every frame.

18. `engine.rs` `draw_quad`, `Sliced`, `blit.rs` `over`: a shadow is kept
    as its nine slices: the corners whole, each edge one row or column
    across, and its middle one pixel, which the straight stretches of its
    edges and its middle repeat exactly, so a 1400 px card's keeps a few
    thousand pixels and any shadow is kept, not only small ones. Each band
    is copied from it directly, source over; patch 17 filled the bands
    through tiny-skia's pattern pipeline, and a large shadow was worked
    out pixel by pixel again each time it was drawn. An opaque gradient
    counts as an opaque body, which the shadow isn't drawn under. Tests
    in `engine.rs` compare it with the shadow worked out whole.
19. `blit.rs` `fill`, `blit`, `engine.rs`, `raster.rs` `Opaque`, `lib.rs`
    `Renderer::draw`: a region's clear and a plain one-colour quad are
    written into the frame directly, in place or source over, not through
    tiny-skia's fill pipeline. A picture remembers whether it has any
    pixel that isn't opaque, kept while the picture is in the frame's
    layers, and an opaque one is copied without looking at each pixel's
    alpha. A test in `blit.rs` covers the fill.
20. `lib.rs` `Renderer::draw`, `covered`, `within_corners`: a region that
    one opaque quad covers whole, clear of its rounded corners (each a
    square of its radius), starts with that quad: what layers and quads
    come before it is hidden, so they and the clear are skipped. A test
    covers the corners.
21. `engine.rs` `draw_quad`: a quad of no colour (an outline drawn over a
    card) fills nothing and only its border is drawn. Stock, its whole
    area went through the anti-aliased path and the clip mask. A test
    draws one clipped.
22. `timing.rs` (new), `window/compositor.rs` `present`: a hook the app
    sets once (`timing::set_hook`), only while its frame trace is on, is
    told of each frame presented: waiting for a buffer the compositor let
    go of, the damage diff, the draw, the present, and the damaged regions
    and their area, and the area patch 23 told the compositor of. Without
    a hook no clock is read.
23. `window/compositor.rs` `present`, `physical`: the compositor is told
    only what differs from the frame presented last (`present_with_damage`
    with those regions in the buffer's pixels), as Slint's software
    renderer tells it its dirty region. Stock presented the whole window as
    damaged on every frame, so a compositor that copies a shared-memory
    buffer into its texture on each commit (Hyprland does so on its main
    thread, Weston at each repaint) copied the whole window for a scrolled
    member list. The draw's own damage is against the buffer's older frame
    (two back, with two buffers), so the compositor's is worked out against
    the last one presented, unless the buffer is that one.

24. `raster.rs` `Resized`, `blit.rs` `resized`, `engine.rs` `trim`: a
    picture drawn unrotated at a size other than its own (every picture at
    a zoom other than 100% or a desktop scale of 125%) is put on whole
    pixels, its corner on the nearest and its size rounded (so a list
    scrolled by fractions of a pixel doesn't change it), scaled once to
    them (bilinear, in integers, as tiny-skia's filter samples) and copied
    in like one at its own size from then on. The copy is kept while the
    picture is in the frame's layers at that size, drawn or not, and goes
    with the first frame it isn't. Stock, and with patches 2
    and 10, such a picture went through tiny-skia's pattern pipeline in
    f32 on every frame: at 110% a scrolled frame of a picture-heavy channel
    took 17 ms to draw rather than 1. Tests in `blit.rs`.
25. `engine.rs` `whole_pixels`: at a scale other than 1, a quad that patches
    8 and 12 would fill directly but for not lying on whole pixels has each
    edge put on its nearest pixel's (so quads that meet still meet), and
    its border a whole number of pixels, one at
    least. Stock, each went through the anti-aliased path and the clip
    mask. A test in `engine.rs`.

26. `enabled.rs` (new), `window/compositor.rs` `with_backend`, `lib.rs`
    `Headless::new`: `set_enabled(false)` keeps this renderer from
    starting, as the app does when it draws with the GPU in a build that
    has both, so a GPU that fails to start is an error rather than a
    window drawn by this renderer from pictures made for the other. iced's
    own choice between the two reads only `ICED_BACKEND`.

Unmarked lines are iced's. Updating iced means taking the new
iced_tiny_skia and carrying each marked change over.

- `src/text.rs` `settled`, `whole_down`: a text's place loses what f32's
  arithmetic added and is rounded the same way above the frame's top as under
  it, as in iced_wgpu's `text.rs`: a row scrolled at 125% or 150% keeps its
  shape and doesn't jump a pixel. A test in `text.rs` moves one a pixel at a
  time.

- `src/fade.rs` (new), the `draw_*` methods in `src/layer.rs`: `set_fade`,
  a part of its alpha that every quad, text and picture drawn keeps, for a
  group fading in.
- `src/ghost.rs` (new), the drawing methods in `src/lib.rs`: `record` notes
  the layers, quads, words and pictures drawn, and `replay` draws them again
  once what drew them is gone. Text fields and meshes aren't noted.
- `src/corners.rs` (new), `fill_quad` in `src/lib.rs`: Appearance's corner
  roundness, `set_corner_scale`, scales every quad's corners, and
  `set_round_scale` circles and pills (corners at least half the short
  side); `draw_raster` in `src/layer.rs` scales pictures' corners the same.
27. `text.rs` `GlyphCache::allocate`: a glyph that draws nothing (a space)
   or that swash can't draw is kept as an empty entry, so it isn't asked of
   swash again on every draw.
28. `engine.rs` `Shadows`: of patches 17 and 18's shadows, up to 64 shapes
   are kept, each apart from its colour (its last four, at most a megabyte
   in all), and the one drawn longest ago goes first. With eight kept, first
   in first out, a frame with more (neon glows take two to each person
   speaking) worked every one of them out again, and a glow whose colour
   moves (a super reaction's) did so on each frame: a square root and a
   curve for each pixel, where a new colour is one multiplication. A region
   that shows none of a shadow works none out. The pixels are the same.
   Tests in `engine.rs` count what's worked out.
29. `text.rs` `draw`, `Glyph`: a line clear of the clip has none of its
   glyphs looked up. Stock looked up all of a text's for any part of it
   drawn again: a long message's or code block's for the strip that changed.
   Each glyph drawn asks the glyph map once, not three times (it says itself
   when it was last drawn). Tests in `text.rs` count the glyphs asked for.
30. `layer.rs` `damage`, `changed`, `same_image`, `engine.rs` `draw_text`:
   what differs between two frames. Layers, and what's in each, are matched
   from the start and from the end, so one more or one fewer damages where it
   is. Stock paired them by their place in the list: a row's hover, a tooltip
   or a particle more moved all after it along, and most of the window was
   drawn again. A layer that comes, goes or changes its bounds damages where
   its contents show, not its bounds, and nothing outside a layer's bounds
   counts, so a moving picture scrolled out of its list draws nothing.
   Pictures are the same when their handles' ids are; stock then compared
   their pixels too, reading every picture on the screen on every frame. A
   text placed by its middle or end is damaged where it shows, and drawn
   inside its clip. Tests in `layer.rs`.
31. `window/compositor.rs` `merged`, `walk`: two regions merge when one round
   both has no more pixels than the two, and what looking through the layers
   once more costs, by how much is in them. Stock, and with patch 9, any two
   merged that took in less than 20,000 pixels more, one after another, so a
   few dozen small moving parts became the window. At most 64 regions. Tests
   beside it count regions and their area.
32. `engine.rs` `clipped`: a path, or a turned picture, that reaches out of
   the clip is drawn on a copy of the part of the frame it shows in, a strip
   of at most 64 Ki pixels at a time, and copied back. Stock drew all of it
   through a mask of the window's size, so a card's see-through edge cost its
   whole area for each small region on it; and the mask was filled anew for
   each layer in each region, whether or not it was used. The mask (a byte
   for each of the window's pixels) is gone. A turned picture's corners are
   drawn when only they are in the region. A test in `engine.rs`.
33. `text.rs` `Kept`, `GlyphCache`, `trim_cache`: glyphs are let go when
   enough new ones have been made, not after 300 frames without them: a small
   part moving for a second or two emptied the cache of all others, and the
   next scroll or hover rasterized them all in one frame. Each is rasterized
   once and coloured for each colour it's drawn in, so a name whose colour
   moves isn't rasterized on every frame. Texts laid out as they're drawn
   stay likewise, where stock dropped each one a frame didn't draw. Enough
   new ones is 4,096, or 8 MiB of them, which some emoji take. Tests in
   `text.rs` count what's rasterized.
34. `blit.rs` `resized`: each source row is stretched once and kept for the
   rows sampling it, and two rows are mixed at a time with no branch. A
   picture that grows is scaled anew on every frame. The pixels are the same;
   a test compares them with each worked out by itself.
35. `window/compositor.rs` `present`, `layer.rs` `Clone`: a frame in which
   nothing differs shares the last one's layers, which stock copied, and any
   other is kept in the room of the oldest, not newly allocated. Regions are
   merged once when the buffer is the one shown.
36. `raster.rs` `MOST_KEPT`, `blit.rs` `resized_part`: a square-cornered
   picture that covers more than four times the frame's pixels has only what
   shows of it scaled, as it's drawn, and no copy kept. With patch 24 the
   picture viewer's, at eight times its fitted size, was scaled whole at each
   step of the zoom: hundreds of megabytes. So has one larger than the
   frame that covers more than four times what shows of it, unless its copy
   is there already: a GIF zoomed in the profile editor's cropper was scaled
   whole for each of its frames. The pixels are the same. A test in
   `raster.rs`.
37. `layer.rs` `same_text`: two paragraphs are the same when they're one
   allocation, as in iced_wgpu's `text.rs`. Stock compared their sizes and
   not their words, so where rows changed places a name as wide as the one
   before it wasn't drawn. A test in `layer.rs`.
38. `lib.rs` `Renderer::draw`, `whole_region`: a damaged region is drawn
   again as every pixel it reaches into. At a scale that leaves its edges
   within a pixel the clear rounded them, and an anti-aliased or partly
   transparent quad had also drawn in the pixel past them, so a closed
   menu's bottom row stayed on the screen. A test in `lib.rs`.
39. `engine.rs` `Falloff`, `LARGE_SHADOW`, `blit.rs` `over_row`: a shadow of
   more than 16 Ki pixels to keep, a wide glow round something small, isn't
   kept: it's worked out as it's drawn, only where it shows and is dark
   enough to change a pixel. With patch 28 a theme's two glowing eyes took
   more than all the room there is for shadows, so each threw the others out
   and 730,000 pixels were worked out again on every frame. A shadow is worked
   out and coloured, and a see-through row (a panel, a picture, a gradient)
   laid, eight pixels at a time where the processor has AVX2, four elsewhere.
   The pixels are the same. Tests in `engine.rs` compare a wide glow with the
   shadow worked out whole and each colour with tiny-skia's, and one in
   `blit.rs` every alpha with `over`.
40. `hidden.rs` (new), `lib.rs` `Renderer::draw`: a region is cut round the
   opaque pictures in it, and what's under one isn't drawn there, as patch
   20 has it for an opaque quad over the whole region. A moving GIF had the
   wallpaper, its glows and the see-through panels drawn again under each of
   its frames, which hid them all. Only where that saves more pixels than
   looking through the layers for the parts round it costs. Not where a
   turned picture shows, whose pixels round otherwise with where it's cut. The pixels are
   the same; a test compares them with everything drawn, at three scales.
41. `engine.rs` `Glows`: a wide glow (patch 39) that was laid over four times
   its own pixels, in the same place and colour, is worked out whole and kept,
   two megabytes of them at most, so a picture moving over it copies its rows
   in. One that breathes never gets there and is worked out as before.
   Tests in `engine.rs`.
42. `engine.rs` `picture_clip`, from `draw_image`, `hidden.rs`: a picture
   larger than its own clip (a cropped one) draws inside it alone, as on the
   GPU. Stock left the clip out: the wallpaper, cut to the window's shape, was
   drawn over the title bar too, with no veil on it. Test in `hidden.rs`.
