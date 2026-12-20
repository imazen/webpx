# Changelog

## [Unreleased]

### QUEUED BREAKING CHANGES

<!-- Not yet landed. Batch into a future breaking release once approved. -->

## [0.5.1] - 2026-12-20

### Added

- **Aligned `webpx::zencodec` API with `zenwebp::zencodec`:**
  - `WebpEncoderConfig`: added `with_preset`, `with_effort`, `with_effort_u32`,
    `generic_effort`, `inner_mut`, `with_exact`, `with_near_lossless`,
    `with_sns_strength`, `with_filter_strength`, `with_filter_sharpness`,
    `with_segments`, `with_target_size`, and `with_target_psnr`.
  - `WebpDecoderConfig`: added `inner`, `inner_mut`, `with_limits`,
    `with_dithering_strength`, `probe_header`, and `decode`.
  - `WebpDecodeJob`: added `with_preferred` (honored by `output_info`, `decoder`,
    `push_decoder`, `streaming_decoder`, and `animation_frame_decoder`).
  - `DecoderConfig`: added `with_dithering_strength(u8)` wiring libwebp's chroma
    `dithering_strength` option (matching `zenwebp::DecodeConfig`).
- **Streamlined README & migration guide:** Rewrote `README.md` (and generated
  `README.crates.md`) for progressive disclosure with a front-loaded `webpx` →
  `zenwebp` migration guide and `0.4 → 0.5` upgrade checklist; expanded
  `examples-crates/zencodec-swap-demo` to verify the full aligned surface across
  both crates.

### Fixed

- `WebpDecoderConfig::with_limits` (and `from_native(DecoderConfig::new().limits(...))`)
  now preserves configured limits when `WebpDecodeJob::with_limits` is not called,
  instead of resetting them to `ResourceLimits::none()`.

## [0.5.0] - 2026-12-20

### Breaking Changes

- Dependencies: `zencodec` 0.2 (was 0.1) and `zenpixels` 0.6 (was 0.2), the
  lines zenwebp 0.5 uses, so `webpx::zencodec` and `zenwebp::zencodec` stay
  swappable (`examples-crates/zencodec-swap-demo` builds against both).
  `webpx::Orientation` is now zenpixels 0.6's type. The `zencodec` feature
  adds `zenmeta` 0.1 (MIT/Apache) for the EXIF orientation rewrite on encode.
  Migration, following zencodec 0.2's API:
  - `PixelDescriptor`/`PixelSlice`/`PixelBuffer` are zenpixels'
    `PixelFormat`/`PixelView`/`PixelBuf`; `supported_descriptors()` is
    `supported_pixel_formats()`.
  - Quality and lossless left the `EncoderConfig` trait: use
    `WebpEncoderConfig::with_calibrated_quality` / `calibrated_quality` and
    `with_lossless_mode`, as in zenwebp, or the trait's `with_fidelity`.
  - Jobs take `with_pulse(SharedPulse)` (was `with_stop(StopToken)`);
    `with_metadata` is `with_unfiltered_metadata`.
  - Animation `push_frame` takes a `FrameDuration` and returns the duration
    written (whole milliseconds, at most 2^24-1); the job's pulse is now
    checked before each frame and at `finish`. `render_next_frame_to_sink`
    reports the frame's timing.
  - `WebpEncodeJob::row_encoder` is unsupported (libwebp encodes whole
    frames); `buffered_row_encoder` collects the rows and encodes at finish.
- zencodec: every trait impl's `type Error` is `At<zencodec::CodecError>`
  (the zencodec error envelope, as zenwebp uses) instead of
  `At<webpx::Error>`. The `webpx::Error` is the envelope's `detail()`, the
  category comes from `CategorizedError`, the codec name is `"webpx"`, and the
  `At` location trace is kept. Generic callers now recover the category after
  `dyn` erasure; code that matched `webpx::Error` from a zencodec call reads
  it with `e.error().detail().and_then(|d| d.downcast_ref::<webpx::Error>())`.
  zencodec-testkit's error-envelope and truncation-series checks pass.
  (`tests/zencodec_conformance.rs`)
