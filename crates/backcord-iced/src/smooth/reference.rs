//! RIFE v4.6 on the CPU, as plainly as it can be written: the network
//! [`super::rife`]'s shaders run, for the tests to hold the GPU's
//! pictures to. Tensors are channels, rows and columns of f32s.

use super::rife::{self, Layer, SLOPE};

#[derive(Clone, Debug)]
pub struct Tensor {
    pub channels: usize,
    pub height: usize,
    pub width: usize,
    pub data: Vec<f32>,
}

impl Tensor {
    pub fn new(channels: usize, height: usize, width: usize) -> Self {
        Self {
            channels,
            height,
            width,
            data: vec![0.0; channels * height * width],
        }
    }

    pub fn at(&self, c: usize, y: usize, x: usize) -> f32 {
        self.data[(c * self.height + y) * self.width + x]
    }

    fn plane(&self, c: usize) -> &[f32] {
        &self.data[c * self.height * self.width..(c + 1) * self.height * self.width]
    }

    /// Channels `from` to `to`.
    pub fn slice(&self, from: usize, to: usize) -> Self {
        let plane = self.height * self.width;
        Self {
            channels: to - from,
            height: self.height,
            width: self.width,
            data: self.data[from * plane..to * plane].to_vec(),
        }
    }

    pub fn cat(parts: &[&Tensor]) -> Self {
        let (height, width) = (parts[0].height, parts[0].width);
        let mut data = Vec::new();
        for part in parts {
            assert_eq!((part.height, part.width), (height, width));
            data.extend_from_slice(&part.data);
        }
        Self {
            channels: data.len() / (height * width),
            height,
            width,
            data,
        }
    }

    fn map(mut self, f: impl Fn(f32) -> f32) -> Self {
        for value in &mut self.data {
            *value = f(*value);
        }
        self
    }

    /// RGB planes from RGBA bytes.
    pub fn from_rgba(pixels: &[u8], width: usize, height: usize) -> Self {
        let mut tensor = Self::new(3, height, width);
        for y in 0..height {
            for x in 0..width {
                for c in 0..3 {
                    tensor.data[(c * height + y) * width + x] =
                        f32::from(pixels[(y * width + x) * 4 + c]) / 255.0;
                }
            }
        }
        tensor
    }
}

/// Bilinear resampling to `(height, width)`, as PyTorch's and ncnn's with
/// corners not aligned: each sample at its centre's place in the source.
pub fn resize(input: &Tensor, height: usize, width: usize) -> Tensor {
    if (height, width) == (input.height, input.width) {
        return input.clone();
    }
    let taps = |to: usize, from: usize| -> Vec<(usize, usize, f32)> {
        (0..to)
            .map(|out| {
                let at = ((out as f32 + 0.5) * from as f32 / to as f32 - 0.5).max(0.0);
                let first = (at.floor() as usize).min(from - 1);
                let second = (first + 1).min(from - 1);
                (first, second, at - first as f32)
            })
            .collect()
    };
    let (rows, columns) = (taps(height, input.height), taps(width, input.width));
    let mut out = Tensor::new(input.channels, height, width);
    for c in 0..input.channels {
        for (y, &(y0, y1, fy)) in rows.iter().enumerate() {
            for (x, &(x0, x1, fx)) in columns.iter().enumerate() {
                let top = input.at(c, y0, x0) * (1.0 - fx) + input.at(c, y0, x1) * fx;
                let bottom = input.at(c, y1, x0) * (1.0 - fx) + input.at(c, y1, x1) * fx;
                out.data[(c * height + y) * width + x] = top * (1.0 - fy) + bottom * fy;
            }
        }
    }
    out
}

