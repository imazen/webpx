use alloc::{boxed::Box, vec::Vec};
use zenpixels::{PixelView, PlanarView};

use super::Control;
use crate::{
    Encoder, EncoderConfig, Error, ImageMetadata, Limits, PixelLayout, Preset, Pulse, Result, Stop,
    at,
};

macro_rules! config_setters {
    ($(#[$doc:meta] $name:ident($value:ty) => $native:ident),+ $(,)?) => {
        $(
            #[$doc]
            #[must_use]
            pub fn $name(mut self, value: $value) -> Self {
                self.inner = self.inner.$native(value);
                self
            }
        )+
    };
}

macro_rules! common_config {
    ($config:ident, $default:ident) => {
        impl Default for $config {
            fn default() -> Self {
                Self { inner: EncoderConfig::$default(), limits: Limits::default() }
            }
        }

        impl $config {
            /// Create a configuration using libwebp-backed defaults.
            #[must_use]
            pub fn new() -> Self {
                Self::default()
            }

            config_setters!(
                /// Set quality on the 0–100 scale.
                with_quality(f32) => quality,
                /// Set libwebp's method (0–6).
                with_method(u8) => method,
                /// Set alpha quality on the 0–100 scale.
                with_alpha_quality(u8) => alpha_quality,
            );

            /// Set dimension, pixel count, metadata and encoded size limits.
            #[must_use]
            pub fn with_limits(mut self, limits: Limits) -> Self {
                self.limits = limits;
                self
            }

            /// Set the maximum width and height accepted by the request.
            #[must_use]
            pub fn with_max_dimensions(mut self, width: u32, height: u32) -> Self {
                self.limits = self.limits.max_dimensions(width, height);
                self
            }
        }
    };
}

/// libwebp lossy encode settings for a native encode request.
#[derive(Clone, Debug)]
pub struct LossyConfig {
    inner: EncoderConfig,
    limits: Limits,
}

common_config!(LossyConfig, new);

impl LossyConfig {
    /// Initialize lossy settings for a content preset.
    #[must_use]
    pub fn with_preset(preset: Preset, quality: f32) -> Self {
        Self {
            inner: EncoderConfig::with_preset(preset, quality),
            ..Self::default()
        }
    }

    config_setters!(
        /// Change the content preset.
        with_preset_value(Preset) => preset,
        /// Enable libwebp's SharpYUV conversion.
        with_sharp_yuv(bool) => sharp_yuv,
        /// Set the spatial noise shaping strength (0–100).
        with_sns_strength(u8) => sns_strength,
        /// Set the loop filter strength (0–100).
        with_filter_strength(u8) => filter_strength,
        /// Set the loop filter sharpness (0–7).
        with_filter_sharpness(u8) => filter_sharpness,
        /// Set the number of segments (1–4).
        with_segments(u8) => segments,
        /// Set the VP8 partition limit (0–100).
        with_partition_limit(u8) => partition_limit,
        /// Set the target size for libwebp's rate control.
        with_target_size(u32) => target_size,
        /// Set the quality target for libwebp's rate control.
        with_target_psnr(f32) => target_psnr,
    );
}

/// libwebp lossless encode settings for a native encode request.
#[derive(Clone, Debug)]
pub struct LosslessConfig {
    inner: EncoderConfig,
    limits: Limits,
}

common_config!(LosslessConfig, new_lossless);

impl LosslessConfig {
    config_setters!(
        /// Preserve RGB samples beneath fully transparent alpha.
        with_exact(bool) => exact,
        /// Set near-lossless preprocessing strength (100 disables it).
        with_near_lossless(u8) => near_lossless,
    );
}

enum Source<'a> {
    Bytes(&'a [u8], PixelLayout, u32, u32),
    Pixels(PixelView<'a>),
    Planes(Box<PlanarView<'a>>),
}

/// An encode operation borrowing settings, pixels and optional metadata.
pub struct EncodeRequest<'a> {
    config: &'a EncoderConfig,
    limits: Limits,
    source: Source<'a>,
    stride: Option<usize>,
    metadata: ImageMetadata<'a>,
    control: Control<'a>,
}

impl<'a> EncodeRequest<'a> {
    fn with_source(config: &'a EncoderConfig, limits: Limits, source: Source<'a>) -> Self {
        Self {
            config,
            limits,
            source,
            stride: None,
            metadata: ImageMetadata::new(),
            control: Control::default(),
        }
    }

    /// Encode packed bytes with a webpx configuration.
    #[must_use]
    pub fn new(
        config: &'a EncoderConfig,
        pixels: &'a [u8],
        layout: PixelLayout,
        width: u32,
        height: u32,
    ) -> Self {
        Self::with_source(
            config,
            Limits::default(),
            Source::Bytes(pixels, layout, width, height),
        )
    }

    /// Encode packed bytes with lossy settings.
    #[must_use]
    pub fn lossy(
        config: &'a LossyConfig,
        pixels: &'a [u8],
        layout: PixelLayout,
        width: u32,
        height: u32,
    ) -> Self {
        Self::with_source(
            &config.inner,
            config.limits,
            Source::Bytes(pixels, layout, width, height),
        )
    }

    /// Encode packed bytes with lossless settings.
    #[must_use]
    pub fn lossless(
        config: &'a LosslessConfig,
        pixels: &'a [u8],
        layout: PixelLayout,
        width: u32,
        height: u32,
    ) -> Self {
        Self::with_source(
            &config.inner,
            config.limits,
            Source::Bytes(pixels, layout, width, height),
        )
    }

    /// Encode RGB8, RGBA8, BGR8 or BGRA8 from a typed view.
    ///
    /// Borrows single-band input. Multi-band input is packed once.
    #[must_use]
    pub fn new_view(config: &'a EncoderConfig, pixels: PixelView<'a>) -> Self {
        Self::with_source(config, Limits::default(), Source::Pixels(pixels))
    }

    /// Encode a typed view with lossy settings.
    #[must_use]
    pub fn lossy_view(config: &'a LossyConfig, pixels: PixelView<'a>) -> Self {
        Self::with_source(&config.inner, config.limits, Source::Pixels(pixels))
    }

    /// Encode a typed view with lossless settings.
    #[must_use]
    pub fn lossless_view(config: &'a LosslessConfig, pixels: PixelView<'a>) -> Self {
        Self::with_source(&config.inner, config.limits, Source::Pixels(pixels))
    }

    /// Encode native lossy YCbCr 4:2:0, with optional straight alpha.
    ///
    /// Planes must use U8 and compatible WebP sampling. Tight planes are
    /// borrowed. Strided or banded planes are packed to libwebp's common
    /// chroma stride without sample conversion.
    #[must_use]
    pub fn lossy_planar(config: &'a LossyConfig, planes: PlanarView<'a>) -> Self {
        Self::with_source(
            &config.inner,
            config.limits,
            Source::Planes(Box::new(planes)),
        )
    }

    /// Override the resource limits for this request.
    #[must_use]
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Set the raw input row stride in pixels.
    #[must_use]
    pub fn with_stride(self, stride_pixels: usize) -> Self {
        if let Source::Bytes(_, layout, _, _) = self.source {
            self.with_byte_stride(stride_pixels.saturating_mul(layout.bytes_per_pixel()))
        } else {
            self
        }
    }

    /// Set the raw input row stride in bytes.
    #[must_use]
    pub fn with_byte_stride(mut self, stride_bytes: usize) -> Self {
        if matches!(self.source, Source::Bytes(..)) {
            self.stride = Some(stride_bytes);
        }
        self
    }

    /// Check cancellation at libwebp's progress callbacks.
    #[must_use]
    pub fn with_stop(mut self, stop: &'a dyn Stop) -> Self {
        self.control.stop = Some(stop);
        self
    }

    /// Report one unit at completion and also use the pulse for cancellation.
    #[must_use]
    pub fn with_pulse(mut self, pulse: &'a dyn Pulse) -> Self {
        self.control.pulse = Some(pulse);
        self
    }

    /// Attach or replace each supplied metadata chunk.
    #[must_use]
    pub fn with_metadata(mut self, metadata: ImageMetadata<'a>) -> Self {
        if metadata.icc_profile.is_some() {
            self.metadata.icc_profile = metadata.icc_profile;
        }
        if metadata.exif.is_some() {
            self.metadata.exif = metadata.exif;
        }
        if metadata.xmp.is_some() {
            self.metadata.xmp = metadata.xmp;
        }
        self
    }

    /// Attach or replace the ICC profile.
    #[must_use]
    pub fn with_icc_profile(self, data: &'a [u8]) -> Self {
        self.with_metadata(ImageMetadata::new().with_icc_profile(data))
    }

    /// Attach or replace EXIF metadata.
    #[must_use]
    pub fn with_exif(self, data: &'a [u8]) -> Self {
        self.with_metadata(ImageMetadata::new().with_exif(data))
    }

    /// Attach or replace XMP metadata.
    #[must_use]
    pub fn with_xmp(self, data: &'a [u8]) -> Self {
        self.with_metadata(ImageMetadata::new().with_xmp(data))
    }

    fn check_dimensions(&self, width: u32, height: u32) -> Result<()> {
        crate::encode::validate_dimensions(width, height)?;
        self.limits
            .check_still_image(width, height)
            .map_err(|e| at!(Error::LimitExceeded(e)))
    }

    fn check_orientation(&self, orientation: crate::Orientation) -> Result<()> {
        if orientation.is_identity() {
            return Ok(());
        }
        #[cfg(feature = "icc")]
        {
            let exif = self.metadata.exif.or(self.config.exif_data.as_deref());
            if exif.and_then(crate::exif_orientation::parse) == Some(orientation) {
                return Ok(());
            }
        }
        Err(at!(Error::InvalidInput(
            "oriented pixels require EXIF with the matching orientation".into()
        )))
    }

    /// Encode to a WebP bitstream.
    pub fn encode(self) -> Result<Vec<u8>> {
        self.control.run(1, || {
            let (width, height) = match &self.source {
                Source::Bytes(_, _, w, h) => (*w, *h),
                Source::Pixels(pixels) => (pixels.width(), pixels.height()),
                Source::Planes(planes) => planes.size(),
            };
            self.check_dimensions(width, height)?;
            let mut metadata = self.metadata;
            let bytes;
            let plane_bytes;
            let encoder = match &self.source {
                Source::Bytes(data, layout, _, _) => {
                    let stride = self
                        .stride
                        .unwrap_or(width as usize * layout.bytes_per_pixel());
                    Encoder::from_packed(data, *layout, width, height, stride)?
                }
                Source::Pixels(pixels) => {
                    self.check_orientation(pixels.orientation())?;
                    let format = pixels.format();
                    let layout = PixelLayout::from_format(format)?;
                    if let zenpixels::ColorSpace::Icc { profile, .. } = format.color() {
                        if metadata
                            .icc_profile
                            .is_some_and(|icc| icc != profile.as_ref())
                        {
                            return Err(at!(Error::InvalidInput(
                                "ICC override differs from the pixel view's profile".into()
                            )));
                        }
                        metadata.icc_profile = Some(profile);
                    }
                    let stride;
                    (bytes, stride) = crate::types::packed_bytes(pixels)?;
                    Encoder::from_packed(&bytes, layout, width, height, stride)?
                }
                Source::Planes(planes) => {
                    self.check_orientation(planes.orientation())?;
                    if let Some(origin) = planes.origin()
                        && origin.icc().map(|icc| icc.as_ref()) != metadata.icc_profile
                    {
                        return Err(at!(Error::InvalidInput(
                            "pass the planar source profile explicitly when encoding ICC-tagged planes".into()
                        )));
                    }
                    plane_bytes = crate::types::webp_planes(planes)?;
                    let [y, u, v, a] = &plane_bytes;
                    let uv_stride = width.div_ceil(2) as usize;
                    Encoder::new_yuv(crate::YuvPlanesRef {
                        y, y_stride: width as usize, u, u_stride: uv_stride, v, v_stride: uv_stride,
                        a: (!a.is_empty()).then_some(a.as_ref()), a_stride: width as usize,
                        width, height,
                    })
                }
            };
            let config = self.config.clone();
            #[cfg(feature = "icc")]
            let webp = {
                let mut config = config;
                let defaults = [
                    config.icc_profile.take(),
                    config.exif_data.take(),
                    config.xmp_data.take(),
                ];
                let metadata = ImageMetadata {
                    icc_profile: metadata.icc_profile.or(defaults[0].as_deref()),
                    exif: metadata.exif.or(defaults[1].as_deref()),
                    xmp: metadata.xmp.or(defaults[2].as_deref()),
                };
                for data in [metadata.icc_profile, metadata.exif, metadata.xmp]
                    .into_iter()
                    .flatten()
                {
                    self.limits
                        .check_metadata_bytes(u32::try_from(data.len()).unwrap_or(u32::MAX))
                        .map_err(|e| at!(Error::LimitExceeded(e)))?;
                }
                let webp = encoder.config(config).encode(&self.control)?;
                if metadata != ImageMetadata::new() {
                    crate::metadata::embed(&webp, &metadata)?
                } else {
                    webp
                }
            };
            #[cfg(not(feature = "icc"))]
            let webp = {
                if metadata != ImageMetadata::new() {
                    return Err(at!(Error::InvalidConfig(
                        "metadata requires the icc feature".into()
                    )));
                }
                encoder.config(config).encode(&self.control)?
            };
            self.limits
                .check_output_size(webp.len() as u64)
                .map_err(|e| at!(Error::LimitExceeded(e)))?;
            Ok(webp)
        })
    }

    /// Append a complete bitstream to an existing buffer.
    pub fn encode_into(self, output: &mut Vec<u8>) -> Result<()> {
        let webp = self.encode()?;
        output
            .try_reserve(webp.len())
            .map_err(|_| at!(Error::OutOfMemory))?;
        output.extend_from_slice(&webp);
        Ok(())
    }

    /// Write the complete bitstream to a writer.
    #[cfg(feature = "std")]
    pub fn encode_to(self, mut writer: impl std::io::Write) -> Result<()> {
        writer
            .write_all(&self.encode()?)
            .map_err(|e| at!(Error::IoError(e.to_string())))
    }
}
