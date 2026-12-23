//! # webpx
//!
//! For new projects, use [`zenwebp`](https://github.com/imazen/zenwebp) — a pure
//! safe-Rust WebP codec that decodes and encodes faster than libwebp, with
//! smaller higher-quality lossy files and matching-to-smaller lossless files,
//! and the same `zencodec` 0.2 / `zenpixels` 0.6 API. `webpx` provides WebP
//! encoding and decoding through libwebp (FFI), with ICC profiles, streaming,
//! and animation support.
//!
//! `webpx` provides ergonomic Rust bindings to Google's libwebp library
//! (FFI to the upstream C codebase).
//!
//! **For new projects, use [`zenwebp`](https://github.com/imazen/zenwebp)
//! instead.** `zenwebp` is a pure safe-Rust reimplementation of libwebp —
//! equally or more capable than `webpx` on every axis (full feature parity:
//! lossy / lossless, animation, alpha, ICC / EXIF / XMP, streaming, presets,
//! limits), with native `wasm32-unknown-unknown` support that `webpx` cannot
//! offer (libwebp requires emscripten) and zero FFI / unsafe-code memory-safety
//! exposure.
//!
//! In zenwebp's reproducible 75-image study against CMake Release
//! libwebp 1.6.0 (full SSE2/SSE4.1/AVX2 runtime dispatch, single-threaded),
//! zenwebp decodes bit-exact and faster (`1.03–1.05×` lossy, `1.04–1.05×`
//! lossless), encodes faster at default/high-quality lossy (`1.03–1.05×` at
//! `m4`–`m6`) and lossless (`1.17–1.68×` at `m0`–`m6 q75`), produces
//! `3.4–4.4%` smaller lossy files at equal perceptual quality across five
//! independent perceptual metrics (`m5` beats `libwebp m6` at `1.97×` speed),
//! and matches or beats libwebp on lossless file size (`-4.86%` at `m0`,
//! `+0.00%` at `m4`, `-0.16%` at `m6`).
//! See [`vs_libwebp_2026-12-20.md`](https://github.com/imazen/zenwebp/blob/main/benchmarks/vs_libwebp_2026-12-20.md).
//!
//! webpx is Imazen support Tier 3 (best-effort), because zenwebp is the
//! better alternative.
//!
//! The security argument is concrete: libwebp has a documented history
//! of high-severity vulnerabilities (most notably CVE-2023-4863, an
//! actively-exploited 0-click heap overflow patched out of band in
//! every major browser), and every libwebp wrapper that has been
//! audited — webpx included — has shipped soundness bugs (versions
//! 0.1.0–0.1.4 are yanked; 0.2.0 + 0.2.1 fixed multiple FFI issues
//! found across two parallel audits). `zenwebp`'s pure-safe-Rust
//! implementation does not have that exposure.
//!
//! `webpx` is maintained for users whose application already links
//! libwebp through another path (existing C / C++ code, system
//! package), who specifically need libwebp's MIPS DSP code paths, or
//! who have benchmarked their content and confirmed libwebp wins.
//!
//! webpx began as a parity oracle in zenwebp's development — a faithful
//! libwebp wrapper used to validate the pure-Rust port — which is why
//! the two crates share a `zencodec` surface.
//!
//! webpx offers:
//!
//! - **Static Images**: Encode/decode RGB, RGBA, and YUV formats with lossy or lossless compression
//! - **Animations**: Create and decode animated WebP files frame-by-frame or in batch
//! - **Metadata**: Embed and extract ICC color profiles, EXIF, and XMP data
//! - **Streaming**: Incremental decoding for large files or network streams
//! - **Presets**: Content-aware optimization (Photo, Picture, Drawing, Icon, Text)
//! - **Advanced Config**: Full control over compression parameters, alpha handling, and more
//!
//! ## Quick Start
//!
//! ```rust
//! use webpx::{Encoder, Unstoppable};
//!
//! // Create a small 2x2 RGBA image (red, green, blue, white)
//! let rgba_data: Vec<u8> = vec![
//!     255, 0, 0, 255,    // red
//!     0, 255, 0, 255,    // green
//!     0, 0, 255, 255,    // blue
//!     255, 255, 255, 255 // white
//! ];
//!
//! // Encode to WebP (lossy, quality 85)
//! let webp_bytes = Encoder::new_rgba(&rgba_data, 2, 2)
//!     .quality(85.0)
//!     .encode(Unstoppable)?;
//!
//! // Decode back to RGBA
//! let (pixels, width, height) = webpx::decode_rgba(&webp_bytes)?;
//! assert_eq!((width, height), (2, 2));
//! # Ok::<(), webpx::At<webpx::Error>>(())
//! ```
//!
//! ## Orientation
//!
//! WebP decoding never rotates or flips: every decode function returns
//! pixels in stored order. A camera image may carry an EXIF Orientation tag
//! saying how to display them; [`ImageInfo::orientation`] (and
//! `AnimationInfo::orientation` with the `animation` feature) reports it.
//! Set [`DecoderConfig::apply_orientation`] to get pixels the way they are
//! meant to be displayed, or decode through the `zencodec` layer with
//! `OrientationHint::Correct`.
//!
//! ## Decoding untrusted input
//!
//! [`Limits::default()`] applies opinionated production caps (64 MP per
//! frame, 256 MP cumulative, 16383×16383, 64 MiB input, 4096 frames,
//! 5 min animation, 4 MiB metadata, 256 MiB output), and every
//! decode-side entry point enforces them unless you opt out — the free
//! functions (`decode_rgba`, `decode_yuv`, `get_icc_profile`, ...), the
//! `Decoder` builder, the `AnimationDecoder`, and the
//! `StreamingDecoder` alike. Override individual fields via the
//! `with_*` builders on top of `Limits::default()`, or pass
//! [`Limits::none()`] through the configurable paths
//! (`DecoderConfig::limits`, `AnimationDecoder::with_options_limits`,
//! `get_*_with_limits`, `StreamingDecoder::limits`) to opt out
//! entirely (only when the input source is fully trusted).
//!
//! ```rust,no_run
//! use webpx::{Decoder, DecoderConfig, Limits};
//!
//! // Tighter than default: 16 MP per frame for a thumbnail decoder.
//! let limits = Limits::default().with_max_pixels(16 * 1024 * 1024);
//!
//! let webp_data: &[u8] = &[];
//! let img = Decoder::new(webp_data)?
//!     .config(DecoderConfig::new().limits(limits))
//!     .decode_rgba()?;
//! # Ok::<(), webpx::At<webpx::Error>>(())
//! ```
//!
//! See the [`Limits`] type for the per-field enforcement matrix and the
//! `decode_with_limits` example for end-to-end usage across the static
//! decoder, animation decoder, and metadata extraction paths.
//!
//! ## Builder API
//!
//! For more control, use the builder pattern:
//!
//! ```rust,no_run
//! use webpx::{Encoder, Preset, Unstoppable};
//!
//! let rgba_data: &[u8] = &[0u8; 640 * 480 * 4]; // placeholder
//! let webp_bytes = Encoder::new_rgba(rgba_data, 640, 480)
//!     .preset(Preset::Photo)  // Optimize for photos
//!     .quality(85.0)          // 0-100, higher = better quality
//!     .method(4)              // 0-6, higher = slower but smaller
//!     .encode(Unstoppable)?;
//! # Ok::<(), webpx::At<webpx::Error>>(())
//! ```
//!
//! ## Feature Flags
//!
//! | Feature | Default | Description |
//! |---------|---------|-------------|
//! | `decode` | Yes | Decoding support |
//! | `encode` | Yes | Encoding support |
//! | `std` | Yes | Standard library (disable for no_std) |
//! | `animation` | No | Animated WebP support |
//! | `icc` | No | ICC/EXIF/XMP metadata |
//! | `streaming` | No | Incremental processing |
//!
//! ## no_std Support
//!
//! This crate supports `no_std` with `alloc`. Disable the `std` feature:
//!
//! ```toml
//! webpx = { version = "0.1", default-features = false, features = ["decode", "encode"] }
//! ```
//!
//! ## Compatibility Shims
//!
//! For easy migration from other WebP crates, see [`compat::webp`] and [`compat::webp_animation`].
//!
//! ## Error Handling
//!
//! All functions return `Result<T, At<Error>>` where [`At`] provides lightweight error
//! location tracking. See the [error module](crate::error) documentation for how to:
//! - Propagate traces with `.at()`
//! - Add your crate's info to traces with `at_crate!`
//! - Convert to plain errors with `.into_inner()`

