//! Picasa stores a JPEG's caption and tags inside the file, as IPTC data in
//! a Photoshop block, not in `.picasa.ini`. Only the file's header is read,
//! and writing changes nothing but that block.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write as _};
use std::path::Path;

const PHOTOSHOP: &[u8] = b"Photoshop 3.0\0";
const IPTC_RESOURCE: u16 = 0x0404;
/// The dataset that declares the text of the others to be UTF-8.
const UTF8_MARK: &[u8] = b"\x1b%G";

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
    if crate::video::is_video(path) {
        return crate::video::metadata(path);
    }
    // By its name: most of these are TIFF files to look at, and what a
    // TIFF reader finds first in them is a thumbnail's directory.
    if crate::raw::is_raw(path) {
        return crate::raw::metadata(path);
    }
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

/// Whether a caption and tags can be stored inside this file.
#[must_use]
pub fn can_embed(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["jpg", "jpeg", "jpe"].contains(&e.to_ascii_lowercase().as_str()))
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_owned())
}

/// Sets the caption and tags of a JPEG, leaving its picture and the rest
/// of its metadata as they are. The file is replaced in one step.
pub fn write(path: &Path, caption: Option<&str>, tags: &[String]) -> io::Result<()> {
    let bytes = std::fs::read(path)?;
    let Some(rewritten) = rewrite_jpeg(&bytes, caption, tags)? else {
        return Ok(());
    };
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let temporary = path.with_file_name(format!(".{name}.tagging"));
    let result = File::create(&temporary)
        .and_then(|mut file| {
            file.write_all(&rewritten)?;
            // The rename can reach the disk before the bytes do, and a
            // power cut then leaves an empty file where the photo was.
            file.sync_all()
        })
        .and_then(|()| {
            let permissions = std::fs::metadata(path)?.permissions();
            std::fs::set_permissions(&temporary, permissions)
        })
        .and_then(|()| std::fs::rename(&temporary, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

/// `None` when the file already says exactly this.
pub(crate) fn rewrite_jpeg(
    bytes: &[u8],
    caption: Option<&str>,
    tags: &[String],
) -> io::Result<Option<Vec<u8>>> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return Err(invalid("not a JPEG"));
    }
    let mut at = 2;
    let mut block = None;
    let mut insert_at = None;
    loop {
        let head = bytes.get(at..at + 4).ok_or_else(|| invalid("cut short"))?;
        if head[0] != 0xFF {
            return Err(invalid("damaged header"));
        }
        let marker = head[1];
        let length = usize::from(u16::from_be_bytes([head[2], head[3]]));
        // Where the block goes if there is none: after the blocks that
        // come first by convention (JFIF, EXIF, XMP, colour profile).
        if insert_at.is_none() && !(0xE0..=0xEC).contains(&marker) {
            insert_at = Some(at);
        }
        if marker == 0xDA {
            break;
        }
        let end = at + 2 + length;
        let body = bytes.get(at + 4..end).ok_or_else(|| invalid("cut short"))?;
        if marker == 0xED && body.starts_with(PHOTOSHOP) {
            if block.is_some() {
                return Err(invalid("more than one Photoshop block"));
            }
            block = Some((at, end));
        }
        at = end;
    }

    let old_resources = block.map_or(&[][..], |(start, end)| {
        &bytes[start + 4 + PHOTOSHOP.len()..end]
    });
    let mut resources = split_resources(old_resources)?;
    let old_iptc = resources
        .iter()
        .find(|(id, ..)| *id == IPTC_RESOURCE)
        .map_or(&[][..], |(_, _, body)| body);
    let mut before = Metadata::default();
    read_iptc(old_iptc, &mut before, &mut None);
    let caption = caption.map(str::trim).filter(|c| !c.is_empty());
    if before.caption.as_deref() == caption && before.tags == tags {
        return Ok(None);
    }
    let iptc = build_iptc(old_iptc, caption, tags)?;
    match resources.iter_mut().find(|(id, ..)| *id == IPTC_RESOURCE) {
        Some((.., body)) => *body = &iptc,
        None => resources.insert(0, (IPTC_RESOURCE, &[0, 0], &iptc)),
    }

    let mut segment = PHOTOSHOP.to_vec();
    for (id, name, body) in resources {
        segment.extend(b"8BIM");
        segment.extend(id.to_be_bytes());
        segment.extend(name);
        segment.extend(u32::try_from(body.len()).unwrap_or(u32::MAX).to_be_bytes());
        segment.extend(body);
        if body.len() % 2 == 1 {
            segment.push(0);
        }
    }
    let length = u16::try_from(segment.len() + 2).map_err(|_| invalid("too much metadata"))?;
    let (start, end) = block.unwrap_or_else(|| {
        let at = insert_at.unwrap_or(2);
        (at, at)
    });
    let mut out = Vec::with_capacity(bytes.len() + segment.len() + 4);
    out.extend(&bytes[..start]);
    out.extend([0xFF, 0xED]);
    out.extend(length.to_be_bytes());
    out.extend(segment);
    out.extend(&bytes[end..]);
    Ok(Some(out))
}

/// A resource of a Photoshop block: its number, its padded name and its
/// body.
type Resource<'a> = (u16, &'a [u8], &'a [u8]);

fn split_resources(mut data: &[u8]) -> io::Result<Vec<Resource<'_>>> {
    let damaged = || invalid("damaged Photoshop block");
    let mut out = Vec::new();
    while !data.is_empty() {
        let rest = data.strip_prefix(b"8BIM").ok_or_else(damaged)?;
        let (id, rest) = rest.split_first_chunk::<2>().ok_or_else(damaged)?;
        let name_size = (usize::from(*rest.first().ok_or_else(damaged)?) + 2) & !1;
        let (name, rest) = rest.split_at_checked(name_size).ok_or_else(damaged)?;
        let (size, rest) = rest.split_first_chunk::<4>().ok_or_else(damaged)?;
        let size = u32::from_be_bytes(*size) as usize;
        let body = rest.get(..size).ok_or_else(damaged)?;
        out.push((u16::from_be_bytes(*id), name, body));
        data = rest.get((size + 1) & !1..).unwrap_or(&[]);
    }
    Ok(out)
}

