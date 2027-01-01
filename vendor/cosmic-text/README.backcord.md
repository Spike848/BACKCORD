# BACKCORD's cosmic-text

This is cosmic-text 0.15.0 from crates.io under its original MIT or
Apache-2.0 licence (`LICENSE-MIT`, `LICENSE-APACHE`), without its tests,
benchmarks, sample fonts and screenshots. iced shapes the iced client's text
with it; the root `Cargo.toml` patches it in through `[patch.crates-io]`.

Changes, marked `BACKCORD port` in the source:

1. `src/font/fallback/mod.rs`, `src/shape.rs`: `Fallback::missing`, a hook
   called with each cluster of a shaped run that the default, script and
   common fallback fonts have no glyph for. The application names the
   families it chose for the cluster's characters, which are tried next,
   before the rest of the database, and may look for a font for the others.
   Stock, cosmic-text finds fallback fonts only per script, among the fonts
   already loaded, so a character of the Common script (𝔟, ⓒ, ⠃) that none
   of them has drew as a box, and one that some loaded font happened to have
   took that font, whatever it was. The iced client asks the system for a
   font per character (`crates/backcord-iced-kit/src/fonts.rs`).
2. `src/font/fallback/mod.rs`: the default family, and the script and
   common fallback families, match at the face nearest the text's weight.
   Stock, they matched only a face of exactly that weight, so semibold text
   skipped DM Sans (one variable face, weight 400) and Twemoji as named
   fallbacks and took whichever loaded face came first, such as a Chinese
   font's plain ❤ before Twemoji's.
3. `src/shape.rs`, `src/buffer.rs`: the blanks at a soft wrap all hang at
   the end of the line, as a browser's `white-space: pre-wrap` has them.
   Stock, one blank past the edge was left out and one more dropped, and the
   rest of a long run began the next line, which looked indented. Blanks
   after a written line break stay. A cursor among those left out is at the
   end of the line they hang from (`Buffer::layout_cursor`), not at the
   paragraph's start.
4. `src/font/system.rs` `FontSystem::held`, `src/shape_run_cache.rs`
   `ShapeRunCache::held`: about the bytes and the count of the fonts and the
   shaped runs kept, for DevTools' memory table. `FontSystem::forget`: lets
   go of a font's faces and of what's cached of it. Stock, a face removed
   from the database stays in the cache, its file with it, for good: Font
   Loader's fonts were never let go of
   (`crates/backcord-iced-kit/src/fonts.rs`).
5. `src/shape.rs` `ShapeLine::turn_line`: a line also ends before a word
   that begins a span, where the text's direction turns, and doesn't fit.
   Stock ended a line only within a span, so in text that mixes Arabic or
   Hebrew with Latin words or numbers such a word ran out of the room. What
   it's joined to without a blank goes with it, and the blanks before it
   hang. A test in `crates/backcord-iced-kit/src/piece.rs`.
6. `src/shape/swap_glyphs.rs`, called by `shape_run` in `src/shape.rs`: a
   fallback font's glyphs take the missing ones' places in one walk of the
   run. Stock walked and moved it for each, so a word of thousands of Arabic
   letters held up the window. The glyphs are the same, one for one: the
   tests in `crates/backcord-iced-kit/src/swap_glyphs_tests.rs` compare the
   two ways.
7. `src/shape.rs` `ShapeLine::build`: the parts of a line that holds a
   paragraph's end other than a line break (U+2029, U+0085, U+001C to U+001E)
   all take the first one's direction. Stock asserted that they have the same,
   and a name or a title somebody else wrote ended BACKCORD. A test in
   `crates/backcord-iced-kit/src/paragraph_breaks_tests.rs`.
