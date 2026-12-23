//! Animated WebP encoding and decoding.

#[cfg(feature = "encode")]
use crate::config::{EncoderConfig, Preset};
use crate::error::{Error, Result};
#[cfg(feature = "encode")]
use crate::ffi::picture::Picture;
use crate::types::ColorMode;
#[cfg(feature = "encode")]
use crate::types::{EncodePixel, PixelLayout};
#[cfg(feature = "encode")]
use alloc::format;
use alloc::vec::Vec;
use core::ptr;
use whereat::*;

/// A single frame in an animation.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Frame {
    /// Frame pixel data, in whichever color mode the decoder was configured
    /// with (defaults to RGBA, 4 bytes per pixel).
    pub data: Vec<u8>,
    /// Frame width.
    pub width: u32,
    /// Frame height.
    pub height: u32,
    /// Frame end timestamp in milliseconds from animation start, as libwebp
    /// reports it: the sum of this and every earlier frame's duration.
    pub timestamp_ms: i32,
    /// Frame duration in milliseconds: this frame's end timestamp minus the
    /// previous frame's, which equals the duration stored in its ANMF chunk.
    pub duration_ms: u32,
}

/// Animation metadata.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct AnimationInfo {
    /// Canvas width.
    pub width: u32,
    /// Canvas height.
    pub height: u32,
    /// Number of frames.
    pub frame_count: u32,
    /// Loop count (0 = infinite).
    pub loop_count: u32,
    /// Background color (ARGB).
    pub bgcolor: u32,
    /// EXIF orientation of the animation; frames are decoded in stored order.
    /// See [`ImageInfo::orientation`](crate::ImageInfo::orientation).
    pub orientation: Option<crate::Orientation>,
}

/// Animated WebP decoder.
///
/// # Example
///
/// ```rust,no_run
/// use webpx::AnimationDecoder;
///
/// fn process_frame(_data: &[u8], _ts: i32) {}
///
/// let webp_data: &[u8] = &[0u8; 100]; // placeholder
/// let mut decoder = AnimationDecoder::new(webp_data)?;
///
/// let info = decoder.info();
/// println!("Animation: {}x{}, {} frames", info.width, info.height, info.frame_count);
///
/// while let Some(frame) = decoder.next_frame()? {
///     process_frame(&frame.data, frame.timestamp_ms);
/// }
/// # Ok::<(), webpx::At<webpx::Error>>(())
/// ```
pub struct AnimationDecoder {
    decoder: *mut libwebp_sys::WebPAnimDecoder,
    info: AnimationInfo,
    bpp: usize,
    /// Limits stashed at construction so `next_frame` / `decode_all` can
    /// keep enforcing per-frame and cumulative caps without the caller
    /// re-passing them.
    limits: crate::Limits,
    /// End timestamp of the previously returned frame (0 before the first),
    /// so each frame's duration is its end minus the previous end.
    prev_timestamp_ms: i32,
    /// Sum of the durations returned so far. Unlike libwebp's `int`
    /// timestamp it cannot wrap, so `max_animation_ms` is checked against it.
    elapsed_ms: u64,
    _data: Vec<u8>, // Keep data alive
}

// SAFETY: WebPAnimDecoder is thread-safe for single-threaded access
unsafe impl Send for AnimationDecoder {}

impl AnimationDecoder {
    /// Create a new animation decoder.
    ///
    /// Applies webpx's default resource limits ([`crate::Limits::default`]).
    /// To decode trusted input without caps, use
    /// [`Self::with_options_limits`] with [`crate::Limits::none`].
    pub fn new(data: &[u8]) -> Result<Self> {
        Self::with_options(data, ColorMode::Rgba, true)
    }

    /// Borrow the [`Limits`](crate::Limits) the decoder was built with.
    pub fn get_limits(&self) -> &crate::Limits {
        &self.limits
    }

