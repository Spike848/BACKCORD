use std::collections::VecDeque;
use std::fs::File;
#[cfg(feature = "tract")]
use std::io::Cursor;
use std::io::Read;
use std::path::PathBuf;
#[cfg(feature = "timings")]
use std::time::Instant;

use anyhow::{bail, ensure, Context, Result};
use flate2::read::GzDecoder;
use ini::Ini;
use itertools::izip;
use ndarray::{prelude::*, Axis};
use tar::Archive;
// BACKCORD: tract 0.23 no longer exports SimpleState in its prelude.
#[cfg(feature = "tract")]
use tract_core::{plan::SimpleState, prelude::*};
#[cfg(feature = "tract")]
#[allow(unused_imports)] // tract splits its traits between the two
use tract_onnx::prelude::*;

use crate::*;

// BACKCORD: tract and what builds the networks for it, only with its feature.
#[cfg(feature = "tract")]
mod graphs;

#[derive(Clone)]
pub struct DfParams {
    config: Ini,
    enc: Vec<u8>,
    erb_dec: Vec<u8>,
    df_dec: Vec<u8>,
}

impl DfParams {
    /// BACKCORD: how many weights and nodes the networks have, an error if
    /// [`crate::dfn3`] reads any of them otherwise than tract: for the tests.
    #[cfg(all(feature = "tract", target_arch = "x86_64"))]
    pub fn read_as_tract_does(&self) -> Result<usize> {
        [&self.enc, &self.erb_dec, &self.df_dec]
            .into_iter()
            .map(|network| crate::dfn3::read_as_tract_does(network))
            .sum()
    }

    pub fn new(tar_file: PathBuf) -> Result<Self> {
        let file = File::open(tar_file).context("Could not open model tar file.")?;
        Self::from_targz(file)
    }
    pub fn from_bytes(tar_buf: &[u8]) -> Result<Self> {
        Self::from_targz(tar_buf)
    }
    fn from_targz<R: Read>(f: R) -> Result<Self> {
        let tar = GzDecoder::new(f);
        let mut archive = Archive::new(tar);
        let mut enc = Vec::new();
        let mut erb_dec = Vec::new();
        let mut df_dec = Vec::new();
        let mut config = Ini::new();
        for e in archive
            .entries()
            .context("Could not extract models from tar file.")?
        {
            let mut file = e.context("Could not open model tar entry.")?;
            let path = file.path().unwrap();
            if path.ends_with("enc.onnx") {
                file.read_to_end(&mut enc)?;
            } else if path.ends_with("erb_dec.onnx") {
                file.read_to_end(&mut erb_dec)?;
            } else if path.ends_with("df_dec.onnx") {
                file.read_to_end(&mut df_dec)?;
            } else if path.ends_with("config.ini") {
                config =
                    Ini::read_from(&mut file).context("Could not load config from tar file.")?;
            } else if path.ends_with("version.txt") {
                let mut version = String::new();
                file.read_to_string(&mut version)
                    .expect("Could not read version.txt");
                log::info!("Loading model with id: {}", version);
            } else {
                log::warn!("Found non-matching item in model tar file: {:?}", path)
            }
        }
        Ok(Self {
            config,
            enc,
            erb_dec,
            df_dec,
        })
    }
}
impl Default for DfParams {
    #[allow(unreachable_code)]
    fn default() -> Self {
        #[cfg(feature = "default-model-ll")]
        {
            log::debug!("Loading model DeepFilterNet3_ll_onnx.tar.gz");
            return DfParams::from_bytes(include_bytes!("../models/DeepFilterNet3_ll_onnx.tar.gz"))
                .expect("Could not load model config");
        }
        #[cfg(feature = "default-model")]
        {
            log::debug!("Loading model DeepFilterNet3_onnx.tar.gz");
            DfParams::from_bytes(include_bytes!("../models/DeepFilterNet3_onnx.tar.gz"))
                .expect("Could not load model config")
        }
        #[cfg(not(feature = "default-model"))]
        panic!("Not compiled with a default model")
    }
}

#[derive(Clone)]
pub enum ReduceMask {
    NONE = 0,
    MAX = 1,
    MEAN = 2,
}
impl Default for ReduceMask {
    fn default() -> Self {
        ReduceMask::NONE
    }
}
impl TryFrom<i32> for ReduceMask {
    type Error = ();

    fn try_from(v: i32) -> Result<Self, Self::Error> {
        match v {
            x if x == ReduceMask::NONE as i32 => Ok(ReduceMask::NONE),
            x if x == ReduceMask::MAX as i32 => Ok(ReduceMask::MAX),
            x if x == ReduceMask::MEAN as i32 => Ok(ReduceMask::MEAN),
            _ => Err(()),
        }
    }
}
pub struct RuntimeParams {
    pub n_ch: usize,
    pub post_filter: bool,
    pub post_filter_beta: f32,
    pub atten_lim_db: f32,
    pub min_db_thresh: f32,
    pub max_db_erb_thresh: f32,
    pub max_db_df_thresh: f32,
    pub reduce_mask: ReduceMask,
    /// BACKCORD: how many hops the networks take per call; see
    /// [`DfTract::process_frames`].
    pub frames: usize,
    /// BACKCORD: whether the networks run as written out in [`crate::dfn3`],
    /// for DeepFilterNet 3 in one channel, rather than by tract; without the
    /// feature `tract` they always do.
    pub written_out: bool,
    /// BACKCORD: what of the processor those use, for the tests; its fastest
    /// unless given.
    #[cfg(target_arch = "x86_64")]
    pub kind: Option<crate::dfn3::Kind>,
}
impl RuntimeParams {
    pub fn new(
        n_ch: usize,
        post_filter_beta: f32,
        atten_lim_db: f32,
        min_db_thresh: f32,
        max_db_erb_thresh: f32,
        max_db_df_thresh: f32,
        reduce_mask: ReduceMask,
    ) -> Self {
        let post_filter = post_filter_beta > 0.;
        Self {
            n_ch,
            post_filter,
            post_filter_beta,
            atten_lim_db,
            min_db_thresh,
            max_db_erb_thresh,
            max_db_df_thresh,
            reduce_mask,
            frames: 1,
            written_out: false,
            #[cfg(target_arch = "x86_64")]
            kind: None,
        }
    }
    pub fn with_post_filter(mut self, beta: f32) -> Self {
        assert!(beta >= 0.); // Cannot be negative
        if beta > 0. {
            self.post_filter = true;
        }
        self.post_filter_beta = beta;
        self
    }
    pub fn with_atten_lim(mut self, atten_lim_db: f32) -> Self {
        self.atten_lim_db = atten_lim_db;
        self
    }
    pub fn with_thresholds(
        mut self,
        min_db_thresh: f32,
        max_db_erb_thresh: f32,
        max_db_df_thresh: f32,
    ) -> Self {
        self.min_db_thresh = min_db_thresh;
        self.max_db_erb_thresh = max_db_erb_thresh;
        self.max_db_df_thresh = max_db_df_thresh;
        self
    }
    pub fn with_mask_reduce(mut self, red: ReduceMask) -> Self {
        self.reduce_mask = red;
        self
    }
    pub fn default_with_ch(channels: usize) -> Self {
        RuntimeParams {
            n_ch: channels,
            post_filter: false,
            post_filter_beta: 0.02,
            atten_lim_db: 100.,
            min_db_thresh: -10.,
            max_db_erb_thresh: 30.,
            max_db_df_thresh: 20.,
            reduce_mask: ReduceMask::MEAN,
            frames: 1,
            written_out: false,
            #[cfg(target_arch = "x86_64")]
            kind: None,
        }
    }
    /// BACKCORD: the networks take `frames` hops per call.
    pub fn with_frames(mut self, frames: usize) -> Self {
        assert!(frames > 0);
        self.frames = frames;
        self
    }
    /// BACKCORD: the networks run as written out in [`crate::dfn3`] if they
    /// can, else by tract.
    pub fn with_written_out(mut self) -> Self {
        self.written_out = true;
        self
    }
    /// BACKCORD: written out for `kind`, though the processor may have a
    /// faster one.
    #[cfg(target_arch = "x86_64")]
    pub fn with_kind(mut self, kind: crate::dfn3::Kind) -> Self {
        self.written_out = true;
        self.kind = Some(kind);
        self
    }
}
impl Default for RuntimeParams {
    fn default() -> Self {
        Self::default_with_ch(1)
    }
}

