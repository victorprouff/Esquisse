//! Minimal EXIF (TIFF) writer, and the whitelist of tags kept on photos.
//!
//! The EXIF segment of a published photo is rebuilt from scratch with only
//! the whitelisted tags, instead of removing unwanted ones from the original:
//! GPS position, serial numbers, embedded thumbnail and anything unknown
//! cannot survive by construction. The writer is generic so that tests can
//! also build EXIF data containing what must disappear.

use std::io::Cursor;

/// A TIFF value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExifValue {
    Byte(Vec<u8>),
    Ascii(String),
    Short(Vec<u16>),
    Long(Vec<u32>),
    Rational(Vec<(u32, u32)>),
    Undefined(Vec<u8>),
    SRational(Vec<(i32, i32)>),
}

impl ExifValue {
    fn type_and_bytes(&self) -> (u16, u32, Vec<u8>) {
        match self {
            ExifValue::Byte(v) => (1, v.len() as u32, v.clone()),
            ExifValue::Ascii(s) => {
                let mut b = s.as_bytes().to_vec();
                b.push(0);
                (2, b.len() as u32, b)
            }
            ExifValue::Short(v) => (
                3,
                v.len() as u32,
                v.iter().flat_map(|x| x.to_be_bytes()).collect(),
            ),
            ExifValue::Long(v) => (
                4,
                v.len() as u32,
                v.iter().flat_map(|x| x.to_be_bytes()).collect(),
            ),
            ExifValue::Rational(v) => (
                5,
                v.len() as u32,
                v.iter()
                    .flat_map(|(n, d)| n.to_be_bytes().into_iter().chain(d.to_be_bytes()))
                    .collect(),
            ),
            ExifValue::Undefined(v) => (7, v.len() as u32, v.clone()),
            ExifValue::SRational(v) => (
                10,
                v.len() as u32,
                v.iter()
                    .flat_map(|(n, d)| n.to_be_bytes().into_iter().chain(d.to_be_bytes()))
                    .collect(),
            ),
        }
    }
}

/// Tags of the three IFDs Esquisse writes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExifData {
    /// Main IFD (Make, Model, Orientation…).
    pub ifd0: Vec<(u16, ExifValue)>,
    /// EXIF sub-IFD (exposure, lens, date…).
    pub exif: Vec<(u16, ExifValue)>,
    /// GPS sub-IFD (only used by tests: Esquisse never writes GPS).
    pub gps: Vec<(u16, ExifValue)>,
}

const EXIF_POINTER: u16 = 0x8769;
const GPS_POINTER: u16 = 0x8825;

fn ifd_size(entries: &[(u16, ExifValue)]) -> usize {
    let data: usize = entries
        .iter()
        .map(|(_, v)| {
            let len = v.type_and_bytes().2.len();
            if len > 4 { len + len % 2 } else { 0 }
        })
        .sum();
    2 + 12 * entries.len() + 4 + data
}

fn write_ifd(out: &mut Vec<u8>, entries: &[(u16, ExifValue)], start: usize) {
    let mut entries = entries.to_vec();
    entries.sort_by_key(|(t, _)| *t);
    let mut data_offset = start + 2 + 12 * entries.len() + 4;
    let mut data = Vec::new();
    out.extend((entries.len() as u16).to_be_bytes());
    for (tag, value) in &entries {
        let (ty, count, bytes) = value.type_and_bytes();
        out.extend(tag.to_be_bytes());
        out.extend(ty.to_be_bytes());
        out.extend(count.to_be_bytes());
        if bytes.len() <= 4 {
            let mut inline = bytes.clone();
            inline.resize(4, 0);
            out.extend(inline);
        } else {
            out.extend((data_offset as u32).to_be_bytes());
            data.extend(&bytes);
            if bytes.len() % 2 == 1 {
                data.push(0);
            }
            data_offset += bytes.len() + bytes.len() % 2;
        }
    }
    out.extend(0u32.to_be_bytes()); // no next IFD (no thumbnail)
    out.extend(data);
}

