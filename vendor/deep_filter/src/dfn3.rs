//! BACKCORD: DeepFilterNet 3's three networks written out, rather than run by
//! tract from their graphs. They are small and never change shape, and tract
//! spent more than half of their time around the sums: packing, copying,
//! starting a kernel for each of a grouped layer's 16 groups. The weights are
//! the graphs' own and most sums go in tract's order, so the sound comes out
//! within a tenth of a 16-bit step of tract's.
//!
//! It needs AVX2 and FMA, which every PC processor has had since about 2013
//! ([`supported`]); without them tract runs the graphs, as it did. The names
//! are the training code's (`DeepFilterNet/df/deepfilternet3.py`).

// The loops count rather than chain iterators: the compiler doesn't inline an
// iterator's steps into a function with processor features of its own, which
// made each of them a call and all of it twice as slow.
#![allow(clippy::needless_range_loop)]

use std::arch::x86_64::*;
use std::collections::HashMap;
use std::io::Cursor;

use anyhow::{ensure, Context, Result};
use tract_core::tract_linalg::element_wise::ElementWise;
use tract_core::tract_linalg::routines::Func;
use tract_onnx::pb;
use tract_onnx::prelude::Framework;

/// The channels of every convolution.
const CH: usize = 64;
/// What the recurrent units take and keep.
const HIDDEN: usize = 256;
/// What the encoder makes of a hop.
const EMB: usize = 512;
const ERB: usize = 32;
const DF: usize = 96;
/// Real and imaginary parts of the five coefficients of a frequency.
const COEFS: usize = 10;
/// The rows of a [`Matrix`] summed at once.
const ROWS: usize = 32;

/// Every channel at one frequency, and the unit weights are kept in: loads
/// never straddle two cache lines.
#[derive(Clone, Copy)]
#[repr(C, align(64))]
struct Channels([f32; CH]);
const ZERO: Channels = Channels([0.0; CH]);

#[derive(Clone, Copy)]
#[repr(C, align(64))]
struct Row([f32; ROWS]);

/// Whether this processor runs these.
pub fn supported() -> bool {
    is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma")
}

/// A graph's weights by the name of what they're given to.
struct Graph {
    values: HashMap<String, pb::TensorProto>,
    /// Each node's inputs, by its name.
    inputs: HashMap<String, Vec<String>>,
}

impl Graph {
    /// `model` goes once it's read, and the graph itself as soon as its
    /// weights are taken: together they are as large as those.
    fn read(model: Vec<u8>) -> Result<Self> {
        let model = tract_onnx::onnx().proto_model_for_read(&mut Cursor::new(model))?;
        let graph = model.graph.context("a network without a graph")?;
        let mut values = HashMap::new();
        for tensor in graph.initializer {
            values.insert(tensor.name.clone(), tensor);
        }
        let mut inputs = HashMap::new();
        for node in graph.node {
            if node.op_type == "Constant" {
                for tensor in node.attribute.into_iter().filter_map(|value| value.t) {
                    values.insert(node.output[0].clone(), tensor);
                }
            }
            inputs.insert(node.name, node.input);
        }
        Ok(Self { values, inputs })
    }

    /// The weights `node` takes as its input `at`, of the shape expected.
    fn weights(&self, node: &str, at: usize, shape: &[usize]) -> Result<Vec<f32>> {
        let name = self
            .inputs
            .get(node)
            .and_then(|inputs| inputs.get(at))
            .with_context(|| format!("no {node} in the network"))?;
        let tensor = self
            .values
            .get(name)
            .with_context(|| format!("no weights for {node}"))?;
        let data = tensor.raw_data.chunks_exact(4);
        // 1 is f32.
        ensure!(
            tensor.data_type == 1
                && tensor
                    .dims
                    .iter()
                    .map(|dim| *dim as usize)
                    .eq(shape.iter().copied())
                && data.len() == shape.iter().product::<usize>(),
            "{node} has weights of shape {:?}, not {shape:?}",
            tensor.dims
        );
        Ok(data
            .map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
            .collect())
    }

    fn bias(&self, node: &str) -> Result<Channels> {
        channels(&self.weights(node, 2, &[CH])?)
    }
}

fn channels(values: &[f32]) -> Result<Channels> {
    Ok(Channels(values.try_into()?))
}

/// A recurrent unit's matrix, `ROWS` rows at a time, column after column.
struct Matrix(Vec<[Row; HIDDEN]>);

/// The rows of a recurrent unit's matrices, as [`Matrix`] sums them: the
/// update's, the reset's and the new state's.
const PANELS: usize = 3 * HIDDEN / ROWS;
type Rows = [[f32; ROWS]; PANELS];