#[cfg(feature = "tract")]
pub type TractModel = TypedSimpleState;

/// BACKCORD: the three networks of a model, planned for a number of channels
/// and hops: the weights, which are most of what a [`DfTract`] holds and
/// which running never changes. Several can run on the same ones, each with
/// its own state and on its own thread.
pub struct Networks {
    config: Ini,
    ch: usize,
    frames: usize,
    reduce_mask: ReduceMask,
    plans: Plans,
}

/// BACKCORD: how the networks run: by tract, or as written out in
/// [`crate::dfn3`].
enum Plans {
    #[cfg(feature = "tract")]
    Tract {
        enc: Arc<TypedSimplePlan>,
        erb_dec: Arc<TypedSimplePlan>,
        df_dec: Arc<TypedSimplePlan>,
    },
    #[cfg(target_arch = "x86_64")]
    WrittenOut(Box<crate::dfn3::Weights>),
}

/// BACKCORD: what one [`DfTract`] keeps of running them.
#[derive(Clone)]
enum States {
    #[cfg(feature = "tract")]
    Tract {
        enc: Box<TractModel>,
        erb_dec: Box<TractModel>,
        df_dec: Box<TractModel>,
        /// What the last call made.
        gains: Vec<f32>,
        coefs: Vec<f32>,
    },
    #[cfg(target_arch = "x86_64")]
    WrittenOut(Box<crate::dfn3::State>),
}

impl Networks {
    /// BACKCORD: whether they run as written out in [`crate::dfn3`].
    pub fn written_out(&self) -> bool {
        match &self.plans {
            #[cfg(feature = "tract")]
            Plans::Tract { .. } => false,
            #[cfg(target_arch = "x86_64")]
            Plans::WrittenOut(_) => true,
        }
    }

    /// BACKCORD: what of the processor they use, written out.
    #[cfg(target_arch = "x86_64")]
    pub fn kind(&self) -> Option<crate::dfn3::Kind> {
        match &self.plans {
            #[cfg(feature = "tract")]
            Plans::Tract { .. } => None,
            Plans::WrittenOut(weights) => Some(weights.kind()),
        }
    }

    /// Reads and plans `dfp`'s networks for the channels, hops and mask
    /// reduction of `rp`; the rest of `rp` is each [`DfTract`]'s own.
    pub fn new(dfp: DfParams, rp: &RuntimeParams) -> Result<Self> {
        let config = dfp.config;
        let (ch, frames) = (rp.n_ch, rp.frames);
        #[cfg(target_arch = "x86_64")]
        if (rp.written_out || cfg!(not(feature = "tract"))) && ch == 1 {
            let kind = rp.kind.unwrap_or_else(crate::dfn3::Kind::best);
            let weights = crate::dfn3::Weights::read(kind, dfp.enc, dfp.erb_dec, dfp.df_dec)?;
            return Ok(Self {
                config,
                ch,
                frames,
                reduce_mask: rp.reduce_mask.clone(),
                plans: Plans::WrittenOut(Box::new(weights)),
            });
        }
        #[cfg(not(feature = "tract"))]
        bail!("without tract only one channel runs, not {ch}");
        #[cfg(feature = "tract")]
        {
            let model_cfg = config.section(Some("deepfilternet")).unwrap();
            let df_cfg = config.section(Some("df")).unwrap();
            let enc =
                graphs::init_encoder_from_read(&mut Cursor::new(dfp.enc), df_cfg, ch, frames)?;
            let erb_dec = graphs::init_erb_decoder_from_read(
                &mut Cursor::new(dfp.erb_dec),
                model_cfg,
                df_cfg,
                ch,
                Some(rp.reduce_mask.clone()),
                frames,
            )?;
            let df_dec = graphs::init_df_decoder_from_read(
                &mut Cursor::new(dfp.df_dec),
                model_cfg,
                df_cfg,
                ch,
                frames,
            )?;
            let plans = Plans::Tract {
                enc: enc.into_runnable()?,
                erb_dec: erb_dec.into_runnable()?,
                df_dec: df_dec.into_runnable()?,
            };
            Ok(Self {
                config,
                ch,
                frames,
                reduce_mask: rp.reduce_mask.clone(),
                plans,
            })
        }
    }
}

#[derive(Clone)]
pub struct DfTract {
    /// BACKCORD: kept so that who shares them finds them while one runs.
    networks: Arc<Networks>,
    states: States,
    pub lookahead: usize,
    pub df_lookahead: usize,
    pub conv_lookahead: usize,
    pub sr: usize,
    pub ch: usize,
    pub fft_size: usize,
    pub hop_size: usize,
    pub nb_erb: usize,
    pub min_nb_erb_freqs: usize,
    pub nb_df: usize,
    pub n_freqs: usize,
    pub df_order: usize,
    pub post_filter: bool,
    pub post_filter_beta: f32,
    pub alpha: f32,
    pub min_db_thresh: f32,
    pub max_db_erb_thresh: f32,
    pub max_db_df_thresh: f32,
    pub reduce_mask: ReduceMask,
    pub atten_lim: Option<f32>,
    pub df_states: Vec<DFState>,
    // BACKCORD: the buffers are ndarray's, not tract's.
    pub spec_buf: ArrayD<f32>, // Real-valued spectrogram buffer of shape [n_ch, 1, 1, n_freqs, 2]
    erb_buf: Array4<f32>,      // Real-valued ERB feature buffer of shape [n_ch, 1, 1, n_erb]
    cplx_buf: Array4<f32>, // Real-valued complex epectrum shape for DF of shape [n_ch, 1, nb_df, 2]
    m_zeros: Vec<f32>,     // Preallocated buffer for applying a zero mask
    rolling_spec_buf_y: VecDeque<ArrayD<f32>>, // Enhanced stage 1 spec buf
    rolling_spec_buf_x: VecDeque<ArrayD<f32>>, // Noisy spec buf
    skip_counter: usize,   // Increment when wanting to skip processing due to low RMS
    /// BACKCORD: hops the networks take per call, and each one's noisy
    /// spectrum, kept from its analysis until it joins the rolling buffers.
    pub frames: usize,
    specs: Vec<ArrayD<f32>>,
    /// BACKCORD: the spectrum synthesis takes as scratch.
    synthesis_buf: Vec<Complex32>,
    /// BACKCORD: a stereo sound's two ears, while it processes one through
    /// networks for one channel.
    ears: Option<Box<Ears>>,
}

