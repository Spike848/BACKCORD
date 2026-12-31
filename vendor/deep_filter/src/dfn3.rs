//! BACKCORD: DeepFilterNet 3's three networks written out, rather than run by
//! tract from their graphs. They are small and never change shape, and tract
//! spent more than half of their time around the sums: packing, copying,
//! starting a kernel for each of a grouped layer's 16 groups. The weights are
//! the graphs' own and most sums go in tract's order, so the sound comes out
//! within a tenth of a 16-bit step of tract's.
//!
//! The sums ([`run`]) are compiled once for each [`Kind`] of processor: AVX2
//! and FMA, which every PC processor has had since about 2013, and less for
//! those before. The names are the training code's
//! (`DeepFilterNet/df/deepfilternet3.py`).

// The loops count rather than chain iterators: the compiler doesn't inline an
// iterator's steps into a function with processor features of its own, which
// made each of them a call and all of it twice as slow.
#![allow(clippy::needless_range_loop)]

use anyhow::{ensure, Result};

#[cfg(feature = "tract")]
pub use graph::read_as_tract_does;
use graph::Graph;

mod graph;
mod lanes;
#[macro_use]
mod run;

networks!(avx2_fma, fused, #[target_feature(enable = "avx2,fma")]);
networks!(avx_fma, fused, #[target_feature(enable = "avx,fma")]);
networks!(avx, apart, #[target_feature(enable = "avx")]);
networks!(sse2, halves, #[target_feature(enable = "sse2")]);

/// What of a processor the sums use. They go in one order whichever it is;
/// without FMA each product is rounded before it's added, as tract's are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Avx2Fma,
    /// AMD's processors of 2012 to 2014.
    AvxFma,
    /// Intel's of 2011 to 2013, among others.
    Avx,
    /// Every x86-64 processor.
    Sse2,
}

impl Kind {
    /// The fastest first.
    pub const ALL: [Self; 4] = [Self::Avx2Fma, Self::AvxFma, Self::Avx, Self::Sse2];

    /// Whether this processor has it.
    pub fn supported(self) -> bool {
        match self {
            Self::Avx2Fma => is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma"),
            Self::AvxFma => is_x86_feature_detected!("avx") && is_x86_feature_detected!("fma"),
            Self::Avx => is_x86_feature_detected!("avx"),
            Self::Sse2 => true,
        }
    }

    /// The fastest this processor has.
    pub fn best() -> Self {
        Self::ALL
            .into_iter()
            .find(|kind| kind.supported())
            .unwrap_or(Self::Sse2)
    }
}

/// Runs a function of [`run`]'s as compiled for a [`Kind`], which the
/// processor must have.
macro_rules! by_kind {
    ($kind:expr, $name:ident($($argument:expr),*)) => {
        match $kind {
            Kind::Avx2Fma => avx2_fma::$name($($argument),*),
            Kind::AvxFma => avx_fma::$name($($argument),*),
            Kind::Avx => avx::$name($($argument),*),
            Kind::Sse2 => sse2::$name($($argument),*),
        }
    };
}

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
}

/// A curve as tract has it, whose coefficients these are: the ratio of two
/// polynomials of the square, the one over by the value too, between
/// `-limit` and `limit`, where it's flat.
struct Curve {
    limit: f32,
    /// The highest power's first.
    over: [f32; 7],
    under: [f32; 4],
}

/// The sigmoid less a half.
const SIGMOID: Curve = Curve {
    limit: 14.5,
    over: [
        -4.433153405e-18,
        1.169974371e-14,
        -1.875289645e-11,
        4.257889523e-8,
        0.00004811817576,
        0.008163842030,
        0.25,
    ],
    under: [3.922935744e-6, 0.001524872358, 0.1159886749, 1.0],
};

const TANH: Curve = Curve {
    limit: 7.5,
    over: [
        -8.488492677e-14,
        5.277853000e-11,
        -2.022500419e-8,
        0.00001115424833,
        0.003103950131,
        0.1308400453,
        1.0,
    ],
    under: [0.0002546136580, 0.02449515379, 0.4641733162, 1.0],
};

/// The sigmoid of each of `values`, or its hyperbolic tangent, by sums of
/// `kind`: for the tests, which put them beside tract's.
pub fn curve(kind: Kind, tanh: bool, values: &mut [f32]) -> Result<()> {
    ensure!(kind.supported(), "the processor has no {kind:?}");
    // SAFETY: the processor has it, as just checked.
    unsafe {
        if tanh {
            by_kind!(kind, tanh(values));
        } else {
            by_kind!(kind, sigmoid(values));
        }
    }
    Ok(())
}

/// As [`curve`], by tract's own for the processor.
#[cfg(feature = "tract")]
pub fn curve_by_tract(tanh: bool, values: &mut [f32]) -> Result<()> {
    use tract_core::tract_linalg::routines::Func;
    let curve = if tanh { Func::Tanh } else { Func::Sigmoid };
    curve.ew_f32()?.run(values)?;
    Ok(())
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
    kind: Kind,
}

fn kernel(weights: &[f32]) -> [[Channels; 3]; 3] {
    let mut kernel = [[ZERO; 3]; 3];
    for (at, weight) in weights.iter().enumerate() {
        kernel[at / 3 % 3][at % 3].0[at / 9] = *weight;
    }
    kernel
}

impl Weights {
    /// What of the processor the sums use.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// From the three graphs, for sums of `kind`; an error where the
    /// processor has none. Each graph goes as soon as its weights are taken.
    pub fn read(kind: Kind, enc: Vec<u8>, erb_dec: Vec<u8>, df_dec: Vec<u8>) -> Result<Self> {
        ensure!(kind.supported(), "the processor has no {kind:?}");
        let model = enc;
        let g = Graph::read(&model)?;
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
        drop(model);
        let model = erb_dec;
        let g = Graph::read(&model)?;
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
        drop(model);
        let model = df_dec;
        let g = Graph::read(&model)?;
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
        Ok(Self { enc, erb, df, kind })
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
    room: Room,
}

/// The recurrent units' room for their work: the first of the sounds going
/// side by side lends its own, kept as zeroing one anew takes a while.
#[derive(Clone, Default)]
struct Room {
    x: Vec<[f32; HIDDEN]>,
    inputs: Vec<Rows>,
    states: Vec<[f32; HIDDEN]>,
    from_states: Vec<Rows>,
}

impl Room {
    fn fit(&mut self, sounds: usize) {
        if self.states.len() < sounds {
            self.x.resize(2 * sounds, [0.0; HIDDEN]);
            self.inputs.resize(2 * sounds, [[0.0; ROWS]; PANELS]);
            self.states.resize(sounds, [0.0; HIDDEN]);
            self.from_states.resize(sounds, [[0.0; ROWS]; PANELS]);
        }
    }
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
            room: Room::default(),
        }
    }

    /// The encoder's first part, on each hop's features: `erb`, 32 a hop, and
    /// `spec`, 96 pairs a hop. [`remember`] and [`Self::estimate`] follow.
    pub fn hear(&mut self, weights: &Weights, erb: &[f32], spec: &[f32]) {
        // SAFETY: there are weights of a kind only where the processor has it.
        unsafe { by_kind!(weights.kind, hear(self, weights, erb, spec)) }
    }

    /// The encoder's last part: `lsnr` gets each hop's speech-to-noise
    /// estimate.
    pub fn estimate(&mut self, weights: &Weights, lsnr: &mut [f32]) {
        // SAFETY: as in `hear`.
        unsafe { by_kind!(weights.kind, estimate(self, weights, lsnr)) }
    }

    /// The gains last made.
    pub fn gains(&self) -> &[f32] {
        self.gains.as_flattened()
    }

    /// The coefficients last made.
    pub fn coefs(&self) -> &[f32] {
        self.coefs.as_flattened().as_flattened()
    }
}

/// The sounds whose recurrent units run side by side; more go in turns.
const SOUNDS: usize = 4;

/// The encoder's recurrent unit, for each of `states`, all of as many hops:
/// between [`State::hear`] and [`State::estimate`].
pub fn remember(weights: &Weights, states: &mut [&mut State]) {
    for states in states.chunks_mut(SOUNDS) {
        // SAFETY: as in `State::hear`.
        unsafe { by_kind!(weights.kind, remember(states, weights)) }
    }
}

/// Each hop's gains, 32 a hop, for each of `states`, from what
/// [`State::estimate`] left.
pub fn make_gains(weights: &Weights, states: &mut [&mut State]) {
    for states in states.chunks_mut(SOUNDS) {
        // SAFETY: as in `State::hear`.
        unsafe { by_kind!(weights.kind, make_gains(states, weights)) }
    }
}

/// Each hop's coefficients, 96 times 5 pairs a hop, for each of `states`, from
/// what [`State::estimate`] left.
pub fn make_coefs(weights: &Weights, states: &mut [&mut State]) {
    for states in states.chunks_mut(SOUNDS) {
        // SAFETY: as in `State::hear`.
        unsafe { by_kind!(weights.kind, make_coefs(states, weights)) }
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

/// Which of a kernel's three frequencies fall on one of `count`, centred on
/// `f`.
#[inline]
fn near(f: usize, count: usize) -> std::ops::Range<usize> {
    usize::from(f == 0)..if f + 1 == count { 2 } else { 3 }
}
