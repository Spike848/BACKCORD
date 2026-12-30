//! BACKCORD: the networks as tract runs them, from their graphs: libDF's own
//! code, moved here from `tract.rs` for a build without tract.

use std::io::Read;
use std::path::Path;

use anyhow::Result;
use tract_core::ops;
use tract_core::prelude::*;
use tract_onnx::{prelude::*, tract_hir::shapefactoid};
use tract_pulse::{internal::ToDim, model::*};

use super::ReduceMask;

// BACKCORD: tract 0.23 dropped `with_output_names`; this puts it back over
// `select_outputs_by_name`, which takes `&mut self`.
trait WithOutputNames: Sized {
    fn with_output_names(
        self,
        names: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> TractResult<Self>;
}
impl WithOutputNames for InferenceModel {
    fn with_output_names(
        mut self,
        names: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> TractResult<Self> {
        self.select_outputs_by_name(names)?;
        Ok(self)
    }
}
impl WithOutputNames for TypedModel {
    fn with_output_names(
        mut self,
        names: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> TractResult<Self> {
        self.select_outputs_by_name(names)?;
        Ok(self)
    }
}

fn init_encoder_impl(
    mut m: InferenceModel,
    df_cfg: &ini::Properties,
    n_ch: usize,
    frames: usize,
) -> Result<TypedModel> {
    log::debug!("Start init encoder.");
    let s = m.symbols.sym("S");

    let nb_erb = df_cfg.get("nb_erb").unwrap().parse::<usize>()?;
    let nb_df = df_cfg.get("nb_df").unwrap().parse::<usize>()?;
    let feat_erb = InferenceFact::dt_shape(f32::datum_type(), shapefactoid!(n_ch, 1, s, nb_erb));
    let feat_spec = InferenceFact::dt_shape(f32::datum_type(), shapefactoid!(n_ch, 2, s, nb_df));

    log::debug!(
        "Encoder input: \n feat_erb  [{:?}]\n feat_spec [{:?}]",
        feat_erb.shape,
        feat_spec.shape,
    );
    m = m
        .with_input_fact(0, feat_erb)?
        .with_input_fact(1, feat_spec)?
        .with_input_names(["feat_erb", "feat_spec"])?
        .with_output_names(["e0", "e1", "e2", "e3", "emb", "c0", "lsnr"])?;

    m.analyse(true)?;
    let mut m = m.into_typed()?;

    m.declutter()?;
    let pulsed = PulsedModel::new(&m, s, &frames.to_dim())?;
    log::info!("Init encoder");
    let m = pulsed.into_typed()?.into_optimized()?;
    Ok(m)
}
fn init_encoder(
    m: &Path,
    df_cfg: &ini::Properties,
    n_ch: usize,
    frames: usize,
) -> Result<TypedModel> {
    let m = tract_onnx::onnx()
        .with_ignore_output_shapes(true)
        .model_for_path(m)?;
    init_encoder_impl(m, df_cfg, n_ch, frames)
}

pub(super) fn init_encoder_from_read(
    m: &mut dyn Read,
    df_cfg: &ini::Properties,
    n_ch: usize,
    frames: usize,
) -> Result<TypedModel> {
    let m = tract_onnx::onnx()
        .with_ignore_output_shapes(true)
        .model_for_read(m)?;
    init_encoder_impl(m, df_cfg, n_ch, frames)
}

fn init_erb_decoder_impl(
    mut m: InferenceModel,
    net_cfg: &ini::Properties,
    df_cfg: &ini::Properties,
    n_ch: usize,
    mask_reduction: Option<ReduceMask>,
    frames: usize,
) -> Result<TypedModel> {
    log::debug!("Start init ERB decoder.");
    let s = m.symbols.sym("S");

    let nb_erb = df_cfg.get("nb_erb").unwrap().parse::<usize>()?;
    let layer_width = net_cfg.get("conv_ch").unwrap().parse::<usize>()?;
    let n_hidden = layer_width * nb_erb / 4;

    let emb = InferenceFact::dt_shape(f32::datum_type(), shapefactoid!(n_ch, s, n_hidden));
    let e3f = nb_erb / 4;
    let e3 = InferenceFact::dt_shape(f32::datum_type(), shapefactoid!(n_ch, layer_width, s, e3f));
    let e2 = InferenceFact::dt_shape(f32::datum_type(), shapefactoid!(n_ch, layer_width, s, e3f));
    let e1f = nb_erb / 2;
    let e1 = InferenceFact::dt_shape(f32::datum_type(), shapefactoid!(n_ch, layer_width, s, e1f));
    let e0 = InferenceFact::dt_shape(
        f32::datum_type(),
        shapefactoid!(n_ch, layer_width, s, nb_erb),
    );
    log::debug!(
        "ERB decoder input: \n emb [{:?}]\n e3  [{:?}]\n e2  [{:?}]\n e1  [{:?}]\n e0  [{:?}]",
        emb.shape,
        e3.shape,
        e2.shape,
        e1.shape,
        e0.shape
    );
    let mut output_name = "m".to_string();

    m = m
        .with_input_fact(0, emb)?
        .with_input_fact(1, e3)?
        .with_input_fact(2, e2)?
        .with_input_fact(3, e1)?
        .with_input_fact(4, e0)?
        .with_input_names(["emb", "e3", "e2", "e1", "e0"])?;
    // .with_output_names([output_name])?;

    m.analyse(true)?;

    let mut m = m.into_typed()?;

    m.declutter()?;
    let pulsed = PulsedModel::new(&m, s, &frames.to_dim())?;
    let mut m = pulsed.into_typed()?;
    log::info!("Init ERB decoder");

    if let Some(r) = mask_reduction {
        let outlets = m.output_outlets()?;
        let mask_outlet = outlets[0];
        let ch_axis = 0;
        match r {
            ReduceMask::MAX => {
                output_name = "reduce_mask_max".to_string();
                m.wire_node(
                    "reduce_mask_max",
                    ops::nn::Reduce::new(tvec!(ch_axis), ops::nn::Reducer::Max),
                    &[mask_outlet],
                )?;
            }
            ReduceMask::MEAN => {
                let sum = m.wire_node(
                    "reduce_mask_sum".to_string(),
                    ops::nn::Reduce::new(tvec!(ch_axis), ops::nn::Reducer::Sum),
                    &[mask_outlet],
                )?[0];
                let ch_i = m
                    .add_const(
                        "ch".to_string(),
                        Tensor::from_shape(&[1, 1, 1, 1], &[1. / n_ch as f32])?,
                    )
                    .unwrap();
                output_name = "reduce_mask_div_ch".to_string();
                m.wire_node(
                    "reduce_mask_div_ch",
                    tract_core::ops::math::mul(),
                    &[sum, ch_i],
                )?;
            }
            _ => (),
        }
    }
    m = m.with_output_names(&[output_name])?;

    let m = m.into_optimized()?;

    Ok(m)
}
fn init_erb_decoder(
    m: &Path,
    net_cfg: &ini::Properties,
    df_cfg: &ini::Properties,
    n_ch: usize,
    mask_reduction: Option<ReduceMask>,
    frames: usize,
) -> Result<TypedModel> {
    let m = tract_onnx::onnx()
        .with_ignore_output_shapes(true)
        .model_for_path(m)?;
    init_erb_decoder_impl(m, net_cfg, df_cfg, n_ch, mask_reduction, frames)
}
pub(super) fn init_erb_decoder_from_read(
    m: &mut dyn Read,
    net_cfg: &ini::Properties,
    df_cfg: &ini::Properties,
    n_ch: usize,
    mask_reduction: Option<ReduceMask>,
    frames: usize,
) -> Result<TypedModel> {
    let m = tract_onnx::onnx()
        .with_ignore_output_shapes(true)
        .model_for_read(m)?;
    init_erb_decoder_impl(m, net_cfg, df_cfg, n_ch, mask_reduction, frames)
}

fn init_df_decoder_impl(
    mut m: InferenceModel,
    net_cfg: &ini::Properties,
    df_cfg: &ini::Properties,
    n_ch: usize,
    frames: usize,
) -> Result<TypedModel> {
    log::debug!("Start init DF decoder.");
    let s = m.symbols.sym("S");

    let nb_erb = df_cfg.get("nb_erb").unwrap().parse::<usize>()?;
    let nb_df = df_cfg.get("nb_df").unwrap().parse::<usize>()?;
    let layer_width = net_cfg.get("conv_ch").unwrap().parse::<usize>()?;
    let n_hidden = layer_width * nb_erb / 4;

    let emb = InferenceFact::dt_shape(f32::datum_type(), shapefactoid!(n_ch, s, n_hidden));
    let c0 = InferenceFact::dt_shape(
        f32::datum_type(),
        shapefactoid!(n_ch, layer_width, s, nb_df),
    );

    log::debug!(
        "ERB decoder input: \n emb [{:?}]\n c0  [{:?}]",
        emb.shape,
        c0.shape,
    );
    m = m
        .with_input_fact(0, emb)?
        .with_input_fact(1, c0)?
        .with_input_names(["emb", "c0"])?
        .with_output_names(["coefs"])?;

    m.analyse(true)?;
    let mut m = m.into_typed()?;

    m.declutter()?;
    let pulsed = PulsedModel::new(&m, s, &frames.to_dim())?;
    log::info!("Init DF decoder");
    let m = pulsed.into_typed()?.into_optimized()?;
    Ok(m)
}
fn init_df_decoder(
    m: &Path,
    net_cfg: &ini::Properties,
    df_cfg: &ini::Properties,
    n_ch: usize,
    frames: usize,
) -> Result<TypedModel> {
    let m = tract_onnx::onnx()
        .with_ignore_output_shapes(true)
        .model_for_path(m)?;
    init_df_decoder_impl(m, net_cfg, df_cfg, n_ch, frames)
}
pub(super) fn init_df_decoder_from_read(
    m: &mut dyn Read,
    net_cfg: &ini::Properties,
    df_cfg: &ini::Properties,
    n_ch: usize,
    frames: usize,
) -> Result<TypedModel> {
    let m = tract_onnx::onnx()
        .with_ignore_output_shapes(true)
        .model_for_read(m)?;
    init_df_decoder_impl(m, net_cfg, df_cfg, n_ch, frames)
}