- zencodec: with no usable format preference, a still decodes to its native
  layout, `RGB8` for an opaque file and `RGBA8` with alpha, as zenwebp does
  (it was always `RGBA8`). `output_info().native_format`, the push decoder
  and the streaming decoder follow; an explicit preference is still honored,
  and animations still decode to RGBA/BGRA (libwebp's animation decoder).
  (`tests/zencodec_decode_geometry.rs::default_format_follows_the_alpha_flag`)

### Fixed

- Native RGB/RGBA/BGRA/BGR decodes of an animated file return its first
  composited frame, as zenwebp's do: the `decode_*` free functions, the typed
  and `_into`/`_append` variants, the `Decoder` builder and
  `StreamingDecoder` (which buffers an animated stream and returns the frame
  from `finish`). libwebp's still decoders refuse animations, which webpx
  passed on as "bitstream error". `decode_yuv` still refuses them, as
  libwebp and zenwebp do; crop, scale, flip and the filter options are
  refused for animations; `StreamingDecoder::with_buffer` refuses an animated
  stream. (`tests/animated_still_decode.rs`)
- zencodec still decodes (`decode`, push decode, streaming) of an animated
  file return its first composited frame, as zenwebp's do and as zencodec
  expects; they failed with libwebp's "bitstream error". Crop, scale, flip
  and the other still-decoder options are refused for animations. The
  native API still refuses animations, like libwebp.
  (`tests/zencodec_integration.rs::still_decode_of_an_animation_is_its_first_frame`)
- Encoding rejects a NaN `quality` or `target_psnr` (and a negative
  `target_psnr`) with `Error::InvalidConfig`. libwebp 1.6.0's checks let NaN
  through to float-to-int casts that are undefined for NaN; on x86 the
  encode succeeded with an arbitrary setting. (libwebp fixed this after
  1.6.0, 6b1fa207c3.) (`tests/soundness.rs::nan_quality_and_target_psnr_are_rejected`)
- A crop of a lossy image returns exactly the pixels of that region of the
  full decode. libwebp rounds a lossy crop's origin down to even while keeping
  its size, so an odd `crop_left`/`crop_top` returned the region shifted one
  pixel up/left (alpha off by up to 255 on `lossy_alpha.webp`); and its fancy
  upsampler treats the crop edge as the image edge, which changed colours
  along it. webpx now decodes the region with a 2-pixel margin and trims it.
  An odd-origin lossy crop combined with scaling is an error, because the
  rounding can't be undone after scaling. (`tests/crop_exact.rs`)
- RGBA input at a non-4-byte-aligned address or stride no longer reaches
  libwebp: for ARGB pictures (lossless, animation frames) libwebp 1.6.0 reads
  RGBA rows through `uint32_t*`, undefined behaviour that UBSan reports at
  `dsp/lossless.c:465` and that faults on targets without unaligned loads
  (fixed upstream after 1.6.0, b31469df48). Such input is copied into an
  aligned buffer first. `just ubsan-alignment` runs the tests under the
  check. (`tests/soundness.rs::unaligned_rgba_input_encodes_like_aligned`)
- zencodec `WebpEncodeJob::with_canvas_size` and
  `WebpDecodeJob::with_start_frame_index` were the trait's no-op defaults.
  The canvas size is now the required frame size (a mismatching frame is an
  error at `push_frame`; an impossible canvas is rejected by
  `animation_frame_encoder`), and the animation decoder composites and drops
  the frames before the start index, so the first yielded frame is that
  frame, numbered from the index.
  (`tests/zencodec_integration.rs::{animation_canvas_size_is_enforced,
  animation_start_frame_index_skips_earlier_frames}`)
- zencodec animation frames use the whole encoder config. The animation
  encoder copied only quality and lossless into `AnimationEncoder`, so
  method/effort, preset, alpha quality, sharp YUV and every other setting
  were silently dropped for animations.
  (`tests/zencodec_integration.rs::animation_frames_use_the_full_encoder_config`)

### Added

- `DecoderConfig::apply_orientation(bool)`: `Decoder` returns pixels with the
  file's EXIF orientation applied (after crop, scale and `flip`), width and
  height swapped for 90°/270°. Default off (stored order). The `_into`,
  `decode_append` and `decode_yuv` paths reject it; through
  `zencodec::WebpDecoderConfig::from_native` it becomes
  `OrientationHint::Correct`. (`tests/native_orientation.rs`)
- `AnimationEncoder::set_config(EncoderConfig)`: every encoder setting for
  animation frames (it was quality, preset and lossless only).
- `AnimationEncoder::set_background_color(argb)`: the ANIM background colour
  (`0xAARRGGBB`, as `AnimationInfo::bgcolor` reports; default opaque white).
- `AnimationEncoder::set_keyframe_interval(min, max)`: libwebp's keyframe
  interval, with libwebp's rules checked instead of silently adjusted. Both
  setters fail once a frame was added. (`tests/animation_encoder.rs`)

### Fixed (compat)

- `compat::webp_animation` passes `EncoderOptions::{kmin, kmax}` to libwebp,
  as webp-animation does; they were ignored.
  (`tests/animation_encoder.rs::compat_keyframe_options_reach_libwebp`)

## [0.4.1] - 2026-10-25

### Behavior changes to check when upgrading

All are fixes, listed below; these are the ones existing callers can notice.

- `AnimationEncoder::new` no longer lets libwebp encode frames lossy when you
  asked for lossless (`allow_mixed` now off by default). (c3a18ed)
- zencodec: unsupported operations return `Error::Unsupported`, not
  `Error::InvalidConfig`; `output_info().native_format` is `RGBA8` for opaque
  files too (what `decoder(.., &[])` returns); decode reports the file's EXIF
  orientation instead of `Identity`. (20dd298, 259b1e0, 69e3796)
- Lossy crops return exactly the requested region (odd origins were shifted
  one pixel), and an odd-origin lossy crop combined with scaling is now an
  error.
- Still RGB-family decodes of an animated file (native and zencodec) return
  its first frame instead of an error; YUV decodes still refuse animations.
- `zenpixels` is a regular dependency; the `zencodec` feature enables `icc`.
  (4e5e455, f3d5913)

### Fixed

- zencodec decode keeps zenpixels' `At` location trace on buffer errors
  (`map_err_at`) instead of flattening it into a string. (71a9dfa, #17)
- `AnimationDecoder::decode_all` no longer overwrites the last frame's
  `duration_ms` with the previous frame's duration (or 100 ms for a one-frame
  animation). Every frame's duration is now the difference of libwebp's end
  timestamps, which equals its ANMF duration; 40/0/130 ms decoded as 40/0/0,
  250 ms as 100 (#18). (`tests/animation_timing.rs`) (ad83d6a)
- `AnimationDecoder::next_frame` now fills `Frame::duration_ms` (end timestamp
  minus the previous frame's) instead of always returning 0; `reset` restarts
  the timeline. The zencodec `WebpAnimationFrameDecoder::render_next_frame`
  goes through `next_frame`, so its `AnimationFrame::duration_ms` was 0 for
  every frame too. (`tests/animation_timing.rs::next_frame_durations_match_demux`) (6d9749d)
- `AnimationDecoder::next_frame` now enforces `Limits::max_animation_ms`
  (default 5 min). Only `decode_all` checked it, so frame-by-frame decoding,
  including the zencodec `render_next_frame` path, decoded past the cap.
  The deprecated `compat::webp_animation::DecoderIterator` maps errors to the
  end of iteration, so it now stops at the cap; `Decoder::decode` returns
  `DecodeFailed`. (`tests/animation_timing.rs::next_frame_enforces_max_animation_ms`) (13208d6)
- `AnimationDecoder` durations stay exact once libwebp's `int` end timestamp
  wraps (total animation past `i32::MAX` ms, ~24.8 days, reachable only with
  `Limits::none()`): the frame crossing the wrap reported 0 ms from a
  saturating subtraction. Durations are now the wrapping difference, which is
  the 24-bit ANMF duration, and `max_animation_ms` is checked against a `u64`
  running total. `Frame::timestamp_ms` is still libwebp's value.
  (`tests/animation_timing.rs::durations_survive_timestamp_wrap`) (b23a11b)
- zencodec `WebpAnimationFrameEncoder` accumulates timestamps with wrapping
  addition. Saturating at `u32::MAX` shortened the frame that crossed it
  (257 frames of 2^24 - 1 ms: last frame stored as 255 ms); libwebp takes
  the wrapping difference of successive timestamps.
  (`tests/zencodec_integration.rs::animation_durations_exact_past_u32_total`) (be122ff)
- zencodec decoding puts the file's ICC/EXIF/XMP into `ImageInfo` (`probe`,
  `Decode::decode`, the streaming decoder and the animation decoder). The
  decode capabilities advertised all three but no path attached them. The
  `zencodec` feature now enables `icc` (no new dependencies), which the
  advertised encode/decode metadata support already needed.
  (`tests/zencodec_integration.rs::decode_extracts_metadata_into_image_info`) (f3d5913)
- zencodec `Decode::decode` builds its `ImageInfo` from the file (as `probe`
  and zenwebp do), so `has_alpha` is the file's flag. It used the output
  layout: an opaque image decoded to RGBA reported alpha, a translucent one
  decoded to RGB reported none.
  (`tests/zencodec_integration.rs::still_decode_alpha_matches_probe`) (1aebdd9)
- zencodec `WebpAnimationFrameDecoder::render_next_frame` numbers frames
  0, 1, 2, … in `AnimationFrame::frame_index`; it passed 0 for every frame.
  (`tests/zencodec_integration.rs::animation_frames_report_index_and_duration`) (d508b6a)
- zencodec `WebpEncodeJob` implements `with_loop_count`. It fell through to
  the trait's no-op default, so every zencodec-encoded animation stored loop
  count 0 (forever) whatever the caller asked for. Counts above 65535 (the
  ANIM chunk's 16-bit field) are rejected by `animation_frame_encoder`.
  (`tests/zencodec_integration.rs::animation_loop_count_*`) (5f9d055)
- zencodec encode and decode capabilities report `animation()` when the
  `animation` feature is enabled; both reported false although the animation
  encoder and decoder work. (`tests/zencodec_integration.rs::capabilities_advertise_animation`) (634c217)
- zencodec `WebpAnimationFrameDecoder::info()` reports the file's VP8X alpha
  flag in `has_alpha`, matching `probe`; it hard-coded `true`, so opaque
  animations disagreed between the two paths.
  (`tests/zencodec_integration.rs::animation_alpha_matches_probe`) (43c1df9)
- zencodec animation encoding with a lossless config gives lossless frames.
  The encoder always set libwebp's `allow_mixed`, which encodes each frame
  lossy or lossless, whichever is smaller, so `WebpEncoderConfig::lossless()`
  animations decoded with changed pixels. `allow_mixed` is now set only for
  lossy configs.
  (`tests/zencodec_conformance.rs::lossless_animation_cross_path_equivalence`) (94a2af4)
- zencodec decode capabilities report `streaming()` when the `streaming`
  feature is enabled; it reported false although `streaming_decoder` works.
  (`tests/zencodec_conformance.rs::decode_capabilities_advertise_streaming`) (f0a4950)
- zencodec operations webpx doesn't support (row-level and pull encode, and
  animation or streaming when those features are off) fail with
  `Error::Unsupported`, which `CodecErrorExt::unsupported_operation()` finds;
  they returned `Error::InvalidConfig(String)`.
  (`tests/zencodec_conformance.rs::capability_honesty`) (20dd298)
- zencodec orientation. Decode (probe, `decode`, streaming, push-sink,
  animation) reports the file's EXIF orientation in `ImageInfo::orientation`
  (it was always `Identity`) and honors `DecodeJob::with_orientation`: under
  `Correct`, `CorrectAndTransform` and `ExactTransform` the pixels are
  transformed, the reported dimensions are the output's, and the reported
  orientation and the EXIF blob's tag become `Identity`, so nothing rotates
  twice; `output_info` reports the transform in `orientation_applied`.
  Encode writes `Metadata::orientation` into the EXIF Orientation tag (it was
  dropped), adding a blob when needed and keeping the caller's other tags.
  zencodec-testkit's orientation round-trip now passes.
  (`tests/zencodec_orientation.rs`,
  `tests/zencodec_conformance.rs::orientation_roundtrip`) (69e3796)
- `AnimationEncoder` lossless means lossless. `new` passed libwebp
  `allow_mixed = true` (libwebp's default is off), which lets libwebp encode
  any frame lossy when that is smaller, so `set_lossless(true)` animations
  decoded with changed pixels. `new` now uses `allow_mixed = false`;
  `with_options(.., allow_mixed: true, ..)` only applies it when the first
  frame is lossy, and rejects a later lossless frame instead of letting
  libwebp pick. The libwebp encoder is now created at the first frame.
  (`tests/animation_encoder.rs`) (c3a18ed)
- `AnimationEncoder::with_options` rejects a loop count above 65535 up front;
  it failed at `finish` with "failed to assemble animation". `finish` and
  `add_frame*` errors now carry libwebp's `WebPAnimEncoderGetError` text. (c3a18ed)
- zencodec decode geometry matches the decoded buffer.
  `output_info` ignored the native crop/scale options (it reported the file
  size) and reported `RGB8` for opaque files although `decoder(.., &[])`
  produces `RGBA8`; the streaming decoder's `info()` also ignored crop/scale;
  `push_decoder` returned `output_info`'s format instead of the format it
  wrote to the sink. With the native `flip` option, the reported orientation
  and the `Correct` bake now include the vertical flip libwebp applied.
  `output_info` sets `crop_applied`. (`tests/zencodec_decode_geometry.rs`) (259b1e0)
- README, crate docs and the crates.io description open by pointing new
  projects to zenwebp.
- `SECURITY.md`: supported versions, private reporting, scope. (7bc108b)
- `ImageInfo::orientation` and `AnimationInfo::orientation`
  (`Option<webpx::Orientation>`): the EXIF Orientation tag of the file's
  `EXIF` chunk, read with the same rules as zencodec's EXIF parser
  (differential test in `src/exif_orientation.rs`). Decoding still returns
  stored-order pixels; the crate docs gained an Orientation section.
  `webpx::Orientation` re-exports `zenpixels::Orientation`, as zenwebp uses,
  so `zenpixels` (no_std, no new transitive dependencies beyond `bytemuck`)
  is now a regular dependency. (`tests/orientation.rs`) (4e5e455)
- `Error::Unsupported(zencodec::UnsupportedOperation)` (with the `zencodec`
  feature) and `impl zencodec::CategorizedError for Error`: every webpx error
  maps to a zencodec `ErrorCategory`, with codec name `"webpx"`.
  `Error::source()` now exposes the `LimitExceeded` / `UnsupportedOperation`
  cause. (`tests/zencodec_conformance.rs::errors_are_categorized`) (20dd298)
- `zencodec` integration upgraded to **0.1.25** (from 0.1.13) and now implements
  native `Fidelity`: `WebpEncoderConfig::{with_fidelity, resolved_target_fidelity}`
  honor `Lossless` (VP8L), a codec-specific quality dial (VP8), and map
  SSIM2 / butteraugli (max-norm) targets onto the quality dial via **measured
  inverse tables** (zenmetrics omni fleet sweep, 2026-06-23 — replacing the
  initial linear `100−12·d` guess) — mirroring `zenwebp`. The
  newer 0.1.25 trait methods (resource estimation, color-emit / metadata policy)
  use the trait defaults. (`tests/zencodec_integration.rs::fidelity_targets_roundtrip`) (e73d5c3, 5a05279)
- `examples/heaptrack_decode.rs`: a reusable heaptrack/valgrind harness that
  decodes a WebP from bytes via `webpx::decode_rgba(..)` in a loop, for profiling
  heap-allocation behaviour. Defaults to the committed `tests/fixtures/lossy_rgb.webp`
  (100×100 lossy VP8) decoded 8×; a path + iteration count can be passed. Driven by
  `just heaptrack-decode`. Complements the existing `alloc_profile` example (which
  single-shots a mix of encode+decode methods) by isolating the decode-from-bytes
  path in a loop so a per-decode leak shows as growth. Profiled result is **healthy**:
  ~5 allocations per decode and the allocation count is **size-invariant** (56 total
  allocs for 100×100 vs 57 for 1024×1024 — libwebp allocates a handful of large
  O(image) buffers in `WebPAllocateDecBuffer` / `VP8InitFrame`, not per-macroblock),
  peak heap 156.7 KiB for the 100×100 fixture (O(image)), and the leaked count is
  pinned at 1 process static across 2/8/16 iterations (no per-decode leak, no churn). (b5c1fc5)
- `docs(readme)`: rewrote the README — decode/encode quick-start, server-safety section (`Limits` + cooperative cancellation), key-types and features tables, factual on-its-own-terms framing, `?style=flat-square` badges, and `readme = "README.md"` in `Cargo.toml`. Fixed stale install versions (now `0.4.0`) and MSRV (`1.89`). (b37818b)

## [0.4.0] - 2026-06-10

### Changed — BREAKING

- **Every decode-side entry point now applies `Limits::default()`
  unless explicitly opted out** (90d79b9). Previously only the
  `Decoder` builder (via `DecoderConfig::default()`) and
  `AnimationDecoder::with_options_limits` enforced caps; the free
  functions (`decode_rgba`, `decode_yuv`, `decode_*_into`,
  `decode::<P>`, `decode_append`, `decode_to_img`, `decode_into::<P>`),
  the metadata getters (`get_icc_profile`, `get_exif`, `get_xmp`),
  `AnimationDecoder::new` / `with_options`, and `StreamingDecoder`
  decoded unbounded. Inputs that exceed the default caps (64 MP per
  frame, 16383×16383, 64 MiB input, 4 MiB metadata chunk, 4096 frames,
  5 min animation) now return `Error::LimitExceeded` where 0.3.4
  decoded them. Opt out for trusted input via the configurable paths:
  `DecoderConfig::new().limits(Limits::none())`,
  `AnimationDecoder::with_options_limits(..)`, `get_*_with_limits(..)`,
  or the new `StreamingDecoder::limits(Limits::none())`.
- `StreamingDecoder` enforces its `Limits` incrementally (90d79b9):
  `max_input_bytes` against the cumulative bytes fed through
  `append`/`update`, and the dimension/pixel caps against the declared
  canvas as soon as the header prefix arrives — before libwebp
  allocates the output canvas. VP8X canvases are read directly from
  the first 30 bytes, so files whose image chunk sits megabytes behind
  ICCP/EXIF metadata are still bounded from the prefix.

### Added

- `StreamingDecoder::limits(Limits)` — replace the streaming decoder's
  resource policy (default: `Limits::default()`) (90d79b9).
- `Decoder::decode_append::<P>` and `Decoder::decode_into::<P>` —
  typed builder counterparts of the free `decode_append` /
  `decode_into` functions, so every free-function capability has a
  custom-limits equivalent (including `Limits::none()`) with no
  workaround copies. Like the byte-level `_into` builder methods, they
  reject crop/scale/flip/filter options the simple API cannot honor
  (ca23ac1).
- Versioned public-API surface snapshot at `docs/public-api/webpx.txt`,
  regenerated on every `cargo test` run via `tests/public_api_doc.rs`
  (`ZEN_API_DOC=check` verifies in CI, `=off` skips); `justfile` recipes
  `api-doc` / `api-doc-check` (40d142a, 44be45a)
- `[package.metadata.docs.rs] all-features = true` so docs.rs resolves
  feature-gated items referenced by the enforcement-matrix docs
  (90d79b9).

### Fixed
- **`Decoder::decode_yuv` and `Decoder::decode_*_into` now enforce
  `DecoderConfig::limits`** (407daa4). These paths use libwebp's simple
  API and bypassed `decode_advanced`, where the budget gates live — so
  a config carrying `max_pixels` / `max_total_pixels` /
  `max_input_bytes` decoded unbounded. The enforcement-matrix docs
  promised "Auto" for all `DecoderConfig::limits` decode paths; now
  they deliver it.
- **`Decoder::decode_yuv` rejects crop/scale configs instead of
  silently ignoring them** (407daa4). Previously
  `.scale(50, 50).decode_yuv()` returned full-size planes. The `_into`
  methods already rejected crop/scale; YUV now matches. All simple-API
  paths (`decode_yuv`, `decode_*_into`) also reject the
  output-affecting advanced options `flip`, `bypass_filtering`,
  `no_fancy_upsampling`, and `alpha_dithering` rather than silently
  producing pixels the caller didn't ask for. `use_threads` remains
  accepted (perf hint only).

### Testing
- `fuzz_regression` harness gained a `run_limits_boundaries` runner
  (407daa4): `limits_boundaries-*` seeds are `Arbitrary`-encoded
  structs, and the harness previously never exercised them — they
  passed without testing anything. Seeds now decode with the fuzz
  target's exact layout and drive the static, YUV, animation, and mux
  limit paths, with success-implies-budget asserts (`arbitrary` added
  as a dev-dependency).
- `limits_boundaries` fuzz target now intersects arbitrary limits with
  a 16 MiPx allocation budget for end-to-end decodes (407daa4; raw
  boundary values still cover the pure `check_*` math). Audit of five
  weekly OOM seeds (`9947b87f07e9`, `36a0851d8893`, `7b78d8c0a5f5`,
  `8ead9eb0c7cd`, `8e6fbe148cef`) showed every one carried
  absent-or-astronomical limits (≥ 4.9e18) — the "OOMs" were
  allocations the configured limits legitimately permitted, not
  enforcement bypasses. With the budget, any future OOM from this
  target is a real bug. The target also covers `decode_yuv` now.
- Weekly fuzz regression seeds from PRs #10–13 merged into
  `fuzz/regression/` (8 seeds total).
- 199 integration tests (was 187), 36 doctests; new coverage for
  default-limit rejection on every free function, builder escape
  hatches, streaming dimension/input caps, and the typed builder
  methods.

### CI
- Superseded CI runs now auto-cancel via a workflow concurrency group;
  stacked pushes were starving the scarce macOS runner pool (4d24f8a).

### Changed
- Excluded `.github/`, `.gitignore`, `CLAUDE.md`, `justfile`, `docs/`, `tests/`, and `benches/` from the published crate tarball; `src/`, `examples/`, `README`, `CHANGELOG`, and `LICENSE` files still ship (863d00b).

## [0.3.4] - 2026-05-05

### Security

- **`StreamingDecoder::update` no longer holds a dangling pointer to
  the caller's buffer.** Earlier versions (≤ 0.3.3) called
  `libwebp_sys::WebPIUpdate`, which is documented by libwebp as "data
  buffer is not copied to the internal memory" — libwebp stores the
  raw `data.as_ptr()` and re-reads it on subsequent calls. Because
  the `update(&mut self, data: &[u8])` signature did not tie `data`'s
  lifetime to the decoder, a caller could drop the buffer between
  calls; the next `update` / `finish` / `get_partial` would
  dereference the dangling pointer. **Use-after-free reachable from
  safe Rust without an `unsafe` block.**

  Fix: route `update` through `append` (which copies internally via
  `WebPIAppend`). Functional behavior for the documented single-call
  use is unchanged; the cost is one `memcpy` of the input. The
  function signature is unchanged so no downstream code needs to
  update.

### Testing

- 19 soundness regression tests (was 18). New
  `streaming_decoder_update_does_not_dangle_input_buffer` exercises
  the canonical UAF shape (drop the input buffer between `update`
  and `finish`). Under ASan the prior code would trip a
  heap-buffer-overflow report; under the fix it must succeed
  because the data was copied during `update`.

## [0.3.3] - 2026-05-03

### Security

- **`progress_hook` (encode.rs) and `write_callback` (streaming.rs)
  now wrap the user-supplied callback in `catch_unwind`.** Both are
  invoked by libwebp from C frames; a panic from the user's
  `Stop::should_stop()` impl or `StreamingEncoder::*_with_callback`
  body would have unwound through libwebp's C stack — undefined
  behavior. The capture now stashes the panic payload in the encode
  context and re-raises it from a Rust frame after `WebPEncode`
  returns control. `#[cfg(feature = "std")]`; `no_std` builds
  typically configure `panic = "abort"` and don't reach the unwinding
  path.
- **`AnimationDecoder::next_frame` now guards against a null `buf`
  pointer** before constructing a Rust slice. libwebp's contract is
  that `WebPAnimDecoderGetNext` returns a non-null pointer on
  success; the guard turns a potential UB into a clean
  `DecodingError::BitstreamError` if libwebp ever violates the
  contract.
- **`decode.rs::decode_into` now uses `output.len().saturating_mul(bpp)`**
  for the buffer-size computation. On 32-bit `usize` (i686 in CI),
  the unchecked multiplication could wrap to 0 for caller-owned
  typed-pixel slices large enough that `len × bpp` exceeds
  `u32::MAX`; the wrapped size was passed to libwebp as the buffer
  byte count, mismatching the actual extent.
- **`config.rs::EncoderConfig::to_libwebp` now passes
  `WEBP_ENCODER_ABI_VERSION`** to `WebPConfigInitInternal` instead of
  the decoder constant. Both equal `528` in libwebp-sys 0.14.2 so
  the bug is harmless today; the fix prevents silent breakage if
  libwebp ever bumps the constants asymmetrically.
- **The `WebPConfig::new_with_preset()` helper from libwebp-sys uses
  `MaybeUninit::uninit()` internally**, the same latent-UB pattern
  fixed in earlier sweeps and PR #8 for the other three bindgen
  helpers. `EncoderConfig::to_libwebp` now goes through explicit
  `MaybeUninit::zeroed()` + `WebPConfigInitInternal`. This was the
  fourth and final bindgen `*::new()` helper webpx still routed
  through; an `unsafe`-block sweep confirms zero remaining sites.

### Added

- **`zencodec` Cargo feature with full trait integration.** webpx now
  exposes `pub mod zencodec` with the same wrapper-type names and
  method signatures as `zenwebp::zencodec`, so source code that
  consumes the trait surface compiles unchanged when swapping crates.
  All four executor traits are wired:
  - `zencodec::encode::Encoder` on `WebpEncoder` — RGBA / BGRA / RGB
    input, ICC / EXIF / XMP metadata, generic-quality and
    generic-effort calibration, `Limits` propagation.
  - `zencodec::encode::AnimationFrameEncoder` on
    `WebpAnimationFrameEncoder` — push / finalize lifecycle, with
    canvas-dimension validation across frames.
  - `zencodec::decode::Decode` + `push_decoder` on `WebpDecoder` —
    one-shot and sink-based single-image decoding.
  - `zencodec::decode::AnimationFrameDecoder` on
    `WebpAnimationFrameDecoder` — frame-by-frame and sink-based
    rendering, with `frame_count` / `loop_count` accessors.
  - `zencodec::decode::StreamingDecode` on `WebpStreamingDecoder` —
    buffered shape (single-batch); a row-batch path against
    libwebp's incremental decoder is a future iteration.
- **`From<webpx::Limits> for zencodec::ResourceLimits`** and the
  reverse impl. Field-for-field mirror minus `max_metadata_bytes`
  (no zencodec counterpart, drops on round-trip).
- **`examples-crates/zencodec-swap-demo/`** — workspace-member crate
  demonstrating the cfg-gated swap pattern with `--features
  use-webpx` ↔ `use-zenwebp`. The demo's `main.rs` body is
  identical between backends; only the `use` import is cfg-gated.
  Both feature combos compile, run, and produce valid WebP via the
  same `zencodec` trait calls.
- **`pub mod zencodec`** re-export with `WebpAnimationFrameDecoder,
  WebpAnimationFrameEncoder, WebpDecodeJob, WebpDecoder,
  WebpDecoderConfig, WebpEncodeJob, WebpEncoder, WebpEncoderConfig,
  WebpStreamingDecoder` — names match `zenwebp::zencodec` exactly.

### Changed (internal — no public API change)

- **`WebpAnimationFrameEncoder` validates canvas dimensions across
  frames.** The first `push_frame` captures the canvas size; later
  frames with mismatched dimensions are rejected with
  `Error::InvalidInput` instead of being silently passed to
  libwebp's fixed-canvas animation encoder.
- **Saturating multiplications added to `width × bytes_per_pixel`
  sites** in `codec.rs:947`, `codec.rs:1021`, `animation.rs:551`.
  Within libwebp's 16383-cap dimensions these can't overflow today,
  but the change matches the rest of the codebase's discipline and
  prevents bitrot if libwebp ever raises its dimension cap.

### Merged (PR #8 from Shnatsel)

- **`AnimationEncoder::add_frame_internal`** — RAII `Picture::new()`
  + `picture.as_mut_ptr()` instead of the bindgen-generated
  `WebPPicture::new()` helper.
- **`Decoder::decode_advanced`** — explicit `MaybeUninit::zeroed()` +
  `WebPInitDecoderConfig` instead of `WebPDecoderConfig::new()`. This
  closes the third of four bindgen `*::new()` helpers using
  `MaybeUninit::uninit` internally.
- **`StreamingEncoder` callback + RGB paths** — `Picture::new()` +
  `MemWriter::new()` RAII; defensive null/zero-size guard on
  `slice::from_raw_parts(data, data_size)` in the writer callback.

### Testing

- 18 soundness regression tests (was 17). New
  `progress_hook_panic_is_caught_and_replayed` exercises the
  panic-through-C fix.
- 7 zencodec integration tests covering encoder roundtrip, lossless
  preservation, animation roundtrip, streaming decode, limits
  propagation, capabilities table, and `Limits` ↔ `ResourceLimits`
  round-trip.
- 12-agent parallel soundness audit run during this release;
  findings drove the Security entries above.

## [0.3.2] - 2026-05-02

### Added

- **`zencodec` feature flag** with a new `pub mod zencodec` exposing
  `WebpEncoderConfig`, `WebpEncodeJob`, `WebpEncoder`,
  `WebpAnimationFrameEncoder`, `WebpDecoderConfig`, `WebpDecodeJob`,
  `WebpDecoder`, `WebpStreamingDecoder`, `WebpAnimationFrameDecoder`.
  Type names and method signatures mirror `zenwebp::zencodec` exactly,
  so the same caller code compiles unchanged when swapping crates —
  the only line that changes is the `use` import. See
  `examples/zencodec_swap.rs` for the swap pattern.
- All four executor traits are wired:
  - `zencodec::encode::Encoder` on `WebpEncoder` — RGBA / BGRA / RGB
    input, ICC / EXIF / XMP metadata, generic-quality / generic-effort
    calibration, `Limits` propagation.
  - `zencodec::encode::AnimationFrameEncoder` on
    `WebpAnimationFrameEncoder` — accepts per-frame `PixelSlice`s,
    converts cumulative-timestamp on the trait side to webpx's
    timestamp-per-frame model, embeds metadata after assembly.
  - `zencodec::decode::Decode` on `WebpDecoder` — full single-image
    decode with caller-preferred descriptor selection.
  - `zencodec::decode::AnimationFrameDecoder` on
    `WebpAnimationFrameDecoder` — frame-by-frame and sink-based
    rendering, with `frame_count` / `loop_count` accessors.
  - `zencodec::decode::StreamingDecode` on `WebpStreamingDecoder` —
    buffered approach (full input → single batch). A row-batch
    implementation against libwebp's true incremental decoder is a
    future iteration.
- `From<webpx::Limits> for zencodec::ResourceLimits` and reverse.
  The two types were designed to mirror each other field-for-field;
  webpx's `max_metadata_bytes` is the only field without a zencodec
  counterpart and drops on the round trip.

### Documentation

- README points at the new example; lib-level rustdoc explains the
  swap pattern.

## [0.3.0] - 2026-05-02

### Security

- `Encoder::new_rgba` / `new_bgra` / `new_rgb` / `new_bgr` no longer
  panic with an arithmetic-overflow trap when constructed with
  `width >= 2^30` (RGBA/BGRA) or `width >= 2^30 + change` (RGB/BGR) —
  `width * 4` / `width * 3` overflowed `u32` *inside the constructor*,
  before the caller had a chance to validate dimensions. The fuzz
  campaign added in 0.2.3 (`dim_extremes`) caught it within seconds
  on its first run. Fix: `saturating_mul` on the byte stride; the
  oversize stride now flows through `validate_buffer_size_stride`
  and produces a clean `Error::InvalidInput` rather than a panic.

### Changed (breaking — caller may need to opt out of caps)

- **`Limits::default()` now applies opinionated production caps.**
  Previously `Limits::default()` returned `Limits::none()` (unbounded);
  callers who construct `DecoderConfig::default()` or
  `AnimationDecoder::with_options(...)` against untrusted input were
  silently relying on libwebp's intrinsic caps only. New default:
  `max_pixels = 64 MiP`, `max_total_pixels = 256 MiP`,
  `max_width = max_height = 16383`, `max_input_bytes = 64 MiB`,
  `max_frames = 4096`, `max_animation_ms = 5 min`,
  `max_metadata_bytes = 4 MiB`, `max_output_bytes = 256 MiB`.
  Code that needs the unbounded behavior must switch to
  `Limits::none()` explicitly.

### Testing

- New `examples/leak_test` harness exercises every webpx surface
  (encode, decode, streaming, animation, mux) in a tight loop. Used
  with `heaptrack` (`just leak-test`) or AddressSanitizer with
  `detect_leaks=1` (`just leak-test-asan`) to verify the FFI RAII
  layer cleans up libwebp's internal allocations on every path,
  including error returns. Wired into the ASan CI job. Local runs
  show zero webpx-attributable leaks; the sole reported leak is
  std's per-thread `stack_overflow::thread_info` allocation,
  released by OS process teardown but not visible to heaptrack
  (suppression added to the LSan list).
- `tests/soundness.rs` gained reproduction tests covering bug-history
  fixes that lacked direct repros: encoder constructor overflow
  panics on huge widths, `from_pixels_stride` truncation,
  `YuvPlanes::new_checked` rejection of out-of-range dims,
  `max_metadata_bytes` enforcement, `max_frames` enforcement against
  declared frame counts, `max_animation_ms` enforcement on
  cumulative timestamps, and `max_pixels` enforcement on
  oversize canvases. 17 soundness tests total.

### Documentation

- README and lib-level rustdoc explain that `Limits::default()` is
  now the safe baseline for untrusted input — callers no longer need
  to remember to apply caps explicitly. The "decoding untrusted
  input" example shows the new pattern (`Limits::default().with_*`).

## [0.2.3] - 2026-05-02

### Testing

- Four new fuzz targets focused on numeric input boundaries:
  `stride_extremes` (every encoder / decoder / streaming entry point
  with strides drawn from `i32::MAX ± N`, `u32::MAX`, and arbitrary),
  `dim_extremes` (width / height at libwebp's 16383 cap and beyond),
  `limits_boundaries` (`Limits` values at u32 / u64 boundaries with
  monotonicity probe), and `yuv_planes` (Y/U/V/A plane sizes /
  strides for `Encoder::new_yuv`). Wired into the cron fuzz matrix.

### Changed (internal — no public API change)

- Introduced an internal `crate::ffi` module with RAII wrappers for
  every libwebp resource that webpx owns. `Demux<'a>` and
  `ChunkIter<'_>` (used by the mux metadata path), `Picture` (used by
  every encode entry point), and `MemWriter` (the encode output
  buffer) auto-release on drop, replacing the bespoke
  `WebPPictureFree` / `WebPMemoryWriterClear` /
  `WebPDemuxReleaseChunkIterator` calls that used to be duplicated at
  every error branch — six sites in `encode.rs` alone, two in `mux.rs`.
  The audit surface for resource cleanup shrinks to one wrapper per
  resource. The wrappers are `pub(crate)`; this is purely an internal
  refactor and the public API is unchanged.
- Stride bounds checks for libwebp's `i32` parameters now live in one
  place: `crate::ffi::validate::stride_fits_i32`. Replaces five
  hand-rolled `if stride > i32::MAX` checks in `encode.rs` and
  `streaming.rs`.

### Documentation

- README, lib-level rustdoc, and the deprecation notes on
  `compat::webp` and `compat::webp_animation` now characterize
  webpx-vs-zenwebp performance honestly: libwebp can be up to ~35 %
  faster on specific photos but up to ~2.5× slower on others, and
  encoded-size differences are at most ~0.02 % (noise). Replaces the
  prior "comparable and sometimes faster" framing.
- Added native `wasm32-unknown-unknown` support to zenwebp's pros
  (webpx requires emscripten because libwebp is C).
- Added libwebp's MIPS DSP-R2 / DSP-ASE assembly paths to webpx's
  narrow set of remaining advantages.

## [0.2.2] - 2026-05-01

### Fixed

- `tests/integration.rs`, `tests/soundness.rs`, `tests/fuzz_regression.rs`,
  and several examples (`quick_encode`, `quick_encode_lossless`,
  `real_image_test`, `wasm_demo`, `mem_formula`) failed to compile
  under `--no-default-features --features decode` (or the symmetric
  `encode`-only build). Tests are now gated on the features they
  exercise; examples carry `required-features` entries; the
  feature-combo CI matrix gained `--tests --examples` builds and
  more single-feature combos so this kind of regression fails fast.
- `src/types.rs` and `src/streaming.rs` exposed encode-side helpers
  (`EncodePixel`, `WebPData::from_raw`, `StreamingEncoder`,
  `AnimationEncoder`) without an `encode` cfg and decode-side
  helpers (`DecodePixel`, `StreamingDecoder`,
  `DecoderConfig::check_still_image`) without a `decode` cfg.
  `cargo build --no-default-features --features <single>` is now
  warning-free.
- `StreamingDecoder::new` rejects `ColorMode::Yuv420` and
  `ColorMode::Yuva420` with `Error::InvalidInput` upfront. The
  prior code mapped them to `MODE_YUV` / `MODE_YUVA` and called
  `WebPINewRGB`, which returns NULL because that FFI only
  constructs RGB-family decoders — callers saw a misleading
  `Error::OutOfMemory`. `with_buffer` already had this rejection;
  `new` now matches.
- `mux::get_chunk` always calls `WebPDemuxReleaseChunkIterator` when
  `WebPDemuxGetChunk` returned non-zero, including the
  empty-chunk / null-bytes branch where the iterator was previously
  leaked. Refactored into a small `inspect_chunk` helper so the
  release path is single-pass.

### Documentation

- README, lib-level rustdoc, and the deprecation notes on
  `compat::webp` and `compat::webp_animation` now position
  **[`zenwebp`](https://github.com/imazen/zenwebp)** as the
  recommended default for any new project. `zenwebp` is equally or
  more capable than `webpx` on every axis (full feature parity:
  lossy / lossless encode and decode, animation, alpha, ICC / EXIF /
  XMP metadata, streaming, presets, limits), with comparable and
  sometimes faster runtime performance and compression, built with
  `#![forbid(unsafe_code)]`. The security argument is concrete:
  libwebp has a documented high-severity CVE history (CVE-2023-4863
  was an actively-exploited 0-click heap overflow patched out of
  band in every major browser), and every libwebp wrapper that has
  been audited — `webpx` included — has shipped soundness bugs
  (0.1.x is yanked; 0.2.0 + 0.2.1 closed multiple FFI issues
  across two audit passes). `zenwebp`'s pure-safe-Rust
  implementation does not have that exposure.
- Dropped "safe Rust" / "safe bindings" framing from the webpx
  positioning (this crate is FFI to libwebp; it inherits whatever
  soundness properties the underlying C provides). Replaced with
  "ergonomic Rust API".

## [0.2.1] - 2026-05-01

### Security

Closes a class of OOB issues found in a second-pass audit: caller-supplied
`u32` / `usize` strides cast to `i32` for libwebp without an upper-bound
check. A stride `>= 2^31` wrapped to a negative `i32`, and libwebp's row
pointer arithmetic walked backwards through process memory. Reachable
from safe Rust without an `unsafe` block by constructing a `&[u8]` of
≥ 2 GiB on 64-bit and passing a stride above `i32::MAX`. Affected sites:
`Encoder::new_rgba_stride` / `new_bgra_stride` / `new_rgb_stride` /
`new_bgr_stride` / `new_argb_stride` / `new_yuv` (every plane stride),
and `StreamingDecoder::with_buffer`.

Also fixed: `Encoder::from_img` and `Encoder::from_pixels_stride`
truncated `(stride * bpp) as u32` when the source `usize` stride
exceeded `u32::MAX / bpp`. Truncation produced a stride smaller than
the actual byte stride, which `validate_buffer_size_stride` could not
catch — libwebp then encoded with a wrong row layout. Not OOB on the
input slice (which still covered the buffer) but a silent
wrong-output bug; saturating cast added so oversized strides hit the
`i32::MAX` upper-bound check instead.

### Changed

- All `MaybeUninit::<libwebp_sys::*>::uninit()` sites switched to
  `MaybeUninit::<libwebp_sys::*>::zeroed()`. libwebp's `*Init*`
  functions only set their documented fields; the `pad` /
  `padding` arrays they leave alone are now initialized to zero
  rather than uninitialized. Resolves a latent UB pattern (reading
  uninit bytes during `assume_init` is technically UB even when
  those bytes are never observed).

### Deprecated

- The compatibility shim modules `compat::webp` and
  `compat::webp_animation` are now `#[deprecated]`. Both swallow
  error variants the main API surfaces (compat `Encoder::encode`
  returns an empty buffer on failure; compat `Decoder::decode`
  collapses every error to `None`) and neither exposes
  [`Limits`](crate::Limits) for untrusted-input decoding. They will
  be retained for at least one minor release.

### Documentation

- `Encoder::new_argb` rustdoc now spells out the
  little-endian-only assumption: the `0xAARRGGBB` numeric layout
  matches libwebp's expected `[B, G, R, A]` byte order on
  little-endian targets (every CI target). Big-endian callers
  should treat this path as unsupported.

### Testing

- `tests/soundness.rs` gains a `stride_overflow` module with four
  regression tests covering ARGB, RGBA, YUV, and streaming
  `with_buffer` stride bounds.


### Added

- `webpx::Limits` — opt-in resource policy modeled on
  `zencodec::ResourceLimits`. Fields: `max_pixels` (per-frame),
  `max_total_pixels` (across all animation frames),
  `max_width`, `max_height`, `max_input_bytes`, `max_frames`,
  `max_animation_ms`, `max_metadata_bytes`, `max_output_bytes`.
  All `Option<T>`; `None` means no webpx-side cap.
  Auto-enforced fields (`max_pixels`, `max_total_pixels`,
  `max_width`, `max_height`, `max_frames`, `max_input_bytes`,
  `max_animation_ms`, `max_metadata_bytes`) are checked at
  parse time on the `_with_limits` decoder / animation /
  mux entry points; see the [`Limits`] docs for the per-field
  enforcement matrix.
- `webpx::LimitExceeded` — error variant carrying the actual value
  and the limit that was exceeded. Returned via the new
  `Error::LimitExceeded` variant, also implements
  `core::error::Error` standalone.
- `DecoderConfig::limits(Limits)` and `::get_limits()` — apply the
  policy at parse time. `max_width`, `max_height`, `max_pixels`, and
  `max_total_pixels` are checked via `WebPGetFeatures` before
  libwebp allocates the output buffer; if `scale()` is also set,
  the post-scale dimensions are checked too.
- `AnimationDecoder::with_options_limits(data, mode, threads, &Limits)`
  + `AnimationDecoder::get_limits()` — applies limits against the
  canvas dimensions, declared `frame_count`, and input size before
  any decode work. `max_total_pixels` catches the W × H × N
  animation-bomb case that per-frame `max_pixels` misses; the
  decoder also enforces `max_animation_ms` against the cumulative
  frame timestamp inside `decode_all`. Closes [#4].
- `mux::get_icc_profile_with_limits` / `get_exif_with_limits` /
  `get_xmp_with_limits` — apply `Limits::max_metadata_bytes` on
  top of the existing 256 MiB internal hard cap.

### Changed (breaking)

- `EncoderConfig` and `DecoderConfig` are now `#[non_exhaustive]`.
  They have `pub(crate)` fields so external struct-literal
  construction was already disallowed; the marker documents that
  these structs will grow (`limits`, future config knobs) without
  another minor bump.
- `error::EncodingError`, `error::DecodingError`, `error::MuxError`
  and `types::ImageInfo` are now `#[non_exhaustive]`. Match arms must
  add `_ =>` and struct construction must go through a constructor.
  This closes the door on adding new libwebp error variants or new
  bitstream-info fields requiring another minor bump.
- `Error` gains a `LimitExceeded(LimitExceeded)` variant. Already
  `#[non_exhaustive]`, so adding the variant is a non-breaking
  additive change for `match` arms with `_ =>`.

### Fixed

- The crate now compiles under every feature combination
  (`--no-default-features` with any subset of `decode` / `encode` /
  `std` / `streaming` / `animation` / `icc`). The compat layer's
  `Encoder` / `Decoder` types are now properly gated on the matching
  feature, and `EncoderConfig`'s encoding entry points are gated on
  `encode`. CI gains a feature-combo matrix to prevent regression.
  Closes [#1].

[#1]: https://github.com/imazen/webpx/issues/1
[#4]: https://github.com/imazen/webpx/issues/4

## [0.2.0] - 2026-05-01

### Security

Soundness and bounds-checking fixes from a multi-pass audit of the FFI layer
(initial review plus parallel sweeps for integer overflow, 32-bit-only
flaws, additional `unsafe` review, and unbounded-resource exposure). Full
technical detail and reproducers will be published in a coordinated security
advisory once 0.2.0 is on crates.io. Versions 0.1.0–0.1.4 will be yanked at
that time. Users on those versions should upgrade.

### Added

- `YuvPlanes::new_checked(width, height, with_alpha) -> Option<Self>` —
  non-panicking constructor that rejects out-of-range dimensions.
- `validate_yuv_planes` (internal) — bounds-checks Y/U/V/A planes
  against stride × rows before pointer-casting into libwebp.
- Hard cap (`MAX_METADATA_CHUNK_BYTES`, 256 MiB) on ICCP/EXIF/XMP chunk
  sizes returned by `get_icc_profile` / `get_exif` / `get_xmp` to bound
  attacker-controlled allocations from the demuxer.

### Changed (breaking)

- `StreamingDecoder` is now `StreamingDecoder<'a>`. The `'a` parameter
  ties a buffer-backed decoder to the buffer's lifetime so the borrow
  checker rejects use-after-free patterns. `StreamingDecoder::new()`
  returns `StreamingDecoder<'static>`, so call sites that don't use
  `with_buffer` compile unchanged. `StreamingDecoder` no longer
  auto-implements `UnwindSafe` / `RefUnwindSafe` as a side effect.
- `AnimationDecoder::with_options` now returns `Err` for color modes
  that libwebp's animation decoder cannot satisfy
  (`ColorMode::Rgb`, `Bgr`, `Argb`). Previously the constructor
  accepted these and `WebPAnimDecoderNew` later returned NULL with
  no explanation.
- `Encoder::new_yuv` now returns an error if the supplied
  `YuvPlanesRef` has plane lengths shorter than `stride × rows`,
  if the strides are below `width`/`uv_width`, or if `u_stride !=
  v_stride` (libwebp uses a single uv_stride field).
- `AnimationDecoder::decode_all` now caps its initial `Vec::with_capacity`
  reservation at 4096 frames; declared frame counts above that are
  appended via `push()` rather than reserved up-front.

### Fixed

- Encoder zero-copy ARGB and YUV-with-alpha paths now keep their input
  buffers strictly read-only.
- `AnimationDecoder::next_frame` derives the frame buffer length from
  the configured color mode rather than a hard-coded value.
- `ImageInfo::from_webp` no longer treats `WebPBitstreamFeatures` as
  initialized when `WebPGetFeatures` reports an error.
- `decode_advanced` calls `WebPFreeDecBuffer` defensively on the error
  path and uses libwebp's reported allocation size for the output slice.
- All `width × height × bpp`, `stride × rows`, and `slice.len() × bpp`
  computations that consume user- or libwebp-supplied dimensions now
  use `saturating_mul`. Previously the unchecked products could wrap
  on 32-bit `usize` (i686 is in the CI matrix) and bypass downstream
  length guards.
- `StreamingDecoder::get_partial` and `::finish` reject negative
  strides / dimensions returned by libwebp so `as usize` cannot wrap
  into a multi-gigabyte read.
- `decode_yuv` validates `y_stride`, `uv_stride`, `height`, and
  `uv_height` are non-negative before computing plane sizes.
- `decode_into` rejects strides that would not fit in libwebp's `i32`
  stride parameter.
- `AnimationDecoder::decode_all` uses `saturating_sub` when computing
  per-frame durations from declared timestamps, preventing wrap on
  hostile non-monotonic timestamps.
- `YuvPlanes::new` validates dimensions before allocating; the
  panicking constructor now panics with a clear message rather than
  via the underlying `vec!` macro on capacity overflow.