impl Matrix {
    fn new(weights: &[f32]) -> Self {
        let mut panels = vec![[Row([0.0; ROWS]); HIDDEN]; PANELS];
        for (at, weight) in weights.iter().enumerate() {
            let (row, col) = (at / HIDDEN, at % HIDDEN);
            panels[row / ROWS][col].0[row % ROWS] = *weight;
        }
        Self(panels)
    }

    /// The matrix by `x`, into `out`: two panels at once, for a sum waits
    /// four cycles for its last. Column after column, as tract sums them, so
    /// it rounds as tract's does.
    #[target_feature(enable = "avx2,fma")]
    fn by_one(&self, x: &[f32; HIDDEN], out: &mut Rows) {
        for pair in 0..PANELS / 2 {
            let (upper, lower) = (&self.0[2 * pair], &self.0[2 * pair + 1]);
            let mut a = [_mm256_setzero_ps(); 4];
            let mut b = [_mm256_setzero_ps(); 4];
            for col in 0..HIDDEN {
                let x = _mm256_set1_ps(x[col]);
                for at in 0..4 {
                    a[at] = _mm256_fmadd_ps(load(&upper[col].0, at), x, a[at]);
                }
                for at in 0..4 {
                    b[at] = _mm256_fmadd_ps(load(&lower[col].0, at), x, b[at]);
                }
            }
            for at in 0..4 {
                store(&mut out[2 * pair], at, a[at]);
                store(&mut out[2 * pair + 1], at, b[at]);
            }
        }
    }

    /// The matrix by each of `x`, reading it once.
    #[target_feature(enable = "avx2,fma")]
    fn by_two(&self, x: [&[f32; HIDDEN]; 2], out: &mut [Rows; 2]) {
        for panel in 0..PANELS {
            let weights = &self.0[panel];
            let mut a = [_mm256_setzero_ps(); 4];
            let mut b = [_mm256_setzero_ps(); 4];
            for col in 0..HIDDEN {
                let (x, y) = (_mm256_set1_ps(x[0][col]), _mm256_set1_ps(x[1][col]));
                for at in 0..4 {
                    let weights = load(&weights[col].0, at);
                    a[at] = _mm256_fmadd_ps(weights, x, a[at]);
                    b[at] = _mm256_fmadd_ps(weights, y, b[at]);
                }
            }
            for at in 0..4 {
                store(&mut out[0][panel], at, a[at]);
                store(&mut out[1][panel], at, b[at]);
            }
        }
    }
}

/// The `at`th eight of `values`.
#[target_feature(enable = "avx2,fma")]
#[inline]
fn load<const N: usize>(values: &[f32; N], at: usize) -> __m256 {
    assert!(at < N / 8);
    // SAFETY: it's within them.
    unsafe { _mm256_loadu_ps(values.as_ptr().add(at * 8)) }
}

#[target_feature(enable = "avx2,fma")]
#[inline]
fn store<const N: usize>(values: &mut [f32; N], at: usize, eight: __m256) {
    assert!(at < N / 8);
    // SAFETY: it's within them.
    unsafe { _mm256_storeu_ps(values.as_mut_ptr().add(at * 8), eight) }
}

/// The eight 8-wide sums of every channel.
type Sums = [__m256; 8];

#[target_feature(enable = "avx2,fma")]
#[inline]
fn sums(values: &Channels) -> Sums {
    let mut sums = [_mm256_setzero_ps(); 8];
    for at in 0..8 {
        sums[at] = load(&values.0, at);
    }
    sums
}

/// Adds `weights` by `x`.
#[target_feature(enable = "avx2,fma")]
#[inline]
fn add_by(sums: &mut Sums, weights: &Channels, x: __m256) {
    for at in 0..8 {
        sums[at] = _mm256_fmadd_ps(load(&weights.0, at), x, sums[at]);
    }
}

/// Adds `weights` by `x`, channel by channel.
#[target_feature(enable = "avx2,fma")]
#[inline]
fn add_each(sums: &mut Sums, weights: &Channels, x: &Channels) {
    for at in 0..8 {
        sums[at] = _mm256_fmadd_ps(load(&weights.0, at), load(&x.0, at), sums[at]);
    }
}

#[target_feature(enable = "avx2,fma")]
#[inline]
fn put(out: &mut Channels, sums: Sums) {
    for at in 0..8 {
        store(&mut out.0, at, sums[at]);
    }
}

/// [`put`], what's under 0 as 0.
#[target_feature(enable = "avx2,fma")]
#[inline]
fn put_relu(out: &mut Channels, sums: Sums) {
    for at in 0..8 {
        store(&mut out.0, at, _mm256_max_ps(sums[at], _mm256_setzero_ps()));
    }
}

/// A convolution of each channel alone over three frequencies.
struct Depthwise([Channels; 3]);

