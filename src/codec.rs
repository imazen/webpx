//! `zencodec` trait implementations for `webpx`.
//!
//! Mirrors `zenwebp::zencodec`'s public types so downstream code that
//! consumes the trait surface compiles unchanged when swapping crates:
//!
//! ```rust,ignore
//! // With webpx:
//! use webpx::zencodec::WebpEncoderConfig;
//! // Or with zenwebp:
//! use zenwebp::zencodec::WebpEncoderConfig;
//!
//! use zencodec::encode::EncoderConfig;
//! let cfg = WebpEncoderConfig::lossy().with_calibrated_quality(85.0);
//! ```
//!
//! All four executor traits — `Encoder`, `Decode`,
//! `AnimationFrameEncoder`, `AnimationFrameDecoder`, `StreamingDecode`
//! — are wired through `zencodec`. Animation and streaming require the
//! matching webpx Cargo features (`animation`, `streaming`); when
//! disabled, the corresponding wrapper types stub out and surface
//! `Error::Unsupported` from their constructors.

use alloc::borrow::Cow;
use alloc::format;
use alloc::sync::Arc;
use alloc::vec::Vec;

use whereat::{At, ResultAtExt, at};
use zencodec::decode::{DecodeOutput, DecodeRowSink, OutputInfo};
use zencodec::encode::EncodeOutput;
use zencodec::{
    CodecError, ImageFormat, ImageInfo, ImageSequence, Metadata, Orientation, OrientationHint,
    ResourceLimits, UnsupportedOperation,
};
use zenpixels::{PixelBuf, PixelFormat, PixelView};

use crate::error::Error;
use crate::{ColorMode, DecoderConfig, EncoderConfig, Limits};

// ── Encoder side ───────────────────────────────────────────────────────────

/// WebP encoder configuration implementing
/// [`zencodec::encode::EncoderConfig`].
#[derive(Clone, Debug)]
pub struct WebpEncoderConfig {
    inner: EncoderConfig,
    lossless_flag: bool,
    trait_quality: Option<f32>,
    trait_effort: Option<i32>,
    alpha_quality_override: Option<f32>,
}

impl WebpEncoderConfig {
    /// Lossy encoder config with library defaults.
    #[must_use]
    pub fn lossy() -> Self {
        Self {
            inner: EncoderConfig::new(),
            lossless_flag: false,
            trait_quality: None,
            trait_effort: None,
            alpha_quality_override: None,
        }
    }

    /// Lossless encoder config with library defaults.
    #[must_use]
    pub fn lossless() -> Self {
        Self {
            inner: EncoderConfig::new().lossless(true),
            lossless_flag: true,
            trait_quality: None,
            trait_effort: None,
            alpha_quality_override: None,
        }
    }

    /// Construct from a content-aware preset and quality (0.0–100.0).
    /// Matches `zenwebp::zencodec::WebpEncoderConfig::with_preset`.
    #[must_use]
    pub fn with_preset(preset: crate::Preset, quality: f32) -> Self {
        Self {
            inner: EncoderConfig::with_preset(preset, quality),
            lossless_flag: false,
            trait_quality: None,
            trait_effort: None,
            alpha_quality_override: None,
        }
    }

    /// Construct from a webpx [`crate::EncoderConfig`] directly.
    #[must_use]
    pub fn from_native(inner: EncoderConfig) -> Self {
        let lossless_flag = inner.is_lossless();
        Self {
            inner,
            lossless_flag,
            trait_quality: None,
            trait_effort: None,
            alpha_quality_override: None,
        }
    }

    /// Borrow the underlying webpx [`crate::EncoderConfig`].
    #[must_use]
    pub fn inner(&self) -> &EncoderConfig {
        &self.inner
    }

    /// Mutably borrow the underlying webpx [`crate::EncoderConfig`].
    #[must_use]
    pub fn inner_mut(&mut self) -> &mut EncoderConfig {
        &mut self.inner
    }

    /// Native webpx quality (0.0–100.0).
    #[must_use]
    pub fn with_quality(mut self, quality: f32) -> Self {
        self.inner = self.inner.clone().quality(quality);
        self
    }

    /// Native webpx encoding method (0–6).
    #[must_use]
    pub fn with_method(mut self, method: u8) -> Self {
        self.inner = self.inner.clone().method(method);
        self
    }

    /// Generic effort on the shared 0–10 scale (mapped to WebP method 0–6).
    /// Matches `zenwebp::zencodec::WebpEncoderConfig::with_effort`.
    #[must_use]
    pub fn with_effort(mut self, effort: i32) -> Self {
        let clamped = effort.clamp(0, 10);
        self.trait_effort = Some(clamped);
        self.inner = self.inner.clone().method(effort_to_method(clamped));
        self
    }

    /// Generic effort on the 0–10 unsigned scale (mapped to WebP method 0–6).
    /// Matches `zenwebp::zencodec::WebpEncoderConfig::with_effort_u32`.
    #[must_use]
    pub fn with_effort_u32(self, effort: u32) -> Self {
        let method = ((u64::from(effort) * 6) / 10).min(6) as u8;
        self.with_method(method)
    }

    /// The generic effort set via [`with_effort`](Self::with_effort) or the trait method.
    #[must_use]
    pub fn generic_effort(&self) -> Option<i32> {
        self.trait_effort
    }

    /// Content-aware preset (lossy only).
    #[must_use]
    pub fn with_preset_value(mut self, preset: crate::Preset) -> Self {
        self.inner = self.inner.clone().preset(preset);
        self
    }

    /// Alpha plane quality (0–100). No-op when the alpha plane is absent.
    #[must_use]
    pub fn with_alpha_quality_value(mut self, quality: u8) -> Self {
        self.inner = self.inner.clone().alpha_quality(quality);
        self
    }

    /// Preserve exact RGB values under fully transparent pixels (lossless only).
    #[must_use]
    pub fn with_exact(mut self, exact: bool) -> Self {
        self.inner = self.inner.clone().exact(exact);
        self
    }

    /// Set near-lossless preprocessing (lossless only, 0–100, 100 = off).
    #[must_use]
    pub fn with_near_lossless(mut self, value: u8) -> Self {
        self.inner = self.inner.clone().near_lossless(value);
        self
    }

    /// Enable libwebp's SharpYUV conversion on lossy encodes.
    #[must_use]
    pub fn with_sharp_yuv(mut self, enable: bool) -> Self {
        self.inner = self.inner.sharp_yuv(enable);
        self
    }

    /// Set spatial noise shaping (SNS) strength (lossy only, 0–100).
    #[must_use]
    pub fn with_sns_strength(mut self, strength: u8) -> Self {
        self.inner = self.inner.clone().sns_strength(strength);
        self
    }

    /// Set deblocking filter strength (lossy only, 0–100).
    #[must_use]
    pub fn with_filter_strength(mut self, strength: u8) -> Self {
        self.inner = self.inner.clone().filter_strength(strength);
        self
    }

    /// Set deblocking filter sharpness (lossy only, 0–7).
    #[must_use]
    pub fn with_filter_sharpness(mut self, sharpness: u8) -> Self {
        self.inner = self.inner.clone().filter_sharpness(sharpness);
        self
    }

    /// Set number of spatial segments (lossy only, 1–4).
    #[must_use]
    pub fn with_segments(mut self, segments: u8) -> Self {
        self.inner = self.inner.clone().segments(segments);
        self
    }

    /// Set target file size in bytes (lossy only, 0 = disabled).
    #[must_use]
    pub fn with_target_size(mut self, bytes: u32) -> Self {
        self.inner = self.inner.clone().target_size(bytes);
        self
    }

    /// Set target PSNR in dB (lossy only, 0.0 = disabled).
    #[must_use]
    pub fn with_target_psnr(mut self, psnr: f32) -> Self {
        self.inner = self.inner.clone().target_psnr(psnr);
        self
    }

    /// Switch between lossless (VP8L) and lossy (VP8) encoding, keeping the
    /// other settings.
    #[must_use]
    pub fn with_lossless_mode(mut self, lossless: bool) -> Self {
        self.lossless_flag = lossless;
        self.inner = self.inner.clone().lossless(lossless);
        self
    }

    /// Quality on the shared zencodec scale (0.0–100.0, clamped). For WebP
    /// this is the VP8 quality dial.
    #[must_use]
    pub fn with_calibrated_quality(mut self, quality: f32) -> Self {
        let clamped = quality.clamp(0.0, 100.0);
        self.trait_quality = Some(clamped);
        self.inner = self.inner.clone().quality(calibrated_webp_quality(clamped));
        self
    }

    /// The quality set by [`with_calibrated_quality`](Self::with_calibrated_quality).
    #[must_use]
    pub fn calibrated_quality(&self) -> Option<f32> {
        self.trait_quality
    }
}

