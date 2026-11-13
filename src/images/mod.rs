//! Photo processing: format detection, limits, orientation, reduction,
//! JPEG encoding and EXIF cleaning. No web code here.

pub mod exif;
pub mod pending;

use std::io::Cursor;

use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageReader};

use crate::content::text::slugify;

/// Errors shown to the user (French).
#[derive(Debug, thiserror::Error)]
pub enum ImageError {
    #[error("Photo trop volumineuse ({size} Mo ; {max} Mo au maximum).")]
    TooLarge { size: u64, max: u64 },
    #[error("Ce fichier n'est pas une photo (formats acceptés : JPEG, PNG, WebP).")]
    NotAPhoto,
    #[error(
        "Les photos HEIC (iPhone) ne sont pas encore acceptées : exportez-la en JPEG, ou réglez l'iPhone sur « Le plus compatible » (Réglages > Appareil photo > Formats)."
    )]
    HeicNotSupported,
    #[error("Photo trop grande ({mpx} millions de pixels ; {max} au maximum).")]
    TooManyPixels { mpx: u64, max: u64 },
    #[error("Photo illisible ou abîmée ({0}).")]
    Decode(String),
    #[error("Enregistrement de la photo impossible ({0}).")]
    Encode(String),
}

/// Detected file format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Jpeg,
    Png,
    Webp,
    Heif,
}

/// Format from the first bytes of a file (never from its name).
pub fn detect(bytes: &[u8]) -> Option<Format> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(Format::Jpeg)
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(Format::Png)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(Format::Webp)
    } else if bytes.len() >= 12
        && &bytes[4..8] == b"ftyp"
        && matches!(
            &bytes[8..12],
            b"heic" | b"heix" | b"hevc" | b"hevx" | b"heim" | b"heis" | b"mif1" | b"msf1"
        )
    {
        Some(Format::Heif)
    } else {
        None
    }
}

/// Processing settings.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    /// Longest edge of the output, in pixels (never enlarged).
    pub max_edge: u32,
    /// JPEG quality (1–100).
    pub quality: u8,
    /// Largest accepted file, in bytes.
    pub max_bytes: u64,
    /// Largest accepted image, in pixels (checked before decoding).
    pub max_pixels: u64,
}

/// Largest accepted file: 50 MB.
pub const MAX_BYTES: u64 = 50 * 1024 * 1024;
/// Largest accepted image: 100 million pixels.
pub const MAX_PIXELS: u64 = 100_000_000;

impl Settings {
    pub fn new(max_edge: u32, quality: u8) -> Settings {
        Settings {
            max_edge,
            quality,
            max_bytes: MAX_BYTES,
            max_pixels: MAX_PIXELS,
        }
    }
}

/// A processed photo, ready to be committed.
#[derive(Debug, Clone)]
pub struct Processed {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Date of the shot, from EXIF.
    pub taken: Option<chrono::NaiveDateTime>,
}

/// Decodes, orients, reduces and re-encodes a photo, keeping only the
/// whitelisted EXIF tags. CPU-heavy: call it from a blocking task.
pub fn process(bytes: &[u8], settings: &Settings) -> Result<Processed, ImageError> {
    let size = bytes.len() as u64;
    if size > settings.max_bytes {
        return Err(ImageError::TooLarge {
            size: size.div_ceil(1024 * 1024),
            max: settings.max_bytes / (1024 * 1024),
        });
    }
    let format = match detect(bytes) {
        Some(Format::Heif) => return Err(ImageError::HeicNotSupported),
        Some(f) => f,
        None => return Err(ImageError::NotAPhoto),
    };
    let image_format = match format {
        Format::Jpeg => image::ImageFormat::Jpeg,
        Format::Png => image::ImageFormat::Png,
        Format::Webp => image::ImageFormat::WebP,
        Format::Heif => return Err(ImageError::HeicNotSupported),
    };

    // Dimensions from the header only: refuse decompression bombs before
    // allocating anything.
    let reader = || ImageReader::with_format(Cursor::new(bytes), image_format);
    let (w, h) = reader()
        .into_dimensions()
        .map_err(|e| ImageError::Decode(e.to_string()))?;
    let pixels = u64::from(w) * u64::from(h);
    if pixels > settings.max_pixels {
        return Err(ImageError::TooManyPixels {
            mpx: pixels.div_ceil(1_000_000),
            max: settings.max_pixels / 1_000_000,
        });
    }

    if format == Format::Jpeg && !jpeg_is_complete(bytes) {
        // The decoder would fill the missing part with grey: an interrupted
        // upload must fail instead, so that it can be sent again.
        return Err(ImageError::Decode(
            "fichier incomplet, l'envoi a sans doute été interrompu".to_string(),
        ));
    }
    let kept = exif::read_kept(bytes);
    let mut decoder = reader()
        .into_decoder()
        .map_err(|e| ImageError::Decode(e.to_string()))?;
    let icc = decoder.icc_profile().ok().flatten();
    let mut img =
        DynamicImage::from_decoder(decoder).map_err(|e| ImageError::Decode(e.to_string()))?;
    if let Some(o) = kept
        .orientation
        .and_then(|o| u8::try_from(o).ok())
        .and_then(image::metadata::Orientation::from_exif)
    {
        img.apply_orientation(o);
    }
    let rgb = flatten(img);
    let rgb = reduce(rgb, settings.max_edge)?;
    let (width, height) = rgb.dimensions();

    let mut out = Vec::new();
    let mut encoder =
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, settings.quality);
    if let Some(icc) = icc {
        // The original colour profile is kept, so that colours do not shift
        // (Display P3 photos from phones, Adobe RGB exports…).
        let _ = encoder.set_icc_profile(icc);
    }
    encoder
        .write_image(rgb.as_raw(), width, height, image::ExtendedColorType::Rgb8)
        .map_err(|e| ImageError::Encode(e.to_string()))?;

    let mut data = kept.data.clone();
    // Pixels are now upright.
    data.ifd0.push((0x0112, exif::ExifValue::Short(vec![1])));
    let jpeg = exif::insert_app1(&out, &data.to_app1());
    Ok(Processed {
        jpeg,
        width,
        height,
        taken: kept.taken,
    })
}

