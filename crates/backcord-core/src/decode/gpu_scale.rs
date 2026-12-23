//! Making a decoded picture smaller on the graphics card before the processor
//! reads it, with Direct3D 11's video processor: a 4K video in a message's cell
//! then crosses to memory at a quarter or a sixteenth of its pixels. The colours
//! stay as they are.

use std::mem::ManuallyDrop;

use anyhow::{Context as _, Result, bail};
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct3D11::{
                D3D11_BIND_RENDER_TARGET, D3D11_TEX2D_VPIV, D3D11_TEX2D_VPOV, D3D11_TEXTURE2D_DESC,
                D3D11_USAGE_DEFAULT, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                D3D11_VIDEO_PROCESSOR_COLOR_SPACE, D3D11_VIDEO_PROCESSOR_CONTENT_DESC,
                D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_INPUT,
                D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
                D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC,
                D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_STREAM,
                D3D11_VIDEO_USAGE_PLAYBACK_NORMAL, D3D11_VPIV_DIMENSION_TEXTURE2D,
                D3D11_VPOV_DIMENSION_TEXTURE2D, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
                ID3D11VideoContext, ID3D11VideoDevice, ID3D11VideoProcessor,
                ID3D11VideoProcessorEnumerator, ID3D11VideoProcessorOutputView,
            },
            Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_FORMAT_P010, DXGI_RATIONAL, DXGI_SAMPLE_DESC},
        },
    },
    core::Interface,
};

/// What a scaler was made for: the size pictures come at and leave at, whether
/// they're 10 bits deep, and whether in the full range.
pub(super) type MadeFor = ((u32, u32), (u32, u32), bool, bool);

pub(super) struct Scaler {
    pub made_for: MadeFor,
    device: ID3D11VideoDevice,
    context: ID3D11VideoContext,
    kinds: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    /// Where the smaller picture goes, and how the processor writes to it.
    made: ID3D11Texture2D,
    onto: ID3D11VideoProcessorOutputView,
}

impl Scaler {
    pub(super) fn new(
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        made_for: MadeFor,
    ) -> Result<Self> {
        let (from, to, deep, full_range) = made_for;
        let format = if deep {
            DXGI_FORMAT_P010
        } else {
            DXGI_FORMAT_NV12
        };
        let videos: ID3D11VideoDevice = device.cast()?;
        let drawing: ID3D11VideoContext = context.cast()?;
        // Only the kinds of scaling offered hang on the rate.
        let rate = DXGI_RATIONAL {
            Numerator: 60,
            Denominator: 1,
        };
        let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: from.0,
            InputHeight: from.1,
            OutputFrameRate: rate,
            OutputWidth: to.0,
            OutputHeight: to.1,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        let wanted = D3D11_TEXTURE2D_DESC {
            Width: to.0,
            Height: to.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let view = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
            },
        };
        let area = |(width, height): (u32, u32)| RECT {
            left: 0,
            top: 0,
            right: width as i32,
            bottom: height as i32,
        };
        // Bits 4 and 5 say the range, 1 for the limited and 2 for the full one:
        // the same going in and coming out, so no colour changes.
        let colours = D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
            _bitfield: if full_range { 2 << 4 } else { 1 << 4 },
        };
        let (source, target) = (area(from), area(to));
        // SAFETY: calls on live objects, with descriptions and places that
        // are locals outliving them.
        unsafe {
            let kinds = videos.CreateVideoProcessorEnumerator(&content)?;
            let both = (D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_INPUT.0
                | D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT.0) as u32;
            if kinds.CheckVideoProcessorFormat(format)? & both != both {
                bail!("the graphics card doesn't scale pictures of this kind");
            }
            let processor = videos.CreateVideoProcessor(&kinds, 0)?;
            let mut made: Option<ID3D11Texture2D> = None;
            device.CreateTexture2D(&wanted, None, Some(&mut made))?;
            let made = made.context("no texture for the smaller pictures")?;
            let mut onto: Option<ID3D11VideoProcessorOutputView> = None;
            videos.CreateVideoProcessorOutputView(&made, &kinds, &view, Some(&mut onto))?;
            let onto = onto.context("no way to draw the smaller pictures")?;
            drawing.VideoProcessorSetStreamFrameFormat(
                &processor,
                0,
                D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            );
            // None of the driver's own sharpening or colours.
            drawing.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            drawing.VideoProcessorSetStreamColorSpace(&processor, 0, &colours);
            drawing.VideoProcessorSetOutputColorSpace(&processor, &colours);
            drawing.VideoProcessorSetStreamSourceRect(&processor, 0, true, Some(&source));
            drawing.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&target));
            drawing.VideoProcessorSetOutputTargetRect(&processor, true, Some(&target));
            Ok(Self {
                made_for,
                device: videos,
                context: drawing,
                kinds,
                processor,
                made,
                onto,
            })
        }
    }

    /// The picture at `index` of `texture`, smaller, in the scaler's texture
    /// until the next.
    pub(super) fn scale(&self, texture: &ID3D11Texture2D, index: u32) -> Result<ID3D11Texture2D> {
        let view = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPIV {
                    MipSlice: 0,
                    ArraySlice: index,
                },
            },
        };
        let mut from = None;
        // SAFETY: calls on live objects; the picture's view outlives the
        // drawing, and is let go of after.
        unsafe {
            self.device.CreateVideoProcessorInputView(
                texture,
                &self.kinds,
                &view,
                Some(&mut from),
            )?;
            let streams = [D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(from),
                ..Default::default()
            }];
            let drawn = self
                .context
                .VideoProcessorBlt(&self.processor, &self.onto, 0, &streams);
            let [stream] = streams;
            drop(ManuallyDrop::into_inner(stream.pInputSurface));
            drawn.context("the graphics card didn't make a picture smaller")?;
        }
        Ok(self.made.clone())
    }
}