    /// Create a new animation decoder with options.
    ///
    /// Equivalent to [`Self::with_options_limits`] with
    /// [`crate::Limits::default`] — production caps suited to untrusted
    /// input. To decode trusted input without caps, call
    /// [`Self::with_options_limits`] with [`crate::Limits::none`].
    ///
    /// # Arguments
    ///
    /// * `data` - WebP animation data
    /// * `color_mode` - Output color format
    /// * `use_threads` - Enable multi-threaded decoding
    pub fn with_options(data: &[u8], color_mode: ColorMode, use_threads: bool) -> Result<Self> {
        Self::with_options_limits(data, color_mode, use_threads, &crate::Limits::default())
    }

    /// Create a new animation decoder with options and a [`crate::Limits`]
    /// policy.
    ///
    /// Caps from `limits` are checked against the canvas dimensions and
    /// declared frame count *before* the decoder is opened, so a hostile
    /// animation declaring 16383×16383 × 100k frames is rejected up
    /// front. `max_total_pixels` is the most useful budget here — it
    /// catches the cumulative cost of `width × height × frame_count`
    /// that per-frame caps miss.
    ///
    /// # Arguments
    ///
    /// * `data` - WebP animation data
    /// * `color_mode` - Output color format
    /// * `use_threads` - Enable multi-threaded decoding
    /// * `limits` - Resource limits policy (use [`crate::Limits::none`] for none)
    pub fn with_options_limits(
        data: &[u8],
        color_mode: ColorMode,
        use_threads: bool,
        limits: &crate::Limits,
    ) -> Result<Self> {
        // Cheapest gate: input-size cap before any libwebp work.
        limits
            .check_input_size(data.len() as u64)
            .map_err(|e| at!(Error::LimitExceeded(e)))?;
        // libwebp's WebPAnimDecoder only accepts MODE_RGBA / MODE_BGRA
        // (and the premultiplied variants, which webpx doesn't expose).
        // Reject anything else with a clear error rather than passing it
        // through and letting `WebPAnimDecoderNew` return NULL with no
        // explanation.
        let (csp_mode, bpp) = match color_mode {
            ColorMode::Rgba => (libwebp_sys::WEBP_CSP_MODE::MODE_RGBA, 4),
            ColorMode::Bgra => (libwebp_sys::WEBP_CSP_MODE::MODE_BGRA, 4),
            _ => {
                return Err(at!(Error::InvalidInput(
                    "animation decoder only supports ColorMode::Rgba or ColorMode::Bgra".into(),
                )));
            }
        };

        // Keep a copy of the data since WebPAnimDecoder references it
        let data_copy = data.to_vec();

        let mut options = core::mem::MaybeUninit::<libwebp_sys::WebPAnimDecoderOptions>::zeroed();
        let ok = unsafe { libwebp_sys::WebPAnimDecoderOptionsInit(options.as_mut_ptr()) };
        if ok == 0 {
            return Err(at!(Error::InvalidConfig(
                "failed to init decoder options".into(),
            )));
        }
        let mut options = unsafe { options.assume_init() };

        options.color_mode = csp_mode;
        options.use_threads = use_threads as i32;

        let webp_data = libwebp_sys::WebPData {
            bytes: data_copy.as_ptr(),
            size: data_copy.len(),
        };

        let decoder = unsafe { libwebp_sys::WebPAnimDecoderNew(&webp_data, &options) };

        if decoder.is_null() {
            return Err(at!(Error::InvalidWebP));
        }

        // Get animation info
        let mut anim_info = libwebp_sys::WebPAnimInfo::default();
        let ok = unsafe { libwebp_sys::WebPAnimDecoderGetInfo(decoder, &mut anim_info) };

        if ok == 0 {
            unsafe { libwebp_sys::WebPAnimDecoderDelete(decoder) };
            return Err(at!(Error::InvalidWebP));
        }

        // Apply Limits against the declared canvas + frame count *before*
        // any decode work. `max_total_pixels` (canvas area × frame count)
        // is the budget that catches the W×H×N animation-bomb case.
        if let Err(e) = limits.check_animation(
            anim_info.canvas_width,
            anim_info.canvas_height,
            anim_info.frame_count,
        ) {
            unsafe { libwebp_sys::WebPAnimDecoderDelete(decoder) };
            return Err(at!(Error::LimitExceeded(e)));
        }

        Ok(Self {
            decoder,
            info: AnimationInfo {
                width: anim_info.canvas_width,
                height: anim_info.canvas_height,
                frame_count: anim_info.frame_count,
                loop_count: anim_info.loop_count,
                bgcolor: anim_info.bgcolor,
                orientation: crate::exif_orientation::from_webp(&data_copy),
            },
            bpp,
            limits: *limits,
            prev_timestamp_ms: 0,
            elapsed_ms: 0,
            _data: data_copy,
        })
    }

