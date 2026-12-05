//! Picasa stores a JPEG's caption and tags inside the file, as IPTC data in
//! a Photoshop block, not in `.picasa.ini`. Only the file's header is read.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use chrono::{NaiveDate, NaiveDateTime};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Metadata {
    /// When the camera took the picture, in the camera's local time.
    pub taken: Option<NaiveDateTime>,
    pub caption: Option<String>,
    /// Picasa's tags (IPTC keywords).
    pub tags: Vec<String>,
}

pub fn read(path: &Path) -> io::Result<Metadata> {
    let mut file = BufReader::new(File::open(path)?);
    let mut start = [0u8; 2];
    if file.read_exact(&mut start).is_err() {
        return Ok(Metadata::default());
    }
    if start == [0xFF, 0xD8] {
        return Ok(read_jpeg(&mut file));
    }
    file.seek(SeekFrom::Start(0))?;
    let exif = exif::Reader::new().read_from_container(&mut file).ok();
    Ok(Metadata {
        taken: exif.as_ref().and_then(exif_taken),
        ..Metadata::default()
    })
}

fn read_jpeg(file: &mut impl Read) -> Metadata {
    let mut meta = Metadata::default();
    let mut iptc_date = None;
    loop {
        let mut head = [0u8; 4];
        if file.read_exact(&mut head).is_err() || head[0] != 0xFF {
            break;
        }
        let marker = head[1];
        let length = usize::from(u16::from_be_bytes([head[2], head[3]]));
        if marker == 0xDA || length < 2 {
            break;
        }
        let mut segment = vec![0u8; length - 2];
        if file.read_exact(&mut segment).is_err() {
            break;
        }
        if marker == 0xE1
            && let Some(tiff) = segment.strip_prefix(b"Exif\0\0")
            && let Ok(exif) = exif::Reader::new().read_raw(tiff.to_vec())
        {
            meta.taken = meta.taken.or_else(|| exif_taken(&exif));
        } else if marker == 0xED
            && let Some(blocks) = segment.strip_prefix(b"Photoshop 3.0\0")
        {
            read_photoshop(blocks, &mut meta, &mut iptc_date);
        }
    }
    // A scan has no camera date, but Picasa may have recorded one.
    meta.taken = meta.taken.or(iptc_date);
    meta
}

fn exif_taken(exif: &exif::Exif) -> Option<NaiveDateTime> {
    let field = exif.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY)?;
    let exif::Value::Ascii(values) = &field.value else {
        return None;
    };
    let text = std::str::from_utf8(values.first()?).ok()?;
    NaiveDateTime::parse_from_str(text.trim_end_matches('\0').trim(), "%Y:%m:%d %H:%M:%S").ok()
}

/// A Photoshop block is a list of `8BIM` resources; number 0x0404 is IPTC.
fn read_photoshop(mut data: &[u8], meta: &mut Metadata, recorded: &mut Option<NaiveDateTime>) {
    while let Some(rest) = data.strip_prefix(b"8BIM") {
        let Some((id, rest)) = rest.split_first_chunk::<2>() else {
            return;
        };
        // Resource names and bodies are padded to an even size.
        let Some(&name_length) = rest.first() else {
            return;
        };
        let name_size = (usize::from(name_length) + 2) & !1;
        let Some(rest) = rest.get(name_size..) else {
            return;
        };
        let Some((size, rest)) = rest.split_first_chunk::<4>() else {
            return;
        };
        let size = u32::from_be_bytes(*size) as usize;
        let Some(body) = rest.get(..size) else {
            return;
        };
        if u16::from_be_bytes(*id) == 0x0404 {
            read_iptc(body, meta, recorded);
        }
        data = rest.get((size + 1) & !1..).unwrap_or(&[]);
    }
}

/// IPTC is a list of records: 0x1C, record number, dataset number, a
/// two-byte length, then the value.
fn read_iptc(mut data: &[u8], meta: &mut Metadata, recorded: &mut Option<NaiveDateTime>) {
    let (mut day, mut time) = (None, None);
    while let [0x1C, record, dataset, high, low, rest @ ..] = data {
        let length = usize::from(u16::from_be_bytes([*high, *low]));
        let Some(value) = rest.get(..length) else {
            return;
        };
        data = &rest[length..];
        match (record, dataset) {
            (2, 120) => meta.caption = Some(text(value)).filter(|c| !c.is_empty()),
            (2, 25) => {
                let tag = text(value);
                if !tag.is_empty() && !meta.tags.contains(&tag) {
                    meta.tags.push(tag);
                }
            }
            (2, 55) => day = NaiveDate::parse_from_str(&text(value), "%Y%m%d").ok(),
            // HHMMSS, possibly followed by a time zone we ignore.
            (2, 60) => {
                time = text(value)
                    .get(..6)
                    .and_then(|t| chrono::NaiveTime::parse_from_str(t, "%H%M%S").ok());
            }
            _ => {}
        }
    }
    *recorded = day.map(|day| day.and_time(time.unwrap_or_default()));
}

