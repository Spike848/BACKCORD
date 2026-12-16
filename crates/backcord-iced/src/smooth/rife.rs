//! AI Smoothness's network: RIFE v4.6 (Practical-RIFE, MIT licence for its
//! code and trained models, credited in THIRD_PARTY.md), which makes the
//! picture between two frames at any time between them from the flow it
//! estimates, as compute passes in WGSL (`rife.wgsl`) on wgpu. Its weights,
//! about 5.3 million, come with the app (`rife_v4_6.bin`, written by
//! `scripts/rife-weights` from the model as rife-ncnn-vulkan ships it).
//!
//! Four flow blocks, each at a scale of the frame (1/8, 1/4, 1/2 and 1 of
//! it in the model, half that here unless the frame is small, see
//! [`scale_for`]): each takes both frames warped by the flow so far, the
//! time and the blend mask, shrunk to its scale, with the flow, through two
//! stride 2 convolutions, eight residual ones and a transposed convolution
//! back to its scale, and adds what it finds to the flow and the mask. The
//! picture is both frames warped by the flow to the time asked, blended by
//! the mask.

use std::sync::OnceLock;

/// The network's passes, in WGSL.
pub const SHADER: &str = include_str!("rife.wgsl");

/// The weights, as `scripts/rife-weights` writes them: each layer's as
/// little-endian f16s, then its bias as little-endian f32s.
const WEIGHTS: &[u8] = include_bytes!("rife_v4_6.bin");

/// Each block's width, and the channels it takes in.
pub const WIDTHS: [usize; 4] = [192, 128, 96, 64];
pub const INPUTS: [usize; 4] = [7, 12, 12, 12];

/// How much smaller than the frame each block works, in the model.
pub const SCALES: [u32; 4] = [8, 4, 2, 1];

/// The leaky ReLU's slope below zero, as `rife.wgsl` has it.
#[cfg(test)]
pub const SLOPE: f32 = 0.2;

/// One of the network's layers: a 3 by 3 convolution (stride 1 or 2), or
/// the 4 by 4 stride 2 transposed convolution ending a block.
pub struct Layer {
    pub outputs: usize,
    pub inputs: usize,
    pub kernel: usize,
    /// The shaders run each layer at the stride its place says; the CPU's
    /// reference reads it.
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "read by the CPU's reference, in tests")
    )]
    pub stride: usize,
    /// By output, input, row and column.
    pub weights: Vec<f32>,
    pub bias: Vec<f32>,
}

impl Layer {
    pub fn weight(&self, output: usize, input: usize, y: usize, x: usize) -> f32 {
        self.weights[((output * self.inputs + input) * self.kernel + y) * self.kernel + x]
    }

    /// A transposed convolution, which ends a block.
    pub fn transposed(&self) -> bool {
        self.kernel == 4
    }
}

/// Each block's layers' shapes: (outputs, inputs, kernel, stride).
fn shapes() -> Vec<(usize, usize, usize, usize)> {
    let mut shapes = Vec::new();
    for (width, inputs) in WIDTHS.into_iter().zip(INPUTS) {
        shapes.push((width / 2, inputs, 3, 2));
        shapes.push((width, width / 2, 3, 2));
        shapes.extend([(width, width, 3, 1); 8]);
        shapes.push((24, width, 4, 2));
    }
    shapes
}

/// The layers of each block: 11.
pub const BLOCK_LAYERS: usize = 11;

/// An IEEE half's value.
fn half(bits: u16) -> f32 {
    let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
    let exponent = i32::from((bits >> 10) & 0x1F);
    let fraction = f32::from(bits & 0x3FF);
    sign * match exponent {
        0 => fraction * 2f32.powi(-24),
        31 if fraction == 0.0 => f32::INFINITY,
        31 => f32::NAN,
        _ => (1.0 + fraction / 1024.0) * 2f32.powi(exponent - 15),
    }
}

/// The network's 44 layers, read once.
pub fn model() -> &'static [Layer] {
    static MODEL: OnceLock<Vec<Layer>> = OnceLock::new();
    MODEL.get_or_init(|| {
        let mut at = 0;
        shapes()
            .into_iter()
            .map(|(outputs, inputs, kernel, stride)| {
                let count = outputs * inputs * kernel * kernel;
                let weights = WEIGHTS[at..at + count * 2]
                    .chunks_exact(2)
                    .map(|bytes| half(u16::from_le_bytes([bytes[0], bytes[1]])))
                    .collect();
                at += count * 2;
                let bias = WEIGHTS[at..at + outputs * 4]
                    .chunks_exact(4)
                    .map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
                    .collect();
                at += outputs * 4;
                Layer {
                    outputs,
                    inputs,
                    kernel,
                    stride,
                    weights,
                    bias,
                }
            })
            .collect()
    })
}

/// How much smaller than the model has it each block works for a frame of
/// `size`, as RIFE's own players shrink it for large frames: half (flow
/// at 1/16 to 1/2 of the frame) from 720p, a quarter from 1080p (1/32 to
/// 1/4); as the model has it below. The flow's finest is then 640 to 960
/// pixels across.
pub fn scale_for(size: (u32, u32)) -> u32 {
    match size.0.max(size.1) {
        1600.. => 4,
        1280.. => 2,
        _ => 1,
    }
}

/// The coarsest the blocks work at, where the GPU can't make a picture
/// at a frame's usual scale within its budget (`smooth::gpu::BUDGET`):
/// the flow's finest a sixteenth of what the model has (at 4K, 240
/// pixels across), coarser for motion, but a picture all the same.
pub const MOST_SCALE: u32 = 16;

/// The size a frame of `size` is padded to (with its edge pixels) for
/// the network at `scale`: each block's input a multiple of 4 pixels.
pub fn padded(size: (u32, u32), scale: u32) -> (u32, u32) {
    let step = 32 * scale;
    (size.0.div_ceil(step) * step, size.1.div_ceil(step) * step)
}