    /// Get animation information.
    pub fn info(&self) -> &AnimationInfo {
        &self.info
    }

    /// Check if there are more frames to decode.
    pub fn has_more_frames(&self) -> bool {
        unsafe { libwebp_sys::WebPAnimDecoderHasMoreFrames(self.decoder) != 0 }
    }

    /// Decode the next frame.
    ///
    /// Returns `None` when all frames have been decoded.
    pub fn next_frame(&mut self) -> Result<Option<Frame>> {
        if !self.has_more_frames() {
            return Ok(None);
        }

        let mut buf: *mut u8 = ptr::null_mut();
        let mut timestamp: i32 = 0;

        let ok =
            unsafe { libwebp_sys::WebPAnimDecoderGetNext(self.decoder, &mut buf, &mut timestamp) };

        if ok == 0 {
            return Err(at!(Error::DecodeFailed(
                crate::error::DecodingError::BitstreamError,
            )));
        }

        // libwebp's contract is that on success `buf` is non-null and
        // points at `width × height × bpp` bytes. Guard against a
        // contract violation rather than constructing a Rust slice
        // from a null pointer (UB).
        if buf.is_null() {
            return Err(at!(Error::DecodeFailed(
                crate::error::DecodingError::BitstreamError,
            )));
        }

        // libwebp returns each frame's *end* timestamp: the previous end plus
        // the frame's 24-bit ANMF duration, in a C `int` that wraps after
        // 2^31 ms. The wrapping u32 difference is therefore exactly the ANMF
        // duration, across a wrap too. Anything >= 2^24 cannot come from
        // libwebp's arithmetic; report it rather than invent a duration.
        let duration_ms = (timestamp as u32).wrapping_sub(self.prev_timestamp_ms as u32);
        if duration_ms >= 1 << 24 {
            return Err(at!(Error::DecodeFailed(
                crate::error::DecodingError::BitstreamError,
            )));
        }

        // Enforce `max_animation_ms` against the running total before
        // copying the frame, so it rejects as soon as the cap is exceeded.
        let elapsed_ms = self.elapsed_ms + u64::from(duration_ms);
        self.limits
            .check_animation_ms(elapsed_ms)
            .map_err(|e| at!(Error::LimitExceeded(e)))?;
        self.prev_timestamp_ms = timestamp;
        self.elapsed_ms = elapsed_ms;

        // Copy the frame data (buffer is owned by decoder). Buffer size
        // matches the configured color mode (3 bpp for RGB/BGR, 4 bpp
        // otherwise). saturating_mul guards against 32-bit usize wrap if
        // libwebp ever returned out-of-spec dimensions.
        let size = (self.info.width as usize)
            .saturating_mul(self.info.height as usize)
            .saturating_mul(self.bpp);
        let data = unsafe { core::slice::from_raw_parts(buf, size).to_vec() };

        Ok(Some(Frame {
            data,
            width: self.info.width,
            height: self.info.height,
            timestamp_ms: timestamp,
            duration_ms,
        }))
    }

