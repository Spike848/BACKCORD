# iced_runtime 0.14.0, patched for BACKCORD

`UserInterface::draw` and `UserInterface::operate` used the overlay layout
kept from the last update. When the overlay changed since (a tooltip shown,
a call popup closed, the call's dock gone as the call is left), the overlay
was drawn with another overlay's layout and a container in it panicked on
`layout.children().next().unwrap()` (iced_widget container.rs:363).

Both now lay the overlay out again before using it, and the overlay
layout the last update kept is gone, as nothing reads it. An overlay that's
gone is forgotten at the next update, not when the view is next built, so
`draw` doesn't look for it each frame.

`UserInterface::update` keeps the pointer's shape for 33 ms while redraws
alone follow each other and the pointer stays where it is (`Pointer`); the
last redraw always asks. `crates/backcord-iced-kit/src/pointer_rests_tests.rs`
checks it. Search for `BACKCORD:`
in `src/user_interface.rs`.

`src/pictures.rs` (new): how a client has moving pictures alone drawn again, in
a window that's otherwise as it was, and redraws one window rather than all;
`vendor/iced_winit` runs it, and BACKCORD's side is
`crates/backcord-iced/src/swaps.rs`. It also keeps which windows show what a
round of messages changed (`only`, `handled`, `take_changed`): a message that
says one has the others keep what they last drew
(`crates/backcord-iced/src/panel_windows.rs`).

`src/work.rs` (new): tells a client when the event loop has work for the
windows' thread, each step of it and when it's done; `vendor/iced_winit` calls
it, and BACKCORD's side, which notes when a window stops answering, is
`crates/backcord-iced/src/hangs.rs`. It also keeps when what each window last
presented was drawn (`presented_at`), which `crates/backcord-iced/src/stream_proof.rs`
waits for before a screen is shared, and calls once as the first frame was
(`on_presented`), for the log's `startup:` line.

`src/sheet.rs` (new): whether a see-through window is made without the sheet
Windows keeps behind it (`WS_EX_NOREDIRECTIONBITMAP`), as those the GPU draws are:
it came out black behind the game overlay. `vendor/iced_winit` asks it as it makes
a window (`src/conversion.rs`).
