# BACKCORD libDF on tract 0.23

This is libDF, DeepFilterNet's Rust implementation, from
https://github.com/Rikorose/DeepFilterNet at `d375b2d`, the repository's last
commit, under its MIT or Apache-2.0 licence (LICENSE-MIT, LICENSE-APACHE, from
the repository's root). crates.io has only its 0.2.5, from before
DeepFilterNet 3.

`src/` is the repository's `libDF/src`. `models/` holds only
`DeepFilterNet3_onnx.tar.gz`, the model `default-model` builds in, from the
repository's `models/`; the other models' features won't build.
`Cargo.toml.orig` is the repository's manifest.

libDF asks for tract `^0.21.4`. It runs on tract 0.23, which takes a third
less time per 10 ms block than 0.21.4, loads faster and allocates less;
the commit that brought it in has the numbers. Changes, marked `BACKCORD:` in
the source where they aren't plain renames:

- `Cargo.toml`: tract 0.23, ndarray 0.17 (tract's), no `readme`, which
  pointed outside the crate.
- `src/tract.rs`: tract 0.23's names for the same calls (`to_plain_array_view`,
  `into_plain_array`, `symbols`, a borrowed plan for `SimpleState::new`, a
  scalar read through `try_as_plain_ram`); `with_output_names` put back over
  `select_outputs_by_name`; `tvalue_to_array_view_mut` for tract's `TValue`,
  now a plain `Arc<Tensor>`; the model read from `../models`.
- `src/lib.rs`: allows ndarray 0.17's deprecation of `into_shape` and newer
  Rust's elided-lifetime lint, which a path dependency's build shows.

Several hops per network call, marked `BACKCORD:` too:

- `RuntimeParams::frames` (`with_frames`) builds the networks to take that
  many hops at once; each init function takes it as the pulse. It's 1 by
  default.
- `DfTract::process_frames` takes that many hops of each channel, one after
  another, and an SNR estimate per hop: it analyses them all, runs each
  network once, then applies each hop's gains and coefficients in order, as
  `process` did for one. A stage runs for every hop when any needs it, and
  digital silence skips the networks only when every hop is silent.
  `process` is `process_frames` with one hop, its output unchanged to the bit;
  `process_raw` takes networks built for one hop only.
- `df` takes one hop's coefficients as a view.
- The rolling buffers take each hop's spectrum into the tensors leaving them,
  and synthesis gets a kept scratch buffer, rather than three new tensors
  a hop.

Networks shared by several users, marked `BACKCORD:` too:

- `Networks` holds a model's config and its three planned networks (the
  weights, most of what a `DfTract` takes); `DfTract::on` runs on ones
  already planned, with a state and buffers of its own, and
  `DfTract::networks` gives them for another to share. `DfTract::new` plans
  its own, as before.

The networks written out, marked `BACKCORD:` too:

- `src/dfn3.rs` runs DeepFilterNet 3's three networks as written out for AVX2
  and FMA, with the weights read from the same graphs, rather than by tract.
  `RuntimeParams::written_out` (`with_written_out`) asks for it; it's off by
  default, and tract still runs them for more than one channel and on a
  processor without either. The sums keep to 32 bits and mostly to tract's
  order: over nine minute-long signals the output was within 0.08 of a 16-bit
  step of tract's. Keeping the recurrent units' weights in 16 bits instead
  was no faster at a call's pace and up to 44 steps off on clipped speech.
  Another model needs another such file: it checks each weight's shape, not
  how the graph joins them.
- `Networks` and `DfTract` hold either kind (`Plans`, `States`);
  `process_frames` runs either, and `process_raw` only tract's.

Two ears by one decision, marked `BACKCORD:` too:

- `DfTract::process_frames` on networks for one channel also takes a stereo
  sound's two. The networks run once, on one spectrum made of both ears
  (`one_of_both`): each frequency as strong as both on average, with the
  phase of their sum or, where they clearly move against each other, of their
  difference, held until they clearly move together (`Lean`). The gains, the deep filter's coefficients, the post-filter and
  the attenuation limit then go alike on each ear's own spectrum (`Ears`,
  `Ear`), so what the ears differ by stays as it came. libDF's own
  `ReduceMask` shares only the gains: with two channels each still gets
  coefficients of its own, which move the sound between the ears.
- One channel and two can follow each other from call to call: `split_ears`
  and `join_ears` go on from what the other held. One channel's output is
  unchanged to the bit.

Update by copying a newer commit's `libDF` over these and porting the changes
again.