static ENCODE_DESCRIPTORS: &[PixelFormat] = &[
    PixelFormat::RGBA8_SRGB,
    PixelFormat::BGRA8_SRGB,
    PixelFormat::RGB8_SRGB,
];

static ENCODE_CAPABILITIES: zencodec::encode::EncodeCapabilities =
    zencodec::encode::EncodeCapabilities::new()
        .with_icc(true)
        .with_exif(true)
        .with_xmp(true)
        .with_stop(true)
        .with_animation(cfg!(feature = "animation"))
        .with_lossy(true)
        .with_lossless(true)
        .with_native_alpha(true)
        .with_effort_range(0, 6)
        .with_quality_range(0.0, 100.0)
        .with_enforces_max_pixels(true);

fn calibrated_webp_quality(generic_q: f32) -> f32 {
    generic_q.clamp(0.0, 100.0)
}

/// Piecewise-linear lookup with clamping at the table bounds; `table` is sorted
/// ascending by metric. Shared by the Fidelity metric-target arms.
fn interp_quality(table: &[(f32, f32)], x: f32) -> f32 {
    if x <= table[0].0 {
        return table[0].1;
    }
    let last = table[table.len() - 1];
    if x >= last.0 {
        return last.1;
    }
    for w in table.windows(2) {
        if x <= w[1].0 {
            let t = (x - w[0].0) / (w[1].0 - w[0].0);
            return w[0].1 + t * (w[1].1 - w[0].1);
        }
    }
    last.1
}

fn effort_to_method(effort: i32) -> u8 {
    let e = effort.clamp(0, 10) as u32;
    ((e * 6) / 10).min(6) as u8
}

impl zencodec::encode::EncoderConfig for WebpEncoderConfig {
    type Error = At<CodecError>;
    type Job = WebpEncodeJob;

    fn format() -> ImageFormat {
        ImageFormat::WebP
    }

    fn supported_pixel_formats() -> &'static [PixelFormat] {
        ENCODE_DESCRIPTORS
    }

    fn capabilities() -> &'static zencodec::encode::EncodeCapabilities {
        &ENCODE_CAPABILITIES
    }

    fn with_generic_effort(mut self, effort: i32) -> Self {
        let clamped = effort.clamp(0, 10);
        self.trait_effort = Some(clamped);
        self.inner = self.inner.clone().method(effort_to_method(clamped));
        self
    }

    fn generic_effort(&self) -> Option<i32> {
        self.trait_effort
    }

    /// Honor a [`Fidelity`](zencodec::encode::Fidelity) target as natively as
    /// WebP allows.
    ///
    /// - `Lossless` → VP8L lossless.
    /// - `Lossy(CodecSpecificQuality(q))` → the VP8 quality dial.
    /// - `Lossy(ApproxSsim2(s))` → the WebP quality that *measured* SSIM2 `s`
    ///   (no native SSIM2 loop; reported as `codec_quality`).
    /// - `Lossy(ApproxButteraugli(d))` → the WebP quality that measured
    ///   butteraugli max-norm `d`.
    ///
    /// The two metric arms interpolate a measured inverse table (median over
    /// 600 images × 3 knobs × 15 q from the cvvdp-v15rc / multi-codec omni
    /// fleet sweep, 2026-06-23) instead of the old linear `100 − 12·d` guess.
    /// The sweep drove the **native** VP8 quality dial, and `webpx`'s
    /// `calibrated_webp_quality` is the identity, so `with_calibrated_quality`
    /// feeds the table value to libwebp's `quality` un-remapped — the same
    /// operating point the sweep measured (libwebp tracks the zenwebp encoder
    /// the table was swept on to ~0.3 % bytes at matched quality). See
    /// `zenwebp/benchmarks/codec_metric_to_q_2026-06-23.md`.
    ///
    /// The lossy arms switch to VP8 first (`with_lossless_mode(false)`) so the
    /// request is honored and `resolved_target_fidelity` reports it correctly
    /// even from a lossless-configured start.
    fn with_fidelity(self, fidelity: zencodec::encode::Fidelity) -> Self {
        use zencodec::encode::{Fidelity, LossyTarget};

        // Measured metric → VP8-quality inverse tables, sorted ascending by the
        // metric (provenance above). `BUTTER_MAX_TO_Q`: butteraugli max-norm
        // (lower better, quality descends); `SSIM2_TO_Q`: SSIM2 (higher better,
        // quality ascends).
        const BUTTER_MAX_TO_Q: &[(f32, f32)] = &[
            (2.41, 95.0),
            (2.57, 90.0),
            (2.86, 85.0),
            (2.93, 80.0),
            (3.39, 75.0),
            (3.51, 65.0),
            (3.72, 60.0),
            (3.80, 55.0),
            (4.00, 45.0),
            (4.90, 35.0),
            (5.57, 25.0),
            (6.55, 15.0),
            (7.47, 10.0),
            (9.07, 5.0),
        ];
        const SSIM2_TO_Q: &[(f32, f32)] = &[
            (53.1, 5.0),
            (58.3, 10.0),
            (62.6, 15.0),
            (69.0, 25.0),
            (71.1, 30.0),
            (73.2, 35.0),
            (76.6, 45.0),
            (78.8, 55.0),
            (79.7, 60.0),
            (80.5, 65.0),
            (82.1, 75.0),
            (84.0, 80.0),
            (85.3, 85.0),
            (86.8, 90.0),
            (87.8, 95.0),
        ];

        match fidelity {
            Fidelity::Lossless => self.with_lossless_mode(true),
            Fidelity::Lossy(LossyTarget::CodecSpecificQuality(q)) => {
                self.with_lossless_mode(false).with_calibrated_quality(q)
            }
            Fidelity::Lossy(LossyTarget::ApproxSsim2(s)) => {
                let q = interp_quality(SSIM2_TO_Q, s).clamp(0.0, 100.0);
                self.with_lossless_mode(false).with_calibrated_quality(q)
            }
            Fidelity::Lossy(LossyTarget::ApproxButteraugli(d)) => {
                let q = interp_quality(BUTTER_MAX_TO_Q, d).clamp(0.0, 100.0);
                self.with_lossless_mode(false).with_calibrated_quality(q)
            }
            // `Fidelity` / `LossyTarget` are `#[non_exhaustive]`.
            _ => self.with_lossless_mode(false),
        }
    }

    fn resolved_target_fidelity(&self) -> Option<zencodec::encode::Fidelity> {
        use zencodec::encode::Fidelity;
        if self.lossless_flag {
            Some(Fidelity::Lossless)
        } else {
            self.calibrated_quality().map(Fidelity::codec_quality)
        }
    }

    fn with_alpha_quality(mut self, quality: f32) -> Self {
        let aq = quality.clamp(0.0, 100.0);
        self.alpha_quality_override = Some(aq);
        self.inner = self.inner.clone().alpha_quality(aq as u8);
        self
    }

    fn alpha_quality(&self) -> Option<f32> {
        self.alpha_quality_override
    }

    fn job(self) -> WebpEncodeJob {
        WebpEncodeJob {
            config: self,
            stop: None,
            icc: None,
            exif: None,
            xmp: None,
            orientation: Orientation::Identity,
            limits: ResourceLimits::none(),
            loop_count: None,
            canvas_size: None,
        }
    }
}

/// Per-operation WebP encode job.
pub struct WebpEncodeJob {
    config: WebpEncoderConfig,
    stop: Option<zencodec::SharedPulse>,
    icc: Option<Arc<[u8]>>,
    exif: Option<Arc<[u8]>>,
    xmp: Option<Arc<[u8]>>,
    /// `Metadata::orientation`. WebP can carry it only as the EXIF
    /// Orientation tag, so `prepared_exif` writes it there.
    orientation: Orientation,
    limits: ResourceLimits,
    /// Animation loop count from `with_loop_count`; `None` is WebP's
    /// default of 0 (loop forever).
    loop_count: Option<u32>,
    /// Animation canvas from `with_canvas_size`; every frame must have this
    /// size. `None`: the first frame's size.
    canvas_size: Option<(u32, u32)>,
}