    /// Reset the decoder to the first frame.
    pub fn reset(&mut self) {
        unsafe {
            libwebp_sys::WebPAnimDecoderReset(self.decoder);
        }
        self.prev_timestamp_ms = 0;
        self.elapsed_ms = 0;
    }

    /// Decode all frames into a vector.
    pub fn decode_all(&mut self) -> Result<Vec<Frame>> {
        self.reset();

        // `frame_count` is from the WebP container (attacker-controlled). Cap
        // the up-front Vec reservation so a malformed file declaring billions
        // of frames cannot trigger an OOM-aborting allocation. Real frames
        // are still appended via push() which grows on demand.
        const MAX_FRAME_HINT: u32 = 4096;
        let cap = (self.info.frame_count as usize).min(MAX_FRAME_HINT as usize);
        let mut frames = Vec::with_capacity(cap);

        while let Some(frame) = self.next_frame()? {
            frames.push(frame);
        }

        Ok(frames)
    }
}

impl Drop for AnimationDecoder {
    fn drop(&mut self) {
        if !self.decoder.is_null() {
            unsafe {
                libwebp_sys::WebPAnimDecoderDelete(self.decoder);
            }
        }
    }
}

/// Animated WebP encoder.
///
/// # Example
///
/// ```rust,no_run
/// use webpx::AnimationEncoder;
/// use rgb::RGBA8;
///
/// // Create frames with typed pixels (preferred)
/// let frame1: Vec<RGBA8> = vec![RGBA8::new(255, 0, 0, 255); 640 * 480];
/// let frame2: Vec<RGBA8> = vec![RGBA8::new(0, 255, 0, 255); 640 * 480];
/// let frame3: Vec<RGBA8> = vec![RGBA8::new(0, 0, 255, 255); 640 * 480];
///
/// let mut encoder = AnimationEncoder::with_options(640, 480, false, 0)?;
/// encoder.set_quality(85.0);
///
/// encoder.add_frame(&frame1, 0)?;      // First frame at t=0
/// encoder.add_frame(&frame2, 100)?;    // Second frame at t=100ms
/// encoder.add_frame(&frame3, 200)?;    // Third frame at t=200ms
///
/// let webp_data = encoder.finish(300)?;     // Total duration 300ms
/// # Ok::<(), webpx::At<webpx::Error>>(())
/// ```
#[cfg(feature = "encode")]
pub struct AnimationEncoder {
    /// Created at the first frame, once the frame config is known (see
    /// `allow_mixed`); null until then.
    encoder: *mut libwebp_sys::WebPAnimEncoder,
    options: libwebp_sys::WebPAnimEncoderOptions,
    /// Whether the caller allowed mixed lossy/lossless frames. libwebp's
    /// option only takes effect when the first frame is lossy.
    allow_mixed: bool,
    width: u32,
    height: u32,
    config: EncoderConfig,
    #[cfg(feature = "icc")]
    icc_profile: Option<Vec<u8>>,
}

// SAFETY: WebPAnimEncoder is thread-safe for single-threaded access
#[cfg(feature = "encode")]
unsafe impl Send for AnimationEncoder {}

#[cfg(feature = "encode")]
impl AnimationEncoder {
    /// Create a new animation encoder that loops forever, with libwebp's
    /// default options: every frame is encoded exactly as its config says
    /// (lossy, or lossless after [`set_lossless(true)`](Self::set_lossless)).
    pub fn new(width: u32, height: u32) -> Result<Self> {
        Self::with_options(width, height, false, 0)
    }