#![cfg_attr(not(feature = "std"), no_std)]
#![deny(unsafe_op_in_unsafe_fn)]
#![warn(missing_docs)]

extern crate alloc;

// Define crate info for whereat traces (enables GitHub links)
whereat::define_at_crate_info!();

mod config;
pub mod error;
mod exif_orientation;
#[cfg(feature = "decode")]
mod orient;
// Only the metadata (`icc`) paths use all of it.
mod ffi;
mod limits;
#[cfg_attr(not(feature = "icc"), allow(dead_code))]
mod riff;
mod types;

#[cfg(feature = "zencodec")]
mod codec;

/// `zencodec` trait implementations.
///
/// Mirror of [`zenwebp::zencodec`](https://docs.rs/zenwebp/latest/zenwebp/zencodec/index.html);
/// use either crate interchangeably under the same call shape.
#[cfg(feature = "zencodec")]
pub mod zencodec {
    pub use crate::codec::{
        WebpAnimationFrameDecoder, WebpAnimationFrameEncoder, WebpDecodeJob, WebpDecoder,
        WebpDecoderConfig, WebpEncodeJob, WebpEncoder, WebpEncoderConfig, WebpStreamingDecoder,
    };
}

#[cfg(feature = "decode")]
mod decode;

#[cfg(feature = "encode")]
mod encode;

