//! Structures for computing audio features.
//!
//! This module contains utilities for computing features of an audio signal. These features are
//! used in two ways: they can be fed into a trained neural net for noise removal and speech
//! detection, or when the `train` feature is enabled they can be collected and used to train new
//! neural nets.

use crate::{
    common, Complex, CEPS_MEM, FRAME_SIZE, FREQ_SIZE, NB_BANDS, NB_DELTA_CEPS, NB_FEATURES,
    PITCH_BUF_SIZE, WINDOW_SIZE,
};
use easyfft::{dyn_size::realfft::DynRealDft, prelude::*};

/// Contains the necessary state to compute the features of audio input and synthesize the output.
///
/// This is quite a large struct and should probably be kept behind some kind of pointer.
#[derive(Clone)]
pub struct DenoiseFeatures {
    /// This stores some of the previous input. Currently, whenever we get new input we shift this
    /// backwards and copy the new input at the end. It might be worth investigating a ring buffer.
    input_mem: [f32; max(FRAME_SIZE, PITCH_BUF_SIZE)],
    /// This is some sort of ring buffer, storing the last bunch of cepstra.
    cepstral_mem: [[f32; crate::NB_BANDS]; crate::CEPS_MEM],
    /// The index pointing to the most recent cepstrum in `cepstral_mem`. The previous cepstra are
    /// at indices mem_id - 1, mem_id - 2, etc (wrapped appropriately).
    mem_id: usize,
    mem_hp_x: [f32; 2],
    synthesis_mem: [f32; FRAME_SIZE],
    window_buf: [f32; WINDOW_SIZE],

    // What follows are various buffers. The names are cryptic, but they follow a pattern.
    /// The Fourier transform of the most recent frame of input.
    pub x: DynRealDft<f32>,
    /// The Fourier transform of a pitch-period-shifted window of input.
    pub p: DynRealDft<f32>,
    /// The band energies of `x` (the signal).
    pub ex: [f32; NB_BANDS],
    /// The band energies of `p` (the signal, lagged by one pitch period).
    pub ep: [f32; NB_BANDS],
    /// The band correlations between `x` (the signal) and `p` (the pitch-period-lagged signal).
    pub exp: [f32; NB_BANDS],
    /// The computed features.
    features: [f32; NB_FEATURES],

    pitch_finder: crate::pitch::PitchFinder,
    /// BACKCORD: the second ear, while there are two.
    second: Option<Box<Ear>>,
}

/// BACKCORD: what the second ear of a stereo sound has of its own; the first's is in
/// [`DenoiseFeatures`], whose features and band energies are both ears'.
#[derive(Clone)]
struct Ear {
    input_mem: [f32; max(FRAME_SIZE, PITCH_BUF_SIZE)],
    mem_hp_x: [f32; 2],
    synthesis_mem: [f32; FRAME_SIZE],
    x: DynRealDft<f32>,
    p: DynRealDft<f32>,
}

/// BACKCORD: takes the mean of both ears' `bands`, the second's given.
fn mean_bands(bands: &mut [f32; NB_BANDS], second: &[f32; NB_BANDS]) {
    for (band, second) in bands.iter_mut().zip(second) {
        *band = (*band + second) * 0.5;
    }
}

/// BACKCORD: one ear for the pitch to be searched in: what both share, or their difference where
/// that's louder, so opposite phases don't cancel it.
fn one_of_both(first: &[f32], second: &[f32]) -> [f32; PITCH_BUF_SIZE] {
    let (mut middle, mut side) = (0.0, 0.0);
    for (a, b) in first.iter().zip(second) {
        middle += (a + b) * (a + b);
        side += (a - b) * (a - b);
    }
    let sign = if side > middle { -1.0 } else { 1.0 };
    let mut one = [0.0; PITCH_BUF_SIZE];
    for (one, (a, b)) in one.iter_mut().zip(first.iter().zip(second)) {
        *one = (a + b * sign) * 0.5;
    }
    one
}

const fn max(a: usize, b: usize) -> usize {
    if a > b {
        a
    } else {
        b
    }
}

