#![cfg(all(feature = "decode", feature = "encode"))]

use webpx::{
    DecodeConfig, DecodeRequest, EncodeRequest, EncoderConfig, Error, Limits, LosslessConfig,
    LossyConfig, PixelLayout,
};
use zenpixels::{ChromaSiting, MatrixCoefficients, PixelFormat, PixelView, PlaneRole, SignalRange};

const PIXELS: [u8; 16] = [
    217, 15, 83, 0, 3, 227, 19, 57, 7, 9, 253, 255, 255, 12, 34, 201,
];

fn independent_rgba(webp: &[u8]) -> Vec<u8> {
    image::load_from_memory_with_format(webp, image::ImageFormat::WebP)
        .unwrap()
        .into_rgba8()
        .into_raw()
}

#[test]
fn requests_preserve_channel_order_and_hidden_rgb() {
    let lossless = LosslessConfig::new().with_exact(true);
    let decode = DecodeConfig::default();
    for layout in [
        PixelLayout::Rgba8,
        PixelLayout::Bgra8,
        PixelLayout::Rgb8,
        PixelLayout::Bgr8,
    ] {
        let channels = layout.bytes_per_pixel();
        let stride = channels * 2 + 5;
        let mut pixels = vec![0xa5; stride * 2];
        let mut expected = PIXELS;
        for (index, rgba) in PIXELS.as_chunks::<4>().0.iter().enumerate() {
            let mut ordered = [rgba[0], rgba[1], rgba[2], rgba[3]];
            if matches!(layout, PixelLayout::Bgr8 | PixelLayout::Bgra8) {
                ordered.swap(0, 2);
            }
            let start = (index / 2) * stride + (index % 2) * channels;
            pixels[start..start + channels].copy_from_slice(&ordered[..channels]);
            if channels == 3 {
                expected[index * 4 + 3] = 255;
            }
        }
        let mut dst = vec![17, 42];
        EncodeRequest::lossless(&lossless, &pixels, layout, 2, 2)
            .with_byte_stride(stride)
            .encode_into(&mut dst)
            .unwrap();
        assert_eq!(&dst[..2], &[17, 42]);
        assert_eq!(independent_rgba(&dst[2..]), expected);
        let native = DecodeRequest::new(&decode, &dst[2..]).decode().unwrap();
        assert_eq!(
            (
                native.width(),
                native.height(),
                native.format().bytes_per_pixel()
            ),
            (2, 2, channels)
        );
        assert_eq!(
            native.as_view().to_contiguous_bytes().unwrap().as_ref(),
            expected
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|px| &px[..channels])
                .copied()
                .collect::<Vec<_>>()
        );

        let mut rgba = [0xfe; 24];
        DecodeRequest::new(&decode, &dst[2..])
            .stride(3)
            .decode_rgba_into(&mut rgba)
            .unwrap();
        assert_eq!(&rgba[..8], &expected[..8]);
        assert_eq!(&rgba[12..20], &expected[8..]);
        assert_eq!(&rgba[8..12], &[0xfe; 4]);
        assert_eq!(&rgba[20..], &[0xfe; 4]);

        let mut rgb = [0x28; 18];
        DecodeRequest::new(&decode, &dst[2..])
            .stride(3)
            .decode_rgb_into(&mut rgb)
            .unwrap();
        for (i, rgba) in expected.as_chunks::<4>().0.iter().enumerate() {
            let start = i / 2 * 9 + i % 2 * 3;
            assert_eq!(&rgb[start..start + 3], &rgba[..3]);
        }
    }
}

#[test]
fn typed_input_preserves_rows_without_final_padding() {
    let config = EncoderConfig::new_lossless().exact(true);
    let mut padded = PIXELS[..8].to_vec();
    padded.extend_from_slice(&[101; 4]);
    padded.extend_from_slice(&PIXELS[8..]);
    let view = PixelView::new(&padded, 2, 2, 12, PixelFormat::RGBA8_SRGB).unwrap();
    let bitstream = EncodeRequest::new_view(&config, view).encode().unwrap();
    assert_eq!(independent_rgba(&bitstream), PIXELS);
    let pixels = webpx::oneshot::decode(&bitstream).unwrap();
    assert_eq!(pixels.format(), &PixelFormat::RGBA8_SRGB);
    assert_eq!(
        pixels.as_view().to_contiguous_bytes().unwrap().as_ref(),
        PIXELS
    );

    let linear = PixelView::new(
        &PIXELS,
        2,
        2,
        8,
        PixelFormat::new(
            zenpixels::SampleLayout::RGBA8,
            zenpixels::ColorSpace::LINEAR_SRGB_ALPHA,
        )
        .unwrap(),
    )
    .unwrap();
    assert!(matches!(
        EncodeRequest::new_view(&config, linear)
            .encode()
            .unwrap_err()
            .error(),
        Error::InvalidInput(_)
    ));
}