/// Small JPEG for the interface (never committed): `width` pixels wide,
/// oriented, without metadata.
pub fn thumbnail(bytes: &[u8], width: u32, settings: &Settings) -> Result<Vec<u8>, ImageError> {
    let format = match detect(bytes) {
        Some(Format::Jpeg) => image::ImageFormat::Jpeg,
        Some(Format::Png) => image::ImageFormat::Png,
        Some(Format::Webp) => image::ImageFormat::WebP,
        Some(Format::Heif) => return Err(ImageError::HeicNotSupported),
        None => return Err(ImageError::NotAPhoto),
    };
    let reader = || ImageReader::with_format(Cursor::new(bytes), format);
    let (w, h) = reader()
        .into_dimensions()
        .map_err(|e| ImageError::Decode(e.to_string()))?;
    if u64::from(w) * u64::from(h) > settings.max_pixels {
        return Err(ImageError::TooManyPixels {
            mpx: (u64::from(w) * u64::from(h)).div_ceil(1_000_000),
            max: settings.max_pixels / 1_000_000,
        });
    }
    let orientation = exif::read_kept(bytes).orientation;
    let mut img = reader()
        .decode()
        .map_err(|e| ImageError::Decode(e.to_string()))?;
    if let Some(o) = orientation
        .and_then(|o| u8::try_from(o).ok())
        .and_then(image::metadata::Orientation::from_exif)
    {
        img.apply_orientation(o);
    }
    let rgb = flatten(img);
    let (iw, ih) = rgb.dimensions();
    let target_w = width.min(iw);
    let target_h = ((u64::from(ih) * u64::from(target_w)) / u64::from(iw.max(1))).max(1) as u32;
    let small = reduce(rgb, target_w.max(target_h))?;
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 75)
        .write_image(
            small.as_raw(),
            small.width(),
            small.height(),
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| ImageError::Encode(e.to_string()))?;
    Ok(out)
}

/// Whether a JPEG has its end-of-image marker after the start of the image
/// data. In entropy-coded data `FF` is always followed by `00` or a restart
/// marker, so `FF D9` there really is the end. Data appended after the end
/// (motion photos…) is allowed.
fn jpeg_is_complete(bytes: &[u8]) -> bool {
    // Walk the header segments (which may embed a whole thumbnail JPEG,
    // with its own end marker) up to the real start of scan.
    let mut pos = 2;
    let sos = loop {
        if pos + 4 > bytes.len() || bytes[pos] != 0xFF {
            return false;
        }
        let marker = bytes[pos + 1];
        if marker == 0xFF {
            pos += 1; // fill byte
            continue;
        }
        let len = usize::from(u16::from_be_bytes([bytes[pos + 2], bytes[pos + 3]]));
        if marker == 0xDA {
            break pos + 2 + len;
        }
        pos += 2 + len;
    };
    sos <= bytes.len() && bytes[sos..].windows(2).any(|w| w == [0xFF, 0xD9])
}

/// RGB image; transparent areas are composited over white.
fn flatten(img: DynamicImage) -> image::RgbImage {
    if !img.color().has_alpha() {
        return img.to_rgb8();
    }
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut rgb = image::RgbImage::new(w, h);
    for (x, y, p) in rgba.enumerate_pixels() {
        let a = u32::from(p[3]);
        let blend = |c: u8| ((u32::from(c) * a + 255 * (255 - a)) / 255) as u8;
        rgb.put_pixel(x, y, image::Rgb([blend(p[0]), blend(p[1]), blend(p[2])]));
    }
    rgb
}

