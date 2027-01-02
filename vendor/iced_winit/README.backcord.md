# iced_winit 0.14.1, patched for BACKCORD

A redraw updated and drew every widget of its window, even one that only a
moving picture had asked for.

- `src/lib.rs`: a redraw that only moving pictures asked for
  (`iced_runtime::pictures`) updates and draws no widget: the client gives the
  renderer their new frames, which take the last ones' places in the layers it
  holds, and the window is presented again. When none changed, nothing is.
  When the renderer has no use for showing the frame (`on_pre_present` isn't
  called), which is what waits for the screen, the next comes no sooner than
  the screen's own next (`unshown` in `src/window.rs`).
- `src/window.rs`: a window remembers whether its next redraw is whole
  (`redraw`, `stale`) and when its pictures ask for theirs (`pictures_at`).
  Whole wins: any other request, a message, an event, an operation, a
  screenshot, a new size or scale, or a paint the system asks for. A move of
  the pointer that no widget asked a redraw for isn't one (`may_show` in
  `src/lib.rs`): what plays under it goes on alone. A widget that shows such
  a move must ask for a redraw, as it must when nothing plays.
- `src/lib.rs` `Action::Run`: what the closure asks for through
  `pictures::ask` redraws that window alone.
- `src/lib.rs`: after a round of messages every window is drawn again, but
  where each of them said which one shows it (`pictures::only`): then that one
  alone, and any whose widgets were outdated. Their views are all built anew
  as ever.
- `src/lib.rs` `AboutToWait`: a window with no event of its own isn't updated
  for a message alone: its view is built anew right after.
- `src/lib.rs` `Control::ChangeFlow`: the loop sleeps until the earliest time
  any window asked for. Stock kept an earlier one that nothing waited for any
  more, and woke for it.
- `src/lib.rs`: each event's work, and its steps, are told to
  `iced_runtime::work`, for a client that watches for a window that stops
  answering. The system's own loops, as a window is moved or resized, aren't
  work. A window's first frame, and all there is to do until any window has
  shown one (`presented` in `src/window.rs`), is told as a window opening.
  A frame drawn whole and really presented is told there too, with when it was
  drawn (`work::presented`).
- `src/conversion.rs`: on Windows a see-through window the GPU draws is made
  without the sheet Windows keeps behind it (`iced_runtime::sheet`).
- `src/lib.rs`: `try_next` is `try_recv`, its new name in `futures`, twice; it
  does the same.

Search for `BACKCORD:`.
