# The vendored toolkit

`vendor/iced_tiny_skia` and `vendor/iced_wgpu` are iced 0.14's renderers
with BACKCORD's changes, patched in through `[patch.crates-io]`; the crate
pins iced to 0.14.0 to match. Their `README.backcord.md` files list the
changes, and each is marked `BACKCORD port` in the source. The tiny-skia
ones draw pictures from the app's own pixels, copy pictures and glyphs onto
the frame directly, clip by rectangles instead of masks, merge damage only
where that draws no more than leaving it apart (so many small moving parts
stay small), match two frames' layers from both ends (so one thing more
damages only where it is), tell pictures apart by their handles, not their
pixels, keep glyphs until enough new ones are made and colour each from one
rasterizing,
draw video frames through the app's hook, keep each saved frame's
background with it so a theme switch repaints regions an older frame
painted in the old colour, count a shadow in its quad's damage so a
shrinking overlay leaves no shadow behind, keep each shadow worked out as
its nine slices and copy it in directly, write a region's clear and
plain fills into the frame directly, copy an opaque picture without
reading its alpha, start a region at the last opaque quad that covers it
whole, fill nothing for a quad of no colour (an outline over a card), draw
a picture at a size other than its own (all of them at a zoom other than
100%) from a copy scaled once to the whole pixels it covers and kept while
it's on screen, put quads on whole pixels at such a zoom, and
keep one scaler context for every glyph, so fonts' hinting is set up once
rather than for each text drawn; the wgpu ones fix two shader mistakes,
upload large pictures in the frame, and on Windows draw with DX12 through
DirectComposition, so a transparent window is. Each has a switch that keeps it
from starting, for the GPU setting (`renderer::choose`).

While frames follow each other and the pointer stays where it is, the widgets
are asked for the pointer's shape at most every 33 ms, not at each frame, and
always at the last one (`Pointer::rests` in `iced_runtime`): asking them all
took as long as drawing them. So a widget's `mouse_interaction` only answers;
what it must do each frame goes in `update`. A menu or tooltip that closed is
looked for no more as the window is drawn, and a message no longer has the
view from before it gone through once more. What builds the view costs the
most while a list scrolls, so what a list says as it moves waits where it can
(`widgets::Settle`): a picture that passes under the pointer is fetched
ahead of a click only once the list rests on it, and a report of the rows in
view that was put off is called off when a later one goes first.

`vendor/iced_winit` and `vendor/iced_runtime` run the windows. Patched, a
redraw that only moving pictures asked for updates and draws no widget: with
the GPU, each picture's new frame takes its last one's place in the layers the
renderer holds (`swaps.rs`, `iced_wgpu::swap`), which are drawn again. The
window is drawn whole whenever anything else asked, after any message or
event (but a move of the pointer no widget asked a redraw for: one that draws
otherwise under the pointer asks as that changes, which
`tests/pointer_moves.rs` checks on the main screens), when a picture was drawn in any way but as itself, and each second at
least while anything moves (`tests/frame_guard.rs` checks that nothing on the main
screens asks for more). A widget that draws a moving picture says so with `swaps::drew`, and
asks for its next frame through `swaps::asks`; one that holds its child's
redraws back runs it within `iced_runtime::pictures::without`. A widget whose
own quads or pictures move (Flaming buttons, the eyes' glow, Backy, a super
reaction's ring, the typing line, the Dynamic Island's glow, a ringing call's
pulse, what plays' bar, a song's on a profile, a field's caret, the rings of
those speaking, the microphone's level in the input menu and in Voice's
settings, a flowing name's letters, the bones of what loads, a camera's cubes,
the bar of files being sent, Audio Scope's trace, Snowfall's flakes and the other seasons', Cursor
Buddy, confetti, Idle Games' pictures, a Custom Icon that moves (`Pic`), a
notice's time left, the light on what Settings' search found)
draws them with `widgets::parts` of the kit,
and they're replaced the same way; Animated Background's shader is given its
new time (`swaps::drew_shader`), and a video upscaled or smoothed its newest
frame (`swaps::drew_video`). A moving background or home icon of the person's
own is a picture like the others (`moving.rs`). A part must paint as many shapes of the same
kinds each time, what doesn't show transparent, or the window is drawn whole;
so it is when one that asked wasn't drawn as a part, or stops. A line of text
that changes by itself is a part too: `widgets::part_text` reads its words on a
timer, and `widgets::told_text` only as whoever changes them asks the window
for its pictures (`pictures::ask`), as the title bar's readout does. The same
words present nothing. Words of another width lay the window out again, unless
the text keeps room for its widest (`room_for`), for as many figures as it
shows, whichever they are (`figures`, the call timers; `leading` has the text
at that room's left), or takes all there is (`filling`). Its colour may be read
with its words (`part_ink`). `widgets::live_text`, which may borrow from the view, has the
window drawn whole each time. A part due
within half a frame of the screen goes with the frame being made. So does a
picture due up to 6 ms later (`swaps::EARLY`), once its frame is decoded and
if its last one showed for most of its time: each present costs the same,
however small the picture. A frame in which nothing changed, or only what a solid card hides
(what moves under Settings), isn't presented on
Windows. The renderer draws such
frames only where they changed (a shader's box only once it draws another
picture), on a copy of the window it keeps meanwhile
(`vendor/iced_wgpu/src/canvas.rs`), which a caret that blinks in a window
otherwise still neither brings nor keeps.

`vendor/iced_futures` runs the subscriptions. Patched, an event listener's
filter runs on the window's thread as the event comes, so it must be quick,
and a thread is woken only for what it lets through.

`vendor/cosmic-text` is the text shaper iced uses, cosmic-text 0.15.0,
patched in the same way with its own `README.backcord.md`: the shaper hands
the client each cluster its default, script and common fallbacks can't draw
and tries the families the client names for it next, and those fallbacks
match a family's face at the weight nearest the text's.

`vendor/cryoglyph`, 0.1.0, draws the shaped text on the GPU for
`vendor/iced_wgpu`. Patched, it stretches the letters of a panel that grows
or shrinks (`TextArea::stretch`) from half their size to half as large
again, where stock made each of them again at every frame's size: that was
most of what made a card or the settings stutter as they opened.