impl WebpEncodeJob {
    fn native_animation_frame_encoder(self) -> Result<WebpAnimationFrameEncoder, At<Error>> {
        #[cfg(not(feature = "animation"))]
        {
            Err(at!(Error::Unsupported(
                UnsupportedOperation::AnimationEncode
            )))
        }
        #[cfg(feature = "animation")]
        {
            // The trait contract gives us pixel data on push_frame, so
            // we can't construct the underlying encoder until the first
            // frame arrives — that's the only point we know the
            // canvas dimensions. Defer the AnimationEncoder::new call.
            //
            // The ANIM chunk stores the loop count in 16 bits; reject
            // what it can't hold rather than letting libwebp fail at
            // assembly after every frame was encoded.
            if let Some((w, h)) = self.canvas_size
                && (w == 0 || h == 0 || w > 16383 || h > 16383)
            {
                return Err(at!(Error::InvalidInput(format!(
                    "WebP canvas must be 1..=16383 pixels on each side, got {w}x{h}"
                ))));
            }
            let loop_count = self.loop_count.unwrap_or(0);
            if loop_count > u32::from(u16::MAX) {
                return Err(at!(Error::InvalidConfig(format!(
                    "WebP loop count must be at most {}, got {loop_count}",
                    u16::MAX
                ))));
            }
            let exif = self.prepared_exif()?;
            Ok(WebpAnimationFrameEncoder {
                inner: None,
                config: self.config.inner.clone(),
                stop: self.stop,
                icc: self.icc,
                exif,
                xmp: self.xmp,
                limits: Limits::from(self.limits),
                last_timestamp_ms: 0,
                canvas_dims: self.canvas_size,
                loop_count,
                timing: zencodec::animation::TimingQuantizer::new(1000, 0x00ff_ffff)
                    .expect("1 kHz clock with a 24-bit duration field is valid"),
            })
        }
    }

    /// The EXIF blob to embed: the caller's, with its Orientation tag set to
    /// `self.orientation` (`Metadata::orientation` is authoritative). A new
    /// blob is created when the image needs a tag and has no EXIF; the
    /// caller's bytes are kept unchanged when the tag already agrees.
    fn prepared_exif(&self) -> Result<Option<Arc<[u8]>>, At<Error>> {
        let original = self.exif.as_deref();
        let tagged = original.and_then(zencodec::helpers::parse_exif_orientation);
        if tagged == Some(self.orientation) || (self.orientation.is_identity() && tagged.is_none())
        {
            return Ok(self.exif.clone());
        }
        // Rewrites the tag in place when it can (byte-identical otherwise),
        // else re-serializes the blob with the tag added.
        match zenmeta::exif::upsert_orientation(original, self.orientation) {
            Ok(Some(bytes)) => Ok(Some(Arc::from(bytes.as_ref()))),
            Ok(None) => Ok(None),
            Err(_) => Err(at!(Error::InvalidInput(
                "EXIF blob is not valid TIFF, so its orientation tag can't be set".into()
            ))),
        }
    }
}

impl zencodec::encode::EncodeJob for WebpEncodeJob {
    type Error = At<CodecError>;
    type Enc = WebpEncoder;
    /// libwebp encodes whole frames, so there is no native row encoder;
    /// `buffered_row_encoder` collects rows and encodes at `finish`.
    type RowEnc = zencodec::encode::Unsupported<At<CodecError>>;
    type AnimationFrameEnc = WebpAnimationFrameEncoder;

    fn with_pulse(mut self, stop: zencodec::SharedPulse) -> Self {
        self.stop = Some(stop);
        self
    }

    fn with_unfiltered_metadata(mut self, meta: Metadata) -> Self {
        self.icc = meta.icc_profile;
        self.exif = meta.exif;
        self.xmp = meta.xmp;
        self.orientation = meta.orientation;
        self
    }

    fn with_limits(mut self, limits: ResourceLimits) -> Self {
        self.limits = limits;
        self
    }

    fn with_loop_count(mut self, count: Option<u32>) -> Self {
        self.loop_count = count;
        self
    }

    fn with_canvas_size(mut self, width: u32, height: u32) -> Self {
        self.canvas_size = Some((width, height));
        self
    }

    fn encoder(self) -> Result<WebpEncoder, At<CodecError>> {
        (move || -> Result<WebpEncoder, At<Error>> {
            let exif = self.prepared_exif()?;
            Ok(WebpEncoder {
                config: self.config.inner.clone(),
                stop: self.stop,
                icc: self.icc,
                exif,
                xmp: self.xmp,
                limits: Limits::from(self.limits),
            })
        })()
        .map_err(CodecError::of)
    }

    fn row_encoder(
        self,
        _declaration: &zencodec::encode::EncodeDeclaration,
    ) -> Result<Self::RowEnc, At<CodecError>> {
        Err(CodecError::of(at!(Error::Unsupported(
            UnsupportedOperation::RowLevelEncode
        ))))
    }

    fn animation_frame_encoder(self) -> Result<WebpAnimationFrameEncoder, At<CodecError>> {
        self.native_animation_frame_encoder()
            .map_err(CodecError::of)
    }
}

/// WebP single-image encoder.
pub struct WebpEncoder {
    config: EncoderConfig,
    stop: Option<zencodec::SharedPulse>,
    icc: Option<Arc<[u8]>>,
    exif: Option<Arc<[u8]>>,
    xmp: Option<Arc<[u8]>>,
    limits: Limits,
}

#[allow(clippy::type_complexity)] // Single internal helper; named struct would add boilerplate without clarity.
fn pixels_to_webp_input<'a>(
    pixels: &PixelView<'a>,
) -> Result<(Cow<'a, [u8]>, ColorMode, u32, u32, u32), At<Error>> {
    let format = pixels.format();
    let mode = if *format == PixelFormat::RGBA8_SRGB {
        ColorMode::Rgba
    } else if *format == PixelFormat::BGRA8_SRGB {
        ColorMode::Bgra
    } else if *format == PixelFormat::RGB8_SRGB {
        ColorMode::Rgb
    } else {
        return Err(at!(Error::InvalidInput(format!(
            "unsupported pixel format for WebP encode: {format:?}"
        ))));
    };
    let (w, h) = (pixels.width(), pixels.height());
    // A single strided band borrows; a multi-band view is packed once.
    let (bytes, stride) = match pixels.as_strided() {
        Some((bytes, stride)) => (Cow::Borrowed(bytes), stride),
        None => {
            let bytes = pixels
                .to_contiguous_bytes()
                .map_err_at(|e| Error::InvalidInput(format!("{e:?}")))?;
            (bytes, (w as usize).saturating_mul(format.bytes_per_pixel()))
        }
    };
    let stride = u32::try_from(stride)
        .map_err(|_| at!(Error::InvalidInput("row stride exceeds u32".into())))?;
    Ok((bytes, mode, w, h, stride))
}

fn apply_metadata(
    webp: Vec<u8>,
    icc: Option<&[u8]>,
    exif: Option<&[u8]>,
    xmp: Option<&[u8]>,
) -> Result<Vec<u8>, At<Error>> {
    let metadata = crate::ImageMetadata {
        icc_profile: icc,
        exif,
        xmp,
    };
    if metadata == crate::ImageMetadata::new() {
        return Ok(webp);
    }
    crate::metadata::embed(&webp, &metadata)
}

/// Bridges `zencodec::SharedPulse` into `enough::Stop`.
struct StopBridge<'a>(Option<&'a zencodec::SharedPulse>);

impl enough::Stop for StopBridge<'_> {
    fn check(&self) -> Result<(), enough::StopReason> {
        match self.0 {
            Some(t) => enough::Stop::check(t),
            None => Ok(()),
        }
    }
    fn should_stop(&self) -> bool {
        self.0.is_some_and(enough::Stop::should_stop)
    }
}

impl zencodec::encode::Encoder for WebpEncoder {
    type Error = At<CodecError>;

    fn reject(op: UnsupportedOperation) -> At<CodecError> {
        CodecError::of(at!(Error::Unsupported(op)))
    }

    fn encode(self, pixels: PixelView<'_>) -> Result<EncodeOutput, At<CodecError>> {
        (move || -> Result<EncodeOutput, At<Error>> {
            let (buf, mode, w, h, stride_bytes) = pixels_to_webp_input(&pixels)?;
            self.limits
                .check_dimensions(w, h)
                .map_err(|e| at!(Error::LimitExceeded(e)))?;

            let stop = StopBridge(self.stop.as_ref());
            let webp = match mode {
                ColorMode::Rgba => crate::Encoder::new_rgba_stride(&buf, w, h, stride_bytes)
                    .config(self.config.clone())
                    .encode(&stop)?,
                ColorMode::Bgra => crate::Encoder::new_bgra_stride(&buf, w, h, stride_bytes)
                    .config(self.config.clone())
                    .encode(&stop)?,
                ColorMode::Rgb => crate::Encoder::new_rgb_stride(&buf, w, h, stride_bytes)
                    .config(self.config.clone())
                    .encode(&stop)?,
                _ => unreachable!(),
            };

            let webp = apply_metadata(
                webp,
                self.icc.as_deref(),
                self.exif.as_deref(),
                self.xmp.as_deref(),
            )?;

            self.limits
                .check_output_size(webp.len() as u64)
                .map_err(|e| at!(Error::LimitExceeded(e)))?;

            Ok(EncodeOutput::new(webp, ImageFormat::WebP))
        })()
        .map_err(CodecError::of)
    }
}

