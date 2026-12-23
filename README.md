# webpx

<!-- crates.io:skip-start -->
[![CI](https://img.shields.io/github/actions/workflow/status/imazen/webpx/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/imazen/webpx/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/webpx?style=flat-square)](https://crates.io/crates/webpx)
[![lib.rs](https://img.shields.io/crates/v/webpx?style=flat-square&label=lib.rs&color=blue)](https://lib.rs/crates/webpx)
[![docs.rs](https://img.shields.io/docsrs/webpx?style=flat-square)](https://docs.rs/webpx)
[![license](https://img.shields.io/crates/l/webpx?style=flat-square)](#license)
<!-- crates.io:skip-end -->

**For new projects, use [`zenwebp`](https://github.com/imazen/zenwebp)** — a pure safe-Rust WebP codec that decodes and encodes faster than libwebp, with smaller higher-quality lossy files and matching-to-smaller lossless files ([75-image study](https://github.com/imazen/zenwebp/blob/main/benchmarks/vs_libwebp_2026-12-20.md)), with the same `zencodec 0.2` / `zenpixels 0.6` API (`zenwebp` is AGPL-3.0 or commercial; `webpx` is MIT / Apache-2.0).

`webpx` wraps Google's [libwebp](https://chromium.googlesource.com/webm/libwebp) C library (FFI) with resource limits, cooperative cancellation, animation, metadata, and streaming for projects that specifically need libwebp (Imazen support Tier 3 — best-effort).

## Quick start

```toml
[dependencies]
webpx = "0.5.1"
# Optional: features = ["zencodec", "animation", "icc", "streaming"]
```

### Decode & encode (native API)

```rust
use webpx::{Encoder, Unstoppable, decode_rgba};

// Decode WebP bytes to packed RGBA8 (enforces Limits::default()).
let (rgba, width, height) = decode_rgba(&webp_bytes)?;

// Encode packed RGBA8 to lossy WebP (quality 0.0..=100.0).
let webp = Encoder::new_rgba(&rgba, width, height)
    .quality(85.0)
    .encode(Unstoppable)?;
# Ok::<(), webpx::At<webpx::Error>>(())
```

Pixels are returned in stored order (use `ImageInfo::from_webp(&bytes)?.orientation` or `DecoderConfig::new().apply_orientation(true)` for EXIF orientation). RGB, BGRA, BGR, and YUV variants are available on both sides — see [docs.rs/webpx](https://docs.rs/webpx).

### Portable `zencodec` API (1-line swappable with `zenwebp`)

Enable `features = ["zencodec"]` to program against [`zencodec`](https://docs.rs/zencodec) 0.2 and [`zenpixels`](https://docs.rs/zenpixels) 0.6 — the exact same surface `zenwebp 0.5` implements:

```rust
use webpx::zencodec::{WebpDecoderConfig, WebpEncoderConfig};
use zencodec::encode::{EncodeJob, Encoder, EncoderConfig};
use zenpixels::{PixelFormat, PixelView};

let cfg = WebpEncoderConfig::lossy().with_calibrated_quality(85.0).with_effort(6);
let view = PixelView::new(&rgba, width, height, (width * 4) as usize, PixelFormat::RGBA8_SRGB)?;
let webp = cfg.job().encoder()?.encode(view)?.into_vec();

let decoded = WebpDecoderConfig::new().decode(&webp)?;
# Ok::<(), Box<dyn std::error::Error>>(())
```

## Migrating to `zenwebp`

### Using `zencodec` (one-line swap)

`webpx::zencodec` and `zenwebp::zencodec` share `WebpEncoderConfig`, `WebpDecoderConfig`, `WebpDecodeJob`, `At<zencodec::CodecError>`, and native opaque-`RGB8` / alpha-`RGBA8` decode defaults. Change only the dependency and import:

```toml
# Cargo.toml
# webpx = { version = "0.5", features = ["zencodec"] }
zenwebp = "0.5"
```

```rust
// Change one line:
// use webpx::zencodec::{WebpDecoderConfig, WebpEncoderConfig};
use zenwebp::zencodec::{WebpDecoderConfig, WebpEncoderConfig};
```

See [`examples-crates/zencodec-swap-demo`](https://github.com/imazen/webpx/tree/main/examples-crates/zencodec-swap-demo) for a runnable binary that compiles the exact same `main()` against either crate.

### Native requests

A reusable config supplies the policy. The request borrows the input and any metadata.
This byte request example uses the same calls in webpx and zenwebp 0.5.

```rust
use webpx::{DecodeConfig, DecodeRequest, EncodeRequest, LosslessConfig, PixelLayout};

let source = [211, 35, 17, 0, 25, 178, 99, 255];
let config = LosslessConfig::new().with_exact(true);
let webp = EncodeRequest::lossless(&config, &source, PixelLayout::Rgba8, 2, 1)
    .encode()?;
let (rgba, width, height) = DecodeRequest::new(&DecodeConfig::default(), &webp)
    .decode_rgba()?;
assert_eq!((width, height), (2, 1));
assert_eq!(rgba, source);
# Ok::<(), webpx::At<webpx::Error>>(())
```

Use `DecodeRequest::decode()` or `oneshot::decode()` for a `zenpixels::PixelBuf`.
Pass its view to `EncodeRequest::lossless_view` to keep the layout and stride with the pixels.
These methods follow zenwebp's upcoming typed-pixel API.

```rust
use webpx::{EncodeRequest, LosslessConfig, oneshot};

let pixels = oneshot::decode(&webp)?;
let config = LosslessConfig::new().with_exact(true);
let encoded = EncodeRequest::lossless_view(&config, pixels.as_view()).encode()?;
# Ok::<(), webpx::At<webpx::Error>>(())
```

Existing `Encoder`, `Decoder`, `DecoderConfig`, root byte decoders and `imgref`
helpers continue to work.

| Surface | libwebp-backed behavior |
|---|---|
| Packed pixels | `PixelView` accepts 8-bit RGB, RGBA, BGR and BGRA with full-range sRGB or an active RGB ICC profile. Choose an explicit conversion for linear, high-precision or other inputs. |
| Planar pixels | `lossy_planar` borrows centered or unspecified-siting U8 YCbCr 4:2:0, with optional straight alpha. Tight planes borrow their storage. Padded or banded planes are packed to a common chroma stride. `decode_planar` returns BT.601 narrow-range planes. |
| Metadata | The `icc` feature enables `metadata::{embed, icc_profile, exif, xmp}` and typed readback of embedded ICC. Raw byte decode remains available for ICC-tagged files on minimal builds. |
| Animation | Use `zencodec` for portable frame durations. The native `AnimationEncoder::add_frame_pixels` takes full-canvas frames and start timestamps. The native decoder reports end timestamps. |
| Limits and cancellation | Defaults follow webpx's limits. libwebp's encoder caps dimensions at 16,383 per axis. Native decode checks the stop token around the synchronous call. Native encode also checks libwebp callbacks. |
| Encoder tuning | libwebp exposes SharpYUV on/off and controls its parameters internally. zenwebp exposes SharpYUV under its expert feature. Backend-specific quality, rate control, metric targeting and memory budgets differ. |

`webpx` returns its own traced native errors. Shared error categories are available
through `zencodec::CodecError`. Backend options such as exact crop and scale
remain available through `DecoderConfig`.

## Upgrading `webpx` 0.4.x → 0.5

`webpx 0.5` updates to **`zencodec 0.2`** and **`zenpixels 0.6`** (matching `zenwebp 0.5`). Native callers only need to note that `webpx::Orientation` is now `zenpixels 0.6`'s type and still decodes of animated WebP files return the first composited frame.

For `zencodec` callers:
- **Pixel types:** `PixelDescriptor` / `PixelSlice` / `PixelBuffer` → `PixelFormat` / `PixelView` / `PixelBuf`; `supported_descriptors()` → `supported_pixel_formats()`.
- **Quality & lossless:** moved off the `EncoderConfig` trait; use `WebpEncoderConfig::with_calibrated_quality` / `with_lossless_mode` or `EncoderConfig::with_fidelity`.
- **Job builders:** `with_stop(StopToken)` → `with_pulse(SharedPulse)`; `with_metadata` → `with_unfiltered_metadata`.
- **Errors:** trait impls return `At<zencodec::CodecError>` (recover the inner error via `e.error().detail().and_then(|d| d.downcast_ref::<webpx::Error>())`).
- **Default decode layout:** opaque stills decode to native `RGB8` (alpha stills to `RGBA8`) when no pixel format preference is set.
- **Animations & row encoding:** `push_frame` takes `FrameDuration` and returns the written duration; use `buffered_row_encoder` (libwebp encodes whole frames).

## Untrusted input: limits & cancellation

Every decode entry point enforces `Limits::default()` (64 MP/frame, 256 MP cumulative, 64 MiB input, 4096 frames, 4 MiB metadata, 256 MiB output) before libwebp allocates. Override with `Limits::default().with_max_pixels(...)`, or pass `Limits::none()` for trusted input.

```rust
use webpx::{Decoder, DecoderConfig, Limits};

let limits = Limits::default().with_max_pixels(16 * 1024 * 1024);
let (pixels, w, h) = Decoder::new(&webp_data)?
    .config(DecoderConfig::new().limits(limits))
    .decode_rgba_raw()?;
# Ok::<(), webpx::At<webpx::Error>>(())
```

Encoding accepts any [`enough::Stop`](https://docs.rs/enough) token (`Unstoppable` disables cancellation; see [`almost-enough`](https://docs.rs/almost-enough) for timeouts and atomic flags). Note that `Limits` guards against DoS, not C memory-safety bugs — for pure safe-Rust memory safety, use [`zenwebp`](https://github.com/imazen/zenwebp).

## Optional capabilities & migration shims

- **Crop, scale, presets & stats:** `Decoder::crop` / `scale`, `Encoder::preset(Preset::Photo)`, `EncoderConfig::encode_rgba_with_stats`.
- **Animation (`animation`):** `AnimationEncoder` / `AnimationDecoder` with per-frame timestamps and `Limits`.
- **Metadata (`icc`):** `embed_icc`, `get_icc_profile_with_limits` (and EXIF / XMP equivalents).
- **Incremental streaming (`streaming`):** `StreamingDecoder` / `StreamingEncoder` for chunked network reads.
- **Drop-in crate shims:** `use webpx::compat::webp::{Encoder, Decoder}` (from `webp`) and `use webpx::compat::webp_animation::{Encoder, Decoder}` (from `webp-animation`).

See [docs.rs/webpx](https://docs.rs/webpx) for complete API examples.

## Features & platforms

| Feature | Default | Purpose |
|---|---|---|
| `decode`, `encode`, `std` | yes | Core decode/encode (`default-features = false` supports `no_std` + `alloc`, still requires a C toolchain). |
| `zencodec` | no | [`zencodec`](https://docs.rs/zencodec) 0.2 + [`zenpixels`](https://docs.rs/zenpixels) 0.6 traits (aligned with `zenwebp 0.5`; enables `icc` + `zenmeta`). |
| `animation`, `icc`, `streaming` | no | Animated WebP, ICC/EXIF/XMP muxing, incremental decode/encode. |

Supports Linux, macOS, Windows (x64 / ARM64), `wasm32-unknown-emscripten`, and MIPS DSP. Requires Rust 1.89+. For native `wasm32-unknown-unknown` without C/Emscripten, use [`zenwebp`](https://github.com/imazen/zenwebp).

## License

Dual-licensed under [Apache-2.0](https://github.com/imazen/webpx/blob/main/LICENSE-APACHE) or [MIT](https://github.com/imazen/webpx/blob/main/LICENSE-MIT), at your option.

## AI-generated code notice

Developed with AI coding assistance. Not all code has been manually line-reviewed; review critical paths before production use.