impl Depthwise {
    fn read(graph: &Graph, node: &str) -> Result<Self> {
        let weights = graph.weights(node, 1, &[CH, 1, 1, 3])?;
        let mut kernel = [ZERO; 3];
        for (at, weight) in weights.iter().enumerate() {
            kernel[at % 3].0[at / 3] = *weight;
        }
        Ok(Self(kernel))
    }

    /// The channels at frequency `at` of `x`, 0 past its ends.
    #[target_feature(enable = "avx2,fma")]
    #[inline]
    fn at(&self, x: &[Channels], at: usize) -> Sums {
        let mut out = sums(&ZERO);
        if at > 0 {
            add_each(&mut out, &self.0[0], &x[at - 1]);
        }
        add_each(&mut out, &self.0[1], &x[at]);
        if at + 1 < x.len() {
            add_each(&mut out, &self.0[2], &x[at + 1]);
        }
        out
    }

    /// As a transposed convolution that doubles the frequencies: the one at
    /// `at` of twice as many as `x` has.
    #[target_feature(enable = "avx2,fma")]
    #[inline]
    fn doubled(&self, x: &[Channels], at: usize) -> Sums {
        let mut out = sums(&ZERO);
        let from = at / 2;
        if at % 2 == 0 {
            add_each(&mut out, &self.0[1], &x[from]);
        } else {
            add_each(&mut out, &self.0[2], &x[from]);
            if from + 1 < x.len() {
                add_each(&mut out, &self.0[0], &x[from + 1]);
            }
        }
        out
    }
}

/// A convolution across channels at one frequency, then what's under 0 as 0.
struct Pointwise {
    /// For each channel it takes.
    weights: Box<[Channels; CH]>,
    bias: Channels,
}

impl Pointwise {
    fn read(graph: &Graph, node: &str) -> Result<Self> {
        let given = graph.weights(node, 1, &[CH, CH, 1, 1])?;
        let mut weights = Box::new([ZERO; CH]);
        for (at, weight) in given.iter().enumerate() {
            weights[at % CH].0[at / CH] = *weight;
        }
        Ok(Self {
            weights,
            bias: graph.bias(node)?,
        })
    }

    #[target_feature(enable = "avx2,fma")]
    #[inline]
    fn run(&self, x: Sums, out: &mut Channels) {
        let mut each = ZERO;
        put(&mut each, x);
        let mut total = sums(&self.bias);
        for from in 0..CH {
            add_by(
                &mut total,
                &self.weights[from],
                _mm256_set1_ps(each.0[from]),
            );
        }
        put_relu(out, total);
    }
}

/// The two in a row, at every `stride`th frequency.
struct Separable {
    depthwise: Depthwise,
    pointwise: Pointwise,
}

impl Separable {
    fn read(graph: &Graph, depthwise: &str, pointwise: &str) -> Result<Self> {
        Ok(Self {
            depthwise: Depthwise::read(graph, depthwise)?,
            pointwise: Pointwise::read(graph, pointwise)?,
        })
    }

    #[target_feature(enable = "avx2,fma")]
    fn run(&self, x: &[Channels], stride: usize, out: &mut [Channels]) {
        for at in 0..out.len() {
            let x = self.depthwise.at(x, at * stride);
            self.pointwise.run(x, &mut out[at]);
        }
    }

    #[target_feature(enable = "avx2,fma")]
    fn doubled(&self, x: &[Channels], out: &mut [Channels]) {
        for at in 0..out.len() {
            let x = self.depthwise.doubled(x, at);
            self.pointwise.run(x, &mut out[at]);
        }
    }
}

/// A weight and a bias for each channel, then what's under 0 as 0: how the
/// encoder's features join the decoder.
struct Path {
    weights: Channels,
    bias: Channels,
}

impl Path {
    fn read(graph: &Graph, node: &str) -> Result<Self> {
        Ok(Self {
            weights: channels(&graph.weights(node, 1, &[CH, 1, 1, 1])?)?,
            bias: graph.bias(node)?,
        })
    }

    /// Adds `x` through it to `out`.
    #[target_feature(enable = "avx2,fma")]
    fn join(&self, x: &[Channels], out: &mut [Channels]) {
        for f in 0..out.len() {
            let mut joined = sums(&self.bias);
            add_each(&mut joined, &self.weights, &x[f]);
            for at in 0..8 {
                let joined = _mm256_max_ps(joined[at], _mm256_setzero_ps());
                let sum = _mm256_add_ps(joined, load(&out[f].0, at));
                store(&mut out[f].0, at, sum);
            }
        }
    }
}

/// A linear layer in groups: each takes its own part of the input and makes
/// its own part of the output. As many groups as fill [`Channels`] go at
/// once.
struct Grouped {
    /// Groups at once, and what each takes and makes.
    together: usize,
    takes: usize,
    makes: usize,
    /// For each such set of groups and each input of a group.
    weights: Vec<Channels>,
}