/// WebP animation-frame encoder implementing
/// [`zencodec::encode::AnimationFrameEncoder`].
///
/// The underlying [`crate::AnimationEncoder`] requires canvas
/// dimensions at construction, but `zencodec`'s trait gives us pixels
/// only at `push_frame` time. We defer the underlying encoder's
/// construction until the first frame arrives so we can read its
/// dimensions; subsequent frames must match.
#[cfg(feature = "animation")]
pub struct WebpAnimationFrameEncoder {
    inner: Option<crate::AnimationEncoder>,
    config: EncoderConfig,
    /// The job's pulse, checked for cancellation before each frame and at
    /// `finish` (libwebp's animation encoder takes no stop hook).
    stop: Option<zencodec::SharedPulse>,
    /// Rounds frame durations to WebP's whole milliseconds (24 bits).
    timing: zencodec::animation::TimingQuantizer,
    icc: Option<Arc<[u8]>>,
    exif: Option<Arc<[u8]>>,
    xmp: Option<Arc<[u8]>>,
    limits: Limits,
    /// Cumulative timestamp of frames added so far. webpx's animation
    /// API takes per-frame timestamps; we track them ourselves so the
    /// trait's `duration_ms` parameter maps cleanly. Wraps: libwebp only
    /// looks at the `uint32` difference between successive timestamps.
    last_timestamp_ms: u32,
    /// Canvas dimensions: from `with_canvas_size`, else captured from the
    /// first frame. Every frame must match — libwebp's animation encoder
    /// is fixed-canvas, so a mismatch would corrupt output or fail inside
    /// libwebp. Reject up front instead.
    canvas_dims: Option<(u32, u32)>,
    /// Loop count for the ANIM chunk (0 = forever), validated to fit 16 bits.
    loop_count: u32,
}

// `inner: Option<crate::AnimationEncoder>` carries `crate::AnimationEncoder`
// which has its own `Drop` impl that calls `WebPAnimEncoderDelete`. So
// when `WebpAnimationFrameEncoder` is dropped without `finish()` being
// called (panic, premature drop, error before finish), the inner
// encoder's Drop fires automatically and frees libwebp's resources.
// No explicit `impl Drop` for `WebpAnimationFrameEncoder` is required —
// the field-level Drop already does the right thing.

#[cfg(feature = "animation")]
impl zencodec::encode::AnimationFrameEncoder for WebpAnimationFrameEncoder {
    type Error = At<CodecError>;

    fn reject(op: UnsupportedOperation) -> At<CodecError> {
        CodecError::of(at!(Error::Unsupported(op)))
    }

    fn push_frame(
        &mut self,
        pixels: PixelView<'_>,
        duration: zencodec::animation::FrameDuration,
        pulse: Option<&dyn zencodec::Pulse>,
    ) -> Result<zencodec::animation::FrameDuration, At<CodecError>> {
        // WebP stores whole milliseconds, 24 bits per frame.
        let mut timing = self.timing.clone();
        let encoded = timing
            .quantize(duration)
            .map_err(|_| Self::reject(UnsupportedOperation::AnimationTiming))?;
        self.push_frame_exact(pixels, encoded, pulse)?;
        self.timing = timing;
        Ok(encoded)
    }

    fn push_frame_exact(
        &mut self,
        pixels: PixelView<'_>,
        duration: zencodec::animation::FrameDuration,
        pulse: Option<&dyn zencodec::Pulse>,
    ) -> Result<(), At<CodecError>> {
        let duration_ms = duration
            .ticks_at(1000)
            .ok()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|&ms| ms <= 0x00ff_ffff)
            .ok_or_else(|| Self::reject(UnsupportedOperation::AnimationTiming))?;
        (move || -> Result<(), At<Error>> {
            for stop in [
                self.stop.as_ref().map(|p| p as &dyn enough::Stop),
                pulse.map(|p| p as &dyn enough::Stop),
            ]
            .into_iter()
            .flatten()
            {
                stop.check().map_err(|r| at!(Error::Stopped(r)))?;
            }
            let (buf, mode, w, h, stride_bytes) = pixels_to_webp_input(&pixels)?;

            self.limits
                .check_dimensions(w, h)
                .map_err(|e| at!(Error::LimitExceeded(e)))?;

            // Every frame must match the canvas (from `with_canvas_size`,
            // else the first frame) — libwebp's animation encoder is
            // fixed-canvas.
            let (cw, ch) = *self.canvas_dims.get_or_insert((w, h));
            if (cw, ch) != (w, h) {
                return Err(at!(Error::InvalidInput(format!(
                    "animation frame dimensions {w}x{h} do not match the {cw}x{ch} canvas"
                ))));
            }
            // Construct the underlying AnimationEncoder on the first frame.
            if self.inner.is_none() {
                // `allow_mixed` lets libwebp encode each frame lossy or
                // lossless, whichever is smaller, so it is only safe for
                // lossy configs: a lossless config must give lossless frames.
                let allow_mixed = !self.config.is_lossless();
                let mut enc =
                    crate::AnimationEncoder::with_options(w, h, allow_mixed, self.loop_count)?;
                // The whole config, not just quality and lossless: method,
                // preset, alpha quality, sharp YUV and the rest apply to
                // animation frames as they do to stills.
                enc.set_config(self.config.clone());
                self.inner = Some(enc);
            }

            let enc = self.inner.as_mut().expect("just initialized");
            let timestamp_ms = self.last_timestamp_ms as i32;

            // The native `add_frame_*` family takes tightly-packed pixel
            // slices (stride = width * bpp). When the caller passes a
            // strided slice, copy into a contiguous buffer first. The
            // common case (stride == width * bpp) is zero-copy via
            // `Cow::Borrowed` from `pixels_to_webp_input`.
            let bpp = match mode {
                ColorMode::Rgba | ColorMode::Bgra => 4,
                ColorMode::Rgb | ColorMode::Bgr => 3,
                _ => unreachable!(),
            };
            let row_bytes = (w as usize).saturating_mul(bpp);
            let stride_bytes_usize = stride_bytes as usize;
            let contiguous: Cow<'_, [u8]> = if stride_bytes_usize == row_bytes {
                buf
            } else {
                // Strided source: copy into a tightly-packed buffer.
                let mut packed = alloc::vec![0u8; row_bytes * h as usize];
                for y in 0..h as usize {
                    let src = &buf[y * stride_bytes_usize..y * stride_bytes_usize + row_bytes];
                    packed[y * row_bytes..(y + 1) * row_bytes].copy_from_slice(src);
                }
                Cow::Owned(packed)
            };

            match mode {
                ColorMode::Rgba => enc.add_frame_rgba(&contiguous, timestamp_ms)?,
                ColorMode::Bgra => enc.add_frame_bgra(&contiguous, timestamp_ms)?,
                ColorMode::Rgb => enc.add_frame_rgb(&contiguous, timestamp_ms)?,
                ColorMode::Bgr => enc.add_frame_bgr(&contiguous, timestamp_ms)?,
                _ => unreachable!(),
            }

            // Wrapping, not saturating: libwebp's WebPAnimEncoderAdd takes the
            // `uint32` difference of successive timestamps ("integer wrap-around
            // is OK"), so a wrapped total still yields every frame's exact
            // duration, while a saturated one shortens the frames after it.
            self.last_timestamp_ms = self.last_timestamp_ms.wrapping_add(duration_ms);
            Ok(())
        })()
        .map_err(CodecError::of)
    }

    fn finish(
        mut self,
        pulse: Option<&dyn zencodec::Pulse>,
    ) -> Result<EncodeOutput, At<CodecError>> {
        (move || -> Result<EncodeOutput, At<Error>> {
            for stop in [
                self.stop.as_ref().map(|p| p as &dyn enough::Stop),
                pulse.map(|p| p as &dyn enough::Stop),
            ]
            .into_iter()
            .flatten()
            {
                stop.check().map_err(|r| at!(Error::Stopped(r)))?;
            }
            let enc = self.inner.take().ok_or_else(|| {
                at!(Error::InvalidConfig(
                    "AnimationFrameEncoder::finish called before any push_frame".into(),
                ))
            })?;
            let webp = enc.finish(self.last_timestamp_ms as i32)?;
            let webp = apply_metadata(
                webp,
                self.icc.as_deref(),
                self.exif.as_deref(),
                self.xmp.as_deref(),
            )?;
            self.limits
                .check_output_size(webp.len() as u64)
                .map_err(|e| at!(Error::LimitExceeded(e)))?;
            Ok(EncodeOutput::new(webp, ImageFormat::WebP))
        })()
        .map_err(CodecError::of)
    }
}

/// Stub when the `animation` feature is off.
#[cfg(not(feature = "animation"))]
pub struct WebpAnimationFrameEncoder {
    _marker: core::marker::PhantomData<()>,
}

