use alloc::vec::Vec;
use zenpixels::{PixelBuf, PlanarBuf};

use super::Control;
use crate::{
    Decoder, DecoderConfig, Error, ImageInfo, Limits, PixelLayout, Pulse, Result, Stop, YuvPlanes,
    at,
};

/// Chroma upsampling for lossy WebP.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpsamplingMethod {
    /// libwebp's fancy upsampler.
    #[default]
    Bilinear,
    /// Nearest-neighbor chroma expansion.
    Simple,
}

/// Reusable native decode settings.
#[derive(Clone, Debug, Default)]
pub struct DecodeConfig(DecoderConfig);

impl DecodeConfig {
    /// Retain all the settings in a webpx decoder configuration.
    #[must_use]
    pub fn from_native(config: DecoderConfig) -> Self {
        Self(config)
    }

    /// Select the lossy chroma upsampler.
    #[must_use]
    pub fn upsampling(self, method: UpsamplingMethod) -> Self {
        Self(
            self.0
                .no_fancy_upsampling(method == UpsamplingMethod::Simple),
        )
    }

    /// Select nearest-neighbor chroma upsampling.
    #[must_use]
    pub fn no_fancy_upsampling(self) -> Self {
        self.upsampling(UpsamplingMethod::Simple)
    }

    /// Set the decode resource limits.
    #[must_use]
    pub fn limits(self, limits: Limits) -> Self {
        Self(self.0.limits(limits))
    }

    /// Set the maximum decoded width and height.
    #[must_use]
    pub fn max_dimensions(self, width: u32, height: u32) -> Self {
        let limits = self.0.get_limits().max_dimensions(width, height);
        self.limits(limits)
    }

    /// Set lossy chroma dithering strength (0–100).
    #[must_use]
    pub fn with_dithering_strength(self, strength: u8) -> Self {
        Self(self.0.with_dithering_strength(strength))
    }
}

/// A decode operation borrowing its settings and compressed input.
pub struct DecodeRequest<'a> {
    config: &'a DecodeConfig,
    data: &'a [u8],
    stride_pixels: Option<u32>,
    control: Control<'a>,
}

impl<'a> DecodeRequest<'a> {
    /// Create a request using reusable settings.
    #[must_use]
    pub fn new(config: &'a DecodeConfig, data: &'a [u8]) -> Self {
        Self {
            config,
            data,
            stride_pixels: None,
            control: Control::default(),
        }
    }

    /// Check cancellation before and after libwebp's synchronous decode.
    #[must_use]
    pub fn stop(mut self, stop: &'a dyn Stop) -> Self {
        self.control.stop = Some(stop);
        self
    }

    /// Report one unit at completion and also check the pulse for cancellation.
    #[must_use]
    pub fn pulse(mut self, pulse: &'a dyn Pulse) -> Self {
        self.control.pulse = Some(pulse);
        self
    }

    /// Set the destination row stride in pixels for the slice-based methods.
    #[must_use]
    pub fn stride(mut self, stride_pixels: u32) -> Self {
        self.stride_pixels = Some(stride_pixels);
        self
    }

    fn check_input_size(&self) -> Result<()> {
        self.config
            .0
            .get_limits()
            .check_input_size(self.data.len() as u64)
            .map_err(|e| at!(Error::LimitExceeded(e)))
    }

