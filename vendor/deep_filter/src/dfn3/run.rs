//! The networks' sums, written once and compiled for each
//! [`Kind`](super::Kind) of processor: `networks!` makes a module of them
//! with the features given, on eight values at once as one of
//! [`lanes`](super::lanes) adds and multiplies them.
//!
//! A macro rather than functions over a trait: a function takes the
//! processor's features by its own attribute alone.

macro_rules! networks {
    ($name:ident, $lanes:ident, #[$features:meta]) => {
        mod $name {
            use super::lanes::$lanes::*;
            use super::*;

            /// The `at`th eight of `values`.
            #[$features]
            #[inline]
            fn load<const N: usize>(values: &[f32; N], at: usize) -> Eight {
                assert!(at < N / 8);
                // SAFETY: it's within them.
                unsafe { read(values.as_ptr().add(at * 8)) }
            }

            #[$features]
            #[inline]
            fn store<const N: usize>(values: &mut [f32; N], at: usize, eight: Eight) {
                assert!(at < N / 8);
                // SAFETY: it's within them.
                unsafe { write(values.as_mut_ptr().add(at * 8), eight) }
            }

            /// The eight 8-wide sums of every channel.
            type Sums = [Eight; 8];

            #[$features]
            #[inline]
            fn sums(values: &Channels) -> Sums {
                let mut sums = [zero(); 8];
                for at in 0..8 {
                    sums[at] = load(&values.0, at);
                }
                sums
            }

            /// Adds `weights` by `x`.
            #[$features]
            #[inline]
            fn add_by(sums: &mut Sums, weights: &Channels, x: Eight) {
                for at in 0..8 {
                    sums[at] = by_add(load(&weights.0, at), x, sums[at]);
                }
            }

            /// Adds `weights` by `x`, channel by channel.
            #[$features]
            #[inline]
            fn add_each(sums: &mut Sums, weights: &Channels, x: &Channels) {
                for at in 0..8 {
                    sums[at] = by_add(load(&weights.0, at), load(&x.0, at), sums[at]);
                }
            }

            #[$features]
            #[inline]
            fn put(out: &mut Channels, sums: Sums) {
                for at in 0..8 {
                    store(&mut out.0, at, sums[at]);
                }
            }

            /// [`put`], what's under 0 as 0.
            #[$features]
            #[inline]
            fn put_relu(out: &mut Channels, sums: Sums) {
                for at in 0..8 {
                    store(&mut out.0, at, greater(sums[at], zero()));
                }
            }

            /// The matrix by `x`, into `out`: two panels at once, for a sum waits
            /// four cycles for its last. Column after column, as tract sums them, so
            /// it rounds as tract's does.
            #[$features]
            fn by_one(matrix: &Matrix, x: &[f32; HIDDEN], out: &mut Rows) {
                for pair in 0..PANELS / 2 {
                    let (upper, lower) = (&matrix.0[2 * pair], &matrix.0[2 * pair + 1]);
                    let mut a = [zero(); 4];
                    let mut b = [zero(); 4];
                    for col in 0..HIDDEN {
                        let x = splat(x[col]);
                        for at in 0..4 {
                            a[at] = by_add(load(&upper[col].0, at), x, a[at]);
                        }
                        for at in 0..4 {
                            b[at] = by_add(load(&lower[col].0, at), x, b[at]);
                        }
                    }
                    for at in 0..4 {
                        store(&mut out[2 * pair], at, a[at]);
                        store(&mut out[2 * pair + 1], at, b[at]);
                    }
                }
            }

            /// The matrix by each of `x`, reading it once. A column that all of them
            /// have 0 for is left out: it adds nothing.
            #[$features]
            fn by_each<const N: usize>(
                matrix: &Matrix,
                x: [&[f32; HIDDEN]; N],
                out: [&mut Rows; N],
            ) {
                let mut cols = [0u8; HIDDEN];
                let mut count = 0;
                for col in 0..HIDDEN {
                    cols[count] = col as u8;
                    count += usize::from(x.iter().any(|x| x[col] != 0.0));
                }
                for panel in 0..PANELS {
                    let weights = &matrix.0[panel];
                    let mut sums = [[zero(); 4]; N];
                    for &col in &cols[..count] {
                        let col = usize::from(col);
                        let x: [Eight; N] = std::array::from_fn(|n| splat(x[n][col]));
                        for at in 0..4 {
                            let weights = load(&weights[col].0, at);
                            for n in 0..N {
                                sums[n][at] = by_add(weights, x[n], sums[n][at]);
                            }
                        }
                    }
                    for n in 0..N {
                        for at in 0..4 {
                            store(&mut out[n][panel], at, sums[n][at]);
                        }
                    }
                }
            }

            /// The matrix by each of `x`, as many at once as [`TOGETHER`].
            #[$features]
            fn by_all(matrix: &Matrix, x: &[[f32; HIDDEN]], out: &mut [Rows]) {
                let out = &mut out[..x.len()];
                for (x, out) in x.chunks(TOGETHER).zip(out.chunks_mut(TOGETHER)) {
                    match (x, out) {
                        ([a], [o]) => by_one(matrix, a, o),
                        ([a, b], [o, p]) => by_each(matrix, [a, b], [o, p]),
                        ([a, b, c], [o, p, q]) => by_each(matrix, [a, b, c], [o, p, q]),
                        ([a, b, c, d], [o, p, q, r]) => by_each(matrix, [a, b, c, d], [o, p, q, r]),
                        _ => unreachable!("up to four, as many of each"),
                    }
                }
            }

            /// The channels at frequency `at` of `x`, 0 past its ends.
            #[$features]
            #[inline]
            fn beside(kernel: &Depthwise, x: &[Channels], at: usize) -> Sums {
                let mut out = sums(&ZERO);
                if at > 0 {
                    add_each(&mut out, &kernel.0[0], &x[at - 1]);
                }
                add_each(&mut out, &kernel.0[1], &x[at]);
                if at + 1 < x.len() {
                    add_each(&mut out, &kernel.0[2], &x[at + 1]);
                }
                out
            }

            /// As a transposed convolution that doubles the frequencies: the one at
            /// `at` of twice as many as `x` has.
            #[$features]
            #[inline]
            fn beside_doubled(kernel: &Depthwise, x: &[Channels], at: usize) -> Sums {
                let mut out = sums(&ZERO);
                let from = at / 2;
                if at % 2 == 0 {
                    add_each(&mut out, &kernel.0[1], &x[from]);
                } else {
                    add_each(&mut out, &kernel.0[2], &x[from]);
                    if from + 1 < x.len() {
                        add_each(&mut out, &kernel.0[0], &x[from + 1]);
                    }
                }
                out
            }

            #[$features]
            #[inline]
            fn across(layer: &Pointwise, x: Sums, out: &mut Channels) {
                let mut each = ZERO;
                put(&mut each, x);
                let mut total = sums(&layer.bias);
                for from in 0..CH {
                    add_by(&mut total, &layer.weights[from], splat(each.0[from]));
                }
                put_relu(out, total);
            }

            #[$features]
            fn separable(layer: &Separable, x: &[Channels], stride: usize, out: &mut [Channels]) {
                for at in 0..out.len() {
                    let x = beside(&layer.depthwise, x, at * stride);
                    across(&layer.pointwise, x, &mut out[at]);
                }
            }

            #[$features]
            fn separable_doubled(layer: &Separable, x: &[Channels], out: &mut [Channels]) {
                for at in 0..out.len() {
                    let x = beside_doubled(&layer.depthwise, x, at);
                    across(&layer.pointwise, x, &mut out[at]);
                }
            }

            /// Adds `x` through `path` to `out`.
            #[$features]
            fn join(path: &Path, x: &[Channels], out: &mut [Channels]) {
                for f in 0..out.len() {
                    let mut joined = sums(&path.bias);
                    add_each(&mut joined, &path.weights, &x[f]);
                    for at in 0..8 {
                        let joined = greater(joined[at], zero());
                        let sum = add(joined, load(&out[f].0, at));
                        store(&mut out[f].0, at, sum);
                    }
                }
            }

            #[$features]
            fn grouped(layer: &Grouped, x: &[f32], out: &mut [f32]) {
                let (takes, together) = (layer.takes, layer.together);
                let made = layer.makes * together;
                for set in 0..layer.weights.len() / takes {
                    let weights = &layer.weights[set * takes..][..takes];
                    let x = &x[set * takes * together..][..takes * together];
                    let mut total = sums(&ZERO);
                    for take in 0..takes {
                        for at in 0..8 {
                            // Which of the groups together makes these eight.
                            let group = at * together / 8;
                            let x = splat(x[group * takes + take]);
                            total[at] = by_add(load(&weights[take].0, at), x, total[at]);
                        }
                    }
                    let mut all = ZERO;
                    put(&mut all, total);
                    out[set * made..][..made].copy_from_slice(&all.0[..made]);
                }
            }

            /// [`grouped`], what's under 0 as 0.
            #[$features]
            fn grouped_relu(layer: &Grouped, x: &[f32], out: &mut [f32]) {
                grouped(layer, x, out);
                for at in 0..out.len() {
                    out[at] = out[at].max(0.0);
                }
            }

            /// The curve's ratio at each of `x`, summed as tract sums it.
            #[$features]
            #[inline]
            fn ratio(curve: &Curve, x: Eight) -> Eight {
                let x = greater(settled(x), splat(-curve.limit));
                let x = lesser(x, splat(curve.limit));
                let square = mul(x, x);
                let mut over = splat(curve.over[0]);
                for at in 1..curve.over.len() {
                    over = by_add(over, square, splat(curve.over[at]));
                }
                let mut under = splat(curve.under[0]);
                for at in 1..curve.under.len() {
                    under = by_add(under, square, splat(curve.under[at]));
                }
                div(mul(over, x), under)
            }

            /// The sigmoid of each of `values`, or its hyperbolic tangent.
            #[$features]
            #[inline]
            fn each<const IS_TANH: bool>(values: &mut [f32]) {
                let (eights, rest) = values.as_chunks_mut::<8>();
                for at in 0..eights.len() {
                    let x = load(&eights[at], 0);
                    store(&mut eights[at], 0, on_curve::<IS_TANH>(x));
                }
                if !rest.is_empty() {
                    let mut last = [0f32; 8];
                    last[..rest.len()].copy_from_slice(rest);
                    let x = load(&last, 0);
                    store(&mut last, 0, on_curve::<IS_TANH>(x));
                    rest.copy_from_slice(&last[..rest.len()]);
                }
            }

            #[$features]
            #[inline]
            fn on_curve<const IS_TANH: bool>(x: Eight) -> Eight {
                if IS_TANH {
                    ratio(&TANH, x)
                } else {
                    add(ratio(&SIGMOID, x), splat(0.5))
                }
            }

            #[$features]
            pub(super) fn sigmoid(values: &mut [f32]) {
                each::<false>(values);
            }

            #[$features]
            pub(super) fn tanh(values: &mut [f32]) {
                each::<true>(values);
            }

            /// Takes each hop of each sound's `hidden` in place, leaving the state
            /// `which` gives after it. The sounds, up to [`SOUNDS`], go side by side, so
            /// the weights, which come from slow memory, are read once for all.
            #[$features]
            fn gru(
                unit: &Gru,
                kept: &mut [&mut State],
                which: impl Fn(&mut State) -> (&mut [[f32; HIDDEN]], &mut [f32; HIDDEN]),
            ) {
                let sounds = kept.len();
                let hops = which(kept[0]).0.len();
                let mut room = std::mem::take(&mut kept[0].room);
                room.fit(sounds);
                let Room {
                    x,
                    inputs,
                    states,
                    from_states,
                } = &mut room;
                for first in (0..hops).step_by(2) {
                    let pair = (hops - first).min(2);
                    for (at, kept) in kept.iter_mut().enumerate() {
                        let (hidden, _) = which(kept);
                        x[at * pair..][..pair].copy_from_slice(&hidden[first..][..pair]);
                    }
                    by_all(&unit.input, &x[..sounds * pair], inputs);
                    for hop in 0..pair {
                        for (at, kept) in kept.iter_mut().enumerate() {
                            states[at] = *which(kept).1;
                        }
                        by_all(&unit.state, &states[..sounds], from_states);
                        for (at, kept) in kept.iter_mut().enumerate() {
                            let (hidden, state) = which(kept);
                            let input = inputs[at * pair + hop].as_flattened_mut();
                            step(unit, input, from_states[at].as_flattened(), state);
                            hidden[first + hop] = *state;
                        }
                    }
                }
                kept[0].room = room;
            }

            /// Moves `state` on by a hop, whose `input` and which itself, `from_state`, are
            /// through their matrices.
            #[$features]
            fn step(unit: &Gru, input: &mut [f32], from_state: &[f32], state: &mut [f32; HIDDEN]) {
                let (gates, new) = input.split_at_mut(2 * HIDDEN);
                let (from_gates, from_new) = from_state.split_at(2 * HIDDEN);
                for at in 0..2 * HIDDEN {
                    gates[at] += from_gates[at] + unit.bias[at];
                }
                sigmoid(gates);
                let (update, reset) = gates.split_at(HIDDEN);
                for at in 0..HIDDEN {
                    let kept = reset[at] * (from_new[at] + unit.state_bias[at]);
                    new[at] += kept + unit.bias[2 * HIDDEN + at];
                }
                tanh(new);
                for at in 0..HIDDEN {
                    state[at] = (1.0 - update[at]) * new[at] + update[at] * state[at];
                }
            }

            #[$features]
            pub(super) fn hear(kept: &mut State, weights: &Weights, erb: &[f32], spec: &[f32]) {
                let enc = &weights.enc;
                let frames = kept.features.len();
                kept.erb.copy_within(frames.., 0);
                kept.erb[2..].as_flattened_mut().copy_from_slice(erb);
                kept.spec.copy_within(frames.., 0);
                let new = kept.spec[2..].as_flattened_mut().as_flattened_mut();
                new.copy_from_slice(spec);
                for hop in 0..frames {
                    let features = &mut kept.features[hop];
                    let erb = &kept.erb[hop..hop + 3];
                    for f in 0..ERB {
                        let mut total = sums(&enc.erb_bias0);
                        for t in 0..3 {
                            for k in near(f, ERB) {
                                let x = splat(erb[t][f + k - 1]);
                                add_by(&mut total, &enc.erb_conv0[t][k], x);
                            }
                        }
                        put_relu(&mut features.e0[f], total);
                    }
                    separable(&enc.erb_conv1, &features.e0, 2, &mut features.e1);
                    separable(&enc.erb_conv2, &features.e1, 2, &mut features.e2);
                    separable(&enc.erb_conv3, &features.e2, 1, &mut features.e3);

                    let c0 = &mut kept.c0[4 + hop];
                    let spec = &kept.spec[hop..hop + 3];
                    for f in 0..DF {
                        let mut total = sums(&ZERO);
                        for t in 0..3 {
                            for k in near(f, DF) {
                                let weights = &enc.df_conv0[t][k].0;
                                let x = spec[t][f + k - 1];
                                let x = [splat(x[0]), splat(x[1])];
                                for at in 0..8 {
                                    let weights = load(weights, at);
                                    total[at] = by_add(weights, x[at / 4], total[at]);
                                }
                            }
                        }
                        across(&enc.df_point0, total, &mut c0[f]);
                    }
                    let mut c1 = [ZERO; DF / 2];
                    separable(&enc.df_conv1, c0, 2, &mut c1);
                    let mut emb = [0f32; EMB];
                    grouped_relu(&enc.df_fc_emb, flat(&c1), &mut emb);
                    let e3 = flat(&features.e3);
                    for at in 0..EMB {
                        emb[at] += e3[at];
                    }
                    grouped_relu(&enc.linear_in, &emb, &mut kept.hidden[hop]);
                }
            }

            #[$features]
            pub(super) fn remember(kept: &mut [&mut State], weights: &Weights) {
                gru(&weights.enc.gru, kept, |kept| {
                    (&mut kept.hidden, &mut kept.enc_gru)
                });
            }

            #[$features]
            pub(super) fn estimate(kept: &mut State, weights: &Weights, lsnr: &mut [f32]) {
                let enc = &weights.enc;
                let hops = kept.features.iter_mut().zip(&kept.hidden).zip(lsnr);
                for ((features, hidden), lsnr) in hops {
                    grouped_relu(&enc.linear_out, hidden, &mut features.emb);
                    let mut value = [dot(&features.emb, &enc.lsnr) + enc.lsnr_bias];
                    sigmoid(&mut value);
                    *lsnr = value[0] * 50.0 - 15.0;
                }
            }

            #[$features]
            pub(super) fn make_gains(kept: &mut [&mut State], weights: &Weights) {
                let dec = &weights.erb;
                for kept in kept.iter_mut() {
                    for (features, hidden) in kept.features.iter().zip(&mut kept.hidden) {
                        grouped_relu(&dec.linear_in, &features.emb, hidden);
                    }
                }
                for (at, unit) in dec.grus.iter().enumerate() {
                    gru(unit, kept, |kept| {
                        (&mut kept.hidden, &mut kept.erb_grus[at])
                    });
                }
                for kept in kept.iter_mut() {
                    gains(kept, weights);
                }
            }

            #[$features]
            fn gains(kept: &mut State, weights: &Weights) {
                let dec = &weights.erb;
                let hops = kept.features.iter().zip(&kept.hidden).zip(&mut kept.gains);
                for ((features, hidden), gains) in hops {
                    let mut d3 = [ZERO; ERB / 4];
                    grouped_relu(&dec.linear_out, hidden, flat_mut(&mut d3));
                    join(&dec.paths[3], &features.e3, &mut d3);
                    let mut d2 = [ZERO; ERB / 4];
                    separable(&dec.convt3, &d3, 1, &mut d2);
                    join(&dec.paths[2], &features.e2, &mut d2);
                    let mut d1 = [ZERO; ERB / 2];
                    separable_doubled(&dec.convt2, &d2, &mut d1);
                    join(&dec.paths[1], &features.e1, &mut d1);
                    let mut d0 = [ZERO; ERB];
                    separable_doubled(&dec.convt1, &d1, &mut d0);
                    join(&dec.paths[0], &features.e0, &mut d0);
                    for f in 0..ERB {
                        gains[f] = dec.conv0_bias;
                        for k in near(f, ERB) {
                            gains[f] += dot(&d0[f + k - 1].0, &dec.conv0_out[k].0);
                        }
                    }
                    sigmoid(gains);
                }
            }

            #[$features]
            pub(super) fn make_coefs(kept: &mut [&mut State], weights: &Weights) {
                let dec = &weights.df;
                for kept in kept.iter_mut() {
                    for (features, hidden) in kept.features.iter().zip(&mut kept.hidden) {
                        grouped_relu(&dec.linear_in, &features.emb, hidden);
                    }
                }
                for (at, unit) in dec.grus.iter().enumerate() {
                    gru(unit, kept, |kept| (&mut kept.hidden, &mut kept.df_grus[at]));
                }
                for kept in kept.iter_mut() {
                    coefs(kept, weights);
                }
            }

            #[$features]
            fn coefs(kept: &mut State, weights: &Weights) {
                let dec = &weights.df;
                for (hop, coefs) in kept.coefs.iter_mut().enumerate() {
                    let mut skip = [0f32; HIDDEN];
                    grouped(&dec.skip, &kept.features[hop].emb, &mut skip);
                    for at in 0..HIDDEN {
                        skip[at] += kept.hidden[hop][at];
                    }
                    grouped(&dec.out, &skip, coefs.as_flattened_mut());
                    tanh(coefs.as_flattened_mut());
                    let c0 = &kept.c0[hop..hop + 5];
                    for f in 0..DF {
                        let mut total = [0f32; 16];
                        total[..COEFS].copy_from_slice(&dec.convp_bias);
                        let mut total = [load(&total, 0), load(&total, 1)];
                        for made in 0..COEFS {
                            let half = made / (COEFS / 2) * 4;
                            let mut lanes = [zero(); 4];
                            for t in 0..5 {
                                let (weights, c0) = (&dec.convp[made][t], &c0[t][f].0);
                                for at in 0..4 {
                                    let x = load(c0, half + at);
                                    lanes[at] = by_add(load(weights, at), x, lanes[at]);
                                }
                            }
                            let value = splat(add_up(lanes));
                            for at in 0..2 {
                                let weights = load(&dec.convp_point[made], at);
                                total[at] = by_add(value, weights, total[at]);
                            }
                        }
                        let mut sum = [0f32; 16];
                        for at in 0..2 {
                            store(&mut sum, at, greater(total[at], zero()));
                        }
                        for at in 0..COEFS {
                            coefs[f][at] += sum[at];
                        }
                    }
                }
                // The next hops' are after the last four.
                let frames = kept.coefs.len();
                kept.c0.copy_within(frames.., 0);
            }

            /// The sum of the products of `a` and `b`, a multiple of 32 of them.
            #[$features]
            fn dot<const N: usize>(a: &[f32; N], b: &[f32; N]) -> f32 {
                let mut lanes = [zero(); 4];
                for at in 0..N / 8 {
                    lanes[at % 4] = by_add(load(a, at), load(b, at), lanes[at % 4]);
                }
                add_up(lanes)
            }
        }
    };
}