    /// Create a new animation encoder with options.
    ///
    /// # Arguments
    ///
    /// * `width` - Canvas width
    /// * `height` - Canvas height
    /// * `allow_mixed` - Let libwebp encode each lossy frame lossless instead
    ///   when that is smaller. It never makes a lossless frame lossy: when the
    ///   first frame is lossless the option is off for the whole animation,
    ///   and adding a lossless frame after a lossy first frame with
    ///   `allow_mixed` on is an error, since libwebp would then pick lossy or
    ///   lossless for it by size.
    /// * `loop_count` - Animation loop count (0 = infinite), at most 65535
    ///   (the ANIM chunk's 16-bit field).
    pub fn with_options(
        width: u32,
        height: u32,
        allow_mixed: bool,
        loop_count: u32,
    ) -> Result<Self> {
        if width == 0 || height == 0 || width > 16383 || height > 16383 {
            return Err(at!(Error::InvalidInput("invalid dimensions".into())));
        }
        if loop_count > u32::from(u16::MAX) {
            return Err(at!(Error::InvalidInput(format!(
                "loop count must be at most {}, got {loop_count}",
                u16::MAX
            ))));
        }

        let mut options = core::mem::MaybeUninit::<libwebp_sys::WebPAnimEncoderOptions>::zeroed();
        let ok = unsafe {
            libwebp_sys::WebPAnimEncoderOptionsInitInternal(
                options.as_mut_ptr(),
                libwebp_sys::WEBP_MUX_ABI_VERSION as i32,
            )
        };
        if ok == 0 {
            return Err(at!(Error::InvalidConfig(
                "failed to init encoder options".into(),
            )));
        }
        let mut options = unsafe { options.assume_init() };
        options.anim_params.loop_count = loop_count as i32;

        Ok(Self {
            encoder: ptr::null_mut(),
            options,
            allow_mixed,
            width,
            height,
            config: EncoderConfig::default(),
            #[cfg(feature = "icc")]
            icc_profile: None,
        })
    }

    /// Set encoding quality.
    pub fn set_quality(&mut self, quality: f32) {
        self.config.quality = quality;
    }

    /// Set content-aware preset.
    pub fn set_preset(&mut self, preset: Preset) {
        self.config.preset = preset;
    }

    /// Enable lossless compression for all frames.
    pub fn set_lossless(&mut self, lossless: bool) {
        self.config.lossless = lossless;
    }

    /// Encode the frames added from now on with `config` (every field:
    /// quality, method, preset, lossless, alpha, filters, ...).
    pub fn set_config(&mut self, config: EncoderConfig) {
        self.config = config;
    }

    /// Set the canvas background colour stored in the ANIM chunk, as
    /// `0xAARRGGBB` (the value [`AnimationInfo::bgcolor`] reports). The
    /// default is `0xFFFFFFFF`, opaque white. WebP viewers may ignore it.
    ///
    /// Fails after the first frame was added: libwebp fixes its options when
    /// the encoder is created.
    pub fn set_background_color(&mut self, argb: u32) -> Result<()> {
        self.check_no_frames("set_background_color")?;
        self.options.anim_params.bgcolor = argb;
        Ok(())
    }

    /// Set how often libwebp may insert keyframes (frames that don't depend
    /// on earlier ones), in frames.
    ///
    /// - `max == 0`: no keyframes after the first frame (`min` must be 0).
    /// - `max == 1`: every frame is a keyframe (`min` must be 0).
    /// - otherwise a keyframe at most every `max` frames and at least `min`
    ///   frames apart: `max / 2 + 1 <= min < max` and `max - min <= 30`.
    ///
    /// Values outside these rules are an error; libwebp would silently
    /// change them. The default is libwebp's: no keyframes after the first
    /// frame, the same as `max == 0`. Fails after the first frame.
    pub fn set_keyframe_interval(&mut self, min: u32, max: u32) -> Result<()> {
        self.check_no_frames("set_keyframe_interval")?;
        let valid = match max {
            0 | 1 => min == 0,
            _ => min < max && min > max / 2 && max - min <= 30 && max <= i32::MAX as u32,
        };
        if !valid {
            return Err(at!(Error::InvalidInput(format!(
                "invalid keyframe interval min {min}, max {max}: need min 0 for max 0 or 1, \
                 else max / 2 + 1 <= min < max and max - min <= 30"
            ))));
        }
        self.options.kmin = min as i32;
        self.options.kmax = max as i32;
        Ok(())
    }

