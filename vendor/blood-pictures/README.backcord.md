# Blood's picture decoders

`backcord_pictures.lib` is compiled from `pictures/`, a few lines that give the
JPEG, PNG and WebP decoders of Blood 0.0.27's standard library
(https://blood-lang.org) a C interface, which `src/lib.rs` calls. It's built for
x86-64 Windows with AVX2: `crates/backcord-core/src/still.rs` asks the processor
first, and reads with the `image` crate without it, on Linux, and for any
picture the library refuses.

A PNG's and a WebP's pixels are the `image` crate's to the byte. A JPEG's are
libjpeg-turbo's and zune-jpeg 0.5.19's to the byte; BACKCORD's zune-jpeg, 0.5.15,
rounds under 1% of a photo's bytes up to 3 away from them. Measured on Windows
against the `image` crate with zune-jpeg 0.5.19: lossy WebP takes 38% to 50% of the time, lossless WebP mostly 60%
to 100%, JPEG 70% to 110% and PNG 75% to 115%. 60,000 damaged files crashed
nothing.

`scripts/build-blood.ps1` makes the library again, on Windows.
Blood's license is `LICENSE`; `LICENSE-UNICODE.txt` covers its Unicode tables.