#[cfg(not(feature = "animation"))]
impl zencodec::encode::AnimationFrameEncoder for WebpAnimationFrameEncoder {
    type Error = At<CodecError>;

    fn reject(op: UnsupportedOperation) -> At<CodecError> {
        CodecError::of(at!(Error::Unsupported(op)))
    }

    fn push_frame(
        &mut self,
        _pixels: PixelView<'_>,
        _duration: zencodec::animation::FrameDuration,
        _pulse: Option<&dyn zencodec::Pulse>,
    ) -> Result<zencodec::animation::FrameDuration, At<CodecError>> {
        Err(Self::reject(UnsupportedOperation::AnimationEncode))
    }

    fn finish(self, _pulse: Option<&dyn zencodec::Pulse>) -> Result<EncodeOutput, At<CodecError>> {
        Err(Self::reject(UnsupportedOperation::AnimationEncode))
    }
}

// ── Decoder side ───────────────────────────────────────────────────────────

/// WebP decoder configuration.
#[derive(Clone, Debug, Default)]
pub struct WebpDecoderConfig {
    inner: DecoderConfig,
}

impl WebpDecoderConfig {
    /// Decoder config with library defaults.
    #[must_use]
    pub fn new() -> Self {
        Self {
            inner: DecoderConfig::new(),
        }
    }

    /// Construct from a webpx [`crate::DecoderConfig`] directly.
    #[must_use]
    pub fn from_native(inner: DecoderConfig) -> Self {
        Self { inner }
    }

    /// Access the underlying [`crate::DecoderConfig`].
    #[must_use]
    pub fn inner(&self) -> &DecoderConfig {
        &self.inner
    }

    /// Mutably access the underlying [`crate::DecoderConfig`].
    #[must_use]
    pub fn inner_mut(&mut self) -> &mut DecoderConfig {
        &mut self.inner
    }

    /// Select the lossy chroma upsampler.
    #[must_use]
    pub fn with_upsampling(mut self, method: crate::UpsamplingMethod) -> Self {
        self.inner = self
            .inner
            .no_fancy_upsampling(method == crate::UpsamplingMethod::Simple);
        self
    }

    /// Set chroma dithering strength (0–100; 0 = off).
    #[must_use]
    pub fn with_dithering_strength(mut self, strength: u8) -> Self {
        self.inner = self.inner.with_dithering_strength(strength);
        self
    }

    /// Set resource limits on the inner decode config.
    /// Matches `zenwebp::zencodec::WebpDecoderConfig::with_limits`.
    #[must_use]
    pub fn with_limits(mut self, limits: ResourceLimits) -> Self {
        self.inner = self.inner.limits(Limits::from(limits));
        self
    }

    /// Convenience: probe image header without decoding pixels.
    /// Matches `zenwebp::zencodec::WebpDecoderConfig::probe_header`.
    pub fn probe_header(&self, data: &[u8]) -> Result<ImageInfo, At<CodecError>> {
        use zencodec::decode::DecodeJob;
        <Self as zencodec::decode::DecoderConfig>::job(self.clone()).probe(data)
    }

    /// Convenience: decode image with this config.
    /// Matches `zenwebp::zencodec::WebpDecoderConfig::decode`.
    pub fn decode(&self, data: &[u8]) -> Result<DecodeOutput, At<CodecError>> {
        use zencodec::decode::{Decode, DecodeJob};
        <Self as zencodec::decode::DecoderConfig>::job(self.clone())
            .decoder(Cow::Borrowed(data), &[])
            .at()?
            .decode()
    }
}

static DECODE_FORMATS: &[ImageFormat] = &[ImageFormat::WebP];

static DECODE_DESCRIPTORS: &[PixelFormat] = &[
    PixelFormat::RGBA8_SRGB,
    PixelFormat::BGRA8_SRGB,
    PixelFormat::RGB8_SRGB,
];

static DECODE_CAPABILITIES: zencodec::decode::DecodeCapabilities =
    zencodec::decode::DecodeCapabilities::new()
        .with_icc(true)
        .with_exif(true)
        .with_xmp(true)
        .with_stop(true)
        .with_animation(cfg!(feature = "animation"))
        .with_streaming(cfg!(feature = "streaming"))
        .with_enforces_max_pixels(true);

impl zencodec::decode::DecoderConfig for WebpDecoderConfig {
    type Error = At<CodecError>;
    type Job<'a> = WebpDecodeJob;

    fn formats() -> &'static [ImageFormat] {
        DECODE_FORMATS
    }

    fn supported_pixel_formats() -> &'static [PixelFormat] {
        DECODE_DESCRIPTORS
    }

    fn capabilities() -> &'static zencodec::decode::DecodeCapabilities {
        &DECODE_CAPABILITIES
    }

    fn job<'a>(mut self) -> Self::Job<'a> {
        // A native config's `apply_orientation` is this layer's `Correct`
        // hint; the native flag is cleared so the transform is applied once.
        let orientation = if self.inner.apply_orientation {
            OrientationHint::Correct
        } else {
            OrientationHint::Preserve
        };
        self.inner.apply_orientation = false;
        WebpDecodeJob {
            config: self,
            stop: None,
            limits: None,
            orientation,
            start_frame_index: 0,
            preferred: Vec::new(),
        }
    }
}

/// Per-operation WebP decode job.
pub struct WebpDecodeJob {
    config: WebpDecoderConfig,
    stop: Option<zencodec::SharedPulse>,
    limits: Option<ResourceLimits>,
    /// How to handle the file's EXIF orientation. Under the default
    /// `Preserve`, pixels stay in stored order and `ImageInfo` reports the
    /// stored dimensions plus the EXIF orientation. Every other hint bakes
    /// the resolved transform into the pixels and reports the output
    /// dimensions with `Orientation::Identity`.
    orientation: OrientationHint,
    /// First animation frame `animation_frame_decoder` yields.
    start_frame_index: u32,
    /// Preferred output pixel formats for `output_info()` / fallback when
    /// `decoder()` receives an empty preference slice.
    preferred: Vec<PixelFormat>,
}

fn build_zencodec_image_info(info: crate::ImageInfo) -> ImageInfo {
    let mut out = ImageInfo::new(info.width, info.height, ImageFormat::WebP)
        .with_orientation(info.orientation.unwrap_or_default());
    if info.has_alpha {
        out = out.with_alpha(true);
    }
    if info.has_animation {
        out = out.with_sequence(ImageSequence::Animation {
            frame_count: Some(info.frame_count),
            loop_count: None,
            random_access: false,
        });
    }
    out
}

/// Attach the file's ICCP/EXIF/XMP chunks, as libwebp's demuxer returns them,
/// to `info`. The decode capabilities advertise all three.
fn attach_metadata(
    mut info: ImageInfo,
    data: &[u8],
    limits: &Limits,
) -> Result<ImageInfo, At<Error>> {
    if let Some(icc) = crate::get_icc_profile_with_limits(data, limits)? {
        info = info.with_icc_profile(icc);
    }
    if let Some(exif) = crate::get_exif_with_limits(data, limits)? {
        info = info.with_exif(exif);
    }
    if let Some(xmp) = crate::get_xmp_with_limits(data, limits)? {
        info = info.with_xmp(xmp);
    }
    Ok(info)
}

/// The first of the caller's preferred formats webpx can decode to.
fn pick_decode_descriptor(preferred: &[PixelFormat]) -> Option<PixelFormat> {
    preferred
        .iter()
        .find(|&p| {
            *p == PixelFormat::RGBA8_SRGB
                || *p == PixelFormat::BGRA8_SRGB
                || *p == PixelFormat::RGB8_SRGB
        })
        .cloned()
}

/// The format a still decodes to when the caller has no usable preference:
/// RGBA8 when the file has alpha, else RGB8 (as zenwebp does).
fn native_descriptor(has_alpha: bool) -> PixelFormat {
    if has_alpha {
        PixelFormat::RGBA8_SRGB
    } else {
        PixelFormat::RGB8_SRGB
    }
}

/// Hand a tightly packed `w`×`h` image to `sink` (split into strips the
/// sink accepts by `push_rows`).
fn write_to_sink(
    sink: &mut dyn DecodeRowSink,
    bytes: &[u8],
    w: u32,
    h: u32,
    format: &PixelFormat,
) -> Result<(), zencodec::decode::SinkError> {
    sink.begin(w, h, format.clone())?;
    let rows = PixelView::from_bytes(bytes, w, h, format)?;
    sink.push_rows(zencodec::decode::BatchMeta::final_rows(0), rows)?;
    sink.finish()
}

// ── Orientation ─────────────────────────────────────────────────────────────
//
// WebP carries orientation only as the EXIF Orientation tag; the bitstream is
// always in stored order. `Preserve` reports the tag and leaves the pixels
// alone. The other hints bake: the resolved transform is applied to the
// pixels, the reported dimensions become the output dimensions, and both the
// reported orientation and the EXIF blob's tag become Identity, so nothing
// downstream applies the transform a second time.

