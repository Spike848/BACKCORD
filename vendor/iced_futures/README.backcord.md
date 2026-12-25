# iced_futures 0.14.0, patched for BACKCORD

`Tracker::broadcast` sent every event to every subscription's stream: each
frame's redraw and each move of the pointer woke an executor thread for each
`event::listen_with` there is, which then threw the event away. With the
window's 15 to 20 listeners that was about a thousand wakes a second at 60
frames a second.

`Recipe::listen` lets a recipe look at an event where it's broadcast, and
`subscription::filter_map` (behind `listen`, `listen_with`, `listen_raw` and
`system::theme_changes`) does: its filter runs on the window's thread, and only
an event it lets through goes to its stream and wakes a thread. A filter must
therefore be quick, and can't count on the executor's context. Search for
`BACKCORD:` in `src/subscription.rs` and `src/subscription/tracker.rs`.