/// Text is UTF-8 when the file says so, as Picasa's does. Unmarked text that
/// happens to be valid UTF-8 almost always is; anything else is Latin-1.
fn text(bytes: &[u8]) -> String {
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
    };
    text.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Photoshop block Picasa 3.9 wrote into a real photo captioned
    /// "eme", with two tags and a date added in the same encoding.
    fn picasa_block() -> Vec<u8> {
        let mut iptc = Vec::new();
        for (record, dataset, value) in [
            (1u8, 0u8, &b"\x00\x04"[..]),
            (1, 90, b"\x1b%G"),
            (2, 0, b"\x00\x04"),
            (2, 120, "Excursi\u{f3} al Montg\u{f3}".as_bytes()),
            (2, 25, b"platja"),
            (2, 25, b"estiu"),
            (2, 55, b"20250625"),
            (2, 60, b"183045+0200"),
        ] {
            iptc.extend([0x1C, record, dataset]);
            iptc.extend(u16::try_from(value.len()).unwrap().to_be_bytes());
            iptc.extend(value);
        }
        let mut block = b"Photoshop 3.0\x008BIM\x04\x04\x00\x00".to_vec();
        block.extend(u32::try_from(iptc.len()).unwrap().to_be_bytes());
        block.extend(&iptc);
        if iptc.len() % 2 == 1 {
            block.push(0);
        }
        block.extend(b"8BIM\x04\x25\x00\x00\x00\x00\x00\x02ab");
        block
    }

    fn jpeg_with(segments: &[(u8, Vec<u8>)]) -> Vec<u8> {
        let mut file = vec![0xFF, 0xD8];
        for (marker, body) in segments {
            file.extend([0xFF, *marker]);
            file.extend(u16::try_from(body.len() + 2).unwrap().to_be_bytes());
            file.extend(body);
        }
        file.extend([0xFF, 0xDA, 0x00, 0x02, 0xFF, 0xD9]);
        file
    }

    #[test]
    fn reads_caption_tags_and_date() {
        let file = jpeg_with(&[(0xE0, b"JFIF\0".to_vec()), (0xED, picasa_block())]);
        let meta = read_jpeg(&mut &file[2..]);
        assert_eq!(meta.caption.as_deref(), Some("Excursió al Montgó"));
        assert_eq!(meta.tags, ["platja", "estiu"]);
        let taken = NaiveDate::from_ymd_opt(2025, 6, 25)
            .unwrap()
            .and_hms_opt(18, 30, 45);
        assert_eq!(meta.taken, taken);
    }

    #[test]
    fn camera_date_wins_and_damage_is_survived() {
        // A minimal EXIF block: one IFD pointing at an Exif IFD with DateTimeOriginal.
        let mut tiff = b"II*\x00\x08\x00\x00\x00".to_vec();
        tiff.extend(b"\x01\x00\x69\x87\x04\x00\x01\x00\x00\x00\x1a\x00\x00\x00\x00\x00\x00\x00");
        tiff.extend(b"\x01\x00\x03\x90\x02\x00\x14\x00\x00\x00\x2c\x00\x00\x00\x00\x00\x00\x00");
        tiff.extend(b"2011:07:01 09:15:00\x00");
        let mut exif = b"Exif\0\0".to_vec();
        exif.extend(&tiff);
        let file = jpeg_with(&[(0xE1, exif), (0xED, picasa_block())]);
        let meta = read_jpeg(&mut &file[2..]);
        let taken = NaiveDate::from_ymd_opt(2011, 7, 1)
            .unwrap()
            .and_hms_opt(9, 15, 0);
        assert_eq!(meta.taken, taken);

        // Photos get truncated by failed copies; that must never crash a scan.
        for end in 0..file.len() {
            let _ = read_jpeg(&mut &file[2.min(end)..end]);
        }
        assert_eq!(read_jpeg(&mut &b"garbage"[..]), Metadata::default());
    }
}