/// BACKCORD: the two ears of a stereo sound that one channel's networks
/// decide on; see [`DfTract::process_frames`].
#[derive(Clone)]
struct Ears {
    each: [Ear; 2],
    lean: Vec<Lean>,
}

/// BACKCORD: how the ears lately move at one frequency: `with` each other, up
/// to `power` over 0 if together and as far under it if opposite, and whether
/// they're taken to be `against` each other.
#[derive(Clone, Default)]
struct Lean {
    with: f32,
    power: f32,
    against: bool,
}

/// BACKCORD: what each of [`Ears`] has of its own: the memory of its
/// analysis and synthesis, each hop's spectrum until it joins the rolling
/// buffers, those buffers, and the spectrum put out.
#[derive(Clone)]
struct Ear {
    state: DFState,
    specs: Vec<Vec<Complex32>>,
    noisy: VecDeque<Vec<Complex32>>,
    enhanced: VecDeque<Vec<Complex32>>,
    out: Vec<Complex32>,
}

impl Ear {
    /// As [`roll`], for hop `f`.
    fn roll(&mut self, f: usize) {
        for rolling in [&mut self.enhanced, &mut self.noisy] {
            let mut oldest = rolling.pop_front().unwrap();
            oldest.copy_from_slice(&self.specs[f]);
            rolling.push_back(oldest);
        }
    }
}

/// BACKCORD: one spectrum for the networks to hear two ears by: at each
/// frequency as strong as both on average, so neither ear's sound is lost,
/// with the phase of their sum, or of their difference where they move
/// against each other, which the sum would cancel. Going from one to the
/// other turns the phase of a sound in the right ear round, which the deep
/// filter, adding several hops up, would thin a voice by: it takes ears that
/// clearly move the other way, not two that share nothing. Of ears that are
/// the same it's that one.
fn one_of_both(left: &[Complex32], right: &[Complex32], lean: &mut [Lean], one: &mut [Complex32]) {
    for (&l, &r, lean, one) in izip!(left, right, lean, one) {
        let power = 0.5 * (l.norm_sqr() + r.norm_sqr());
        lean.with = 0.9 * lean.with + l.re * r.re + l.im * r.im;
        lean.power = 0.9 * lean.power + power;
        if lean.power < 1e-20 {
            lean.with = 0.;
            lean.power = 0.;
        }
        if lean.with.abs() > 0.5 * lean.power {
            lean.against = lean.with < 0.;
        }
        if l == r {
            *one = l;
            continue;
        }
        let both = if lean.against { l - r } else { l + r };
        let toward = if both.norm_sqr() > power * 1e-6 {
            both
        } else {
            l
        };
        let size = toward.norm_sqr();
        *one = if size > 0. {
            toward * (power / size).sqrt()
        } else {
            Complex32::default()
        };
    }
}

#[cfg(all(not(feature = "capi"), feature = "default-model"))]
impl Default for DfTract {
    fn default() -> Self {
        let r_params = RuntimeParams::default();
        let df_params = DfParams::default();
        DfTract::new(df_params, &r_params).expect("Could not load DfTract")
    }
}

impl DfTract {
    pub fn new(dfp: DfParams, rp: &RuntimeParams) -> Result<Self> {
        Self::on(Arc::new(Networks::new(dfp, rp)?), rp)
    }

    /// BACKCORD: runs on `networks`, which others may run on too; `rp` has
    /// the channels, hops and mask reduction they were planned for.
    pub fn on(networks: Arc<Networks>, rp: &RuntimeParams) -> Result<Self> {
        #[cfg(feature = "timings")]
        let t0 = Instant::now();
        let (ch, frames) = (networks.ch, networks.frames);
        ensure!(
            (ch, frames) == (rp.n_ch, rp.frames)
                && networks.reduce_mask.clone() as i32 == rp.reduce_mask.clone() as i32,
            "the networks were planned for other parameters"
        );
        let config = &networks.config;
        let model_cfg = config.section(Some("deepfilternet")).unwrap();
        let df_cfg = config.section(Some("df")).unwrap();
        let states = match &networks.plans {
            #[cfg(feature = "tract")]
            Plans::Tract {
                enc,
                erb_dec,
                df_dec,
            } => States::Tract {
                enc: Box::new(SimpleState::new(enc)?),
                erb_dec: Box::new(SimpleState::new(erb_dec)?),
                df_dec: Box::new(SimpleState::new(df_dec)?),
                gains: Vec::new(),
                coefs: Vec::new(),
            },
            #[cfg(target_arch = "x86_64")]
            Plans::WrittenOut(_) => States::WrittenOut(Box::new(crate::dfn3::State::new(frames))),
        };
        #[cfg(feature = "timings")]
        let t1 = Instant::now();

        let sr = df_cfg.get("sr").unwrap().parse::<usize>()?;
        let hop_size = df_cfg.get("hop_size").unwrap().parse::<usize>()?;
        let fft_size = df_cfg.get("fft_size").unwrap().parse::<usize>()?;
        let min_nb_erb_freqs = df_cfg.get("min_nb_erb_freqs").unwrap().parse::<usize>()?;
        let nb_erb = df_cfg.get("nb_erb").unwrap().parse::<usize>()?;
        let nb_df = df_cfg.get("nb_df").unwrap().parse::<usize>()?;
        let df_order = df_cfg
            .get("df_order")
            .unwrap_or_else(|| model_cfg.get("df_order").unwrap())
            .parse::<usize>()?;
        let conv_lookahead = model_cfg.get("conv_lookahead").unwrap().parse::<usize>()?;
        let df_lookahead = df_cfg
            .get("df_lookahead")
            .unwrap_or_else(|| model_cfg.get("df_lookahead").unwrap())
            .parse::<usize>()?;
        let n_freqs = fft_size / 2 + 1;
        let alpha = if let Some(a) = df_cfg.get("norm_alpha") {
            a.parse::<f32>()?
        } else {
            let tau = df_cfg.get("norm_tau").unwrap().parse::<f32>()?;
            calc_norm_alpha(sr, hop_size, tau)
        };
        let atten_lim = rp.atten_lim_db.abs();
        let atten_lim = if atten_lim >= 100. {
            None
        } else if atten_lim < 0.01 {
            log::warn!("Attenuation limit too strong. No noise reduction will be performed");
            Some(1.)
        } else {
            log::info!("Running with an attenuation limit of {:.0} dB", atten_lim);
            Some(10f32.powf(-atten_lim / 20.))
        };
        // BACKCORD: `init` makes these for the channels there are.
        let spec_buf = ArrayD::zeros(&[0usize][..]);
        let erb_buf = Array4::zeros((0, 0, 0, 0));
        let cplx_buf = Array4::zeros((0, 0, 0, 0));
        let m_zeros = vec![0.; nb_erb];

        let model_type = config.section(Some("train")).unwrap().get("model").unwrap();
        let lookahead = match model_type {
            "deepfilternet2" => bail!(
                "DeepFilterNet2 models are deprecated. Please use version v0.3.1 for these models."
            ),
            "deepfilternet3" => conv_lookahead.max(df_lookahead),
            _ => bail!("Unsupported model type {}", model_type),
        };
        log::info!(
            "Running with model type {} lookahead {}",
            model_type,
            lookahead
        );

        let rolling_spec_buf_y = VecDeque::with_capacity(df_order + lookahead);
        let rolling_spec_buf_x = VecDeque::with_capacity(lookahead.max(df_order));

        let mut state = DFState::new(sr, fft_size, hop_size, nb_erb, min_nb_erb_freqs);
        state.init_norm_states(nb_df);
        let df_states = vec![state];

        let mut m = Self {
            networks: networks.clone(),
            states,
            lookahead,
            conv_lookahead,
            df_lookahead,
            sr,
            ch,
            fft_size,
            hop_size,
            nb_erb,
            min_nb_erb_freqs,
            nb_df,
            n_freqs,
            df_order,
            alpha,
            min_db_thresh: rp.min_db_thresh,
            max_db_erb_thresh: rp.max_db_erb_thresh,
            max_db_df_thresh: rp.max_db_df_thresh,
            reduce_mask: rp.reduce_mask.clone(),
            atten_lim,
            spec_buf,
            erb_buf,
            cplx_buf,
            m_zeros,
            rolling_spec_buf_y,
            rolling_spec_buf_x,
            df_states,
            post_filter: rp.post_filter,
            post_filter_beta: rp.post_filter_beta,
            skip_counter: 0,
            frames,
            specs: Vec::new(),
            synthesis_buf: Vec::with_capacity(n_freqs),
            ears: None,
        };
        m.init()?;
        #[cfg(feature = "timings")]
        log::info!(
            "Init DfTract in {:.2}ms (models in {:.2}ms)",
            t0.elapsed().as_secs_f32() * 1000.,
            (t1 - t0).as_secs_f32() * 1000.
        );

        Ok(m)
    }