impl ExifData {
    pub fn is_empty(&self) -> bool {
        self.ifd0.is_empty() && self.exif.is_empty() && self.gps.is_empty()
    }

    /// TIFF structure (big-endian), as stored after `Exif\0\0`.
    pub fn to_tiff(&self) -> Vec<u8> {
        let mut ifd0 = self.ifd0.clone();
        ifd0.retain(|(t, _)| *t != EXIF_POINTER && *t != GPS_POINTER);
        // Pointers first, with placeholder values: sizes do not depend on them.
        if !self.exif.is_empty() {
            ifd0.push((EXIF_POINTER, ExifValue::Long(vec![0])));
        }
        if !self.gps.is_empty() {
            ifd0.push((GPS_POINTER, ExifValue::Long(vec![0])));
        }
        let ifd0_start = 8;
        let exif_start = ifd0_start + ifd_size(&ifd0);
        let gps_start = exif_start
            + if self.exif.is_empty() {
                0
            } else {
                ifd_size(&self.exif)
            };
        for (t, v) in ifd0.iter_mut() {
            if *t == EXIF_POINTER {
                *v = ExifValue::Long(vec![exif_start as u32]);
            } else if *t == GPS_POINTER {
                *v = ExifValue::Long(vec![gps_start as u32]);
            }
        }
        let mut out = b"MM\x00\x2a\x00\x00\x00\x08".to_vec();
        write_ifd(&mut out, &ifd0, ifd0_start);
        if !self.exif.is_empty() {
            write_ifd(&mut out, &self.exif, exif_start);
        }
        if !self.gps.is_empty() {
            write_ifd(&mut out, &self.gps, gps_start);
        }
        out
    }

    /// Complete APP1 segment (`FF E1`, length, `Exif\0\0`, TIFF).
    pub fn to_app1(&self) -> Vec<u8> {
        let tiff = self.to_tiff();
        let len = (2 + 6 + tiff.len()) as u16;
        let mut seg = vec![0xFF, 0xE1];
        seg.extend(len.to_be_bytes());
        seg.extend(b"Exif\0\0");
        seg.extend(tiff);
        seg
    }
}

/// Inserts an APP1 segment into a JPEG, after SOI and a possible JFIF APP0.
pub fn insert_app1(jpeg: &[u8], app1: &[u8]) -> Vec<u8> {
    let mut pos = 2; // after SOI
    if jpeg.len() > 6 && jpeg[2] == 0xFF && jpeg[3] == 0xE0 {
        let len = u16::from_be_bytes([jpeg[4], jpeg[5]]) as usize;
        pos = (4 + len).min(jpeg.len());
    }
    let mut out = Vec::with_capacity(jpeg.len() + app1.len());
    out.extend(&jpeg[..pos]);
    out.extend(app1);
    out.extend(&jpeg[pos..]);
    out
}

/// What Esquisse keeps from the original metadata.
#[derive(Debug, Clone, Default)]
pub struct Kept {
    pub data: ExifData,
    /// EXIF orientation of the original (1 to 8).
    pub orientation: Option<u16>,
    /// Date of the shot.
    pub taken: Option<chrono::NaiveDateTime>,
}

/// IFD0 tags kept: Make, Model.
const KEEP_IFD0: &[u16] = &[0x010F, 0x0110];
/// EXIF tags kept: ExposureTime, FNumber, ExposureProgram, ISO,
/// DateTimeOriginal, OffsetTimeOriginal, ExposureBias, FocalLength,
/// FocalLengthIn35mmFilm, LensMake, LensModel.
const KEEP_EXIF: &[u16] = &[
    0x829A, 0x829D, 0x8822, 0x8827, 0x9003, 0x9011, 0x9204, 0x920A, 0xA405, 0xA433, 0xA434,
];

