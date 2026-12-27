# BACKCORD nnnoiseless for two ears

This is nnnoiseless 0.5.2, RNNoise in Rust, from crates.io, under its
BSD-3-Clause licence (COPYING). Only what the library itself needs is here:
its command, C interface, trainer, `dasp` signal, examples, benches and
tests, with the features that built them, are left out. `Cargo.toml.orig` is
its own manifest. `src/weights.rnn` is the network as it came.

Changes, marked `BACKCORD:` in the source:

- `DenoiseState::process_ears` takes the noise out of a stereo sound's two
  ears by one network. The network listens to what they hold together: each
  band's energy, and its correlation with the sound a pitch period before, is
  the mean of the ears', which opposite phases don't cancel; the pitch is
  searched in their sum, or in their difference where that's louder. The
  pitch filter, its gains and the network's are then worked out once and put
  on each ear's own spectrum, so what the ears differ by stays as it came.
- The second ear's buffers (`features::Ear`) are made from the first's when
  the ears first differ, so nothing jumps, and go at the next
  `process_frame`, whose output is the crate's own to the bit.
- `src/lib.rs`: allows newer Rust's elided-lifetime lint, which a path
  dependency's build shows.

Update by copying a newer version's files over these and porting the changes
again.