    /// Set libwebp's keyframe options unchecked; libwebp adjusts invalid
    /// values. For the `webp-animation` compatibility shim, which passes
    /// them through the same way.
    pub(crate) fn set_keyframe_interval_unchecked(&mut self, kmin: i32, kmax: i32) {
        self.options.kmin = kmin;
        self.options.kmax = kmax;
    }

    fn check_no_frames(&self, what: &str) -> Result<()> {
        if self.encoder.is_null() {
            Ok(())
        } else {
            Err(at!(Error::InvalidConfig(format!(
                "{what} must be called before the first frame is added"
            ))))
        }
    }

    /// Set ICC profile to embed.
    #[cfg(feature = "icc")]
    pub fn set_icc_profile(&mut self, profile: Vec<u8>) {
        self.icc_profile = Some(profile);
    }

    /// Add a frame with typed pixel data.
    ///
    /// This is the preferred method for type-safe frame addition with rgb crate types.
    ///
    /// # Supported Types
    /// - [`rgb::RGBA8`] - 4-channel RGBA
    /// - [`rgb::RGB8`] - 3-channel RGB
    /// - [`rgb::alt::BGRA8`] - 4-channel BGRA (Windows/GPU native)
    /// - [`rgb::alt::BGR8`] - 3-channel BGR (OpenCV)
    ///
    /// # Arguments
    ///
    /// * `pixels` - Frame pixel data
    /// * `timestamp_ms` - Frame timestamp in milliseconds from animation start
    pub fn add_frame<P: EncodePixel>(&mut self, pixels: &[P], timestamp_ms: i32) -> Result<()> {
        let bpp = P::LAYOUT.bytes_per_pixel();
        let data = unsafe {
            core::slice::from_raw_parts(
                pixels.as_ptr() as *const u8,
                pixels.len().saturating_mul(bpp),
            )
        };
        self.add_frame_internal(data, timestamp_ms, P::LAYOUT)
    }

    /// Add a frame with RGBA byte data.
    ///
    /// # Arguments
    ///
    /// * `data` - Frame pixel data (RGBA, 4 bytes per pixel)
    /// * `timestamp_ms` - Frame timestamp in milliseconds from animation start
    pub fn add_frame_rgba(&mut self, data: &[u8], timestamp_ms: i32) -> Result<()> {
        self.add_frame_internal(data, timestamp_ms, PixelLayout::Rgba)
    }

    /// Add a frame with RGB byte data (no alpha).
    ///
    /// # Arguments
    ///
    /// * `data` - Frame pixel data (RGB, 3 bytes per pixel)
    /// * `timestamp_ms` - Frame timestamp in milliseconds from animation start
    pub fn add_frame_rgb(&mut self, data: &[u8], timestamp_ms: i32) -> Result<()> {
        self.add_frame_internal(data, timestamp_ms, PixelLayout::Rgb)
    }

    /// Add a frame with BGRA byte data.
    ///
    /// BGRA is the native format on Windows and some GPU APIs.
    ///
    /// # Arguments
    ///
    /// * `data` - Frame pixel data (BGRA, 4 bytes per pixel)
    /// * `timestamp_ms` - Frame timestamp in milliseconds from animation start
    pub fn add_frame_bgra(&mut self, data: &[u8], timestamp_ms: i32) -> Result<()> {
        self.add_frame_internal(data, timestamp_ms, PixelLayout::Bgra)
    }

    /// Add a frame with BGR byte data (no alpha).
    ///
    /// BGR is common in OpenCV and some image libraries.
    ///
    /// # Arguments
    ///
    /// * `data` - Frame pixel data (BGR, 3 bytes per pixel)
    /// * `timestamp_ms` - Frame timestamp in milliseconds from animation start
    pub fn add_frame_bgr(&mut self, data: &[u8], timestamp_ms: i32) -> Result<()> {
        self.add_frame_internal(data, timestamp_ms, PixelLayout::Bgr)
    }