    /// BACKCORD: the networks it runs on, for another to share.
    pub fn networks(&self) -> &Arc<Networks> {
        &self.networks
    }

    pub fn set_pf_beta(&mut self, beta: f32) {
        log::debug!("Setting post-filter beta to {beta}");
        self.post_filter_beta = beta;
        if beta > 0. {
            self.post_filter = true;
        } else if beta == 0. {
            self.post_filter = false;
        } else {
            log::warn!("Post-filter beta cannot be smaller than 0.");
            self.post_filter = false;
            self.post_filter_beta = 0.;
        }
    }

    pub fn set_atten_lim(&mut self, db: f32) {
        let lim = db.abs();
        self.atten_lim = if lim >= 100. {
            None
        } else if lim < 0.01 {
            log::warn!("Attenuation limit too strong. No noise reduction will be performed");
            Some(1.)
        } else {
            log::debug!("Setting attenuation limit to {:.1} dB", lim);
            Some(10f32.powf(-lim / 20.))
        };
    }

    /// BACKCORD: goes on with two ears, if it hasn't, each from all that one
    /// channel holds.
    fn split_ears(&mut self) -> Result<()> {
        if self.ears.is_some() {
            return Ok(());
        }
        let spectra = |buffer: &VecDeque<ArrayD<f32>>| -> VecDeque<Vec<Complex32>> {
            buffer
                .iter()
                .map(|spec| as_slice_complex(spec.as_slice().unwrap()).to_vec())
                .collect()
        };
        let ear = Ear {
            state: self.df_states[0].clone(),
            specs: vec![vec![Complex32::default(); self.n_freqs]; self.frames],
            noisy: spectra(&self.rolling_spec_buf_x),
            enhanced: spectra(&self.rolling_spec_buf_y),
            out: vec![Complex32::default(); self.n_freqs],
        };
        self.ears = Some(Box::new(Ears {
            each: [ear.clone(), ear],
            lean: vec![Lean::default(); self.n_freqs],
        }));
        Ok(())
    }

    /// BACKCORD: goes on with one channel, if it had two ears, from all that
    /// the left one holds.
    fn join_ears(&mut self) -> Result<()> {
        let Some(ears) = self.ears.take() else {
            return Ok(());
        };
        let [left, _] = ears.each;
        self.df_states[0].analysis_mem = left.state.analysis_mem;
        self.df_states[0].synthesis_mem = left.state.synthesis_mem;
        for (buffer, ear) in [
            (&mut self.rolling_spec_buf_x, left.noisy),
            (&mut self.rolling_spec_buf_y, left.enhanced),
        ] {
            for (spec, ear) in buffer.iter_mut().zip(ear) {
                as_slice_mut_complex(spec.as_slice_mut().unwrap()).copy_from_slice(&ear);
            }
        }
        Ok(())
    }

    pub fn init(&mut self) -> Result<()> {
        self.ears = None;
        let ch = self.ch;
        let spec_shape = [ch, 1, 1, self.n_freqs, 2];
        self.rolling_spec_buf_y.clear();
        for _ in 0..(self.df_order + self.conv_lookahead) {
            self.rolling_spec_buf_y
                .push_back(ArrayD::zeros(&spec_shape[..]));
        }
        for _ in 0..self.df_order.max(self.lookahead) {
            self.rolling_spec_buf_x
                .push_back(ArrayD::zeros(&spec_shape[..]));
        }
        if ch > self.df_states.len() {
            for _ in self.df_states.len()..ch {
                let mut state = DFState::new(
                    self.sr,
                    self.fft_size,
                    self.hop_size,
                    self.nb_erb,
                    self.min_nb_erb_freqs,
                );
                state.init_norm_states(self.nb_df);
                self.df_states.push(state)
            }
        }
        self.spec_buf = ArrayD::zeros(&spec_shape[..]);
        self.erb_buf = Array4::zeros((ch, 1, self.frames, self.nb_erb));
        self.cplx_buf = Array4::zeros((ch, self.frames, self.nb_df, 2));
        self.specs = vec![ArrayD::zeros(&spec_shape[..]); self.frames];

        Ok(())
    }

    /// Process a FD sample and return the raw gains and DF coefs.
    ///
    /// Warning:
    ///     `self.spec_buf` needs to be initialized correctly before calling this method!
    ///
    /// Returns:
    ///     - lsnr: Local SNR estiamte.
    ///     - gains: Gain estimates of shape `[n_ch, 1, 1, n_erb]`.
    ///     - coefs: Real-valued DF coefficients estimates of shape `[n_ch, 1, 1, n_erb, 2]`.
    ///
    /// BACKCORD: only for networks built for one hop and run by tract.
    #[cfg(feature = "tract")]
    pub fn process_raw(&mut self) -> Result<(f32, Option<Tensor>, Option<Tensor>)> {
        ensure!(self.frames == 1, "process_raw takes one hop");
        let limits = self.limits();
        #[allow(irrefutable_let_patterns)] // the only kind off x86-64
        let States::Tract {
            enc,
            erb_dec,
            df_dec,
            ..
        } = &mut self.states
        else {
            bail!("process_raw runs by tract");
        };
        let spec = &self.spec_buf;
        let ch = spec.len_of(Axis(0));

        for (nsy_ch, mut erb_ch, mut cplx_ch, state) in izip!(
            spec.axis_iter(Axis(0)),
            self.erb_buf.axis_iter_mut(Axis(0)),
            self.cplx_buf.axis_iter_mut(Axis(0)),
            self.df_states.iter_mut()
        ) {
            let nsy_ch = as_slice_complex(nsy_ch.as_slice().unwrap());
            state.feat_erb(nsy_ch, self.alpha, erb_ch.as_slice_mut().unwrap());
            state.feat_cplx(
                &nsy_ch[..self.nb_df],
                self.alpha,
                as_slice_mut_complex(cplx_ch.as_slice_mut().unwrap()),
            );
        }
        // Run encoder
        let mut enc_emb = enc.run(tvec!(
            TValue::from(tensor(&self.erb_buf)?),
            TValue::from(tensor(&self.cplx_buf)?.permute_axes(&[0, 3, 1, 2])?)
        ))?;

        let &lsnr = enc_emb
            .pop()
            .unwrap()
            .try_as_plain_ram()?
            .to_scalar::<f32>()?;
        let c0 = enc_emb.pop().unwrap();
        let emb = enc_emb.pop().unwrap();

        let (apply_gains, apply_gain_zeros, apply_df) = stages(lsnr, limits);

        log::trace!(
            "Enhancing frame with lsnr {:>5.1} dB. Applying stage 1: {} and stage 2: {}.",
            lsnr,
            apply_gains,
            apply_df
        );

        let m = if apply_gains {
            let dec_input = tvec!(
                emb.clone(),
                enc_emb.pop().unwrap(), // e3
                enc_emb.pop().unwrap(), // e2
                enc_emb.pop().unwrap(), // e1
                enc_emb.pop().unwrap(), // e0
            );
            let mut m = erb_dec.run(dec_input)?;
            let mut m = m.pop().unwrap().into_tensor();
            m.remove_axis(1)?;
            m.remove_axis(1)?;
            Some(m)
        } else if apply_gain_zeros {
            Some(Tensor::zero::<f32>(&[self.ch, self.nb_erb])?)
        } else {
            None
        };

        let coefs = if apply_df {
            let mut coefs = df_dec.run(tvec!(emb, c0))?.pop().unwrap().into_tensor();
            coefs.set_shape(&[ch, self.nb_df, self.df_order, 2])?;
            Some(coefs)
        } else {
            None
        };

        Ok((lsnr, m, coefs))
    }