/// Decode `data` to `descriptor` (RGBA8, BGRA8 or RGB8). For an animated
/// file this is its first composited frame: zencodec's still decode of an
/// animation yields the first frame (as zenwebp's does), while libwebp's
/// still decoder refuses animations.
fn decode_still(
    data: &[u8],
    cfg: DecoderConfig,
    descriptor: &PixelFormat,
    animated: bool,
) -> Result<(Vec<u8>, u32, u32), At<Error>> {
    if animated {
        return first_frame(data, &cfg, descriptor);
    }
    let dec = crate::Decoder::new(data)?.config(cfg);
    if *descriptor == PixelFormat::BGRA8_SRGB {
        dec.decode_bgra_raw()
    } else if *descriptor == PixelFormat::RGB8_SRGB {
        dec.decode_rgb_raw()
    } else {
        dec.decode_rgba_raw()
    }
}

#[cfg(feature = "animation")]
fn first_frame(
    data: &[u8],
    cfg: &DecoderConfig,
    descriptor: &PixelFormat,
) -> Result<(Vec<u8>, u32, u32), At<Error>> {
    // libwebp's animation decoder has none of the still decoder's output
    // options; reject them rather than ignore them.
    if cfg.use_cropping
        || cfg.use_scaling
        || cfg.flip
        || cfg.bypass_filtering
        || cfg.no_fancy_upsampling
        || cfg.alpha_dithering > 0
        || cfg.dithering_strength > 0
    {
        return Err(at!(Error::InvalidConfig(
            "crop, scale, flip, bypass_filtering, no_fancy_upsampling and alpha_dithering \
             are not supported when decoding an animated file"
                .into(),
        )));
    }
    let mode = if *descriptor == PixelFormat::BGRA8_SRGB {
        ColorMode::Bgra
    } else {
        ColorMode::Rgba
    };
    let mut dec = crate::AnimationDecoder::with_options_limits(data, mode, false, &cfg.limits)?;
    let frame = dec.next_frame()?.ok_or_else(|| at!(Error::InvalidWebP))?;
    let px = if *descriptor == PixelFormat::RGB8_SRGB {
        frame
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect()
    } else {
        frame.data
    };
    Ok((px, frame.width, frame.height))
}

#[cfg(not(feature = "animation"))]
fn first_frame(
    _data: &[u8],
    _cfg: &DecoderConfig,
    _descriptor: &PixelFormat,
) -> Result<(Vec<u8>, u32, u32), At<Error>> {
    Err(at!(Error::Unsupported(
        UnsupportedOperation::AnimationDecode
    )))
}

/// Size of a native decode of a `w`×`h` image under `config`: the scale
/// target if set, else the crop size if set, else the image size, as
/// `Decoder::decode_advanced` produces it.
fn native_output_dims(config: &DecoderConfig, w: u32, h: u32) -> (u32, u32) {
    if config.use_scaling {
        (config.scaled_width, config.scaled_height)
    } else if config.use_cropping {
        (config.crop_width, config.crop_height)
    } else {
        (w, h)
    }
}

/// How to display a decoded buffer, given the file's EXIF orientation: the
/// native `flip` option already flipped the buffer vertically, so undoing
/// that comes first.
fn buffer_orientation(config: &DecoderConfig, intrinsic: Orientation) -> Orientation {
    if config.flip {
        Orientation::FlipV.then(intrinsic)
    } else {
        intrinsic
    }
}

/// The transform to bake into stored-order pixels for `hint`, given the
/// file's EXIF orientation. `Identity` for `Preserve`.
fn resolve_orientation(hint: OrientationHint, intrinsic: Orientation) -> Orientation {
    match hint {
        OrientationHint::Correct => intrinsic,
        OrientationHint::CorrectAndTransform(t) => intrinsic.then(t),
        OrientationHint::ExactTransform(t) => t,
        _ => Orientation::Identity,
    }
}

/// Rewrite `info` (stored dimensions + EXIF orientation) to describe the
/// output of `hint`. Unchanged for `Preserve`.
fn orient_info(mut info: ImageInfo, hint: OrientationHint) -> ImageInfo {
    if !hint.bakes() {
        return info;
    }
    let resolved = resolve_orientation(hint, info.orientation);
    (info.width, info.height) = resolved.output_dimensions(info.width, info.height);
    if let Some(exif) = info.embedded_metadata.exif.as_deref()
        && let Some(upright) = zencodec::helpers::set_exif_orientation(exif, Orientation::Identity)
    {
        info.embedded_metadata.exif = Some(upright.into());
    }
    info.with_orientation(Orientation::Identity)
}

/// Bake `hint` into decoded stored-order pixels; returns them unchanged for
/// `Preserve` or an identity transform.
fn orient_decoded(
    bytes: Vec<u8>,
    w: u32,
    h: u32,
    bpp: usize,
    hint: OrientationHint,
    intrinsic: Orientation,
) -> (Vec<u8>, u32, u32) {
    let resolved = resolve_orientation(hint, intrinsic);
    if resolved.is_identity() {
        return (bytes, w, h);
    }
    crate::orient::orient_pixels(&bytes, w, h, w as usize * bpp, bpp, resolved)
}

impl WebpDecodeJob {
    /// Set preferred output pixel formats before calling `output_info()` or
    /// decoding. Matches `zenwebp::zencodec::WebpDecodeJob::with_preferred`.
    #[must_use]
    pub fn with_preferred(mut self, preferred: &[PixelFormat]) -> Self {
        self.preferred = preferred.to_vec();
        self
    }

    fn effective_preferred<'p>(&'p self, preferred: &'p [PixelFormat]) -> &'p [PixelFormat] {
        if preferred.is_empty() {
            &self.preferred
        } else {
            preferred
        }
    }

    fn effective_limits(&self) -> Limits {
        match self.limits {
            Some(ref l) => Limits::from(*l),
            None => self.config.inner.limits,
        }
    }

    fn native_animation_frame_decoder(
        self,
        _data: Cow<'_, [u8]>,
        _preferred: &[PixelFormat],
    ) -> Result<WebpAnimationFrameDecoder, At<Error>> {
        #[cfg(not(feature = "animation"))]
        {
            Err(at!(Error::Unsupported(
                UnsupportedOperation::AnimationDecode
            )))
        }
        #[cfg(feature = "animation")]
        {
            // libwebp's animation decoder only produces RGBA / BGRA;
            // map preferred descriptor to one of those.
            let mode = if pick_decode_descriptor(self.effective_preferred(_preferred))
                .is_some_and(|p| p == PixelFormat::BGRA8_SRGB)
            {
                ColorMode::Bgra
            } else {
                ColorMode::Rgba
            };
            let descriptor = match mode {
                ColorMode::Bgra => PixelFormat::BGRA8_SRGB,
                _ => PixelFormat::RGBA8_SRGB,
            };
            let owned = _data.into_owned();
            let limits = self.effective_limits();
            let inner = crate::AnimationDecoder::with_options_limits(&owned, mode, true, &limits)?;
            // The output canvas is always RGBA/BGRA, but `has_alpha`
            // describes the image: report the VP8X alpha flag, as `probe`
            // does, rather than the output layout.
            let has_alpha = crate::ImageInfo::from_webp(&owned)?.has_alpha;
            let n_info = inner.info();
            let zen_info = ImageInfo::new(n_info.width, n_info.height, ImageFormat::WebP)
                .with_alpha(has_alpha)
                .with_sequence(ImageSequence::Animation {
                    frame_count: Some(n_info.frame_count),
                    loop_count: Some(n_info.loop_count),
                    random_access: false,
                });
            let zen_info = attach_metadata(zen_info, &owned, &limits)?;
            let intrinsic = n_info.orientation.unwrap_or_default();
            let zen_info = orient_info(zen_info.with_orientation(intrinsic), self.orientation);
            Ok(WebpAnimationFrameDecoder {
                inner,
                _data: owned,
                info: zen_info,
                descriptor,
                bake: resolve_orientation(self.orientation, intrinsic),
                last_pixels: Vec::new(),
                last_width: 0,
                last_height: 0,
                next_index: 0,
                start_frame_index: self.start_frame_index,
            })
        }
    }