fn build_iptc(old: &[u8], caption: Option<&str>, tags: &[String]) -> io::Result<Vec<u8>> {
    let mut datasets: Vec<(u8, u8, Vec<u8>)> = Vec::new();
    let mut data = old;
    while let [0x1C, record, dataset, high, low, rest @ ..] = data {
        let length = usize::from(u16::from_be_bytes([*high, *low]));
        // A length with the top bit set is in a longer form nobody uses
        // for captions; better to refuse than to cut such a file up.
        let value = rest
            .get(..length)
            .filter(|_| length < 0x8000)
            .ok_or_else(|| invalid("damaged IPTC data"))?;
        datasets.push((*record, *dataset, value.to_vec()));
        data = &rest[length..];
    }
    // Padding is harmless; anything else is data this would throw away.
    if data.iter().any(|&b| b != 0) {
        return Err(invalid("damaged IPTC data"));
    }
    let was_utf8 = datasets
        .iter()
        .any(|(record, dataset, value)| (*record, *dataset) == (1, 90) && value == UTF8_MARK);
    datasets
        .retain(|(record, dataset, _)| !matches!((*record, *dataset), (1, 90) | (2, 0 | 25 | 120)));
    if !was_utf8 {
        // What was Latin-1 has to be said again in the encoding now declared.
        for (record, _, value) in &mut datasets {
            if *record == 2 && std::str::from_utf8(value).is_err() {
                *value = value
                    .iter()
                    .map(|&b| char::from(b))
                    .collect::<String>()
                    .into_bytes();
            }
        }
    }
    let mut ordered = vec![(1, 90, UTF8_MARK.to_vec())];
    ordered.extend(datasets.iter().filter(|d| d.0 == 1).cloned());
    ordered.push((2, 0, vec![0, 4]));
    ordered.extend(datasets.iter().filter(|d| d.0 == 2).cloned());
    ordered.extend(caption.map(|c| (2, 120, c.as_bytes().to_vec())));
    ordered.extend(
        tags.iter()
            .map(|tag| (2, 25, tag.trim().as_bytes().to_vec())),
    );
    ordered.extend(datasets.iter().filter(|d| d.0 > 2).cloned());

    let mut out = Vec::new();
    for (record, dataset, value) in ordered {
        let length = u16::try_from(value.len())
            .ok()
            .filter(|l| *l < 0x8000)
            .ok_or_else(|| invalid("text too long"))?;
        out.extend([0x1C, record, dataset]);
        out.extend(length.to_be_bytes());
        out.extend(value);
    }
    Ok(out)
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
    fn writing_changes_only_the_caption_and_tags() {
        let plain = jpeg_with(&[(0xE0, b"JFIF\0".to_vec()), (0xDB, vec![7; 10])]);
        let tags = ["estiu".to_owned(), "Montg\u{f3}".to_owned()];
        let written = rewrite_jpeg(&plain, Some("Hola"), &tags).unwrap().unwrap();
        // The block goes after JFIF and before the tables.
        assert_eq!(written[..11], plain[..11]);
        assert_eq!(written[11..13], [0xFF, 0xED]);
        assert!(written.ends_with(&plain[11..]));
        let meta = read_jpeg(&mut &written[2..]);
        assert_eq!(meta.caption.as_deref(), Some("Hola"));
        assert_eq!(meta.tags, tags);
        assert_eq!(rewrite_jpeg(&written, Some("Hola"), &tags).unwrap(), None);
        assert_eq!(rewrite_jpeg(&plain, None, &[]).unwrap(), None);

        // What Picasa wrote besides stays: the date and the other resource.
        let file = jpeg_with(&[(0xE0, b"JFIF\0".to_vec()), (0xED, picasa_block())]);
        let written = rewrite_jpeg(&file, None, &["sol".to_owned()])
            .unwrap()
            .unwrap();
        let meta = read_jpeg(&mut &written[2..]);
        assert_eq!(meta.caption, None);
        assert_eq!(meta.tags, ["sol"]);
        assert_eq!(
            meta.taken.map(|t| t.to_string()).as_deref(),
            Some("2025-06-25 18:30:45")
        );
        let tail = b"8BIM\x04\x25\x00\x00\x00\x00\x00\x02ab";
        assert!(written.windows(tail.len()).any(|w| w == tail));
        assert!(written.ends_with(&[0xFF, 0xDA, 0x00, 0x02, 0xFF, 0xD9]));

        assert!(rewrite_jpeg(b"GIF89a", Some("x"), &[]).is_err());
        assert!(rewrite_jpeg(&plain[..8], Some("x"), &[]).is_err());
    }

    #[test]
    fn latin1_text_is_kept_readable_once_utf8_is_declared() {
        let mut iptc = Vec::new();
        for (dataset, value) in [(0u8, &b"\x00\x02"[..]), (80, b"Sim\xf3")] {
            iptc.extend([0x1C, 2, dataset]);
            iptc.extend(u16::try_from(value.len()).unwrap().to_be_bytes());
            iptc.extend(value);
        }
        let built = build_iptc(&iptc, Some("x"), &[]).unwrap();
        let author = "Sim\u{f3}".as_bytes();
        assert!(built.windows(author.len()).any(|w| w == author));
        assert!(built.starts_with(b"\x1c\x01\x5a\x00\x03\x1b%G"));

        // Padding after the last dataset is let go; anything else is not
        // thrown away without a word.
        let padded = [&iptc[..], &[0, 0]].concat();
        assert_eq!(build_iptc(&padded, Some("x"), &[]).unwrap(), built);
        let trailing = [&iptc[..], b"\x1d\x02\x50"].concat();
        assert!(build_iptc(&trailing, Some("x"), &[]).is_err());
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