    /// Process a noisy time domain sample and return the enhanced sample via mutable argument.
    ///
    /// BACKCORD: one hop, for networks built for one ([`RuntimeParams::frames`]);
    /// [`Self::process_frames`] takes several.
    pub fn process(&mut self, noisy: ArrayView2<f32>, enh: ArrayViewMut2<f32>) -> Result<f32> {
        let mut lsnr = [0.];
        self.process_frames(noisy, enh, &mut lsnr)?;
        Ok(lsnr[0])
    }

    /// BACKCORD: processes [`Self::frames`] hops at once, one after another in
    /// `noisy` and `enh` (`[n_ch, frames * hop_size]`), writing each hop's
    /// local SNR estimate to `lsnr`. Each network runs once for all of them,
    /// which costs much less than once per hop, and each hop comes out as it
    /// would one at a time, with two exceptions: a stage runs for every hop
    /// when any of them needs it, so its state goes through them all, and
    /// digital silence skips the networks only when every hop is silent.
    ///
    /// Networks for one channel also take two, a stereo sound's ears, by one
    /// decision: they run once, on a spectrum made of both, and the gains and
    /// the coefficients they give go on each ear's own, so neither gets louder
    /// or quieter against the other than it came. One and two channels can
    /// follow each other from call to call: the left ear goes on without a
    /// seam.
    pub fn process_frames(
        &mut self,
        noisy: ArrayView2<f32>,
        enh: ArrayViewMut2<f32>,
        lsnr: &mut [f32],
    ) -> Result<()> {
        process_together(&mut [Pass {
            network: self,
            noisy,
            enh,
            lsnr,
        }])
    }

    /// The first part of [`Self::process_frames`]: the features the networks
    /// take. False where the sound needs none of them, and is done.
    fn analyse(
        &mut self,
        noisy: ArrayView2<f32>,
        enh: &mut ArrayViewMut2<f32>,
        lsnr: &mut [f32],
    ) -> Result<bool> {
        let (frames, hop) = (self.frames, self.hop_size);
        ensure!(
            noisy.dim() == enh.dim(),
            "noisy and enhanced differ in shape"
        );
        ensure!(noisy.len_of(Axis(1)) == frames * hop, "not {frames} hops");
        ensure!(lsnr.len() == frames, "not {frames} SNR estimates");
        if self.ch == 1 && noisy.len_of(Axis(0)) == 2 {
            self.split_ears()?;
        } else {
            ensure!(noisy.len_of(Axis(0)) == self.ch, "not {} channels", self.ch);
            self.join_ears()?;
        }
        let mut silent = true;
        for f in 0..frames {
            let noisy = noisy.slice(s![.., f * hop..(f + 1) * hop]);
            let (max_a, e) = noisy.iter().fold((0f32, 0f32), |acc, x| {
                (acc.0.max(x.abs()), acc.1 + x.powi(2))
            });
            let rms = e / noisy.len() as f32;
            if rms < 1e-7 {
                self.skip_counter += 1;
            } else {
                self.skip_counter = 0;
            }
            silent &= self.skip_counter > 5;
            if max_a > 0.9999 {
                log::warn!("Possible clipping detected ({:.3}).", max_a)
            }
        }
        if silent {
            enh.fill(0.);
            lsnr.fill(-15.);
            return Ok(false);
        }

        for f in 0..frames {
            if let Some(ears) = &mut self.ears {
                let hop = noisy.slice(s![.., f * hop..(f + 1) * hop]);
                for (ear, noisy) in ears.each.iter_mut().zip(hop.axis_iter(Axis(0))) {
                    ear.state
                        .analysis(noisy.as_slice().unwrap(), &mut ear.specs[f]);
                }
                one_of_both(
                    &ears.each[0].specs[f],
                    &ears.each[1].specs[f],
                    &mut ears.lean,
                    as_slice_mut_complex(self.specs[f].as_slice_mut().unwrap()),
                );
                continue;
            }
            for (ns_ch, mut rbuf, state) in izip!(
                noisy
                    .slice(s![.., f * hop..(f + 1) * hop])
                    .axis_iter(Axis(0)),
                self.specs[f].axis_iter_mut(Axis(0)),
                self.df_states.iter_mut(),
            ) {
                let spec = as_slice_mut_complex(rbuf.as_slice_mut().unwrap());
                state.analysis(ns_ch.as_slice().unwrap(), spec);
            }
        }
        if self.atten_lim.unwrap_or_default() == 1. {
            for f in 0..frames {
                roll(
                    &self.specs[f],
                    [&mut self.rolling_spec_buf_y, &mut self.rolling_spec_buf_x],
                )?;
                for ear in self.ears.iter_mut().flat_map(|ears| &mut ears.each) {
                    ear.roll(f);
                }
            }
            enh.assign(&noisy);
            lsnr.fill(35.);
            return Ok(false);
        }

        for (f, spec) in self.specs.iter().enumerate() {
            for (c, (nsy_ch, state)) in spec
                .axis_iter(Axis(0))
                .zip(self.df_states.iter_mut())
                .enumerate()
            {
                let nsy_ch = as_slice_complex(nsy_ch.as_slice().unwrap());
                let mut erb_f = self.erb_buf.slice_mut(s![c, 0, f, ..]);
                state.feat_erb(nsy_ch, self.alpha, erb_f.as_slice_mut().unwrap());
                let mut cplx_f = self.cplx_buf.slice_mut(s![c, f, .., ..]);
                state.feat_cplx(
                    &nsy_ch[..self.nb_df],
                    self.alpha,
                    as_slice_mut_complex(cplx_f.as_slice_mut().unwrap()),
                );
            }
        }
        Ok(true)
    }