    fn native_streaming_decoder(
        self,
        _data: Cow<'_, [u8]>,
        _preferred: &[PixelFormat],
    ) -> Result<WebpStreamingDecoder, At<Error>> {
        #[cfg(not(feature = "streaming"))]
        {
            Err(at!(Error::Unsupported(
                UnsupportedOperation::RowLevelDecode
            )))
        }
        #[cfg(feature = "streaming")]
        {
            // Probe the bitstream up-front for the ImageInfo we need
            // to expose via the trait, plus to surface limit
            // violations before any allocation.
            let probe = crate::ImageInfo::from_webp(&_data)?;
            let limits = self.effective_limits();
            limits
                .check_dimensions(probe.width, probe.height)
                .map_err(|e| at!(Error::LimitExceeded(e)))?;

            let descriptor = pick_decode_descriptor(self.effective_preferred(_preferred))
                .unwrap_or(native_descriptor(probe.has_alpha));
            let config = self.config.inner;
            let (w, h) = native_output_dims(&config, probe.width, probe.height);
            let intrinsic = buffer_orientation(&config, probe.orientation.unwrap_or_default());
            let mut zen_info = attach_metadata(build_zencodec_image_info(probe), &_data, &limits)?;
            (zen_info.width, zen_info.height) = (w, h);
            let zen_info = orient_info(zen_info.with_orientation(intrinsic), self.orientation);
            // Buffered approach: stash the input, expose the whole
            // image as a single batch via the native one-shot
            // decoder. A row-by-row implementation against
            // crate::StreamingDecoder is possible but that API takes
            // mutable input chunks and we already own the data here;
            // the buffered shape is simpler and matches zenwebp's.
            Ok(WebpStreamingDecoder {
                data: _data.into_owned(),
                descriptor,
                info: zen_info,
                config,
                limits,
                orientation: self.orientation,
                intrinsic,
                emitted: false,
                decoded: None,
            })
        }
    }

    fn native_output_info(&self, data: &[u8]) -> Result<OutputInfo, At<Error>> {
        let info = crate::ImageInfo::from_webp(data)?;
        let config = &self.config.inner;
        let (w, h) = native_output_dims(config, info.width, info.height);
        let shown = buffer_orientation(config, info.orientation.unwrap_or_default());
        let resolved = resolve_orientation(self.orientation, shown);
        let (w, h) = resolved.output_dimensions(w, h);
        let format = pick_decode_descriptor(&self.preferred)
            .unwrap_or_else(|| native_descriptor(info.has_alpha));
        let mut out = OutputInfo::full_decode(w, h, format).with_orientation_applied(resolved);
        if config.use_cropping {
            out.crop_applied = Some([
                config.crop_left,
                config.crop_top,
                config.crop_width,
                config.crop_height,
            ]);
        }
        Ok(out)
    }
}

impl<'a> zencodec::decode::DecodeJob<'a> for WebpDecodeJob {
    type Error = At<CodecError>;
    type Dec = WebpDecoder<'a>;
    type StreamDec = WebpStreamingDecoder;
    type AnimationFrameDec = WebpAnimationFrameDecoder;

    fn with_pulse(mut self, stop: zencodec::SharedPulse) -> Self {
        self.stop = Some(stop);
        self
    }

    fn with_limits(mut self, limits: ResourceLimits) -> Self {
        self.limits = Some(limits);
        self
    }

    fn with_orientation(mut self, hint: OrientationHint) -> Self {
        self.orientation = hint;
        self
    }

    fn with_start_frame_index(mut self, index: u32) -> Self {
        self.start_frame_index = index;
        self
    }

    fn probe(&self, data: &[u8]) -> Result<ImageInfo, At<CodecError>> {
        (move || -> Result<ImageInfo, At<Error>> {
            let info = crate::ImageInfo::from_webp(data)?;
            let info = attach_metadata(
                build_zencodec_image_info(info),
                data,
                &self.effective_limits(),
            )?;
            Ok(orient_info(info, self.orientation))
        })()
        .map_err(CodecError::of)
    }

    fn output_info(&self, data: &[u8]) -> Result<OutputInfo, At<CodecError>> {
        self.native_output_info(data).map_err(CodecError::of)
    }

    fn wrap_sink_error(e: zencodec::decode::SinkError) -> At<CodecError> {
        CodecError::of(at!(Error::InvalidInput(format!("sink error: {e}"))))
    }

    fn decoder(
        self,
        data: Cow<'a, [u8]>,
        preferred: &[PixelFormat],
    ) -> Result<WebpDecoder<'a>, At<CodecError>> {
        let limits = self.effective_limits();
        let chosen = pick_decode_descriptor(self.effective_preferred(preferred));
        Ok(WebpDecoder {
            data,
            config: self.config.inner,
            stop: self.stop,
            chosen,
            limits,
            orientation: self.orientation,
        })
    }

    fn push_decoder(
        self,
        data: Cow<'a, [u8]>,
        sink: &mut dyn DecodeRowSink,
        preferred: &[PixelFormat],
    ) -> Result<OutputInfo, At<CodecError>> {
        (move || -> Result<_, At<Error>> {
            // Decode normally, then hand the bytes to the sink in strips. A future iteration could push the libwebp decoder
            // through scanlines, but row-level WebP decoding requires the
            // incremental API plus more bookkeeping than we want here.
            let dec_job = self;
            let mut info_z = dec_job.native_output_info(&data)?;
            let limits = dec_job.effective_limits();
            let chosen = pick_decode_descriptor(dec_job.effective_preferred(preferred))
                .unwrap_or_else(|| info_z.native_format.clone());
            info_z.native_format = chosen.clone();
            info_z.has_alpha = chosen.has_alpha();
            let dec = WebpDecoder {
                data,
                config: dec_job.config.inner,
                stop: dec_job.stop,
                chosen: Some(chosen.clone()),
                limits,
                orientation: dec_job.orientation,
            };
            let out = dec.native_decode()?;
            let buf = out.into_buffer();
            let (w, h) = (buf.width(), buf.height());
            let bytes = buf
                .as_view()
                .to_contiguous_bytes()
                .map_err_at(|e| Error::InvalidInput(format!("{e:?}")))?
                .into_owned();
            Ok((info_z, bytes, w, h, chosen))
        })()
        .map_err(CodecError::of)
        .and_then(|(info_z, bytes, w, h, chosen)| {
            write_to_sink(sink, &bytes, w, h, &chosen).map_err(Self::wrap_sink_error)?;
            Ok(info_z)
        })
    }

    fn streaming_decoder(
        self,
        _data: Cow<'a, [u8]>,
        _preferred: &[PixelFormat],
    ) -> Result<WebpStreamingDecoder, At<CodecError>> {
        self.native_streaming_decoder(_data, _preferred)
            .map_err(CodecError::of)
    }

    fn animation_frame_decoder(
        self,
        _data: Cow<'a, [u8]>,
        _preferred: &[PixelFormat],
    ) -> Result<WebpAnimationFrameDecoder, At<CodecError>> {
        self.native_animation_frame_decoder(_data, _preferred)
            .map_err(CodecError::of)
    }
}

/// WebP single-image decoder.
pub struct WebpDecoder<'a> {
    data: Cow<'a, [u8]>,
    config: DecoderConfig,
    stop: Option<zencodec::SharedPulse>,
    /// The caller's preferred format; `None`: the file's native one.
    chosen: Option<PixelFormat>,
    limits: Limits,
    orientation: OrientationHint,
}

impl WebpDecoder<'_> {
    fn native_decode(self) -> Result<DecodeOutput, At<Error>> {
        let stop = StopBridge(self.stop.as_ref());
        crate::Stop::check(&stop).map_err(|e| at!(Error::Stopped(e)))?;
        let file = crate::ImageInfo::from_webp(&self.data)?;
        let descriptor = self
            .chosen
            .clone()
            .unwrap_or_else(|| native_descriptor(file.has_alpha));
        let cfg = self.config.clone().limits(self.limits);
        let (bytes, w, h) = decode_still(&self.data, cfg, &descriptor, file.has_animation)?;

        // Describe the file (alpha flag, sequence, metadata) as `probe`
        // does, not the output layout; only the dimensions come from the
        // decoded buffer, which reflects any configured scaling.
        let mut info = build_zencodec_image_info(file);
        info.width = w;
        info.height = h;
        let info = attach_metadata(info, &self.data, &self.limits)?;
        let shown = buffer_orientation(&self.config, info.orientation);
        let info = info.with_orientation(shown);
        let (bytes, w, h) = orient_decoded(
            bytes,
            w,
            h,
            descriptor.bytes_per_pixel(),
            self.orientation,
            info.orientation,
        );
        let info = orient_info(info, self.orientation);
        let buf = PixelBuf::from_bytes(bytes, w, h, descriptor)
            .map_err_at(|inner| Error::InvalidInput(format!("{inner:?}")))?;
        crate::Stop::check(&stop).map_err(|e| at!(Error::Stopped(e)))?;
        Ok(DecodeOutput::new(buf, info))
    }
}

impl zencodec::decode::Decode for WebpDecoder<'_> {
    type Error = At<CodecError>;

    fn decode(self) -> Result<DecodeOutput, At<CodecError>> {
        self.native_decode().map_err(CodecError::of)
    }
}