impl DenoiseFeatures {
    /// Creates a new, empty, `DenoiseFeatures`.
    pub fn new() -> DenoiseFeatures {
        DenoiseFeatures {
            input_mem: [0.0; max(FRAME_SIZE, PITCH_BUF_SIZE)],
            cepstral_mem: [[0.0; NB_BANDS]; CEPS_MEM],
            mem_id: 0,
            mem_hp_x: [0.0; 2],
            synthesis_mem: [0.0; FRAME_SIZE],
            window_buf: [0.0; WINDOW_SIZE],
            x: DynRealDft::new(0.0, &[Complex::default(); FREQ_SIZE - 1], WINDOW_SIZE),
            p: DynRealDft::new(0.0, &[Complex::default(); FREQ_SIZE - 1], WINDOW_SIZE),
            ex: [0.0; NB_BANDS],
            ep: [0.0; NB_BANDS],
            exp: [0.0; NB_BANDS],
            features: [0.0; NB_FEATURES],
            pitch_finder: crate::pitch::PitchFinder::new(),
            second: None,
        }
    }

    /// BACKCORD: goes on with two ears, if it hasn't: the second starts from all the first holds.
    pub(crate) fn split_ears(&mut self) {
        if self.second.is_none() {
            self.second = Some(Box::new(Ear {
                input_mem: self.input_mem,
                mem_hp_x: self.mem_hp_x,
                synthesis_mem: self.synthesis_mem,
                x: self.x.clone(),
                p: self.p.clone(),
            }));
        }
    }

    /// BACKCORD: goes on with the first ear alone.
    pub(crate) fn join_ears(&mut self) {
        self.second = None;
    }

    /// BACKCORD: [`DenoiseFeatures::shift_and_filter_input`] for the second ear, if there is one.
    pub(crate) fn shift_and_filter_second(&mut self, input: &[f32]) {
        assert!(input.len() == FRAME_SIZE);
        if let Some(second) = &mut self.second {
            let new_idx = second.input_mem.len() - FRAME_SIZE;
            second.input_mem.copy_within(FRAME_SIZE.., 0);
            crate::util::BIQUAD_HP.filter(
                &mut second.input_mem[new_idx..],
                &mut second.mem_hp_x,
                input,
            );
        }
    }

    /// Returns the computed features.
    pub fn features(&self) -> &[f32] {
        &self.features[..]
    }

    /// Shifts our input buffer and adds the new input to it. This is mainly used when generating
    /// training data: when running the noise reduction we use [`DenoiseFeatures::shift_and_filter_input`]
    /// instead.
    pub fn shift_input(&mut self, input: &[f32]) {
        assert!(input.len() == FRAME_SIZE);
        let new_idx = self.input_mem.len() - FRAME_SIZE;
        for i in 0..new_idx {
            self.input_mem[i] = self.input_mem[i + FRAME_SIZE];
        }
        for (x, y) in self.input_mem[new_idx..].iter_mut().zip(input) {
            *x = *y;
        }
    }

    /// Shifts our input buffer and adds the new input to it, while running the input through a
    /// high-pass filter.
    pub fn shift_and_filter_input(&mut self, input: &[f32]) {
        assert!(input.len() == FRAME_SIZE);
        let new_idx = self.input_mem.len() - FRAME_SIZE;
        for i in 0..new_idx {
            self.input_mem[i] = self.input_mem[i + FRAME_SIZE];
        }
        crate::util::BIQUAD_HP.filter(&mut self.input_mem[new_idx..], &mut self.mem_hp_x, input);
    }

    fn find_pitch(&mut self) -> usize {
        let input = &self.input_mem[self.input_mem.len().checked_sub(PITCH_BUF_SIZE).unwrap()..];
        // BACKCORD: of two ears, in one made of both.
        let (pitch, _gain) = match &self.second {
            Some(second) => {
                let start = second.input_mem.len() - PITCH_BUF_SIZE;
                let one = one_of_both(input, &second.input_mem[start..]);
                self.pitch_finder.process(&one)
            }
            None => self.pitch_finder.process(input),
        };
        pitch
    }

