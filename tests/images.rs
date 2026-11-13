//! Photo processing (step 3.2): synthetic images and real photos.

mod common;

use std::io::Cursor;

use esquisse::images::{self, ImageError, Settings};

fn settings() -> Settings {
    Settings::new(3000, 85)
}

fn exif_of(jpeg: &[u8]) -> exif::Exif {
    exif::Reader::new()
        .read_from_container(&mut Cursor::new(jpeg))
        .unwrap()
}

fn field(e: &exif::Exif, tag: exif::Tag) -> Option<String> {
    e.get_field(tag, exif::In::PRIMARY)
        .map(|f| f.display_value().to_string())
}

fn decode(jpeg: &[u8]) -> image::RgbImage {
    image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
        .unwrap()
        .to_rgb8()
}

#[test]
fn keeps_useful_exif_and_drops_the_rest() {
    let src = common::jpeg(400, 300, Some(&common::full_exif(1, "2026:07:20 07:00:15")));
    let out = images::process(&src, &settings()).unwrap();
    assert_eq!((out.width, out.height), (400, 300), "jamais agrandie");
    let e = exif_of(&out.jpeg);
    assert_eq!(field(&e, exif::Tag::Make).as_deref(), Some("\"FUJIFILM\""));
    assert_eq!(field(&e, exif::Tag::Model).as_deref(), Some("\"X-T5\""));
    assert_eq!(
        field(&e, exif::Tag::LensModel).as_deref(),
        Some("\"XF56mmF1.2 R\"")
    );
    assert_eq!(field(&e, exif::Tag::ExposureTime).as_deref(), Some("1/250"));
    assert_eq!(field(&e, exif::Tag::FNumber).as_deref(), Some("2.8"));
    assert_eq!(
        field(&e, exif::Tag::PhotographicSensitivity).as_deref(),
        Some("400")
    );
    assert_eq!(field(&e, exif::Tag::FocalLength).as_deref(), Some("56"));
    assert_eq!(
        field(&e, exif::Tag::DateTimeOriginal).as_deref(),
        Some("2026-07-20 07:00:15")
    );
    assert_eq!(
        field(&e, exif::Tag::Orientation).as_deref(),
        Some("row 0 at top and column 0 at left")
    );
    for gone in [
        exif::Tag::GPSLatitude,
        exif::Tag::GPSLongitude,
        exif::Tag::BodySerialNumber,
        exif::Tag::LensSerialNumber,
        exif::Tag::Software,
        exif::Tag::Artist,
    ] {
        assert!(
            e.get_field(gone, exif::In::PRIMARY).is_none(),
            "{gone} aurait dû disparaître"
        );
    }
    assert!(
        !out.jpeg.windows(6).any(|w| w == b"SERIE-"),
        "numéro de série resté dans le fichier"
    );
    assert_eq!(out.taken.unwrap().to_string(), "2026-07-20 07:00:15");
}

#[test]
fn orientation_is_applied_then_reset() {
    // Orientation 6: the stored image must be turned 90° clockwise.
    let src = common::jpeg(200, 100, Some(&common::full_exif(6, "2026:01:01 10:00:00")));
    let out = images::process(&src, &settings()).unwrap();
    assert_eq!((out.width, out.height), (100, 200));
    let img = decode(&out.jpeg);
    // The original's red right edge is now at the bottom.
    let bottom = img.get_pixel(50, 195);
    let top = img.get_pixel(50, 4);
    assert!(
        bottom[0] > 200 && top[0] < 60,
        "haut {top:?}, bas {bottom:?}"
    );
    let e = exif_of(&out.jpeg);
    assert_eq!(
        e.get_field(exif::Tag::Orientation, exif::In::PRIMARY)
            .unwrap()
            .value
            .get_uint(0),
        Some(1)
    );
}

#[test]
fn large_images_are_reduced() {
    let src = common::jpeg(4000, 2500, None);
    let out = images::process(&src, &settings()).unwrap();
    assert_eq!((out.width, out.height), (3000, 1875));
    assert!(out.taken.is_none());
    let small = images::process(&src, &Settings::new(1000, 85)).unwrap();
    assert_eq!((small.width, small.height), (1000, 625));
}