impl Grouped {
    fn read(graph: &Graph, node: &str, shape: [usize; 3]) -> Result<Self> {
        let given = graph.weights(node, 1, &shape)?;
        let [groups, takes, makes] = shape;
        let together = CH / makes;
        let mut weights = vec![ZERO; groups / together * takes];
        for (at, weight) in given.iter().enumerate() {
            let (group, take, make) = (at / makes / takes, at / makes % takes, at % makes);
            weights[group / together * takes + take].0[group % together * makes + make] = *weight;
        }
        Ok(Self {
            together,
            takes,
            makes,
            weights,
        })
    }

    #[target_feature(enable = "avx2,fma")]
    fn run(&self, x: &[f32], out: &mut [f32]) {
        let (takes, together) = (self.takes, self.together);
        let made = self.makes * together;
        for set in 0..self.weights.len() / takes {
            let weights = &self.weights[set * takes..][..takes];
            let x = &x[set * takes * together..][..takes * together];
            let mut total = sums(&ZERO);
            for take in 0..takes {
                for at in 0..8 {
                    // Which of the groups together makes these eight.
                    let group = at * together / 8;
                    let x = _mm256_set1_ps(x[group * takes + take]);
                    total[at] = _mm256_fmadd_ps(load(&weights[take].0, at), x, total[at]);
                }
            }
            let mut all = ZERO;
            put(&mut all, total);
            out[set * made..][..made].copy_from_slice(&all.0[..made]);
        }
    }

    /// [`Self::run`], what's under 0 as 0.
    #[target_feature(enable = "avx2,fma")]
    fn relu(&self, x: &[f32], out: &mut [f32]) {
        self.run(x, out);
        for at in 0..out.len() {
            out[at] = out[at].max(0.0);
        }
    }
}

/// A gated recurrent unit's weights.
struct Gru {
    input: Matrix,
    state: Matrix,
    /// The update's, the reset's and the new state's, the first two with the
    /// state's own added.
    bias: [f32; 3 * HIDDEN],
    /// The state's own for the new state, which the reset scales.
    state_bias: [f32; HIDDEN],
}

impl Gru {
    fn read(graph: &Graph, node: &str) -> Result<Self> {
        let shape = [1, 3 * HIDDEN, HIDDEN];
        let bias = graph.weights(node, 3, &[1, 6 * HIDDEN])?;
        let (input, state) = bias.split_at(3 * HIDDEN);
        let mut together = input.to_vec();
        for (bias, state) in together.iter_mut().zip(&state[..2 * HIDDEN]) {
            *bias += state;
        }
        Ok(Self {
            input: Matrix::new(&graph.weights(node, 1, &shape)?),
            state: Matrix::new(&graph.weights(node, 2, &shape)?),
            bias: together.as_slice().try_into()?,
            state_bias: state[2 * HIDDEN..].try_into()?,
        })
    }

    /// Takes each hop of `x` in place, leaving the state after it.
    #[target_feature(enable = "avx2,fma")]
    fn run(&self, curves: &Curves, x: &mut [[f32; HIDDEN]], state: &mut [f32; HIDDEN]) {
        let mut hop = 0;
        while hop < x.len() {
            let mut inputs = [[[0f32; ROWS]; PANELS]; 2];
            let hops = (x.len() - hop).min(2);
            if hops == 2 {
                self.input.by_two([&x[hop], &x[hop + 1]], &mut inputs);
            } else {
                self.input.by_one(&x[hop], &mut inputs[0]);
            }
            for input in &mut inputs[..hops] {
                self.step(curves, input.as_flattened_mut(), state);
                x[hop] = *state;
                hop += 1;
            }
        }
    }

    /// Moves `state` on by a hop, whose `input` is through its matrix.
    #[target_feature(enable = "avx2,fma")]
    fn step(&self, curves: &Curves, input: &mut [f32], state: &mut [f32; HIDDEN]) {
        let mut from_state = [[0f32; ROWS]; PANELS];
        self.state.by_one(state, &mut from_state);
        let (gates, new) = input.split_at_mut(2 * HIDDEN);
        let (from_gates, from_new) = from_state.as_flattened().split_at(2 * HIDDEN);
        for at in 0..2 * HIDDEN {
            gates[at] += from_gates[at] + self.bias[at];
        }
        curves.sigmoid(gates);
        let (update, reset) = gates.split_at(HIDDEN);
        for at in 0..HIDDEN {
            let kept = reset[at] * (from_new[at] + self.state_bias[at]);
            new[at] += kept + self.bias[2 * HIDDEN + at];
        }
        curves.tanh(new);
        for at in 0..HIDDEN {
            state[at] = (1.0 - update[at]) * new[at] + update[at] * state[at];
        }
    }
}

