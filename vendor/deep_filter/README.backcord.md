# BACKCORD libDF, its networks written out

This is libDF, DeepFilterNet's Rust implementation, from
https://github.com/Rikorose/DeepFilterNet at `d375b2d`, the repository's last
commit, under its MIT or Apache-2.0 licence (LICENSE-MIT, LICENSE-APACHE, from
the repository's root). crates.io has only its 0.2.5, from before
DeepFilterNet 3.

`src/` is the repository's `libDF/src`. `models/` holds only
`DeepFilterNet3_onnx.tar.gz`, the model `default-model` builds in, from the
repository's `models/`; the other models' features won't build.
`Cargo.toml.orig` is the repository's manifest.

libDF runs its networks on tract, a general engine. BACKCORD doesn't ship it:
the feature `dfn3` is libDF's processing with the networks written out, and
the feature `tract` adds tract, for BACKCORD's tests to compare them with and
for processors other than x86-64. libDF asks for tract `^0.21.4`; here it's
0.23. Changes, marked `BACKCORD:` in the source where they aren't plain
renames:

- `Cargo.toml`: tract 0.23, ndarray 0.17 (tract's), the feature `dfn3`, no
  `readme`, which pointed outside the crate; and an `rlib` alone, without the
  C libraries (`cdylib`, `staticlib`) nothing here links, 107 to 194 MB for
  each build.
- `src/tract.rs`: ndarray's arrays where it had tract's; the model read from
  `../models`; tract 0.23's names for the same calls. What builds the networks
  for tract is in `src/tract/graphs.rs`, with `with_output_names` put back
  over `select_outputs_by_name`.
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

- `src/dfn3.rs` runs DeepFilterNet 3's three networks as written out, with the
  weights read from the same graphs (`src/dfn3/graph.rs` reads the ONNX files),
  rather than by tract. `src/dfn3/run.rs` has the sums once, compiled for each
  `Kind` of processor: AVX2 and FMA, AVX and FMA, AVX, and SSE2, which every
  x86-64 processor has; `src/dfn3/lanes.rs` has what they add and multiply
  with. The sigmoid and the hyperbolic tangent are tract's (MIT or Apache-2.0,
  https://github.com/sonos/tract), the same coefficients in the same order, so
  that with AVX2 and FMA they are its own to the bit.
  `RuntimeParams::written_out` (`with_written_out`) asks for it; with the
  feature `tract` it's off by default. More than one channel needs tract. The sums keep to 32 bits and mostly to tract's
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

Several sounds side by side, marked `BACKCORD:` too:

- `process_together` is `process_frames` for several sounds (`Pass`), each its
  output unchanged to the bit; `process_frames` is it with one. Every sound's
  features come first (`analyse`), then the networks, then what they made goes
  on each (`enhance`). Sounds on the same `Networks`, written out, go through
  the recurrent units four at a time (`gru`): their weights don't fit the
  processor's nearer caches beside a call's other work, and reading them is
  most of the time, so each matrix is read once for all (`by_all`).
- A matrix's columns whose inputs are all 0 are left out, a quarter to under a
  half of them after a rectifier.

Update by copying a newer commit's `libDF` over these and porting the changes
again.