#[test]
fn png_and_webp_become_jpeg() {
    let out = images::process(&common::png_with_alpha(64, 32), &settings()).unwrap();
    assert_eq!(images::detect(&out.jpeg), Some(images::Format::Jpeg));
    let img = decode(&out.jpeg);
    assert!(
        img.get_pixel(2, 16)[0] > 230,
        "zone transparente posée sur du blanc"
    );
    let out = images::process(&common::webp(80, 60), &settings()).unwrap();
    assert_eq!((out.width, out.height), (80, 60));
    assert_eq!(images::detect(&out.jpeg), Some(images::Format::Jpeg));
}

#[test]
fn bad_files_are_refused_with_clear_messages() {
    let err = images::process(b"Ceci est un texte renomme en .jpg", &settings()).unwrap_err();
    assert!(matches!(err, ImageError::NotAPhoto));
    assert_eq!(
        err.to_string(),
        "Ce fichier n'est pas une photo (formats acceptés : JPEG, PNG, WebP)."
    );

    let err = images::process(&common::png_bomb(100_000, 100_000), &settings()).unwrap_err();
    assert!(matches!(err, ImageError::TooManyPixels { .. }), "{err}");
    assert_eq!(
        err.to_string(),
        "Photo trop grande (10000 millions de pixels ; 100 au maximum)."
    );

    let mut truncated = common::jpeg(300, 200, None);
    truncated.truncate(truncated.len() / 3);
    let err = images::process(&truncated, &settings()).unwrap_err();
    assert!(
        err.to_string().starts_with("Photo illisible ou abîmée"),
        "{err}"
    );

    let heic = b"\x00\x00\x00\x18ftypheic\x00\x00\x00\x00mif1heic";
    let err = images::process(heic, &settings()).unwrap_err();
    assert!(matches!(err, ImageError::HeicNotSupported));

    let mut tiny = settings();
    tiny.max_bytes = 1024;
    let err = images::process(&common::jpeg(300, 200, None), &tiny).unwrap_err();
    assert!(matches!(err, ImageError::TooLarge { .. }), "{err}");
}

#[test]
fn real_camera_photo_is_cleaned() {
    let Some(src) = common::real_photo("20260720-DSCF1346.jpg") else {
        return;
    };
    let original = exif_of(&src);
    assert!(
        original
            .get_field(exif::Tag::BodySerialNumber, exif::In::PRIMARY)
            .is_some()
    );

    let out = images::process(&src, &settings()).unwrap();
    assert_eq!((out.width, out.height), (3000, 2000));
    let e = exif_of(&out.jpeg);
    assert_eq!(field(&e, exif::Tag::Make).as_deref(), Some("\"FUJIFILM\""));
    assert_eq!(field(&e, exif::Tag::Model).as_deref(), Some("\"X-S20\""));
    assert_eq!(
        field(&e, exif::Tag::LensModel).as_deref(),
        Some("\"150-500mm F/5-6.7 DiIII VC VXD A057X\"")
    );
    assert_eq!(field(&e, exif::Tag::ExposureTime).as_deref(), Some("1/640"));
    assert_eq!(
        field(&e, exif::Tag::PhotographicSensitivity).as_deref(),
        Some("3200")
    );
    assert_eq!(out.taken.unwrap().to_string(), "2026-07-20 07:02:31");
    for gone in [
        exif::Tag::BodySerialNumber,
        exif::Tag::LensSerialNumber,
        exif::Tag::Software,
    ] {
        assert!(
            e.get_field(gone, exif::In::PRIMARY).is_none(),
            "{gone} aurait dû disparaître"
        );
    }
    // No thumbnail IFD, no XMP, no Photoshop/IPTC block, no serial anywhere.
    assert!(
        e.get_field(exif::Tag::JPEGInterchangeFormat, exif::In::THUMBNAIL)
            .is_none()
    );
    for needle in [
        &b"http://ns.adobe.com"[..],
        b"Photoshop 3.0",
        b"4WA00419",
        b"Lightroom",
    ] {
        assert!(
            !out.jpeg.windows(needle.len()).any(|w| w == needle),
            "{:?} resté",
            String::from_utf8_lossy(needle)
        );
    }
    assert!(
        out.jpeg.len() < 4 * 1024 * 1024,
        "{} octets",
        out.jpeg.len()
    );
}

#[test]
fn every_real_photo_is_processed() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/images");
    let mut count = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "jpg") {
            continue;
        }
        let out = images::process(&std::fs::read(&path).unwrap(), &settings()).unwrap();
        assert_eq!(out.width.max(out.height), 3000, "{}", path.display());
        assert!(out.taken.is_some(), "{}", path.display());
        count += 1;
    }
    if count == 0 {
        eprintln!("aucune vraie photo dans tests/images : test ignoré");
    }
}