/// tract's own sigmoid and hyperbolic tangent, for the processor.
struct Curves {
    sigmoid: Box<dyn ElementWise<f32>>,
    tanh: Box<dyn ElementWise<f32>>,
}

impl Curves {
    fn new() -> Result<Self> {
        Ok(Self {
            sigmoid: Func::Sigmoid.ew_f32()?,
            tanh: Func::Tanh.ew_f32()?,
        })
    }

    fn sigmoid(&self, values: &mut [f32]) {
        self.sigmoid.run(values).expect("a sigmoid of numbers");
    }

    fn tanh(&self, values: &mut [f32]) {
        self.tanh.run(values).expect("a tanh of numbers");
    }
}

struct Encoder {
    /// Three hops by three frequencies.
    erb_conv0: [[Channels; 3]; 3],
    erb_bias0: Channels,
    erb_conv1: Separable,
    erb_conv2: Separable,
    erb_conv3: Separable,
    /// The first half of the channels are the spectrum's real part's, the
    /// others its imaginary part's.
    df_conv0: [[Channels; 3]; 3],
    df_point0: Pointwise,
    df_conv1: Separable,
    df_fc_emb: Grouped,
    linear_in: Grouped,
    gru: Gru,
    linear_out: Grouped,
    lsnr: [f32; EMB],
    lsnr_bias: f32,
}

struct ErbDecoder {
    linear_in: Grouped,
    grus: [Gru; 2],
    linear_out: Grouped,
    paths: [Path; 4],
    convt3: Separable,
    convt2: Separable,
    convt1: Separable,
    conv0_out: [Channels; 3],
    conv0_bias: f32,
}

struct DfDecoder {
    linear_in: Grouped,
    grus: [Gru; 2],
    skip: Grouped,
    out: Grouped,
    /// For each coefficient and hop, half the channels.
    convp: [[[f32; CH / 2]; 5]; COEFS],
    /// For each coefficient taken, those made, with room to load them.
    convp_point: [[f32; 16]; COEFS],
    convp_bias: [f32; COEFS],
}

/// The three networks' weights, for any number of [`State`]s.
pub struct Weights {
    enc: Encoder,
    erb: ErbDecoder,
    df: DfDecoder,
    curves: Curves,
}

fn kernel(weights: &[f32]) -> [[Channels; 3]; 3] {
    let mut kernel = [[ZERO; 3]; 3];
    for (at, weight) in weights.iter().enumerate() {
        kernel[at / 3 % 3][at % 3].0[at / 9] = *weight;
    }
    kernel
}

