# iced_runtime 0.14.0, patched for BACKCORD

`UserInterface::draw` and `UserInterface::operate` used the overlay layout
kept from the last update. When the overlay changed since (a tooltip shown,
a call popup closed, the call's dock gone as the call is left), the overlay
was drawn with another overlay's layout and a container in it panicked on
`layout.children().next().unwrap()` (iced_widget container.rs:363).

Both now lay the overlay out again before using it, and the overlay
layout the last update kept is gone, as nothing reads it. Search for `BACKCORD:`
in `src/user_interface.rs`.

`src/pictures.rs` (new): how a client has moving pictures alone drawn again, in
a window that's otherwise as it was, and redraws one window rather than all;
`vendor/iced_winit` runs it, and BACKCORD's side is
`crates/backcord-iced/src/swaps.rs`.