fn convert(value: &exif::Value) -> Option<ExifValue> {
    use exif::Value as V;
    Some(match value {
        V::Byte(v) => ExifValue::Byte(v.clone()),
        V::Ascii(parts) => {
            let s = parts.first()?;
            ExifValue::Ascii(
                String::from_utf8_lossy(s)
                    .trim_end_matches('\0')
                    .trim()
                    .to_string(),
            )
        }
        V::Short(v) => ExifValue::Short(v.clone()),
        V::Long(v) => ExifValue::Long(v.clone()),
        V::Rational(v) => ExifValue::Rational(v.iter().map(|r| (r.num, r.denom)).collect()),
        V::SRational(v) => ExifValue::SRational(v.iter().map(|r| (r.num, r.denom)).collect()),
        V::Undefined(v, _) => ExifValue::Undefined(v.clone()),
        _ => return None,
    })
}

/// Reads the original metadata and keeps only the whitelisted tags.
/// Files without EXIF (or with unreadable EXIF) simply keep nothing.
pub fn read_kept(bytes: &[u8]) -> Kept {
    let Ok(parsed) = exif::Reader::new().read_from_container(&mut Cursor::new(bytes)) else {
        return Kept::default();
    };
    let mut kept = Kept::default();
    for field in parsed.fields() {
        if field.ifd_num != exif::In::PRIMARY {
            continue;
        }
        let number = field.tag.number();
        match field.tag.context() {
            exif::Context::Tiff if number == 0x0112 => {
                kept.orientation = field.value.get_uint(0).map(|o| o as u16);
            }
            exif::Context::Tiff if KEEP_IFD0.contains(&number) => {
                if let Some(v) = convert(&field.value) {
                    kept.data.ifd0.push((number, v));
                }
            }
            exif::Context::Exif if KEEP_EXIF.contains(&number) => {
                if number == 0x9003 {
                    if let exif::Value::Ascii(parts) = &field.value {
                        if let Some(p) = parts.first() {
                            let s = String::from_utf8_lossy(p);
                            kept.taken = chrono::NaiveDateTime::parse_from_str(
                                s.trim(),
                                "%Y:%m:%d %H:%M:%S",
                            )
                            .ok();
                        }
                    }
                }
                if let Some(v) = convert(&field.value) {
                    kept.data.exif.push((number, v));
                }
            }
            _ => {}
        }
    }
    // Empty strings are not worth keeping.
    let filled = |(_, v): &(u16, ExifValue)| !matches!(v, ExifValue::Ascii(s) if s.is_empty());
    kept.data.ifd0.retain(filled);
    kept.data.exif.retain(filled);
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_exif_reads_back() {
        let data = ExifData {
            ifd0: vec![
                (0x010F, ExifValue::Ascii("FUJIFILM".into())),
                (0x0110, ExifValue::Ascii("X-S20".into())),
                (0x0112, ExifValue::Short(vec![6])),
            ],
            exif: vec![
                (0x829A, ExifValue::Rational(vec![(1, 640)])),
                (0x9003, ExifValue::Ascii("2026:07:20 07:00:15".into())),
                (0xA431, ExifValue::Ascii("4WA00419".into())),
            ],
            gps: vec![(0x0002, ExifValue::Rational(vec![(48, 1), (51, 1), (0, 1)]))],
        };
        let mut tiff = b"Exif\0\0".to_vec();
        tiff.extend(data.to_tiff());
        let parsed = exif::Reader::new().read_raw(data.to_tiff()).unwrap();
        let make = parsed
            .get_field(exif::Tag::Make, exif::In::PRIMARY)
            .unwrap();
        assert_eq!(make.display_value().to_string(), "\"FUJIFILM\"");
        assert!(
            parsed
                .get_field(exif::Tag::GPSLatitude, exif::In::PRIMARY)
                .is_some()
        );
        assert!(
            parsed
                .get_field(exif::Tag::BodySerialNumber, exif::In::PRIMARY)
                .is_some()
        );
        let et = parsed
            .get_field(exif::Tag::ExposureTime, exif::In::PRIMARY)
            .unwrap();
        assert_eq!(et.display_value().to_string(), "1/640");
    }
}