impl Weights {
    /// From the three graphs; an error where the processor can't run them.
    pub fn read(enc: Vec<u8>, erb_dec: Vec<u8>, df_dec: Vec<u8>) -> Result<Self> {
        ensure!(supported(), "the processor has no AVX2 or no FMA");
        let g = Graph::read(enc)?;
        let enc = Encoder {
            erb_conv0: kernel(&g.weights("/erb_conv0/1/Conv", 1, &[CH, 1, 3, 3])?),
            erb_bias0: g.bias("/erb_conv0/1/Conv")?,
            erb_conv1: Separable::read(&g, "/erb_conv1/0/Conv", "/erb_conv1/1/Conv")?,
            erb_conv2: Separable::read(&g, "/erb_conv2/Conv", "/erb_conv2/Conv_1")?,
            erb_conv3: Separable::read(&g, "/erb_conv3/0/Conv", "/erb_conv3/1/Conv")?,
            df_conv0: kernel(&g.weights("/df_conv0/1/Conv", 1, &[CH, 1, 3, 3])?),
            df_point0: Pointwise::read(&g, "/df_conv0/2/Conv")?,
            df_conv1: Separable::read(&g, "/df_conv1/Conv", "/df_conv1/Conv_1")?,
            df_fc_emb: Grouped::read(&g, "/df_fc_emb/0/Einsum", [32, 96, 16])?,
            linear_in: Grouped::read(&g, "/emb_gru/linear_in/0/Einsum", [16, 32, 16])?,
            gru: Gru::read(&g, "/emb_gru/GRU")?,
            linear_out: Grouped::read(&g, "/emb_gru/linear_out/0/Einsum", [16, 16, 32])?,
            lsnr: g
                .weights("/lsnr_fc/0/MatMul", 1, &[EMB, 1])?
                .as_slice()
                .try_into()?,
            lsnr_bias: g.weights("/lsnr_fc/0/Add", 0, &[1])?[0],
        };
        drop(g);
        let g = Graph::read(erb_dec)?;
        let out = g.weights("/conv0_out/0/Conv", 1, &[1, CH, 1, 3])?;
        let mut conv0_out = [ZERO; 3];
        for (at, weight) in out.iter().enumerate() {
            conv0_out[at % 3].0[at / 3] = *weight;
        }
        let erb = ErbDecoder {
            linear_in: Grouped::read(&g, "/emb_gru/linear_in/Einsum", [16, 32, 16])?,
            grus: [
                Gru::read(&g, "/emb_gru/GRU")?,
                Gru::read(&g, "/emb_gru/GRU_1")?,
            ],
            linear_out: Grouped::read(&g, "/emb_gru/linear_out/Einsum", [16, 16, 32])?,
            paths: [
                Path::read(&g, "/conv0p/Conv")?,
                Path::read(&g, "/conv1p/Conv")?,
                Path::read(&g, "/conv2p/Conv")?,
                Path::read(&g, "/conv3p/0/Conv")?,
            ],
            convt3: Separable::read(&g, "/convt3/Conv", "/convt3/Conv_1")?,
            convt2: Separable::read(&g, "/convt2/0/ConvTranspose", "/convt2/1/Conv")?,
            convt1: Separable::read(&g, "/convt1/ConvTranspose", "/convt1/Conv")?,
            conv0_out,
            conv0_bias: g.weights("/conv0_out/0/Conv", 2, &[1])?[0],
        };
        drop(g);
        let g = Graph::read(df_dec)?;
        let mut convp = [[[0.0; CH / 2]; 5]; COEFS];
        let given = g.weights("/df_convp/df_convp.1/Conv", 1, &[COEFS, CH / 2, 5, 1])?;
        for (at, weight) in given.iter().enumerate() {
            convp[at / 160][at % 5][at / 5 % (CH / 2)] = *weight;
        }
        let mut convp_point = [[0.0; 16]; COEFS];
        let given = g.weights("/df_convp/df_convp.2/Conv", 1, &[COEFS, COEFS, 1, 1])?;
        for (at, weight) in given.iter().enumerate() {
            convp_point[at % COEFS][at / COEFS] = *weight;
        }
        let df = DfDecoder {
            linear_in: Grouped::read(&g, "/df_gru/linear_in/linear_in.0/Einsum", [8, 64, 32])?,
            grus: [
                Gru::read(&g, "/df_gru/gru/GRU")?,
                Gru::read(&g, "/df_gru/gru/GRU_1")?,
            ],
            skip: Grouped::read(&g, "/df_skip/Einsum", [16, 32, 16])?,
            out: Grouped::read(&g, "/df_out/df_out.0/Einsum", [16, 16, 60])?,
            convp,
            convp_point,
            convp_bias: g
                .weights("/df_convp/df_convp.2/Conv", 2, &[COEFS])?
                .as_slice()
                .try_into()?,
        };
        Ok(Self {
            enc,
            erb,
            df,
            curves: Curves::new()?,
        })
    }
}

/// What a hop leaves for the decoders.
#[derive(Clone)]
struct Features {
    e0: [Channels; ERB],
    e1: [Channels; ERB / 2],
    e2: [Channels; ERB / 4],
    e3: [Channels; ERB / 4],
    emb: [f32; EMB],
}

/// What one sound's networks keep from hop to hop, with room for their work.
#[derive(Clone)]
pub struct State {
    /// The last two hops' inputs, then those of the hops going on.
    erb: Vec<[f32; ERB]>,
    spec: Vec<[[f32; 2]; DF]>,
    enc_gru: [f32; HIDDEN],
    erb_grus: [[f32; HIDDEN]; 2],
    df_grus: [[f32; HIDDEN]; 2],
    /// The encoder's `c0` of the last four hops the coefficients were made
    /// for, then those of the hops going on.
    c0: Vec<[Channels; DF]>,
    features: Vec<Features>,
    hidden: Vec<[f32; HIDDEN]>,
    gains: Vec<[f32; ERB]>,
    coefs: Vec<[[f32; COEFS]; DF]>,
}

impl State {
    pub fn new(frames: usize) -> Self {
        let features = Features {
            e0: [ZERO; ERB],
            e1: [ZERO; ERB / 2],
            e2: [ZERO; ERB / 4],
            e3: [ZERO; ERB / 4],
            emb: [0.0; EMB],
        };
        Self {
            erb: vec![[0.0; ERB]; 2 + frames],
            spec: vec![[[0.0; 2]; DF]; 2 + frames],
            enc_gru: [0.0; HIDDEN],
            erb_grus: [[0.0; HIDDEN]; 2],
            df_grus: [[0.0; HIDDEN]; 2],
            c0: vec![[ZERO; DF]; 4 + frames],
            features: vec![features; frames],
            hidden: vec![[0.0; HIDDEN]; frames],
            gains: vec![[0.0; ERB]; frames],
            coefs: vec![[[0.0; COEFS]; DF]; frames],
        }
    }