    /// Tract's networks on the features, kept with their states: each hop's
    /// gains and coefficients, made when any hop needs them.
    #[cfg(feature = "tract")]
    fn run_tract(&mut self, lsnr: &mut [f32]) -> Result<()> {
        let (frames, limits) = (self.frames, self.limits());
        #[allow(irrefutable_let_patterns)] // the only kind elsewhere
        let States::Tract {
            enc,
            erb_dec,
            df_dec,
            gains,
            coefs,
        } = &mut self.states
        else {
            return Ok(());
        };
        let mut enc_emb = enc.run(tvec!(
            TValue::from(tensor(&self.erb_buf)?),
            TValue::from(tensor(&self.cplx_buf)?.permute_axes(&[0, 3, 1, 2])?)
        ))?;
        let estimates = enc_emb.pop().unwrap();
        let estimates = estimates.try_as_plain_ram()?.as_slice::<f32>()?;
        ensure!(
            estimates.len() == frames,
            "{} SNR estimates for {frames} hops",
            estimates.len()
        );
        lsnr.copy_from_slice(estimates);
        let c0 = enc_emb.pop().unwrap();
        let emb = enc_emb.pop().unwrap();
        gains.clear();
        if lsnr.iter().any(|&lsnr| stages(lsnr, limits).0) {
            let dec_input = tvec!(
                emb.clone(),
                enc_emb.pop().unwrap(), // e3
                enc_emb.pop().unwrap(), // e2
                enc_emb.pop().unwrap(), // e1
                enc_emb.pop().unwrap(), // e0
            );
            let made = erb_dec.run(dec_input)?.pop().unwrap();
            gains.extend_from_slice(made.try_as_plain_ram()?.as_slice::<f32>()?);
        }
        coefs.clear();
        if lsnr.iter().any(|&lsnr| stages(lsnr, limits).2) {
            let made = df_dec.run(tvec!(emb, c0))?.pop().unwrap();
            coefs.extend_from_slice(made.try_as_plain_ram()?.as_slice::<f32>()?);
        }
        Ok(())
    }

    /// The last part of [`Self::process_frames`]: what the networks made goes on
    /// each hop.
    fn enhance(&mut self, enh: &mut ArrayViewMut2<f32>, lsnr: &[f32]) -> Result<()> {
        let (frames, hop) = (self.frames, self.hop_size);
        let limits = self.limits();
        // Gains of shape [n_ch or 1, 1, frames, nb_erb], and coefficients of
        // shape [n_ch, frames, nb_df, df_order, 2].
        let (gains, coefs): (&[f32], &[f32]) = match &self.states {
            #[cfg(feature = "tract")]
            States::Tract { gains, coefs, .. } => (gains, coefs),
            #[cfg(target_arch = "x86_64")]
            States::WrittenOut(state) => (state.gains(), state.coefs()),
        };
        log::trace!("Enhancing frames with lsnr {lsnr:?}.");

        for (f, &lsnr) in lsnr.iter().enumerate() {
            let (apply_erb, apply_zeros, apply_df) = stages(lsnr, limits);
            // Signal model: y = f(s + n) = f(x)
            roll(
                &self.specs[f],
                [&mut self.rolling_spec_buf_y, &mut self.rolling_spec_buf_x],
            )?;
            if let Some(ears) = &mut self.ears {
                let gains = if apply_erb {
                    Some(&gains[f * self.nb_erb..][..self.nb_erb])
                } else {
                    apply_zeros.then_some(&self.m_zeros[..])
                };
                for ear in &mut ears.each {
                    ear.roll(f);
                    let enhanced = &mut ear.enhanced[self.df_order - 1];
                    if let Some(gains) = gains {
                        self.df_states[0].apply_mask(enhanced, gains);
                    }
                    ear.out.copy_from_slice(enhanced);
                    if apply_df {
                        let size = self.nb_df * self.df_order;
                        let coefs = &as_slice_complex(coefs)[f * size..][..size];
                        let out = &mut ear.out[..self.nb_df];
                        out.fill(Complex32::default());
                        for (order, noisy) in ear.noisy.iter().take(self.df_order).enumerate() {
                            let coefs = coefs[order..].iter().step_by(self.df_order);
                            for (o, &s, &c) in izip!(out.iter_mut(), noisy, coefs) {
                                *o += s * c;
                            }
                        }
                    }
                }
            }
            if apply_erb || apply_zeros {
                let spec = &mut self.rolling_spec_buf_y[self.df_order - 1];
                for (c, mut spec_ch) in spec.axis_iter_mut(Axis(0)).enumerate() {
                    let gains_ch = if apply_erb {
                        // A mask reduced to one channel applies to all.
                        let channels = gains.len() / (frames * self.nb_erb);
                        let at = c.min(channels - 1) * frames + f;
                        &gains[at * self.nb_erb..][..self.nb_erb]
                    } else {
                        &self.m_zeros[..]
                    };
                    self.df_states[0].apply_mask(
                        as_slice_mut_complex(spec_ch.as_slice_mut().unwrap()),
                        gains_ch,
                    );
                }
                self.skip_counter = 0;
            } else {
                // gains are None => skipped due to LSNR
                self.skip_counter += 1;
            }

            // This spectrum will only be used for the upper frequecies
            let spec = self.rolling_spec_buf_y.get(self.df_order - 1).unwrap();
            self.spec_buf.assign(spec);
            if apply_df {
                let coefs = ArrayView4::from_shape(
                    (self.ch, frames, self.nb_df, self.df_order),
                    as_slice_complex(coefs),
                )?;
                df(
                    &self.rolling_spec_buf_x,
                    coefs.slice_move(s![.., f, .., ..]),
                    self.nb_df,
                    self.n_freqs,
                    &mut self.spec_buf,
                )?;
            };

            let spec_noisy = as_arrayview_complex(
                self.rolling_spec_buf_x
                    .get(self.lookahead.max(self.df_order) - self.lookahead - 1)
                    .unwrap()
                    .view(),
                &[self.ch, self.n_freqs],
            )
            .into_dimensionality::<Ix2>()
            .unwrap();
            let mut spec_enh =
                as_arrayview_mut_complex(self.spec_buf.view_mut(), &[self.ch, self.n_freqs])
                    .into_dimensionality::<Ix2>()
                    .unwrap();

            // Run post filter
            if apply_erb && self.post_filter {
                // BACKCORD: what it does to the one spectrum goes on both ears.
                let before: Vec<f32> = match self.ears {
                    Some(_) => spec_enh.iter().map(|x| x.norm()).collect(),
                    None => Vec::new(),
                };
                post_filter(
                    spec_noisy.as_slice().unwrap(),
                    spec_enh.as_slice_mut().unwrap(),
                    self.post_filter_beta,
                );
                for ear in self.ears.iter_mut().flat_map(|ears| &mut ears.each) {
                    for (o, x, &before) in izip!(&mut ear.out, spec_enh.iter(), &before) {
                        if before > 0. {
                            *o *= x.norm() / before;
                        }
                    }
                }
            }

            // BACKCORD: each ear with its own noisy signal mixed back.
            if let Some(ears) = &mut self.ears {
                let late = self.lookahead.max(self.df_order) - self.lookahead - 1;
                let mut hop = enh.slice_mut(s![.., f * hop..(f + 1) * hop]);
                for (ear, mut enh) in ears.each.iter_mut().zip(hop.axis_iter_mut(Axis(0))) {
                    if let Some(lim) = self.atten_lim {
                        for (o, &noisy) in ear.out.iter_mut().zip(&ear.noisy[late]) {
                            *o = *o * (1. - lim) + noisy * lim;
                        }
                    }
                    ear.state
                        .synthesis(&mut ear.out, enh.as_slice_mut().unwrap());
                }
                continue;
            }

            // Limit noise attenuation by mixing back some of the noisy signal
            if let Some(lim) = self.atten_lim {
                spec_enh.map_inplace(|x| *x *= 1. - lim);
                spec_enh.scaled_add(lim.into(), &spec_noisy);
            }

            // Synthesis takes its input as scratch; the enhanced spectrum
            // stays in spec_buf.
            for (state, spec_ch, mut enh_out_ch) in izip!(
                self.df_states.iter_mut(),
                spec_enh.axis_iter(Axis(0)),
                enh.slice_mut(s![.., f * hop..(f + 1) * hop])
                    .axis_iter_mut(Axis(0)),
            ) {
                self.synthesis_buf.clear();
                self.synthesis_buf.extend(spec_ch.iter());
                state.synthesis(&mut self.synthesis_buf, enh_out_ch.as_slice_mut().unwrap());
            }
        }
        Ok(())
    }

