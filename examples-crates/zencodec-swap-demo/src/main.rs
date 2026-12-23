//! Demonstrates the trivial-swap pattern between `webpx::zencodec` and
//! `zenwebp::zencodec`. The body of `main()` is identical for both
//! backends — only the `use` import below is cfg-gated.
//!
//! Build / run:
//!
//! ```sh
//! cargo run -p zencodec-swap-demo --no-default-features --features use-webpx
//! cargo run -p zencodec-swap-demo --no-default-features --features use-zenwebp
//! ```
//!
//! Both invocations produce identical-shape output through the same
//! `zencodec` trait surface.

use backend::{
    DecodeConfig, DecodeRequest, EncodeRequest, ImageMetadata, LosslessConfig, PixelLayout, Preset,
    metadata,
    zencodec::{WebpDecoderConfig, WebpEncoderConfig},
};
#[cfg(feature = "use-webpx")]
use webpx as backend;
#[cfg(feature = "use-zenwebp")]
use zenwebp as backend;

#[cfg(not(any(feature = "use-webpx", feature = "use-zenwebp")))]
compile_error!(
    "zencodec-swap-demo: enable exactly one of the `use-webpx` or `use-zenwebp` features"
);

#[cfg(all(feature = "use-webpx", feature = "use-zenwebp"))]
compile_error!(
    "zencodec-swap-demo: enable exactly one of the `use-webpx` or `use-zenwebp` features"
);

#[cfg(any(feature = "use-webpx", feature = "use-zenwebp"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use zencodec::ImageFormat;
    use zencodec::decode::{Decode, DecodeJob, DecoderConfig};
    use zencodec::encode::{EncodeJob, Encoder, EncoderConfig};
    use zenpixels::{PixelFormat, PixelView};

    #[cfg(feature = "use-webpx")]
    let backend = "webpx (libwebp FFI)";
    #[cfg(feature = "use-zenwebp")]
    let backend = "zenwebp (pure safe-Rust)";

    println!("backend: {backend}");
    println!(
        "encoder format: {:?}, lossy: {}, lossless: {}",
        <WebpEncoderConfig as EncoderConfig>::format(),
        <WebpEncoderConfig as EncoderConfig>::capabilities().lossy(),
        <WebpEncoderConfig as EncoderConfig>::capabilities().lossless(),
    );

    // Build a 32×32 RGBA gradient.
    let width = 32u32;
    let height = 32u32;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            rgba.extend_from_slice(&[(x * 8) as u8, (y * 8) as u8, 64, 255]);
        }
    }

    // ── Encode (aligned inherent + trait surface) ────────────────────
    let cfg = WebpEncoderConfig::with_preset(Preset::Photo, 85.0)
        .with_calibrated_quality(85.0)
        .with_effort(6)
        .with_sns_strength(50)
        .with_filter_strength(40)
        .with_segments(4);
    assert_eq!(cfg.calibrated_quality(), Some(85.0));
    assert_eq!(cfg.generic_effort(), Some(6));
    let encoder = cfg.job().encoder()?;
    let pixels = PixelView::new(
        &rgba,
        width,
        height,
        (width * 4) as usize,
        PixelFormat::RGBA8_SRGB,
    )?;
    let webp = encoder.encode(pixels)?.into_vec();
    println!("encoded {} bytes of WebP", webp.len());

    // ── Probe & Decode (convenience + job helpers) ───────────────────
    let dcfg = WebpDecoderConfig::new()
        .with_upsampling(backend::decoder::UpsamplingMethod::Simple)
        .with_dithering_strength(0)
        .with_limits(zencodec::ResourceLimits::none().with_max_pixels(1024 * 1024));
    let info = dcfg.probe_header(&webp)?;
    assert_eq!(info.width, width);
    assert_eq!(info.height, height);
    assert_eq!(info.format, ImageFormat::WebP);
    println!(
        "probe: {}×{}, format={:?}",
        info.width, info.height, info.format
    );

    let direct = dcfg.clone().decode(&webp)?;
    assert_eq!((direct.width(), direct.height()), (width, height));

    let djob = dcfg.job().with_preferred(&[PixelFormat::RGBA8_SRGB]);
    let decoder = djob.decoder(std::borrow::Cow::Borrowed(&webp), &[])?;
    let result = decoder.decode()?;
    println!(
        "decoded: {}×{}, has_alpha={}",
        result.width(),
        result.height(),
        result.has_alpha(),
    );
    assert_eq!(result.width(), width);
    assert_eq!(result.height(), height);

    check_native_requests()?;
    check_animation()?;

    println!();
    println!("Same source code produced identical-shape output via {backend}.");
    println!("Toggle `--features use-webpx` ↔ `use-zenwebp` to swap backends.");
    Ok(())
}