    /// Runs the encoder on each hop's features: `erb`, 32 a hop, and `spec`,
    /// 96 pairs a hop. `lsnr` gets each hop's speech-to-noise estimate.
    pub fn encode(&mut self, weights: &Weights, erb: &[f32], spec: &[f32], lsnr: &mut [f32]) {
        // SAFETY: there are weights only where the processor has these.
        unsafe { self.encode_with(weights, erb, spec, lsnr) }
    }

    /// Each hop's gains, 32 a hop, from what [`Self::encode`] left.
    pub fn make_gains(&mut self, weights: &Weights) {
        // SAFETY: as in `encode`.
        unsafe { self.gains_with(weights) }
    }

    /// Each hop's coefficients, 96 times 5 pairs a hop, from what
    /// [`Self::encode`] left.
    pub fn make_coefs(&mut self, weights: &Weights) {
        // SAFETY: as in `encode`.
        unsafe { self.coefs_with(weights) }
    }

    /// The gains last made.
    pub fn gains(&self) -> &[f32] {
        self.gains.as_flattened()
    }

    /// The coefficients last made.
    pub fn coefs(&self) -> &[f32] {
        self.coefs.as_flattened().as_flattened()
    }

    #[target_feature(enable = "avx2,fma")]
    fn encode_with(&mut self, weights: &Weights, erb: &[f32], spec: &[f32], lsnr: &mut [f32]) {
        let enc = &weights.enc;
        let frames = self.features.len();
        self.erb.copy_within(frames.., 0);
        self.erb[2..].as_flattened_mut().copy_from_slice(erb);
        self.spec.copy_within(frames.., 0);
        let new = self.spec[2..].as_flattened_mut().as_flattened_mut();
        new.copy_from_slice(spec);
        for hop in 0..frames {
            let features = &mut self.features[hop];
            let erb = &self.erb[hop..hop + 3];
            for f in 0..ERB {
                let mut total = sums(&enc.erb_bias0);
                for t in 0..3 {
                    for k in near(f, ERB) {
                        let x = _mm256_set1_ps(erb[t][f + k - 1]);
                        add_by(&mut total, &enc.erb_conv0[t][k], x);
                    }
                }
                put_relu(&mut features.e0[f], total);
            }
            enc.erb_conv1.run(&features.e0, 2, &mut features.e1);
            enc.erb_conv2.run(&features.e1, 2, &mut features.e2);
            enc.erb_conv3.run(&features.e2, 1, &mut features.e3);

            let c0 = &mut self.c0[4 + hop];
            let spec = &self.spec[hop..hop + 3];
            for f in 0..DF {
                let mut total = sums(&ZERO);
                for t in 0..3 {
                    for k in near(f, DF) {
                        let weights = &enc.df_conv0[t][k].0;
                        let x = spec[t][f + k - 1];
                        let x = [_mm256_set1_ps(x[0]), _mm256_set1_ps(x[1])];
                        for at in 0..8 {
                            let weights = load(weights, at);
                            total[at] = _mm256_fmadd_ps(weights, x[at / 4], total[at]);
                        }
                    }
                }
                enc.df_point0.run(total, &mut c0[f]);
            }
            let mut c1 = [ZERO; DF / 2];
            enc.df_conv1.run(c0, 2, &mut c1);
            let mut emb = [0f32; EMB];
            enc.df_fc_emb.relu(flat(&c1), &mut emb);
            let e3 = flat(&features.e3);
            for at in 0..EMB {
                emb[at] += e3[at];
            }
            enc.linear_in.relu(&emb, &mut self.hidden[hop]);
        }
        enc.gru
            .run(&weights.curves, &mut self.hidden, &mut self.enc_gru);
        for ((features, hidden), lsnr) in self.features.iter_mut().zip(&self.hidden).zip(lsnr) {
            enc.linear_out.relu(hidden, &mut features.emb);
            let mut value = [dot(&features.emb, &enc.lsnr) + enc.lsnr_bias];
            weights.curves.sigmoid(&mut value);
            *lsnr = value[0] * 50.0 - 15.0;
        }
    }

    #[target_feature(enable = "avx2,fma")]
    fn gains_with(&mut self, weights: &Weights) {
        let dec = &weights.erb;
        for (features, hidden) in self.features.iter().zip(&mut self.hidden) {
            dec.linear_in.relu(&features.emb, hidden);
        }
        for (gru, state) in dec.grus.iter().zip(&mut self.erb_grus) {
            gru.run(&weights.curves, &mut self.hidden, state);
        }
        let hops = self.features.iter().zip(&self.hidden).zip(&mut self.gains);
        for ((features, hidden), gains) in hops {
            let mut d3 = [ZERO; ERB / 4];
            dec.linear_out.relu(hidden, flat_mut(&mut d3));
            dec.paths[3].join(&features.e3, &mut d3);
            let mut d2 = [ZERO; ERB / 4];
            dec.convt3.run(&d3, 1, &mut d2);
            dec.paths[2].join(&features.e2, &mut d2);
            let mut d1 = [ZERO; ERB / 2];
            dec.convt2.doubled(&d2, &mut d1);
            dec.paths[1].join(&features.e1, &mut d1);
            let mut d0 = [ZERO; ERB];
            dec.convt1.doubled(&d1, &mut d0);
            dec.paths[0].join(&features.e0, &mut d0);
            for f in 0..ERB {
                gains[f] = dec.conv0_bias;
                for k in near(f, ERB) {
                    gains[f] += dot(&d0[f + k - 1].0, &dec.conv0_out[k].0);
                }
            }
            weights.curves.sigmoid(gains);
        }
    }