#[test]
fn validates_limits_and_cancellation_before_processing() {
    let limited = LossyConfig::new().with_max_dimensions(1, 2);
    let mut output = vec![42];
    let err = EncodeRequest::lossy(&limited, &PIXELS, PixelLayout::Rgba8, 2, 2)
        .encode_into(&mut output)
        .unwrap_err();
    assert!(matches!(err.error(), Error::LimitExceeded(_)));
    assert_eq!(output, [42]);

    let config = LosslessConfig::new().with_limits(Limits::none().with_max_output_bytes(1));
    assert!(matches!(
        EncodeRequest::lossless(&config, &PIXELS, PixelLayout::Rgba8, 2, 2)
            .encode()
            .unwrap_err()
            .error(),
        Error::LimitExceeded(_)
    ));

    struct Cancelled;
    impl webpx::Stop for Cancelled {
        fn check(&self) -> core::result::Result<(), webpx::StopReason> {
            Err(webpx::StopReason::Cancelled)
        }
    }
    let stop = Cancelled;
    let bytes = include_bytes!("fixtures/lossless_2color.webp");
    let decode = DecodeConfig::default();
    assert!(matches!(
        DecodeRequest::new(&decode, bytes)
            .stop(&stop)
            .decode_rgba()
            .unwrap_err()
            .error(),
        Error::Stopped(_)
    ));
    assert!(matches!(
        EncodeRequest::lossy(&LossyConfig::new(), &PIXELS, PixelLayout::Rgba8, 2, 2)
            .with_stop(&stop)
            .encode()
            .unwrap_err()
            .error(),
        Error::Stopped(_)
    ));
    let limit = DecodeConfig::default().limits(Limits::none().with_max_input_bytes(1));
    assert!(matches!(
        DecodeRequest::new(&limit, bytes)
            .info()
            .unwrap_err()
            .error(),
        Error::LimitExceeded(_)
    ));
}

#[test]
fn odd_planar_geometry_and_alpha_round_trip() {
    let (w, h) = (5, 3);
    let mut yuv = webpx::YuvPlanes::new(w, h, true);
    yuv.y.fill(81);
    // Different chroma strides exercise repacking for libwebp's shared stride.
    yuv.u_stride = 4;
    yuv.u = vec![90, 90, 90, 17, 90, 90, 90, 29];
    yuv.v.fill(240);
    yuv.a.as_mut().unwrap().fill(197);
    let input = yuv.into_planar_buf().unwrap();
    let view = input.as_view();
    assert_eq!(view.chroma_siting(), ChromaSiting::Center);
    assert_eq!(view.matrix_coefficients(), Some(MatrixCoefficients::BT601));
    assert_eq!(view.range_override(), Some(SignalRange::Narrow));
    let loss = LossyConfig::new().with_quality(100.);
    let bitstream = EncodeRequest::lossy_planar(&loss, view).encode().unwrap();
    let rgba = independent_rgba(&bitstream);
    assert_eq!(rgba.len(), (w * h * 4) as usize);
    for px in rgba.as_chunks::<4>().0 {
        assert!(px[0] >= 248 && px[1] <= 7 && px[2] <= 7, "{px:?}");
        assert_eq!(px[3], 197);
    }

    let config = DecodeConfig::default();
    let planes = DecodeRequest::new(&config, &bitstream)
        .decode_planar()
        .unwrap();
    let view = planes.as_view();
    assert_eq!(view.size(), (w, h));
    let cb = view.plane_by_role(PlaneRole::Cb).unwrap();
    let cr = view.plane_by_role(PlaneRole::Cr).unwrap();
    assert_eq!((cb.width(), cb.height()), (3, 2));
    assert!(cb.rows().flatten().all(|&v| v.abs_diff(90) <= 3));
    assert!(cr.rows().flatten().all(|&v| v.abs_diff(240) <= 3));
    let full_range = input.as_view().with_range_override(SignalRange::Full);
    assert!(
        EncodeRequest::lossy_planar(&loss, full_range)
            .encode()
            .is_err()
    );
}