    fn decoder(&self) -> Result<Decoder<'a>> {
        self.check_input_size()?;
        let decoder = Decoder::new(self.data)?;
        let info = decoder.info();
        self.config.0.check_still_image(info.width, info.height)?;
        Ok(decoder.config(self.config.0.clone()))
    }

    fn icc_profile(&self) -> Result<Option<&'a [u8]>> {
        let Some(icc) = crate::riff::find_chunk(self.data, b"ICCP") else {
            return Ok(None);
        };
        #[cfg(not(feature = "icc"))]
        {
            let _ = icc;
            Err(at!(Error::InvalidConfig(
                "typed decode of an ICC-tagged file requires the icc feature".into()
            )))
        }
        #[cfg(feature = "icc")]
        {
            let limits = self.config.0.get_limits();
            let max = limits
                .max_metadata_bytes
                .unwrap_or(u32::MAX)
                .min(crate::mux::MAX_METADATA_CHUNK_BYTES as u32);
            let actual = u32::try_from(icc.len()).unwrap_or(u32::MAX);
            if actual > max {
                return Err(at!(Error::LimitExceeded(
                    crate::LimitExceeded::MetadataSize { actual, max }
                )));
            }
            Ok(Some(icc))
        }
    }

    /// Probe the stored dimensions, alpha and format without decoding pixels.
    pub fn info(self) -> Result<ImageInfo> {
        self.control.run(1, || Ok(self.decoder()?.info().clone()))
    }

    /// Decode to a packed RGB8 or RGBA8 buffer in the file's color space.
    ///
    /// With the ICC feature, an embedded profile becomes the active color
    /// space and is also carried as source provenance.
    pub fn decode(self) -> Result<PixelBuf> {
        self.control.run(1, || {
            let decoder = self.decoder()?;
            #[cfg_attr(not(feature = "icc"), allow(unused_variables))]
            let icc = self.icc_profile()?;
            let orientation = if self.config.0.apply_orientation {
                crate::Orientation::Identity
            } else {
                decoder.info().orientation.unwrap_or_default()
            };
            let (bytes, w, h, layout) = if decoder.info().has_alpha {
                let (bytes, w, h) = decoder.decode_rgba_raw()?;
                (bytes, w, h, PixelLayout::Rgba)
            } else {
                let (bytes, w, h) = decoder.decode_rgb_raw()?;
                (bytes, w, h, PixelLayout::Rgb)
            };
            let format = layout.format();
            #[cfg(feature = "icc")]
            let (format, origin) = {
                if let Some(icc) = icc {
                    let icc: alloc::sync::Arc<[u8]> = icc.into();
                    let color = zenpixels::ColorSpace::icc(
                        icc.clone(),
                        3,
                        format.alpha(),
                        zenpixels::RenderingIntent::Perceptual,
                    );
                    (
                        zenpixels::PixelFormat::new(format.layout(), color)
                            .map_err(|e| at!(Error::InvalidInput(alloc::format!("{e}"))))?,
                        Some(zenpixels::ColorOrigin::from_icc(icc)),
                    )
                } else {
                    (format, None)
                }
            };
            let pixels = PixelBuf::from_bytes(bytes, w, h, format)
                .map_err(|e| at!(Error::InvalidInput(alloc::format!("{e}"))))?
                .with_orientation(orientation);
            #[cfg(feature = "icc")]
            if let Some(origin) = origin {
                return Ok(pixels.with_origin(origin));
            }
            Ok(pixels)
        })
    }

    /// Decode to tightly packed RGBA8.
    pub fn decode_rgba(self) -> Result<(Vec<u8>, u32, u32)> {
        self.control.run(1, || self.decoder()?.decode_rgba_raw())
    }

    /// Decode to tightly packed RGB8, discarding alpha.
    pub fn decode_rgb(self) -> Result<(Vec<u8>, u32, u32)> {
        self.control.run(1, || self.decoder()?.decode_rgb_raw())
    }

    /// Decode RGBA8 into a caller-owned buffer using libwebp's simple API.
    pub fn decode_rgba_into(self, output: &mut [u8]) -> Result<(u32, u32)> {
        self.decode_into(output, PixelLayout::Rgba)
    }

    /// Decode RGB8 into a caller-owned buffer using libwebp's simple API.
    pub fn decode_rgb_into(self, output: &mut [u8]) -> Result<(u32, u32)> {
        self.decode_into(output, PixelLayout::Rgb)
    }

    fn decode_into(self, output: &mut [u8], layout: PixelLayout) -> Result<(u32, u32)> {
        self.control.run(1, || {
            let decoder = self.decoder()?;
            let stride = self
                .stride_pixels
                .unwrap_or(decoder.info().width)
                .checked_mul(layout.bytes_per_pixel() as u32)
                .ok_or_else(|| at!(Error::InvalidInput("destination stride overflows".into())))?;
            match layout {
                PixelLayout::Rgba => decoder.decode_rgba_into(output, stride),
                PixelLayout::Rgb => decoder.decode_rgb_into(output, stride),
                _ => unreachable!(),
            }
        })
    }

    /// Decode into the legacy YUV420 plane representation.
    pub fn decode_yuv420(self) -> Result<YuvPlanes> {
        self.control.run(1, || self.decoder()?.decode_yuv())
    }

    /// Decode to native YCbCr 4:2:0 planes.
    pub fn decode_planar(self) -> Result<PlanarBuf> {
        self.control.run(1, || {
            let decoder = self.decoder()?;
            let icc = self.icc_profile()?;
            let orientation = decoder.info().orientation.unwrap_or_default();
            let planes = decoder
                .decode_yuv()?
                .into_planar_buf()?
                .with_orientation(orientation);
            if let Some(icc) = icc {
                return Ok(planes.with_origin(zenpixels::ColorOrigin::from_icc(icc.into())));
            }
            Ok(planes)
        })
    }
}