    #[target_feature(enable = "avx2,fma")]
    fn coefs_with(&mut self, weights: &Weights) {
        let dec = &weights.df;
        for (features, hidden) in self.features.iter().zip(&mut self.hidden) {
            dec.linear_in.relu(&features.emb, hidden);
        }
        for (gru, state) in dec.grus.iter().zip(&mut self.df_grus) {
            gru.run(&weights.curves, &mut self.hidden, state);
        }
        for (hop, coefs) in self.coefs.iter_mut().enumerate() {
            let mut skip = [0f32; HIDDEN];
            dec.skip.run(&self.features[hop].emb, &mut skip);
            for at in 0..HIDDEN {
                skip[at] += self.hidden[hop][at];
            }
            dec.out.run(&skip, coefs.as_flattened_mut());
            weights.curves.tanh(coefs.as_flattened_mut());
            let c0 = &self.c0[hop..hop + 5];
            for f in 0..DF {
                let mut total = [0f32; 16];
                total[..COEFS].copy_from_slice(&dec.convp_bias);
                let mut total = [load(&total, 0), load(&total, 1)];
                for made in 0..COEFS {
                    let half = made / (COEFS / 2) * 4;
                    let mut lanes = [_mm256_setzero_ps(); 4];
                    for t in 0..5 {
                        let (weights, c0) = (&dec.convp[made][t], &c0[t][f].0);
                        for at in 0..4 {
                            let x = load(c0, half + at);
                            lanes[at] = _mm256_fmadd_ps(load(weights, at), x, lanes[at]);
                        }
                    }
                    let value = _mm256_set1_ps(add_up(lanes));
                    for at in 0..2 {
                        let weights = load(&dec.convp_point[made], at);
                        total[at] = _mm256_fmadd_ps(value, weights, total[at]);
                    }
                }
                let mut sum = [0f32; 16];
                for at in 0..2 {
                    store(&mut sum, at, _mm256_max_ps(total[at], _mm256_setzero_ps()));
                }
                for at in 0..COEFS {
                    coefs[f][at] += sum[at];
                }
            }
        }
        // The next hops' are after the last four.
        let frames = self.coefs.len();
        self.c0.copy_within(frames.., 0);
    }
}

fn flat(channels: &[Channels]) -> &[f32] {
    // SAFETY: `Channels` is its 64 values and nothing else, aligned to its
    // own size's divisor, so an array of them is their values in a row.
    unsafe { std::slice::from_raw_parts(channels.as_ptr().cast(), channels.len() * CH) }
}

fn flat_mut(channels: &mut [Channels]) -> &mut [f32] {
    // SAFETY: as in `flat`.
    unsafe { std::slice::from_raw_parts_mut(channels.as_mut_ptr().cast(), channels.len() * CH) }
}

#[target_feature(enable = "avx2,fma")]
#[inline]
fn add_up(lanes: [__m256; 4]) -> f32 {
    let [a, b, c, d] = lanes;
    let all = _mm256_add_ps(_mm256_add_ps(a, b), _mm256_add_ps(c, d));
    let four = _mm_add_ps(_mm256_castps256_ps128(all), _mm256_extractf128_ps::<1>(all));
    let two = _mm_add_ps(four, _mm_movehl_ps(four, four));
    _mm_cvtss_f32(_mm_add_ss(two, _mm_shuffle_ps::<1>(two, two)))
}

/// The sum of the products of `a` and `b`, a multiple of 32 of them.
#[target_feature(enable = "avx2,fma")]
fn dot<const N: usize>(a: &[f32; N], b: &[f32; N]) -> f32 {
    let mut lanes = [_mm256_setzero_ps(); 4];
    for at in 0..N / 8 {
        lanes[at % 4] = _mm256_fmadd_ps(load(a, at), load(b, at), lanes[at % 4]);
    }
    add_up(lanes)
}

/// Which of a kernel's three frequencies fall on one of `count`, centred on
/// `f`.
#[inline]
fn near(f: usize, count: usize) -> std::ops::Range<usize> {
    usize::from(f == 0)..if f + 1 == count { 2 } else { 3 }
}