    /// Add a full-canvas, sRGB RGB8, RGBA8, BGR8 or BGRA8 frame.
    ///
    /// The timestamp is the frame start in milliseconds. Strided views
    /// borrow their input when all rows are in a single band.
    pub fn add_frame_pixels(
        &mut self,
        pixels: zenpixels::PixelView<'_>,
        timestamp_ms: i32,
    ) -> Result<()> {
        if (pixels.width(), pixels.height()) != (self.width, self.height) {
            return Err(at!(Error::InvalidInput(
                "frame does not match the animation canvas".into()
            )));
        }
        let layout = PixelLayout::from_format(pixels.format())?;
        if pixels.format() != &layout.format() || !pixels.orientation().is_identity() {
            return Err(at!(Error::InvalidInput(
                "typed animation frames require sRGB pixels in display orientation".into()
            )));
        }
        let (bytes, stride) = crate::types::packed_bytes(&pixels)?;
        crate::ffi::validate::stride_fits_i32(stride, "animation pixels")?;
        self.add_frame_strided(&bytes, timestamp_ms, layout, stride as u32)
    }

    fn add_frame_internal(
        &mut self,
        data: &[u8],
        timestamp_ms: i32,
        layout: PixelLayout,
    ) -> Result<()> {
        let stride = self.width * layout.bytes_per_pixel() as u32;
        self.add_frame_strided(data, timestamp_ms, layout, stride)
    }

    fn add_frame_strided(
        &mut self,
        data: &[u8],
        timestamp_ms: i32,
        layout: PixelLayout,
        stride: u32,
    ) -> Result<()> {
        crate::encode::validate_buffer_size_stride(
            data.len(),
            self.width,
            self.height,
            stride,
            layout.bytes_per_pixel() as u32,
        )?;

        let webp_config = self.config.to_libwebp()?;
        if self.encoder.is_null() {
            // `allow_mixed` makes libwebp try both lossy and lossless for
            // every frame, lossless-configured ones included, so it is only
            // enabled when the first frame is lossy.
            self.options.allow_mixed = (self.allow_mixed && !self.config.lossless) as i32;
            self.encoder = unsafe {
                libwebp_sys::WebPAnimEncoderNewInternal(
                    self.width as i32,
                    self.height as i32,
                    &self.options,
                    libwebp_sys::WEBP_MUX_ABI_VERSION as i32,
                )
            };
            if self.encoder.is_null() {
                return Err(at!(Error::OutOfMemory));
            }
        } else if self.options.allow_mixed != 0 && self.config.lossless {
            return Err(at!(Error::InvalidConfig(
                "a lossless frame can't follow a lossy first frame when allow_mixed is on: \
                 libwebp would encode it lossy if that were smaller"
                    .into(),
            )));
        }

        // Use webpx's zeroed RAII wrapper, not
        // `libwebp_sys::WebPPicture::new()`: the generated helper starts from
        // uninitialized memory, but bindgen exposes libwebp's reserved fields
        // as normal Rust fields. If libwebp leaves any of those fields
        // untouched, `assume_init` would construct an invalid Rust value.
        let mut picture = Picture::new()?;
        picture.inner_mut().width = self.width as i32;
        picture.inner_mut().height = self.height as i32;
        picture.inner_mut().use_argb = 1;

        let stride = stride as i32;
        let import_ok = unsafe {
            match layout {
                PixelLayout::Rgba => {
                    crate::ffi::picture::import_rgba(picture.as_mut_ptr(), data, stride as usize)
                }
                PixelLayout::Rgb => {
                    libwebp_sys::WebPPictureImportRGB(picture.as_mut_ptr(), data.as_ptr(), stride)
                }
                PixelLayout::Bgra => {
                    libwebp_sys::WebPPictureImportBGRA(picture.as_mut_ptr(), data.as_ptr(), stride)
                }
                PixelLayout::Bgr => {
                    libwebp_sys::WebPPictureImportBGR(picture.as_mut_ptr(), data.as_ptr(), stride)
                }
            }
        };

        if import_ok == 0 {
            return Err(at!(Error::OutOfMemory));
        }

        let ok = unsafe {
            libwebp_sys::WebPAnimEncoderAdd(
                self.encoder,
                picture.as_mut_ptr(),
                timestamp_ms,
                &webp_config,
            )
        };

        if ok == 0 {
            return Err(at!(Error::AnimationError(
                self.last_error("failed to add frame")
            )));
        }

        Ok(())
    }