    /// Computes the features of the current frame.
    ///
    /// The return value is `true` if the input was pretty much silent.
    pub fn compute_frame_features(&mut self) -> bool {
        let mut ly = [0.0; NB_BANDS];
        let mut tmp = [0.0; NB_BANDS];

        transform_input(
            &self.input_mem,
            0,
            &mut self.window_buf,
            &mut self.x,
            &mut self.ex,
        );
        // BACKCORD: the bands of two ears are the mean of both's, here and below.
        let mut bands = [0.0; NB_BANDS];
        if let Some(second) = &mut self.second {
            transform_input(
                &second.input_mem,
                0,
                &mut self.window_buf,
                &mut second.x,
                &mut bands,
            );
            mean_bands(&mut self.ex, &bands);
        }
        let pitch_idx = self.find_pitch();

        transform_input(
            &self.input_mem,
            pitch_idx,
            &mut self.window_buf,
            &mut self.p,
            &mut self.ep,
        );
        crate::compute_band_corr(&mut self.exp[..], &self.x[..], &self.p[..]);
        if let Some(second) = &mut self.second {
            transform_input(
                &second.input_mem,
                pitch_idx,
                &mut self.window_buf,
                &mut second.p,
                &mut bands,
            );
            mean_bands(&mut self.ep, &bands);
            crate::compute_band_corr(&mut bands[..], &second.x[..], &second.p[..]);
            mean_bands(&mut self.exp, &bands);
        }
        for i in 0..NB_BANDS {
            self.exp[i] /= (0.001 + self.ex[i] * self.ep[i]).sqrt();
        }
        crate::dct(&mut tmp[..], &self.exp[..]);
        for i in 0..NB_DELTA_CEPS {
            self.features[NB_BANDS + 2 * NB_DELTA_CEPS + i] = tmp[i];
        }

        self.features[NB_BANDS + 2 * NB_DELTA_CEPS] -= 1.3;
        self.features[NB_BANDS + 2 * NB_DELTA_CEPS + 1] -= 0.9;
        self.features[NB_BANDS + 3 * NB_DELTA_CEPS] = 0.01 * (pitch_idx as f32 - 300.0);
        let mut log_max = -2.0;
        let mut follow = -2.0;
        let mut e = 0.0;
        for i in 0..NB_BANDS {
            ly[i] = (1e-2 + self.ex[i])
                .log10()
                .max(log_max - 7.0)
                .max(follow - 1.5);
            log_max = log_max.max(ly[i]);
            follow = (follow - 1.5).max(ly[i]);
            e += self.ex[i];
        }

        if e < 0.04 {
            /* If there's no audio, avoid messing up the state. */
            for i in 0..NB_FEATURES {
                self.features[i] = 0.0;
            }
            return true;
        }
        crate::dct(&mut self.features, &ly[..]);
        self.features[0] -= 12.0;
        self.features[1] -= 4.0;
        let ceps_0_idx = self.mem_id;
        let ceps_1_idx = if self.mem_id < 1 {
            CEPS_MEM + self.mem_id - 1
        } else {
            self.mem_id - 1
        };
        let ceps_2_idx = if self.mem_id < 2 {
            CEPS_MEM + self.mem_id - 2
        } else {
            self.mem_id - 2
        };

        for i in 0..NB_BANDS {
            self.cepstral_mem[ceps_0_idx][i] = self.features[i];
        }
        self.mem_id += 1;

        let ceps_0 = &self.cepstral_mem[ceps_0_idx];
        let ceps_1 = &self.cepstral_mem[ceps_1_idx];
        let ceps_2 = &self.cepstral_mem[ceps_2_idx];
        for i in 0..NB_DELTA_CEPS {
            self.features[i] = ceps_0[i] + ceps_1[i] + ceps_2[i];
            self.features[NB_BANDS + i] = ceps_0[i] - ceps_2[i];
            self.features[NB_BANDS + NB_DELTA_CEPS + i] = ceps_0[i] - 2.0 * ceps_1[i] + ceps_2[i];
        }

        /* Spectral variability features. */
        let mut spec_variability = 0.0;
        if self.mem_id == CEPS_MEM {
            self.mem_id = 0;
        }
        for i in 0..CEPS_MEM {
            let mut min_dist = 1e15f32;
            for j in 0..CEPS_MEM {
                let mut dist = 0.0;
                for k in 0..NB_BANDS {
                    let tmp = self.cepstral_mem[i][k] - self.cepstral_mem[j][k];
                    dist += tmp * tmp;
                }
                if j != i {
                    min_dist = min_dist.min(dist);
                }
            }
            spec_variability += min_dist;
        }

        self.features[NB_BANDS + 3 * NB_DELTA_CEPS + 1] = spec_variability / CEPS_MEM as f32 - 2.1;

        false
    }