/// A 3 by 3 convolution, padded by zeros, at the layer's stride.
pub fn conv(input: &Tensor, layer: &Layer) -> Tensor {
    assert_eq!(input.channels, layer.inputs);
    let stride = layer.stride;
    let (height, width) = (
        (input.height - 1) / stride + 1,
        (input.width - 1) / stride + 1,
    );
    let mut out = Tensor::new(layer.outputs, height, width);
    for o in 0..layer.outputs {
        let plane = &mut out.data[o * height * width..(o + 1) * height * width];
        plane.fill(layer.bias[o]);
        for i in 0..layer.inputs {
            let source = input.plane(i);
            for ky in 0..3 {
                for kx in 0..3 {
                    let weight = layer.weight(o, i, ky, kx);
                    for y in 0..height {
                        let sy = (y * stride + ky) as isize - 1;
                        if sy < 0 || sy >= input.height as isize {
                            continue;
                        }
                        let row = &source[sy as usize * input.width..][..input.width];
                        for x in 0..width {
                            let sx = (x * stride + kx) as isize - 1;
                            if sx >= 0 && sx < input.width as isize {
                                plane[y * width + x] += row[sx as usize] * weight;
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

pub fn leaky(value: f32) -> f32 {
    if value > 0.0 { value } else { value * SLOPE }
}

/// The 4 by 4 stride 2 transposed convolution (padding 1) ending a block,
/// then its 24 channels spread 2 by 2 into 6 (pixel shuffle).
pub fn deconv_shuffle(input: &Tensor, layer: &Layer) -> Tensor {
    let (height, width) = (input.height * 2, input.width * 2);
    let mut wide = Tensor::new(layer.outputs, height, width);
    for o in 0..layer.outputs {
        for y in 0..height {
            for x in 0..width {
                let mut sum = layer.bias[o];
                for ky in 0..4 {
                    let sy = y as isize + 1 - ky as isize;
                    if sy < 0 || sy % 2 != 0 || sy / 2 >= input.height as isize {
                        continue;
                    }
                    for kx in 0..4 {
                        let sx = x as isize + 1 - kx as isize;
                        if sx < 0 || sx % 2 != 0 || sx / 2 >= input.width as isize {
                            continue;
                        }
                        for i in 0..layer.inputs {
                            sum += input.at(i, sy as usize / 2, sx as usize / 2)
                                * layer.weight(o, i, ky, kx);
                        }
                    }
                }
                wide.data[(o * height + y) * width + x] = sum;
            }
        }
    }
    let mut out = Tensor::new(layer.outputs / 4, height * 2, width * 2);
    for c in 0..out.channels {
        for y in 0..height {
            for x in 0..width {
                for i in 0..2 {
                    for j in 0..2 {
                        out.data[(c * out.height + y * 2 + i) * out.width + x * 2 + j] =
                            wide.at(c * 4 + i * 2 + j, y, x);
                    }
                }
            }
        }
    }
    out
}

/// `image` sampled at each pixel moved by `flow` (x then y), bilinearly,
/// clamped to its edge.
pub fn warp(image: &Tensor, flow: &Tensor) -> Tensor {
    let (height, width) = (image.height, image.width);
    let mut out = Tensor::new(image.channels, height, width);
    for y in 0..height {
        for x in 0..width {
            let sx = (x as f32 + flow.at(0, y, x)).clamp(0.0, (width - 1) as f32);
            let sy = (y as f32 + flow.at(1, y, x)).clamp(0.0, (height - 1) as f32);
            let (x0, y0) = (sx.floor() as usize, sy.floor() as usize);
            let (x1, y1) = ((x0 + 1).min(width - 1), (y0 + 1).min(height - 1));
            let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
            for c in 0..image.channels {
                let top = image.at(c, y0, x0) * (1.0 - fx) + image.at(c, y0, x1) * fx;
                let bottom = image.at(c, y1, x0) * (1.0 - fx) + image.at(c, y1, x1) * fx;
                out.data[(c * height + y) * width + x] = top * (1.0 - fy) + bottom * fy;
            }
        }
    }
    out
}

/// One block over `input`, at its scale: 6 channels at the same size.
pub fn block(input: &Tensor, layers: &[Layer]) -> Tensor {
    let mut x = conv(input, &layers[0]).map(leaky);
    x = conv(&x, &layers[1]).map(leaky);
    for layer in &layers[2..10] {
        let mut y = conv(&x, layer);
        for (y, x) in y.data.iter_mut().zip(&x.data) {
            *y = leaky(*y + x);
        }
        x = y;
    }
    deconv_shuffle(&x, &layers[10])
}

/// What the network makes: the flow (4 channels: to the first frame, to
/// the second), the mask before its sigmoid, and the picture.
pub struct Made {
    pub flow: Tensor,
    pub mask: Tensor,
    pub picture: Tensor,
}

/// The picture at `time` (0 the first frame, 1 the second) between
/// `first` and `second`, RGB planes of a padded size, each block
/// `scale` times smaller than the model has it.
pub fn interpolate(first: &Tensor, second: &Tensor, time: f32, scale: u32) -> Made {
    let (height, width) = (first.height, first.width);
    let layers: Vec<Layer> = rife::layers().collect();
    let time_plane = Tensor {
        channels: 1,
        height,
        width,
        data: vec![time; height * width],
    };
    let mut flow = Tensor::new(4, height, width);
    let mut mask = Tensor::new(1, height, width);
    let (mut warped_first, mut warped_second) = (first.clone(), second.clone());
    for (index, block_layers) in layers.chunks(rife::BLOCK_LAYERS).enumerate() {
        let down = (rife::SCALES[index] * scale) as usize;
        let (h, w) = (height / down, width / down);
        let input = if index == 0 {
            resize(&Tensor::cat(&[first, second, &time_plane]), h, w)
        } else {
            let images = resize(
                &Tensor::cat(&[&warped_first, &warped_second, &time_plane, &mask]),
                h,
                w,
            );
            let flow = resize(&flow, h, w).map(|value| value / down as f32);
            Tensor::cat(&[&images, &flow])
        };
        let out = resize(&block(&input, block_layers), height, width);
        let found_flow = out.slice(0, 4).map(|value| value * down as f32);
        for (flow, found) in flow.data.iter_mut().zip(&found_flow.data) {
            *flow += found;
        }
        for (mask, found) in mask.data.iter_mut().zip(out.plane(4)) {
            *mask += found;
        }
        warped_first = warp(first, &flow.slice(0, 2));
        warped_second = warp(second, &flow.slice(2, 4));
    }
    let mut picture = Tensor::new(3, height, width);
    let plane = height * width;
    for c in 0..3 {
        for at in 0..plane {
            let m = 1.0 / (1.0 + (-mask.data[at]).exp());
            picture.data[c * plane + at] = warped_first.data[c * plane + at] * m
                + warped_second.data[c * plane + at] * (1.0 - m);
        }
    }
    Made {
        flow,
        mask,
        picture,
    }
}