#[cfg(feature = "icc")]
mod mux;

#[cfg(feature = "streaming")]
mod streaming;

#[cfg(feature = "animation")]
mod animation;

pub mod heuristics;

pub mod compat;

#[cfg(any(feature = "decode", feature = "encode"))]
mod request;

#[cfg(feature = "decode")]
pub use request::{DecodeConfig, DecodeRequest, UpsamplingMethod};
#[cfg(feature = "encode")]
pub use request::{EncodeRequest, LosslessConfig, LossyConfig};
pub use types::ImageMetadata;
#[cfg(any(feature = "decode", feature = "encode"))]
pub use types::PixelLayout;

pub use how_far::{NoPulse, Pulse, StopOnly};

/// Native decoding errors retain the underlying libwebp error.
pub type DecodeError = Error;
/// Traced result of a native decode operation.
pub type DecodeResult<T> = Result<T>;
/// Native encoding errors retain the underlying libwebp error.
pub type EncodeError = Error;
/// Traced result of a native encode operation.
pub type EncodeResult<T> = Result<T>;

/// Read, write and remove container metadata.
#[cfg(feature = "icc")]
pub mod metadata {
    pub use crate::mux::{
        embed, embed_exif, embed_icc, embed_xmp, get_exif as exif, get_icc_profile as icc_profile,
        get_xmp as xmp, remove_exif, remove_icc, remove_xmp,
    };
}

/// One-shot native WebP decoding.
#[cfg(feature = "decode")]
pub mod oneshot {
    pub use crate::{
        decode_bgr, decode_bgr_into, decode_bgra, decode_bgra_into, decode_rgb, decode_rgb_into,
        decode_rgba, decode_rgba_into, decode_yuv as decode_yuv420,
    };

    /// Decode RGB8 or RGBA8 using the default resource limits.
    pub fn decode(data: &[u8]) -> crate::DecodeResult<zenpixels::PixelBuf> {
        crate::DecodeRequest::new(&crate::DecodeConfig::default(), data).decode()
    }
}

/// Native WebP decode settings and operations.
#[cfg(feature = "decode")]
pub mod decoder {
    pub use crate::oneshot::*;
    pub use crate::{
        DecodeConfig, DecodeError, DecodeRequest, DecodeResult, ImageInfo, Limits, UpsamplingMethod,
    };
}

// Re-exports
pub use config::{AlphaFilter, DecoderConfig, EncodeStats, EncoderConfig, ImageHint, Preset};
pub use error::{DecodingError, EncodingError, Error, MuxError, Result};
pub use limits::{LimitExceeded, Limits};
pub use types::{BitstreamFormat, ColorMode, ImageInfo, WebPData, YuvPlanes, YuvPlanesRef};
pub use zenpixels::Orientation;

// Re-export enough crate types for cooperative cancellation
pub use enough::{Stop, StopReason, Unstoppable};

// Re-export whereat types for error location tracking
pub use whereat::{At, ResultAtExt, at, at_crate};

#[cfg(feature = "decode")]
pub use decode::{
    Decoder, decode, decode_append, decode_bgr, decode_bgr_into, decode_bgra, decode_bgra_into,
    decode_into, decode_rgb, decode_rgb_into, decode_rgba, decode_rgba_into, decode_to_img,
    decode_yuv,
};
// DecodePixel trait is intentionally not exported - it's a sealed implementation detail.
// Users use concrete types (RGBA8, RGB8, etc.) with decode functions.

#[cfg(feature = "encode")]
pub use encode::Encoder;

#[cfg(feature = "icc")]
pub use mux::{
    embed_exif, embed_icc, embed_xmp, get_exif, get_exif_with_limits, get_icc_profile,
    get_icc_profile_with_limits, get_xmp, get_xmp_with_limits, remove_exif, remove_icc, remove_xmp,
};

#[cfg(feature = "streaming")]
pub use streaming::DecodeStatus;
#[cfg(all(feature = "streaming", feature = "decode"))]
pub use streaming::StreamingDecoder;
#[cfg(all(feature = "streaming", feature = "encode"))]
pub use streaming::StreamingEncoder;

#[cfg(feature = "animation")]
pub use animation::AnimationDecoder;
#[cfg(all(feature = "animation", feature = "encode"))]
pub use animation::AnimationEncoder;
#[cfg(feature = "animation")]
pub use animation::{AnimationInfo, Frame};

/// Library version information.
pub fn version() -> (u32, u32, u32) {
    let v = unsafe { libwebp_sys::WebPGetDecoderVersion() } as u32;
    ((v >> 16) & 0xff, (v >> 8) & 0xff, v & 0xff)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version() {
        let (major, minor, patch) = version();
        assert!(
            major >= 1,
            "Expected libwebp 1.x, got {}.{}.{}",
            major,
            minor,
            patch
        );
    }
}