/// WebP streaming decoder implementing
/// [`zencodec::decode::StreamingDecode`].
///
/// The current shape buffers the full input, then hands the entire
/// decoded image back as a single batch on the first `next_batch`
/// call. libwebp's true incremental decoder ([`crate::StreamingDecoder`])
/// can yield rows as they're decoded; wiring that in row-batch form
/// is left for a future iteration. The trait contract permits this
/// shape (a single `(0, full_image)` batch followed by `Ok(None)`).
#[cfg(feature = "streaming")]
pub struct WebpStreamingDecoder {
    data: Vec<u8>,
    descriptor: PixelFormat,
    info: ImageInfo,
    config: DecoderConfig,
    limits: Limits,
    orientation: OrientationHint,
    /// The file's EXIF orientation (`info` reports the baked result).
    intrinsic: Orientation,
    emitted: bool,
    decoded: Option<(Vec<u8>, u32, u32)>,
}

#[cfg(feature = "streaming")]
impl WebpStreamingDecoder {
    fn native_next_batch(&mut self) -> Result<Option<(u32, PixelView<'_>)>, At<Error>> {
        if self.emitted {
            return Ok(None);
        }
        if self.decoded.is_none() {
            let cfg = self.config.clone().limits(self.limits);
            let animated = crate::ImageInfo::from_webp(&self.data)?.has_animation;
            let (bytes, w, h) = decode_still(&self.data, cfg, &self.descriptor, animated)?;
            self.decoded = Some(orient_decoded(
                bytes,
                w,
                h,
                self.descriptor.bytes_per_pixel(),
                self.orientation,
                self.intrinsic,
            ));
        }
        self.emitted = true;
        let (bytes, w, h) = self.decoded.as_ref().unwrap();
        let stride_bytes = (*w as usize).saturating_mul(self.descriptor.bytes_per_pixel());
        let slice = PixelView::new(bytes, *w, *h, stride_bytes, &self.descriptor)
            .map_err_at(|inner| Error::InvalidInput(format!("{inner:?}")))?;
        Ok(Some((0, slice)))
    }
}

#[cfg(feature = "streaming")]
impl zencodec::decode::StreamingDecode for WebpStreamingDecoder {
    type Error = At<CodecError>;

    fn next_batch(&mut self) -> Result<Option<(u32, PixelView<'_>)>, At<CodecError>> {
        self.native_next_batch().map_err(CodecError::of)
    }

    fn info(&self) -> &ImageInfo {
        &self.info
    }
}

/// Stub when the `streaming` feature is off.
#[cfg(not(feature = "streaming"))]
pub struct WebpStreamingDecoder {
    _marker: core::marker::PhantomData<()>,
}

#[cfg(not(feature = "streaming"))]
impl zencodec::decode::StreamingDecode for WebpStreamingDecoder {
    type Error = At<CodecError>;

    fn next_batch(&mut self) -> Result<Option<(u32, PixelView<'_>)>, At<CodecError>> {
        Err(CodecError::of(at!(Error::Unsupported(
            UnsupportedOperation::RowLevelDecode
        ))))
    }

    fn info(&self) -> &ImageInfo {
        unreachable!("streaming feature not enabled");
    }
}

/// WebP animation-frame decoder implementing
/// [`zencodec::decode::AnimationFrameDecoder`].
#[cfg(feature = "animation")]
pub struct WebpAnimationFrameDecoder {
    inner: crate::AnimationDecoder,
    /// Holds the input bytes alive for the duration of the decoder.
    /// libwebp's demuxer keeps a raw pointer into this slice.
    _data: Vec<u8>,
    info: ImageInfo,
    descriptor: PixelFormat,
    /// Transform applied to every composited frame (`Identity` unless an
    /// orientation hint bakes).
    bake: Orientation,
    /// Most recently produced frame's pixels. Owned so the
    /// `AnimationFrame<'_>` we return can borrow from it; cleared on
    /// each new `render_next_frame` call.
    last_pixels: Vec<u8>,
    last_width: u32,
    last_height: u32,
    /// Index of the next frame `render_next_frame` returns. libwebp yields
    /// one composited canvas per ANMF frame, so iteration order is the
    /// displayed-frame index.
    next_index: u32,
    /// Frames before this index are composited but not returned
    /// (`with_start_frame_index`).
    start_frame_index: u32,
}

#[cfg(feature = "animation")]
impl WebpAnimationFrameDecoder {
    fn native_render_next_frame(
        &mut self,
        _stop: Option<&dyn enough::Stop>,
    ) -> Result<Option<zencodec::decode::AnimationFrame<'_>>, At<Error>> {
        // Frames before `with_start_frame_index` are composited and dropped:
        // a WebP frame draws onto the canvas the earlier frames left.
        while self.next_index < self.start_frame_index {
            if self.inner.next_frame()?.is_none() {
                return Ok(None);
            }
            self.next_index += 1;
        }
        let frame = match self.inner.next_frame()? {
            Some(f) => f,
            None => return Ok(None),
        };
        // Cache pixels so the returned PixelView can borrow safely.
        let (pixels, w, h) = if self.bake.is_identity() {
            (frame.data, frame.width, frame.height)
        } else {
            let bpp = self.descriptor.bytes_per_pixel();
            crate::orient::orient_pixels(
                &frame.data,
                frame.width,
                frame.height,
                frame.width as usize * bpp,
                bpp,
                self.bake,
            )
        };
        self.last_pixels = pixels;
        self.last_width = w;
        self.last_height = h;
        let stride_bytes =
            (self.last_width as usize).saturating_mul(self.descriptor.bytes_per_pixel());
        let slice = PixelView::new(
            &self.last_pixels,
            self.last_width,
            self.last_height,
            stride_bytes,
            &self.descriptor,
        )
        .map_err_at(|inner| Error::InvalidInput(format!("{inner:?}")))?;
        let frame_index = self.next_index;
        self.next_index = self.next_index.saturating_add(1);
        Ok(Some(zencodec::decode::AnimationFrame::new(
            slice,
            frame.duration_ms,
            frame_index,
        )))
    }
}

#[cfg(feature = "animation")]
impl zencodec::decode::AnimationFrameDecoder for WebpAnimationFrameDecoder {
    type Error = At<CodecError>;

    fn wrap_sink_error(e: zencodec::decode::SinkError) -> At<CodecError> {
        CodecError::of(at!(Error::InvalidInput(format!("sink error: {e}"))))
    }

    fn info(&self) -> &ImageInfo {
        &self.info
    }

    fn render_next_frame(
        &mut self,
        pulse: Option<&dyn zencodec::Pulse>,
    ) -> Result<Option<zencodec::decode::AnimationFrame<'_>>, At<CodecError>> {
        self.native_render_next_frame(pulse.map(|p| p as &dyn enough::Stop))
            .map_err(CodecError::of)
    }

    fn render_next_frame_to_sink(
        &mut self,
        pulse: Option<&dyn zencodec::Pulse>,
        sink: &mut dyn DecodeRowSink,
    ) -> Result<Option<OutputInfo>, At<CodecError>> {
        // Frame timing rides on the returned `OutputInfo`.
        let bake = self.bake;
        Ok(zencodec::helpers::copy_frame_to_sink(self, pulse, sink)?
            .map(|info| info.with_orientation_applied(bake)))
    }

    fn frame_count(&self) -> Option<u32> {
        Some(self.inner.info().frame_count)
    }

    fn loop_count(&self) -> Option<u32> {
        Some(self.inner.info().loop_count)
    }
}

/// Stub when the `animation` feature is off.
#[cfg(not(feature = "animation"))]
pub struct WebpAnimationFrameDecoder {
    _marker: core::marker::PhantomData<()>,
}

#[cfg(not(feature = "animation"))]
impl zencodec::decode::AnimationFrameDecoder for WebpAnimationFrameDecoder {
    type Error = At<CodecError>;

    fn wrap_sink_error(_e: zencodec::decode::SinkError) -> At<CodecError> {
        CodecError::of(at!(Error::Unsupported(
            UnsupportedOperation::AnimationDecode
        )))
    }

    fn info(&self) -> &ImageInfo {
        unreachable!("animation feature not enabled");
    }

    fn render_next_frame(
        &mut self,
        _pulse: Option<&dyn zencodec::Pulse>,
    ) -> Result<Option<zencodec::decode::AnimationFrame<'_>>, At<CodecError>> {
        Err(CodecError::of(at!(Error::Unsupported(
            UnsupportedOperation::AnimationDecode
        ))))
    }

    fn render_next_frame_to_sink(
        &mut self,
        _pulse: Option<&dyn zencodec::Pulse>,
        _sink: &mut dyn zencodec::decode::DecodeRowSink,
    ) -> Result<Option<OutputInfo>, At<CodecError>> {
        Err(CodecError::of(at!(Error::Unsupported(
            UnsupportedOperation::AnimationDecode
        ))))
    }
}