#[cfg(feature = "icc")]
#[test]
fn metadata_survives_native_requests_and_typed_pixels() {
    use image::ImageDecoder;
    use webpx::{ImageMetadata, metadata};

    // A structurally valid RGB ICC header with an empty tag table.
    let mut icc = [0; 132];
    icc[..4].copy_from_slice(&132u32.to_be_bytes());
    icc[12..24].copy_from_slice(b"mntrRGB XYZ ");
    icc[36..40].copy_from_slice(b"acsp");
    let config = LosslessConfig::new().with_exact(true);
    let bitstream = EncodeRequest::lossless(&config, &PIXELS, PixelLayout::Rgba8, 2, 2)
        .with_icc_profile(&icc)
        .with_metadata(
            ImageMetadata::new()
                .with_exif(b"test EXIF payload")
                .with_xmp(b"test XMP payload"),
        )
        .encode()
        .unwrap();
    let mut independent =
        image::codecs::webp::WebPDecoder::new(std::io::Cursor::new(&bitstream)).unwrap();
    assert_eq!(independent.icc_profile().unwrap().unwrap(), icc);
    assert_eq!(
        independent.exif_metadata().unwrap().unwrap(),
        b"test EXIF payload"
    );
    assert_eq!(
        independent.xmp_metadata().unwrap().unwrap(),
        b"test XMP payload"
    );
    assert_eq!(independent_rgba(&bitstream), PIXELS);

    let pixels = DecodeRequest::new(&DecodeConfig::default(), &bitstream)
        .decode()
        .unwrap();
    assert_eq!(pixels.origin().icc().unwrap().as_ref(), icc);
    assert!(
        matches!(pixels.format().color(), zenpixels::ColorSpace::Icc { profile, .. } if profile.as_ref() == icc)
    );
    let config = EncoderConfig::new_lossless().exact(true);
    let reencoded = EncodeRequest::new_view(&config, pixels.as_view())
        .encode()
        .unwrap();
    assert_eq!(metadata::icc_profile(&reencoded).unwrap().unwrap(), icc);
    assert_eq!(independent_rgba(&reencoded), PIXELS);
}

#[cfg(feature = "animation")]
#[test]
fn typed_animation_frames_preserve_data_and_start_times() {
    use image::AnimationDecoder as _;

    let mut encoder = webpx::AnimationEncoder::new(2, 2).unwrap();
    encoder.set_lossless(true);
    let first = [255, 0, 0, 255].repeat(4);
    let second = [0, 0, 255, 255].repeat(4);
    for (timestamp, pixels) in [(0, &first), (35, &second)] {
        let view = PixelView::new(pixels, 2, 2, 8, PixelFormat::RGBA8_SRGB).unwrap();
        encoder.add_frame_pixels(view, timestamp).unwrap();
    }
    let bitstream = encoder.finish(91).unwrap();
    let independent =
        image::codecs::webp::WebPDecoder::new(std::io::Cursor::new(&bitstream)).unwrap();
    let frames = independent.into_frames().collect_frames().unwrap();
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[0].delay().numer_denom_ms(), (35, 1));
    assert_eq!(frames[1].delay().numer_denom_ms(), (56, 1));
    assert_eq!(frames[0].buffer().as_raw(), &first);
    assert_eq!(frames[1].buffer().as_raw(), &second);
    assert_eq!(
        DecodeRequest::new(&DecodeConfig::default(), &bitstream)
            .decode_rgba()
            .unwrap()
            .0,
        first
    );
}

#[test]
fn lossy_requests_forward_sharp_yuv_and_upsampling() {
    let width = 17;
    let height = 11;
    let pixels: Vec<_> = (0..width * height)
        .flat_map(|i| [(i * 79) as u8, (i * 53) as u8, (i * 37) as u8])
        .collect();
    let view = PixelView::new(
        &pixels,
        width,
        height,
        width as usize * 3,
        PixelFormat::RGB8_SRGB,
    )
    .unwrap();
    let mut outputs = Vec::new();
    for sharp in [false, true] {
        let quality = 82.0;
        let request = LossyConfig::new()
            .with_sharp_yuv(sharp)
            .with_quality(quality);
        let encoded = EncodeRequest::lossy_view(&request, view.clone())
            .with_pulse(&webpx::NoPulse)
            .encode()
            .unwrap();
        let native = EncoderConfig::new_lossy()
            .with_quality(quality)
            .with_sharp_yuv(sharp);
        let request = EncodeRequest::new(&native, &pixels, PixelLayout::Rgb8, width, height)
            .with_stride(width as usize);
        #[cfg(feature = "std")]
        let from_bytes = {
            let mut bytes = Vec::new();
            request.encode_to(&mut bytes).unwrap();
            bytes
        };
        #[cfg(not(feature = "std"))]
        let from_bytes = request.encode().unwrap();
        assert_eq!(encoded, from_bytes);
        outputs.push(encoded);
    }
    assert_ne!(outputs[0], outputs[1]);

    let bitstream = &outputs[0];
    let cfg = DecodeConfig::default()
        .max_dimensions(width, height)
        .with_dithering_strength(10)
        .no_fancy_upsampling();
    let actual = DecodeRequest::new(&cfg, bitstream)
        .pulse(&webpx::NoPulse)
        .decode_rgb()
        .unwrap();
    let old_config = webpx::DecoderConfig::new()
        .no_fancy_upsampling(true)
        .with_dithering_strength(10);
    let expected = webpx::Decoder::new(bitstream)
        .unwrap()
        .config(old_config)
        .decode_rgb_raw()
        .unwrap();
    assert_eq!(actual, expected);
    assert_ne!(actual, webpx::decode_rgb(bitstream).unwrap());
}