#[cfg(not(any(feature = "use-webpx", feature = "use-zenwebp")))]
fn main() {}

#[cfg(any(feature = "use-webpx", feature = "use-zenwebp"))]
fn check_native_requests() -> Result<(), Box<dyn std::error::Error>> {
    let expected = [
        1, 9, 217, 0, 11, 221, 93, 181, 31, 75, 191, 255, 57, 19, 10, 255,
    ];
    let mut padded = [0xcc; 22];
    padded[..8].copy_from_slice(&expected[..8]);
    padded[11..19].copy_from_slice(&expected[8..]);
    let config = LosslessConfig::new()
        .with_exact(true)
        .with_max_dimensions(2, 2);
    let mut encoded = vec![17];
    EncodeRequest::lossless(&config, &padded, PixelLayout::Rgba8, 2, 2)
        .with_byte_stride(11)
        .with_metadata(ImageMetadata::new().with_xmp(b"portable XMP payload"))
        .encode_into(&mut encoded)?;
    assert_eq!(encoded[0], 17);
    let encoded = &encoded[1..];
    assert_eq!(
        metadata::xmp(encoded)?.as_deref(),
        Some(b"portable XMP payload".as_slice())
    );
    let config = DecodeConfig::default().max_dimensions(2, 2);
    let probe = DecodeRequest::new(&config, encoded).info()?;
    assert_eq!((probe.width, probe.height, probe.has_alpha), (2, 2, true));
    let mut actual = [0xa5; 24];
    DecodeRequest::new(&config, encoded)
        .stride(3)
        .decode_rgba_into(&mut actual)?;
    assert_eq!(&actual[..8], &expected[..8]);
    assert_eq!(&actual[12..20], &expected[8..]);
    assert_eq!(&actual[8..12], &[0xa5; 4]);
    assert_eq!(&actual[20..], &[0xa5; 4]);
    let too_small = DecodeConfig::default().max_dimensions(1, 2);
    assert!(
        DecodeRequest::new(&too_small, encoded)
            .decode_rgba()
            .is_err()
    );
    println!("Native request verified exact RGBA, padded rows, XMP, and dimension limits.");
    Ok(())
}

#[cfg(any(feature = "use-webpx", feature = "use-zenwebp"))]
fn check_animation() -> Result<(), Box<dyn std::error::Error>> {
    use std::borrow::Cow;
    use zencodec::animation::FrameDuration;
    use zencodec::decode::{AnimationFrameDecoder, DecodeJob, DecoderConfig};
    use zencodec::encode::{AnimationFrameEncoder, EncodeJob, EncoderConfig};
    use zenpixels::{PixelFormat, PixelView};

    let colors = [([249, 9, 51, 255], 17), ([12, 117, 237, 255], 89)];
    let config = WebpEncoderConfig::lossless().with_exact(true);
    let mut encoder = config
        .job()
        .with_canvas_size(4, 4)
        .with_loop_count(Some(3))
        .animation_frame_encoder()?;
    for (color, ms) in colors {
        let bytes = color.repeat(16);
        let pixels = PixelView::new(&bytes, 4, 4, 16, PixelFormat::RGBA8_SRGB)?;
        let duration = FrameDuration::from_millis(ms);
        assert_eq!(encoder.push_frame(pixels, duration, None)?, duration);
    }

    let webp = encoder.finish(None)?.into_vec();
    let mut decoder = WebpDecoderConfig::new()
        .job()
        .animation_frame_decoder(Cow::Borrowed(&webp), &[PixelFormat::RGBA8_SRGB])?;
    assert_eq!(decoder.loop_count(), Some(3));
    for (color, ms) in colors {
        let frame = decoder.render_next_frame(None)?.expect("two frames");
        assert_eq!(frame.duration(), FrameDuration::from_millis(ms));
        assert_eq!(
            frame.pixels().to_contiguous_bytes()?.as_ref(),
            color.repeat(16)
        );
    }
    assert!(decoder.render_next_frame(None)?.is_none());
    println!("Animation adapter verified two exact frames, durations, and loop count.");
    Ok(())
}