    /// Applies a filter to the audio, attenuating pitches that have poor correlation with the
    /// pitch-lagged signal.
    pub fn pitch_filter(&mut self, gain: &[f32; NB_BANDS]) {
        let mut r = [0.0; NB_BANDS];
        let mut rf = [0.0; FREQ_SIZE];
        for i in 0..NB_BANDS {
            r[i] = if self.exp[i] > gain[i] {
                1.0
            } else {
                let exp_sq = self.exp[i] * self.exp[i];
                let g_sq = gain[i] * gain[i];
                exp_sq * (1.0 - g_sq) / (0.001 + g_sq * (1.0 - exp_sq))
            };
            r[i] = r[i].clamp(0.0, 1.0).sqrt();
            r[i] *= (self.ex[i] / (1e-8 + self.ep[i])).sqrt();
        }
        crate::interp_band_gain(&mut rf[..], &r[..]);
        let rf: &mut [f32] = &mut rf;
        add_pitch(&mut self.x, &self.p, rf);

        let mut new_e = [0.0; NB_BANDS];
        crate::compute_band_corr(&mut new_e[..], &self.x, &self.x);
        // BACKCORD: the same filter on the second ear, and the energy of both.
        if let Some(second) = &mut self.second {
            add_pitch(&mut second.x, &second.p, rf);
            let mut bands = [0.0; NB_BANDS];
            crate::compute_band_corr(&mut bands[..], &second.x[..], &second.x[..]);
            mean_bands(&mut new_e, &bands);
        }
        for i in 0..NB_BANDS {
            r[i] = (self.ex[i] / (1e-8 + new_e[i])).sqrt();
        }
        crate::interp_band_gain(&mut rf[..], &r[..]);
        self.x *= &*rf;
        if let Some(second) = &mut self.second {
            second.x *= &*rf;
        }
    }

    pub(crate) fn apply_gain(&mut self, gain: &[f32; FREQ_SIZE]) {
        self.x *= gain as &[f32];
        if let Some(second) = &mut self.second {
            second.x *= gain as &[f32];
        }
    }

    pub(crate) fn frame_synthesis(&mut self, out: &mut [f32]) {
        synthesis(&self.x, &mut self.window_buf, &mut self.synthesis_mem, out);
    }

    /// BACKCORD: [`DenoiseFeatures::frame_synthesis`] for the second ear, if there is one.
    pub(crate) fn second_synthesis(&mut self, out: &mut [f32]) {
        if let Some(second) = &mut self.second {
            synthesis(
                &second.x,
                &mut self.window_buf,
                &mut second.synthesis_mem,
                out,
            );
        }
    }
}

/// BACKCORD: adds the sound a pitch period before, `p`, to `x` by the gains of `rf`; a function,
/// for each ear.
fn add_pitch(x: &mut DynRealDft<f32>, p: &DynRealDft<f32>, rf: &[f32]) {
    *x.get_offset_mut() += p.get_offset() * rf[0];
    for ((x, p), rf) in x
        .get_frequency_bins_mut()
        .iter_mut()
        .zip(p.get_frequency_bins())
        .zip(rf[1..].iter())
    {
        *x += p * rf;
    }
}

/// BACKCORD: puts out the spectrum `x` over what `synthesis_mem` has of the last; a function, for
/// each ear.
fn synthesis(
    x: &DynRealDft<f32>,
    window_buf: &mut [f32; WINDOW_SIZE],
    synthesis_mem: &mut [f32; FRAME_SIZE],
    out: &mut [f32],
) {
    x.real_ifft_using(&mut *window_buf);
    // Not too sure why this scaling factor is introduced
    for x in window_buf.iter_mut() {
        *x /= 2.0;
    }

    crate::apply_window_in_place(&mut window_buf[..]);
    for i in 0..FRAME_SIZE {
        out[i] = window_buf[i] + synthesis_mem[i];
        synthesis_mem[i] = window_buf[FRAME_SIZE + i];
    }
}

/// Fourier transforms the input.
///
/// The Fourier transform goes in `x` and the band energies go in `ex`.
fn transform_input(
    input: &[f32],
    lag: usize,
    window_buf: &mut [f32; WINDOW_SIZE],
    x: &mut DynRealDft<f32>,
    ex: &mut [f32],
) {
    let input = &input[input.len().checked_sub(WINDOW_SIZE + lag).unwrap()..];
    crate::apply_window(&mut window_buf[..], input);
    window_buf.real_fft_using(x);

    // In the original RNNoise code, the forward transform is normalized and the inverse
    // tranform isn't. `rustfft` doesn't normalize either one, so we do it ourselves.
    let norm = common().wnorm;
    *x *= norm;

    crate::compute_band_corr(ex, x, x);
}