    /// For some frames, processing may be skipped based on the current local snr and the defined
    /// thresholds. This methods indiciated whether stage 1 (gains) and stage 2 (DF) can be
    /// skipped.
    ///
    /// Args:
    ///     - lsnr: Current local SNR estimate
    ///
    /// Returns:
    ///     - apply_gains: Local SNR is above `min_dfb_erb_thresh`, gains are estimated and should be
    ///         applied
    ///     - apply_gain_zeros: Local SNR is less than `min_db_thresh`, no speech is detected.
    ///         Zeros should be applied instead of the gain estimates.
    ///     - apply_df: Local SNR is greater than `max_db_df_thresh` and the estimated DF coefs
    ///         should be applied
    pub fn apply_stages(&self, lsnr: f32) -> (bool, bool, bool) {
        stages(lsnr, self.limits())
    }

    /// BACKCORD: the thresholds [`stages`] takes.
    fn limits(&self) -> (f32, f32, f32) {
        (
            self.min_db_thresh,
            self.max_db_erb_thresh,
            self.max_db_df_thresh,
        )
    }

    pub fn set_spec_buffer(&mut self, spec: ArrayView2<f32>) -> Result<()> {
        debug_assert_eq!(self.spec_buf.shape(), spec.shape());
        let mut buf = self
            .spec_buf
            .view_mut()
            .into_shape([self.ch, self.n_freqs])?;
        for (i_ch, mut b_ch) in spec.outer_iter().zip(buf.outer_iter_mut()) {
            for (&i, b) in i_ch.iter().zip(b_ch.iter_mut()) {
                *b = i
            }
        }
        Ok(())
    }

    pub fn get_spec_noisy(&self) -> ArrayView2<Complex32> {
        as_arrayview_complex(
            self.rolling_spec_buf_x
                .get(self.lookahead.max(self.df_order) - self.lookahead - 1)
                .unwrap()
                .view(),
            &[self.ch, self.n_freqs],
        )
        .into_dimensionality::<Ix2>()
        .unwrap()
    }
    pub fn get_spec_enh(&self) -> ArrayView2<Complex32> {
        as_arrayview_complex(self.spec_buf.view(), &[self.ch, self.n_freqs])
            .into_dimensionality::<Ix2>()
            .unwrap()
    }
    pub fn get_mut_spec_enh(&mut self) -> ArrayViewMut2<Complex32> {
        as_arrayview_mut_complex(self.spec_buf.view_mut(), &[self.ch, self.n_freqs])
            .into_dimensionality::<Ix2>()
            .unwrap()
    }
}

/// BACKCORD: a sound for [`process_together`], as [`DfTract::process_frames`]
/// takes it.
pub struct Pass<'a> {
    pub network: &'a mut DfTract,
    pub noisy: ArrayView2<'a, f32>,
    pub enh: ArrayViewMut2<'a, f32>,
    pub lsnr: &'a mut [f32],
}

/// BACKCORD: [`DfTract::process_frames`] for several sounds, each as it comes out
/// alone, to the bit. Those on the same networks, written out, run them side
/// by side: reading the weights is most of the time a sound takes, and
/// they're read once for all.
pub fn process_together(passes: &mut [Pass]) -> Result<()> {
    let mut left = Vec::with_capacity(passes.len());
    for pass in passes {
        if pass
            .network
            .analyse(pass.noisy.view(), &mut pass.enh, pass.lsnr)?
        {
            left.push(pass);
        }
    }
    #[cfg(feature = "tract")]
    for pass in &mut left {
        pass.network.run_tract(pass.lsnr)?;
    }
    #[cfg(target_arch = "x86_64")]
    {
        // The sounds of the same networks in a row.
        left.sort_by_key(|pass| Arc::as_ptr(&pass.network.networks));
        for passes in
            left.chunk_by_mut(|a, b| Arc::ptr_eq(&a.network.networks, &b.network.networks))
        {
            let networks = passes[0].network.networks.clone();
            #[allow(irrefutable_let_patterns)] // the only kind without tract
            if let Plans::WrittenOut(weights) = &networks.plans {
                run_written_out(weights, passes);
            }
        }
    }
    for pass in left {
        pass.network.enhance(&mut pass.enh, pass.lsnr)?;
    }
    Ok(())
}

/// The networks written out, on the features of each of `passes`: each hop's
/// gains and coefficients, made when any hop of the sound needs them.
#[cfg(target_arch = "x86_64")]
fn run_written_out(weights: &crate::dfn3::Weights, passes: &mut [&mut Pass]) {
    use crate::dfn3::{make_coefs, make_gains, remember, State};
    fn state<'a>(pass: &'a mut Pass) -> Option<&'a mut State> {
        match &mut pass.network.states {
            States::WrittenOut(state) => Some(state),
            #[cfg(feature = "tract")]
            States::Tract { .. } => None,
        }
    }
    for pass in passes.iter_mut() {
        let network = &mut *pass.network;
        #[allow(irrefutable_let_patterns)] // the only kind without tract
        if let States::WrittenOut(state) = &mut network.states {
            state.hear(
                weights,
                network.erb_buf.as_slice().unwrap(),
                network.cplx_buf.as_slice().unwrap(),
            );
        }
    }
    let mut states: Vec<&mut State> = passes.iter_mut().filter_map(|pass| state(pass)).collect();
    remember(weights, &mut states);
    for pass in passes.iter_mut() {
        #[allow(irrefutable_let_patterns)] // the only kind without tract
        if let States::WrittenOut(state) = &mut pass.network.states {
            state.estimate(weights, pass.lsnr);
        }
    }
    // The sounds with a hop that needs a stage.
    let needs = |pass: &Pass, stage: fn((bool, bool, bool)) -> bool| {
        let limits = pass.network.limits();
        pass.lsnr.iter().any(|&lsnr| stage(stages(lsnr, limits)))
    };
    let mut states: Vec<&mut State> = passes
        .iter_mut()
        .filter(|pass| needs(pass, |stages| stages.0))
        .filter_map(|pass| state(pass))
        .collect();
    make_gains(weights, &mut states);
    let mut states: Vec<&mut State> = passes
        .iter_mut()
        .filter(|pass| needs(pass, |stages| stages.2))
        .filter_map(|pass| state(pass))
        .collect();
    make_coefs(weights, &mut states);
}