    /// libwebp's message for the last failed call, or `fallback`.
    fn last_error(&self, fallback: &str) -> alloc::string::String {
        let msg = unsafe {
            let ptr = libwebp_sys::WebPAnimEncoderGetError(self.encoder);
            if ptr.is_null() {
                None
            } else {
                core::ffi::CStr::from_ptr(ptr).to_str().ok()
            }
        };
        match msg {
            Some(m) if !m.is_empty() => m.into(),
            _ => fallback.into(),
        }
    }

    /// Finish encoding and return the WebP data.
    ///
    /// libwebp merges consecutive identical frames (adding their
    /// durations), and when only one frame remains it writes a still image
    /// (`OptimizeSingleFrame`): a one-frame animation displays the same as a
    /// still, so no ANIM/ANMF chunks, duration or loop count are stored.
    /// Decoding such a file with [`AnimationDecoder`] yields one frame of
    /// 0 ms and `loop_count` 1, libwebp's values for a still image.
    ///
    /// # Arguments
    ///
    /// * `end_timestamp_ms` - End timestamp (determines duration of last frame)
    pub fn finish(self, end_timestamp_ms: i32) -> Result<Vec<u8>> {
        if self.encoder.is_null() {
            return Err(at!(Error::InvalidInput("animation has no frames".into())));
        }
        // Add NULL frame to signal end
        let ok = unsafe {
            libwebp_sys::WebPAnimEncoderAdd(
                self.encoder,
                ptr::null_mut(),
                end_timestamp_ms,
                ptr::null(),
            )
        };

        if ok == 0 {
            return Err(at!(Error::AnimationError(
                self.last_error("failed to finalize animation")
            )));
        }

        // Assemble the animation
        let mut webp_data = libwebp_sys::WebPData::default();
        let ok = unsafe { libwebp_sys::WebPAnimEncoderAssemble(self.encoder, &mut webp_data) };

        if ok == 0 {
            return Err(at!(Error::AnimationError(
                self.last_error("failed to assemble animation")
            )));
        }

        let result = unsafe {
            if webp_data.bytes.is_null() || webp_data.size == 0 {
                return Err(at!(Error::AnimationError("empty output".into())));
            }
            let slice = core::slice::from_raw_parts(webp_data.bytes, webp_data.size);
            let vec = slice.to_vec();
            libwebp_sys::WebPDataClear(&mut webp_data);
            vec
        };

        // Embed ICC profile if set
        #[cfg(feature = "icc")]
        if let Some(ref icc) = self.icc_profile {
            return crate::mux::embed_icc(&result, icc);
        }

        Ok(result)
    }
}

#[cfg(feature = "encode")]
impl Drop for AnimationEncoder {
    fn drop(&mut self) {
        if !self.encoder.is_null() {
            unsafe {
                libwebp_sys::WebPAnimEncoderDelete(self.encoder);
            }
        }
    }
}

#[cfg(all(test, feature = "encode"))]
mod tests {
    use super::*;

    #[test]
    fn test_animation_encoder_creation() {
        let encoder = AnimationEncoder::new(100, 100);
        assert!(encoder.is_ok());
    }

    #[test]
    fn test_animation_encoder_invalid_dimensions() {
        assert!(AnimationEncoder::new(0, 100).is_err());
        assert!(AnimationEncoder::new(100, 0).is_err());
        assert!(AnimationEncoder::new(20000, 100).is_err());
    }
}