/// Output size: longest edge at most `max_edge`, never enlarged.
pub fn target_size(w: u32, h: u32, max_edge: u32) -> (u32, u32) {
    let longest = w.max(h);
    if longest <= max_edge {
        return (w, h);
    }
    let scale = f64::from(max_edge) / f64::from(longest);
    let sw = ((f64::from(w) * scale).round() as u32).clamp(1, max_edge);
    let sh = ((f64::from(h) * scale).round() as u32).clamp(1, max_edge);
    (sw, sh)
}

fn reduce(img: image::RgbImage, max_edge: u32) -> Result<image::RgbImage, ImageError> {
    let (w, h) = img.dimensions();
    let (tw, th) = target_size(w, h, max_edge);
    if (tw, th) == (w, h) {
        return Ok(img);
    }
    use fast_image_resize as fr;
    let src = fr::images::Image::from_vec_u8(w, h, img.into_raw(), fr::PixelType::U8x3)
        .map_err(|e| ImageError::Encode(e.to_string()))?;
    let mut dst = fr::images::Image::new(tw, th, fr::PixelType::U8x3);
    // Default algorithm: Lanczos3 convolution.
    fr::Resizer::new()
        .resize(&src, &mut dst, None)
        .map_err(|e| ImageError::Encode(e.to_string()))?;
    image::RgbImage::from_raw(tw, th, dst.into_vec())
        .ok_or_else(|| ImageError::Encode("taille de l'image réduite incohérente".to_string()))
}

/// Cleaned file name for an uploaded photo: original stem in lowercase,
/// without accents or spaces, `.jpg` extension (`IMG_1234.HEIC` →
/// `img-1234.jpg`); `photo.jpg` if nothing is left.
pub fn clean_name(original: &str) -> String {
    // Keep only the last component of whatever path the browser sent.
    let base = original.rsplit(['/', '\\']).next().unwrap_or(original);
    let stem = match base.rfind('.') {
        Some(i) if i > 0 => &base[..i],
        _ => base,
    };
    let slug = slugify(stem);
    let slug = if slug.is_empty() {
        "photo".to_string()
    } else {
        slug
    };
    format!("{slug}.jpg")
}

/// `name`, or `name-2.jpg`, `name-3.jpg`… — the first one not taken.
pub fn unique_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_string();
    }
    let stem = name.strip_suffix(".jpg").unwrap_or(name);
    (2..)
        .map(|n| format!("{stem}-{n}.jpg"))
        .find(|c| !taken(c))
        .unwrap_or_else(|| unreachable!("an infinite range always yields a free name"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(clean_name("IMG_1234.HEIC"), "img-1234.jpg");
        assert_eq!(clean_name("Été à la mer (2).jpeg"), "ete-a-la-mer-2.jpg");
        assert_eq!(clean_name("../../etc/passwd"), "passwd.jpg");
        assert_eq!(clean_name("C:\\Photos\\DSCF1262.JPG"), "dscf1262.jpg");
        assert_eq!(clean_name(".jpg"), "jpg.jpg");
        assert_eq!(clean_name("🦊.png"), "photo.jpg");
        let taken = ["a.jpg", "a-2.jpg"];
        assert_eq!(unique_name("a.jpg", |n| taken.contains(&n)), "a-3.jpg");
        assert_eq!(unique_name("b.jpg", |n| taken.contains(&n)), "b.jpg");
    }

    #[test]
    fn sizes() {
        assert_eq!(target_size(6240, 4160, 3000), (3000, 2000));
        assert_eq!(target_size(3120, 4160, 3000), (2250, 3000));
        assert_eq!(target_size(800, 600, 3000), (800, 600));
    }

    #[test]
    fn completeness_ignores_the_thumbnail_end_marker() {
        // SOI, APP1 containing a fake thumbnail with FF D9, SOS, scan data cut.
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1, 0x00, 0x06, 0xFF, 0xD8, 0xFF, 0xD9];
        jpeg.extend([0xFF, 0xDA, 0x00, 0x04, 0x01, 0x02, 0x10, 0x20, 0x30]);
        assert!(!jpeg_is_complete(&jpeg));
        jpeg.extend([0xFF, 0xD9]);
        assert!(jpeg_is_complete(&jpeg));
    }

    #[test]
    fn detection() {
        assert_eq!(detect(&[0xFF, 0xD8, 0xFF, 0xE0]), Some(Format::Jpeg));
        assert_eq!(
            detect(b"\x00\x00\x00\x18ftypheic\x00\x00"),
            Some(Format::Heif)
        );
        assert_eq!(detect(b"RIFF\x00\x00\x00\x00WEBPVP8 "), Some(Format::Webp));
        assert_eq!(detect(b"<html>"), None);
    }
}