/// BACKCORD: moves a hop's noisy spectrum into both rolling buffers, in the
/// arrays leaving them rather than new ones.
fn roll(spec: &ArrayD<f32>, buffers: [&mut VecDeque<ArrayD<f32>>; 2]) -> Result<()> {
    for rolling in buffers {
        let mut oldest = rolling.pop_front().unwrap();
        oldest.assign(spec);
        rolling.push_back(oldest);
    }
    Ok(())
}

/// BACKCORD: [`DfTract::apply_stages`] with its three thresholds, lowest first.
fn stages(lsnr: f32, (noise, gains, coefs): (f32, f32, f32)) -> (bool, bool, bool) {
    if lsnr < noise {
        // Only noise detected, just apply a zero mask
        (false, true, false)
    } else if lsnr > gains {
        // Clean speech signal detected, don't apply any processing
        (false, false, false)
    } else if lsnr > coefs {
        // Only little noisy signal detected, just apply 1st stage, skip DF stage
        (true, false, false)
    } else {
        // Regular noisy signal detected, apply 1st and 2nd stage
        (true, false, true)
    }
}

/// Deep Filtering.
///
/// Args:
///     - spec: Spectrogram buffer for the corresponding time steps. Needs to contain `df_order + conv_lookahead` frames and applies DF to the oldest frames.
///     - coefs: Complex DF coefficients of shape `[C, N, F', 2]`, `N`: `df_order`, `F'`: `nb_df`
///     - nb_df: Number of DF frequency bins
///     - df_order: Deep Filtering order
///     - n_freqs: Number of FFT bins
///     - spec_out: Ouput buffer of shape `[C, F, 2]`, `F`: `n_freqs`
///
/// BACKCORD: `coefs` is one hop's, `[C, F', N]`, from [`DfTract::process_frames`].
fn df(
    spec: &VecDeque<ArrayD<f32>>,
    coefs_arr: ArrayView3<Complex32>,
    nb_df: usize,
    n_freqs: usize,
    spec_out: &mut ArrayD<f32>,
) -> Result<()> {
    let ch = spec.back().unwrap().shape()[0];
    let df_order = coefs_arr.shape()[2];
    debug_assert_eq!(n_freqs, spec.back().unwrap().shape()[3]);
    debug_assert_eq!(n_freqs, spec_out.shape()[3]);
    debug_assert_eq!(ch, coefs_arr.shape()[0]);
    debug_assert_eq!(nb_df, coefs_arr.shape()[1]);
    debug_assert_eq!(ch, spec_out.shape()[0]);
    debug_assert!(spec.len() >= df_order);
    let mut o_f: ArrayViewMut2<Complex32> =
        as_arrayview_mut_complex(spec_out.view_mut(), &[ch, n_freqs]).into_dimensionality()?;
    // Zero relevant frequency bins of output
    o_f.slice_mut(s![.., ..nb_df]).fill(Complex32::default());
    // Transform spec to an complex array and iterate over time frames of spec and coefs
    let spec_iter = spec.iter().map(|s| {
        as_arrayview_complex(s.view(), &[ch, n_freqs])
            .into_dimensionality::<Ix2>()
            .unwrap()
    });
    // Iterate over DF frames
    for (s_f, c_f) in spec_iter.zip(coefs_arr.axis_iter(Axis(2))) {
        // Iterate over channels
        for (s_ch, c_ch, mut o_ch) in
            izip!(s_f.outer_iter(), c_f.outer_iter(), o_f.outer_iter_mut())
        {
            // Apply DF for each frequency bin up to `nb_df`
            for (&s, &c, o) in izip!(s_ch, c_ch, o_ch.iter_mut()) {
                *o += s * c
            }
        }
    }
    Ok(())
}

fn calc_norm_alpha(sr: usize, hop_size: usize, tau: f32) -> f32 {
    let dt = hop_size as f32 / sr as f32;
    let alpha = f32::exp(-dt / tau);
    let mut a = 1.0;
    let mut precision = 3;
    while a >= 1.0 {
        a = (alpha * 10i32.pow(precision) as f32).round() / 10i32.pow(precision) as f32;
        precision += 1;
    }
    a
}

pub fn as_slice_complex(buffer: &[f32]) -> &[Complex32] {
    unsafe {
        let ptr = buffer.as_ptr() as *const Complex32;
        let len = buffer.len();
        std::slice::from_raw_parts(ptr, len / 2)
    }
}

#[allow(clippy::needless_pass_by_ref_mut)]
pub fn as_slice_mut_complex(buffer: &mut [f32]) -> &mut [Complex32] {
    unsafe {
        let ptr = buffer.as_ptr() as *mut Complex32;
        let len = buffer.len();
        std::slice::from_raw_parts_mut(ptr, len / 2)
    }
}

#[allow(clippy::needless_pass_by_ref_mut)]
pub fn as_slice_mut_real(buffer: &mut [Complex32]) -> &mut [f32] {
    unsafe {
        let ptr = buffer.as_ptr() as *mut f32;
        let len = buffer.len();
        std::slice::from_raw_parts_mut(ptr, len * 2)
    }
}

pub fn slice_as_arrayview<'a>(
    buffer: &[f32],
    shape: &[usize], // having an explicit shape parameter allows to also squeeze axes.
) -> ArrayViewD<'a, f32> {
    debug_assert_eq!(buffer.len(), shape.iter().product::<usize>());
    unsafe {
        let ptr = buffer.as_ptr(); // as *mut Complex32;
        ArrayViewD::from_shape_ptr(shape, ptr)
    }
}
pub fn mut_slice_as_arrayviewmut<'a>(
    buffer: &mut [f32],
    shape: &[usize], // having an explicit shape parameter allows to also squeeze axes.
) -> ArrayViewMutD<'a, f32> {
    debug_assert_eq!(buffer.len(), shape.iter().product::<usize>());
    unsafe {
        let ptr = buffer.as_mut_ptr(); // as *mut Complex32;
        ArrayViewMutD::from_shape_ptr(shape, ptr)
    }
}
pub fn as_arrayview_complex<'a>(
    buffer: ArrayViewD<'a, f32>,
    shape: &[usize], // having an explicit shape parameter allows to also squeeze axes.
) -> ArrayViewD<'a, Complex32> {
    debug_assert_eq!(buffer.shape().last().unwrap(), &2);
    debug_assert_eq!(buffer.len(), 2 * shape.iter().product::<usize>());
    unsafe {
        let ptr = buffer.as_ptr() as *mut Complex32;
        ArrayViewD::from_shape_ptr(shape, ptr)
    }
}
pub fn as_arrayview_mut_complex<'a>(
    buffer: ArrayViewMutD<'a, f32>,
    shape: &[usize], // having an explicit shape parameter allows to also squeeze axes.
) -> ArrayViewMutD<'a, Complex32> {
    debug_assert_eq!(buffer.shape().last().unwrap(), &2);
    debug_assert_eq!(buffer.len(), 2 * shape.iter().product::<usize>());
    unsafe {
        let ptr = buffer.as_ptr() as *mut Complex32;
        ArrayViewMutD::from_shape_ptr(shape, ptr)
    }
}
/// BACKCORD: `array` as tract takes it.
#[cfg(feature = "tract")]
fn tensor(array: &Array4<f32>) -> TractResult<Tensor> {
    Tensor::from_shape(array.shape(), array.as_slice().unwrap())
}
