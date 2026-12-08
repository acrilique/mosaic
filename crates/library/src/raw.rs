//! Camera RAW files: what a sensor recorded, before the camera made a
//! picture of it.
//!
//! Nearly every such file also holds the picture the camera did make, as a
//! JPEG for its own screen. That one is shown wherever it has the pixels
//! asked for: it is read in a fraction of the time, and looks as the
//! camera meant. Where it is smaller than what is asked for, the sensor's
//! data is developed (by `rawler`, with the `raw-develop` feature), and the
//! result is given the tones of the camera's picture, so that a photo does
//! not change its look between its thumbnail and its full size.
//!
//! Nothing here ever writes to a RAW file.

use std::io::{self, Read as _};
use std::path::Path;

use chrono::NaiveDateTime;
use image::metadata::Orientation;
use image::{DynamicImage, ImageError, ImageResult, RgbImage};

use crate::metadata::Metadata;

/// Extensions (lowercase) of the RAW formats Picasa listed, and of those
/// that came after it.
pub const RAW_EXTENSIONS: [&str; 25] = [
    "3fr", "arw", "cr2", "cr3", "crw", "dcr", "dng", "erf", "iiq", "kdc", "mef", "mos", "mrw",
    "nef", "nrw", "orf", "pef", "raf", "raw", "rw2", "rwl", "sr2", "srf", "srw", "x3f",
];

/// Under this many pixels on its longer side, the picture found by
/// following the file's own structure is taken for a thumbnail, and a
/// larger one is looked for among the camera's own notes.
const SMALL_PREVIEW: u32 = 2000;
/// A camera's picture with this many pixels on its longer side makes a
/// thumbnail, and shows the faces there are to find. The first digital
/// cameras left one the size of a stamp, which does neither.
const QUICK_ENOUGH: u32 = 480;
/// How far into one of Canon's newer files its boxes of facts are
/// looked for.
const CANON_HEAD: usize = 256 * 1024;
/// How much of a file is read to learn its date: the tables that say it
/// are at the start of nearly every format.
const HEAD: u64 = 512 * 1024;
/// A preview this much of the sensor's width is the picture at full size:
/// cameras leave a few columns of the sensor out of theirs.
#[cfg(feature = "raw-develop")]
const FULL_SIZE: f32 = 0.9;

#[must_use]
pub fn is_raw(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| RAW_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// The JPEG a camera put inside a RAW file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    /// Where it starts; a JPEG says itself where it ends.
    pub start: usize,
    pub size: (u32, u32),
}

/// What a RAW file says of itself without its sensor data being read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Info {
    pub preview: Option<Preview>,
    /// The EXIF orientation (1 to 8) of the picture as stored.
    pub orientation: u8,
    pub taken: Option<NaiveDateTime>,
}

/// How much of the picture is wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    /// About this many pixels on the longer side, from the camera's own
    /// picture whatever its size: for thumbnails and for finding faces,
    /// where a library of RAW files must not take hours.
    Quick(u32),
    /// At least this many pixels on the longer side, if the file has them.
    Pixels(u32),
    /// All there is.
    Full,
}

/// A RAW file's picture, as stored: not yet turned upright.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub image: DynamicImage,
    pub orientation: Orientation,
    /// The size [`Want::Full`] gives, which `image` may be smaller than.
    pub full_size: (u32, u32),
    pub taken: Option<NaiveDateTime>,
}

fn undecodable(what: &str) -> ImageError {
    ImageError::IoError(io::Error::new(io::ErrorKind::InvalidData, what.to_owned()))
}

/// A TIFF structure, which most RAW formats are, some under a magic
/// number of their own (Olympus, Panasonic).
struct Tiff<'a> {
    data: &'a [u8],
    little: bool,
}

#[derive(Clone, Copy)]
struct Entry {
    tag: u16,
    kind: u16,
    count: u32,
    /// Where the value is in the file.
    at: usize,
}

impl<'a> Tiff<'a> {
    fn open(data: &'a [u8]) -> Option<(Self, usize)> {
        let little = match data.get(..2)? {
            b"II" => true,
            b"MM" => false,
            _ => return None,
        };
        let tiff = Tiff { data, little };
        let first = tiff.u32(4)? as usize;
        Some((tiff, first))
    }

    fn u16(&self, at: usize) -> Option<u16> {
        let bytes = *self.data.get(at..)?.first_chunk::<2>()?;
        Some(if self.little {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let bytes = *self.data.get(at..)?.first_chunk::<4>()?;
        Some(if self.little {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        })
    }

    /// The entries of the directory at `at`, and where the next one is.
    fn directory(&self, at: usize) -> Option<(Vec<Entry>, usize)> {
        let count = usize::from(self.u16(at)?);
        let mut entries = Vec::with_capacity(count);
        for index in 0..count {
            let entry = at + 2 + index * 12;
            let kind = self.u16(entry + 2)?;
            let count = self.u32(entry + 4)?;
            let unit: u64 = match kind {
                3 | 8 => 2,
                4 | 9 | 11 | 13 => 4,
                5 | 10 | 12 => 8,
                _ => 1,
            };
            let at = if unit * u64::from(count) <= 4 {
                entry + 8
            } else {
                self.u32(entry + 8)? as usize
            };
            entries.push(Entry {
                tag: self.u16(entry)?,
                kind,
                count,
                at,
            });
        }
        let next = self.u32(at + 2 + count * 12).unwrap_or(0) as usize;
        Some((entries, next))
    }

    /// The first value of an entry that holds whole numbers.
    fn number(&self, entry: &Entry) -> Option<u32> {
        self.number_at(entry, 0)
    }

    fn number_at(&self, entry: &Entry, index: u32) -> Option<u32> {
        if index >= entry.count {
            return None;
        }
        match entry.kind {
            3 => self.u16(entry.at + index as usize * 2).map(u32::from),
            4 | 13 => self.u32(entry.at + index as usize * 4),
            1 => self
                .data
                .get(entry.at + index as usize)
                .copied()
                .map(u32::from),
            _ => None,
        }
    }

    fn text(&self, entry: &Entry) -> Option<&'a str> {
        let bytes = self.data.get(entry.at..entry.at + entry.count as usize)?;
        std::str::from_utf8(bytes)
            .ok()
            .map(|text| text.trim_end_matches('\0').trim())
    }
}

fn parse_date(text: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(text, "%Y:%m:%d %H:%M:%S").ok()
}

/// What following a TIFF's directories finds.
#[derive(Default)]
struct Walked {
    /// Where JPEGs that are pictures to look at may start.
    candidates: Vec<usize>,
    orientation: Option<u8>,
    taken: Option<NaiveDateTime>,
    changed: Option<NaiveDateTime>,
    /// Adobe's format, in which the sensor's data may itself be a JPEG.
    dng: bool,
}

const COMPRESSION: u16 = 0x103;
const PHOTOMETRIC: u16 = 0x106;
const STRIP_OFFSETS: u16 = 0x111;
const ORIENTATION: u16 = 0x112;
const DATE_TIME: u16 = 0x132;
const SUB_DIRECTORIES: u16 = 0x14a;
const JPEG_START: u16 = 0x201;
const EXIF_DIRECTORY: u16 = 0x8769;
const DATE_TIME_ORIGINAL: u16 = 0x9003;
const DNG_VERSION: u16 = 0xc612;
/// Panasonic's: the whole JPEG as the value of an entry.
const JPG_FROM_RAW: u16 = 0x2e;
/// Colour filter array, and linear raw: sensor data, not a picture.
const SENSOR_DATA: [u32; 2] = [32803, 34892];

fn walk(tiff: &Tiff<'_>, first: usize) -> Walked {
    let mut walked = Walked::default();
    let mut waiting = vec![(first, true)];
    let mut seen = Vec::new();
    while let Some((at, pictures)) = waiting.pop() {
        // A damaged file may point a directory at itself.
        if at == 0 || seen.contains(&at) || seen.len() > 64 {
            continue;
        }
        seen.push(at);
        let Some((entries, next)) = tiff.directory(at) else {
            continue;
        };
        if pictures {
            waiting.push((next, true));
        }
        let find = |tag: u16| entries.iter().find(|entry| entry.tag == tag);
        let value = |tag: u16| find(tag).and_then(|entry| tiff.number(entry));
        if let Some(sub) = find(SUB_DIRECTORIES) {
            for index in 0..sub.count.min(16) {
                if let Some(at) = tiff.number_at(sub, index) {
                    waiting.push((at as usize, true));
                }
            }
        }
        if let Some(exif) = value(EXIF_DIRECTORY) {
            waiting.push((exif as usize, false));
        }
        if let Some(taken) = find(DATE_TIME_ORIGINAL).and_then(|entry| tiff.text(entry)) {
            walked.taken = walked.taken.or_else(|| parse_date(taken));
        }
        if !pictures {
            continue;
        }
        walked.dng |= find(DNG_VERSION).is_some();
        if walked.orientation.is_none() {
            walked.orientation = value(ORIENTATION)
                .and_then(|o| u8::try_from(o).ok())
                .filter(|o| (1..=8).contains(o));
        }
        if let Some(changed) = find(DATE_TIME).and_then(|entry| tiff.text(entry)) {
            walked.changed = walked.changed.or_else(|| parse_date(changed));
        }
        if let Some(start) = value(JPEG_START) {
            walked.candidates.push(start as usize);
        }
        if let Some(whole) = find(JPG_FROM_RAW).filter(|entry| entry.count > 4) {
            walked.candidates.push(whole.at);
        }
        let sensor = value(PHOTOMETRIC).is_some_and(|kind| SENSOR_DATA.contains(&kind));
        if matches!(value(COMPRESSION), Some(6 | 7))
            && !sensor
            && let Some(strips) = find(STRIP_OFFSETS).filter(|entry| entry.count == 1)
            && let Some(start) = tiff.number(strips)
        {
            walked.candidates.push(start as usize);
        }
    }
    walked
}

/// The size of the picture a JPEG starting here holds, if it is one to
/// look at: eight bits, grey or colour. The sensor data of several
/// formats is a JPEG too, of the lossless kind, which is not.
fn jpeg_size(data: &[u8]) -> Option<(u32, u32)> {
    if !data.starts_with(&[0xff, 0xd8, 0xff]) {
        return None;
    }
    let mut at = 2;
    loop {
        let head = data.get(at..at + 4)?;
        if head[0] != 0xff {
            return None;
        }
        let marker = head[1];
        let length = usize::from(u16::from_be_bytes([head[2], head[3]]));
        match marker {
            0xc0..=0xc2 => {
                let frame = data.get(at + 4..at + 10)?;
                let height = u32::from(u16::from_be_bytes([frame[1], frame[2]]));
                let width = u32::from(u16::from_be_bytes([frame[3], frame[4]]));
                let fine = frame[0] == 8 && matches!(frame[5], 1 | 3) && width > 0 && height > 0;
                return fine.then_some((width, height));
            }
            // Other ways of coding a frame, the start of the picture's
            // data, and markers that have no place in a header.
            0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf | 0xda | 0xd0..=0xd9 => return None,
            _ if length < 2 => return None,
            _ => at += 2 + length,
        }
    }
}

fn largest(data: &[u8], starts: impl Iterator<Item = usize>) -> Option<Preview> {
    starts
        .filter_map(|start| {
            let size = jpeg_size(data.get(start..)?)?;
            Some(Preview { start, size })
        })
        .max_by_key(|preview| u64::from(preview.size.0) * u64::from(preview.size.1))
}

/// Every place in the file where a JPEG to look at starts. Cameras keep
/// their larger pictures in notes of their own, each in its own form;
/// looking for the JPEGs themselves finds them all.
fn every_jpeg(data: &[u8]) -> impl Iterator<Item = usize> + '_ {
    let mut at = 0;
    std::iter::from_fn(move || {
        while at + 3 < data.len() {
            let here = at;
            at += 1;
            if data[here] == 0xff
                && data[here + 1] == 0xd8
                && data[here + 2] == 0xff
                && matches!(data[here + 3], 0xc4 | 0xdb | 0xe0..=0xef | 0xfe)
            {
                return Some(here);
            }
        }
        None
    })
}

fn longer(preview: &Preview) -> u32 {
    preview.size.0.max(preview.size.1)
}

/// The orientation and the date a JPEG's own EXIF block says.
fn jpeg_facts(jpeg: &[u8]) -> (Option<u8>, Option<NaiveDateTime>) {
    let (segments, _) = crate::save::segments(jpeg);
    let exif = segments.iter().find_map(|(marker, segment)| {
        (*marker == 0xe1)
            .then(|| segment.get(4..)?.strip_prefix(b"Exif\0\0"))
            .flatten()
    });
    let Some((tiff, first)) = exif.and_then(Tiff::open) else {
        return (None, None);
    };
    let walked = walk(&tiff, first);
    (walked.orientation, walked.taken.or(walked.changed))
}

/// Looks through a RAW file held in memory, or the start of one.
#[must_use]
pub fn inspect(data: &[u8]) -> Info {
    let mut info = Info {
        orientation: 1,
        ..Info::default()
    };
    let mut dng = false;
    let mut found = None;
    if data.starts_with(b"FUJIFILMCCD-RAW") {
        // Fuji's header says where its JPEG is.
        let start = data.get(84..88).and_then(|b| b.first_chunk::<4>());
        found = largest(
            data,
            start.map(|b| u32::from_be_bytes(*b) as usize).into_iter(),
        );
    } else if let Some((tiff, first)) = Tiff::open(data) {
        let walked = walk(&tiff, first);
        dng = walked.dng;
        info.orientation = walked.orientation.unwrap_or(1);
        info.taken = walked.taken.or(walked.changed);
        found = largest(data, walked.candidates.into_iter());
    } else if data.get(4..8) == Some(b"ftyp") {
        // Canon's newer files keep what a TIFF says in boxes of their
        // own near the start: one for the picture, one for the exposure.
        let head = &data[..data.len().min(CANON_HEAD)];
        let boxed = |name: &[u8]| {
            let at = head.windows(4).position(|window| window == name)?;
            let (tiff, first) = Tiff::open(&data[at + 4..])?;
            Some(walk(&tiff, first))
        };
        info.orientation = boxed(b"CMT1").and_then(|w| w.orientation).unwrap_or(1);
        info.taken = boxed(b"CMT2").and_then(|w| w.taken);
    }
    // Not in Adobe's format, where the sensor's data can be a JPEG of
    // the ordinary kind and would be taken for the picture.
    if !dng
        && found
            .as_ref()
            .is_none_or(|preview| longer(preview) < SMALL_PREVIEW)
    {
        let searched = largest(data, every_jpeg(data));
        if searched.as_ref().map(longer) > found.as_ref().map(longer) {
            found = searched;
        }
    }
    if let Some(preview) = &found
        && (info.taken.is_none() || info.orientation == 1)
    {
        let (orientation, taken) = jpeg_facts(&data[preview.start..]);
        if info.orientation == 1 {
            info.orientation = orientation.unwrap_or(1);
        }
        info.taken = info.taken.or(taken);
    }
    info.preview = found;
    info
}

/// When a RAW file was taken, from as little of it as says so.
pub fn metadata(path: &Path) -> io::Result<Metadata> {
    let mut file = std::fs::File::open(path)?;
    let length = file.metadata()?.len();
    let mut head = Vec::new();
    file.by_ref().take(HEAD).read_to_end(&mut head)?;
    let mut taken = inspect(&head).taken;
    if taken.is_none() && length > HEAD {
        file.read_to_end(&mut head)?;
        taken = inspect(&head).taken.or_else(|| developed::taken(&head));
    }
    Ok(Metadata {
        taken,
        ..Metadata::default()
    })
}

/// The size of the picture [`Want::Full`] gives, as stored.
#[must_use]
pub fn dimensions(path: &Path) -> Option<(u32, u32)> {
    let data = std::fs::read(path).ok()?;
    let info = inspect(&data);
    let preview = info.preview.as_ref().map(|preview| preview.size);
    let (width, height) = full_size(developed::size(&data), preview)?;
    // As for every other format: the size of the upright picture.
    Some(if info.orientation >= 5 {
        (height, width)
    } else {
        (width, height)
    })
}

/// The size of the whole picture: the sensor's, cut to the shape of the
/// camera's own picture, or else that picture's.
fn full_size(sensor: Option<(u32, u32)>, preview: Option<(u32, u32)>) -> Option<(u32, u32)> {
    match (sensor, preview) {
        (Some(sensor), Some(preview)) if !is_whole(preview, sensor) => {
            let (_, _, width, height) = same_shape(sensor, preview);
            Some((width, height))
        }
        (_, Some(preview)) => Some(preview),
        (sensor, None) => sensor,
    }
}

/// Whether the camera's picture has as many pixels as the sensor gives.
fn is_whole(preview: (u32, u32), sensor: (u32, u32)) -> bool {
    #[cfg(feature = "raw-develop")]
    {
        #[expect(clippy::cast_precision_loss, reason = "sizes of pictures")]
        let enough = sensor.0.max(sensor.1) as f32 * FULL_SIZE;
        #[expect(clippy::cast_precision_loss, reason = "sizes of pictures")]
        let has = preview.0.max(preview.1) as f32;
        has >= enough
    }
    #[cfg(not(feature = "raw-develop"))]
    {
        let _ = (preview, sensor);
        true
    }
}

/// The part of a picture of `size`, about its middle, that has the shape
/// of `like`: left, top, width, height. A camera set to another shape
/// than its sensor's cuts its picture so, and what is developed here
/// must show the same.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "sizes of pictures"
)]
fn same_shape(size: (u32, u32), like: (u32, u32)) -> (u32, u32, u32, u32) {
    let (width, height) = (size.0 as f32, size.1 as f32);
    let shape = like.0 as f32 / like.1 as f32;
    // The few pixels cameras leave off the edges are not another shape.
    let turned = (size.0 > size.1 && like.0 < like.1) || (size.0 < size.1 && like.0 > like.1);
    if (width / height / shape - 1.0).abs() < 0.02 || turned {
        return (0, 0, size.0, size.1);
    }
    if width / height > shape {
        let cut = ((height * shape).round() as u32).clamp(1, size.0);
        ((size.0 - cut) / 2, 0, cut, size.1)
    } else {
        let cut = ((width / shape).round() as u32).clamp(1, size.1);
        (0, (size.1 - cut) / 2, size.0, cut)
    }
}

/// The camera's own picture, read no larger than gives `longest` on its
/// longer side.
fn read_preview(data: &[u8], preview: &Preview, longest: Option<u32>) -> ImageResult<DynamicImage> {
    let jpeg = &data[preview.start..];
    if let Some(longest) = longest
        && let Some((picture, _)) = crate::detect::reduced_jpeg(jpeg, longest)
    {
        return Ok(picture);
    }
    image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
}

/// The picture of a RAW file held in memory.
pub fn load(data: &[u8], want: Want) -> ImageResult<Loaded> {
    let info = inspect(data);
    let orientation = Orientation::from_exif(info.orientation).unwrap_or(Orientation::NoTransforms);
    let preview_size = info.preview.as_ref().map(|preview| preview.size);
    let loaded = |image: DynamicImage, full_size: Option<(u32, u32)>| Loaded {
        full_size: full_size.unwrap_or((image.width(), image.height())),
        image,
        orientation,
        taken: info.taken,
    };
    let sensor = developed::size(data);
    let full = full_size(sensor, preview_size);
    let whole = match (preview_size, sensor) {
        (Some(preview), Some(sensor)) => is_whole(preview, sensor),
        (preview, _) => preview.is_some(),
    };
    let (longest, enough) = match want {
        Want::Quick(longest) => (Some(longest), longest.min(QUICK_ENOUGH)),
        Want::Pixels(longest) => (Some(longest), longest),
        Want::Full => (None, u32::MAX),
    };
    let usable = |preview: &&Preview| whole || longer(preview) >= enough;
    if let Some(preview) = info.preview.as_ref().filter(usable) {
        return Ok(loaded(read_preview(data, preview, longest)?, full));
    }
    let small = info
        .preview
        .as_ref()
        .and_then(|preview| read_preview(data, preview, Some(TONES_FROM)).ok());
    match developed::develop(data, small.as_ref().map(DynamicImage::to_rgb8).as_ref()) {
        Ok(image) => Ok(loaded(DynamicImage::ImageRgb8(image), None)),
        // A camera too new to be developed here still made its own picture.
        Err(error) => match &info.preview {
            Some(preview) => Ok(loaded(read_preview(data, preview, None)?, None)),
            None => Err(undecodable(&error)),
        },
    }
}

/// The picture of a RAW file, upright, and the EXIF orientation it had.
pub fn load_upright(path: &Path, want: Want) -> ImageResult<(DynamicImage, u8, (u32, u32))> {
    let data = std::fs::read(path)?;
    let loaded = load(&data, want)?;
    drop(data);
    let mut image = loaded.image;
    image.apply_orientation(loaded.orientation);
    let turned = loaded.orientation.to_exif() >= 5;
    let (width, height) = loaded.full_size;
    let full_size = if turned {
        (height, width)
    } else {
        (width, height)
    };
    Ok((image, loaded.orientation.to_exif(), full_size))
}

/// A JPEG's EXIF block that says when the picture was taken: what a
/// JPEG made from a RAW file is filed by.
pub(crate) fn exif_with_date(taken: NaiveDateTime) -> Vec<u8> {
    let date = format!("{}\0", taken.format("%Y:%m:%d %H:%M:%S"));
    let mut tiff = b"II*\x00\x08\x00\x00\x00".to_vec();
    // One directory that points at the EXIF one, which holds the date.
    tiff.extend(b"\x01\x00\x69\x87\x04\x00\x01\x00\x00\x00\x1a\x00\x00\x00\x00\x00\x00\x00");
    tiff.extend(b"\x01\x00\x03\x90\x02\x00\x14\x00\x00\x00\x2c\x00\x00\x00\x00\x00\x00\x00");
    tiff.extend(date.as_bytes());
    let mut segment = vec![0xff, 0xe1];
    let length = u16::try_from(tiff.len() + 8).unwrap_or(u16::MAX);
    segment.extend(length.to_be_bytes());
    segment.extend(b"Exif\0\0");
    segment.extend(tiff);
    segment
}

/// Puts the date a RAW file was taken into a JPEG made from it, after
/// the JPEG's own first header.
pub(crate) fn date_jpeg(encoded: Vec<u8>, taken: Option<NaiveDateTime>) -> Vec<u8> {
    let Some(taken) = taken else {
        return encoded;
    };
    let (segments, _) = crate::save::segments(&encoded);
    let after = match segments.first() {
        Some((0xe0, first)) => 2 + first.len(),
        _ => 2,
    };
    let mut out = encoded[..after].to_vec();
    out.extend(exif_with_date(taken));
    out.extend(&encoded[after..]);
    out
}

/// The longer side of the camera's picture as read to take its tones.
const TONES_FROM: u32 = 512;

/// Gives `developed` (sixteen bits, as it comes from the sensor's data)
/// the tones and colours of `like`, the camera's own small picture of the
/// same view: each channel gets the curve that makes its values as often
/// dark and as often light as they are there.
#[cfg_attr(
    not(feature = "raw-develop"),
    expect(dead_code, reason = "only what is developed")
)]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "levels of a picture, kept within their range"
)]
fn match_tones(
    developed: &image::ImageBuffer<image::Rgb<u16>, Vec<u16>>,
    like: &RgbImage,
) -> RgbImage {
    const LEVELS: usize = 4096;
    let (width, height) = developed.dimensions();
    let pixels = (width as usize) * (height as usize);
    // A few hundred thousand pixels say how often each level comes.
    let step = (pixels / 400_000).max(1);
    let mut curves = Vec::with_capacity(3);
    for channel in 0..3 {
        let mut ours = vec![0f64; LEVELS];
        for pixel in developed.as_raw().as_chunks::<3>().0.iter().step_by(step) {
            ours[usize::from(pixel[channel] >> 4)] += 1.0;
        }
        let mut theirs = [0f64; 256];
        for pixel in like.pixels() {
            theirs[usize::from(pixel.0[channel])] += 1.0;
        }
        let total = |counts: &[f64]| counts.iter().sum::<f64>().max(1.0);
        let (ours_total, theirs_total) = (total(&ours), total(&theirs));
        let mut curve = vec![0f32; LEVELS];
        let (mut below, mut level, mut below_theirs) = (0.0, 0usize, theirs[0]);
        for (value, count) in ours.iter().enumerate() {
            // The middle of the pixels of this level, among all of them.
            let rank = (below + count / 2.0) / ours_total;
            below += count;
            while level < 255 && below_theirs / theirs_total < rank {
                level += 1;
                below_theirs += theirs[level];
            }
            curve[value] = level as f32;
        }
        // A level no pixel has says nothing: it goes between what its
        // neighbours that have pixels are given.
        let has: Vec<usize> = (0..LEVELS).filter(|value| ours[*value] > 0.0).collect();
        if let (Some(&first), Some(&last)) = (has.first(), has.last()) {
            let (low, high) = (curve[first], curve[last]);
            curve[..first].fill(low);
            curve[last..].fill(high);
            for pair in has.windows(2) {
                let (from, to) = (pair[0], pair[1]);
                for value in from + 1..to {
                    let part = (value - from) as f32 / (to - from) as f32;
                    curve[value] = curve[from] + (curve[to] - curve[from]) * part;
                }
            }
        }
        // Levels crowded together in one picture and spread in the other
        // would make steps of a smooth sky: the curve is evened out.
        for _ in 0..2 {
            let before = curve.clone();
            for (value, smoothed) in curve.iter_mut().enumerate() {
                let from = value.saturating_sub(LEVELS / 64);
                let to = (value + LEVELS / 64).min(LEVELS - 1);
                let part = &before[from..=to];
                *smoothed = part.iter().sum::<f32>() / part.len() as f32;
            }
        }
        curves.push(curve);
    }
    let mut out = RgbImage::new(width, height);
    let pixels = out.as_mut().as_chunks_mut::<3>().0.iter_mut();
    for (to, from) in pixels.zip(developed.as_raw().as_chunks::<3>().0) {
        for ((to, from), curve) in to.iter_mut().zip(from).zip(&curves) {
            let value = usize::from(from >> 4);
            let part = f32::from(from & 15) / 16.0;
            let next = curve[(value + 1).min(LEVELS - 1)];
            let level = curve[value] + (next - curve[value]) * part;
            *to = level.round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

#[cfg(feature = "raw-develop")]
mod developed {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use chrono::NaiveDateTime;
    use image::{DynamicImage, RgbImage};
    use rawler::decoders::RawDecodeParams;
    use rawler::imgop::develop::RawDevelop;
    use rawler::rawsource::RawSource;

    /// The decoder reads formats nobody documents, from files that may
    /// be cut short: what it cannot make sense of must not take the
    /// program down with it.
    fn guarded<T>(work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        catch_unwind(AssertUnwindSafe(work))
            .unwrap_or_else(|_| Err("the RAW decoder gave up on this file".to_owned()))
    }

    /// The size of the picture the sensor's data makes.
    pub(super) fn size(data: &[u8]) -> Option<(u32, u32)> {
        guarded(|| {
            let source = RawSource::new_from_slice(data);
            let decoder = rawler::get_decoder(&source).map_err(|e| e.to_string())?;
            let raw = decoder
                .raw_image(&source, &RawDecodeParams::default(), true)
                .map_err(|e| e.to_string())?;
            let area = raw.crop_area.or(raw.active_area);
            let (width, height) = area.map_or((raw.width, raw.height), |area| (area.d.w, area.d.h));
            let side = |side: usize| u32::try_from(side).map_err(|e| e.to_string());
            Ok((side(width)?, side(height)?))
        })
        .ok()
        .filter(|(width, height)| *width > 0 && *height > 0)
    }

    pub(super) fn taken(data: &[u8]) -> Option<NaiveDateTime> {
        guarded(|| {
            let source = RawSource::new_from_slice(data);
            let decoder = rawler::get_decoder(&source).map_err(|e| e.to_string())?;
            let metadata = decoder
                .raw_metadata(&source, &RawDecodeParams::default())
                .map_err(|e| e.to_string())?;
            let said = metadata
                .exif
                .date_time_original
                .or(metadata.exif.create_date);
            said.as_deref()
                .and_then(super::parse_date)
                .ok_or_else(String::new)
        })
        .ok()
    }

    /// The picture the sensor's data makes, with the tones of `like` if
    /// the camera left a picture of its own, and cut to its shape.
    pub(super) fn develop(data: &[u8], like: Option<&RgbImage>) -> Result<RgbImage, String> {
        let picture = guarded(|| {
            let source = RawSource::new_from_slice(data);
            let decoder = rawler::get_decoder(&source).map_err(|e| e.to_string())?;
            let raw = decoder
                .raw_image(&source, &RawDecodeParams::default(), false)
                .map_err(|e| e.to_string())?;
            let developed = RawDevelop::default()
                .develop_intermediate(&raw)
                .map_err(|e| e.to_string())?;
            developed
                .to_dynamic_image()
                .ok_or_else(|| "the developed picture has no pixels".to_owned())
        })?;
        let Some(like) = like else {
            return Ok(picture.into_rgb8());
        };
        let (x, y, width, height) =
            super::same_shape((picture.width(), picture.height()), like.dimensions());
        let cut = picture.crop_imm(x, y, width, height);
        Ok(match cut {
            DynamicImage::ImageRgb16(picture) => super::match_tones(&picture, like),
            other => super::match_tones(&other.into_rgb16(), like),
        })
    }
}

#[cfg(not(feature = "raw-develop"))]
mod developed {
    use chrono::NaiveDateTime;
    use image::RgbImage;

    pub(super) fn size(_: &[u8]) -> Option<(u32, u32)> {
        None
    }

    pub(super) fn taken(_: &[u8]) -> Option<NaiveDateTime> {
        None
    }

    pub(super) fn develop(_: &[u8], _: Option<&RgbImage>) -> Result<RgbImage, String> {
        Err("this build of the program does not develop RAW files".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use image::codecs::jpeg::JpegEncoder;

    use super::*;

    fn jpeg(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::new();
        JpegEncoder::new_with_quality(&mut out, 80)
            .encode_image(&RgbImage::from_pixel(
                width,
                height,
                image::Rgb([200, 120, 40]),
            ))
            .unwrap();
        out
    }

    /// The header of a JPEG of the lossless kind, as sensor data is
    /// stored in several formats.
    fn lossless(width: u16, height: u16) -> Vec<u8> {
        let mut out = vec![0xff, 0xd8, 0xff, 0xc4, 0, 4, 0, 0, 0xff, 0xc3, 0, 11, 14];
        out.extend(height.to_be_bytes());
        out.extend(width.to_be_bytes());
        out.extend([2, 1, 0x11, 0, 2, 0x11, 0]);
        out
    }

    #[test]
    fn only_a_jpeg_to_look_at_is_taken_for_the_cameras_picture() {
        assert_eq!(jpeg_size(&jpeg(40, 30)), Some((40, 30)));
        assert_eq!(jpeg_size(&lossless(4000, 3000)), None);
        assert_eq!(jpeg_size(&jpeg(40, 30)[..20]), None);
        assert_eq!(jpeg_size(b"\xff\xd8\xff"), None);
        assert_eq!(jpeg_size(b""), None);
    }

    #[test]
    fn fuji_says_where_its_picture_is() {
        let picture = jpeg(64, 48);
        let mut file = b"FUJIFILMCCD-RAW 0201FF389501FinePix S5000".to_vec();
        file.resize(160, 0);
        file[84..88].copy_from_slice(&160u32.to_be_bytes());
        file[88..92].copy_from_slice(&u32::try_from(picture.len()).unwrap().to_be_bytes());
        file.extend(&picture);
        file.extend(lossless(4000, 3000));
        let info = inspect(&file);
        assert_eq!(
            info.preview,
            Some(Preview {
                start: 160,
                size: (64, 48)
            })
        );
        let loaded = load(&file, Want::Quick(32)).unwrap();
        // Read at the half of its size that is enough.
        assert_eq!((loaded.image.width(), loaded.image.height()), (32, 24));
        assert_eq!(loaded.full_size, (64, 48));
    }

    #[test]
    fn a_picture_kept_in_the_cameras_own_notes_is_found() {
        // Olympus' magic number, a directory with only a thumbnail in
        // it, and the larger picture somewhere the directory does not say.
        let (thumbnail, larger) = (jpeg(16, 12), jpeg(96, 72));
        let entry = |tag: u16, kind: u16, value: u32| {
            let mut entry = tag.to_le_bytes().to_vec();
            entry.extend(kind.to_le_bytes());
            entry.extend(1u32.to_le_bytes());
            entry.extend(value.to_le_bytes());
            entry
        };
        let made = |adobe: bool| {
            let mut file = b"IIRO\x08\x00\x00\x00".to_vec();
            file.extend((3 + u16::from(adobe)).to_le_bytes());
            file.extend(entry(ORIENTATION, 3, 8));
            file.extend(entry(JPEG_START, 4, 100));
            file.extend(entry(0x202, 4, u32::try_from(thumbnail.len()).unwrap()));
            if adobe {
                file.extend(entry(DNG_VERSION, 1, 1));
            }
            file.extend(0u32.to_le_bytes());
            file.resize(100, 0);
            file.extend(&thumbnail);
            file.extend(lossless(4000, 3000));
            file.extend([0xff, 0xd8, 0xff, 0, 0]);
            let at = file.len();
            file.extend(&larger);
            (file, at)
        };
        let (file, at) = made(false);
        let info = inspect(&file);
        assert_eq!(info.orientation, 8);
        assert_eq!(
            info.preview,
            Some(Preview {
                start: at,
                size: (96, 72)
            })
        );

        // In Adobe's format the sensor's data may be a JPEG like any
        // other: there, only what the directories say is believed.
        let info = inspect(&made(true).0);
        assert_eq!(info.preview.map(|p| p.size), Some((16, 12)));
    }

    #[test]
    fn canons_newer_files_say_their_date_and_orientation_in_boxes() {
        let entry = |tag: u16, kind: u16, count: u32, value: u32| {
            let mut entry = tag.to_le_bytes().to_vec();
            entry.extend(kind.to_le_bytes());
            entry.extend(count.to_le_bytes());
            entry.extend(value.to_le_bytes());
            entry
        };
        let mut file = b"\0\0\0\x18ftypcrx \0\0\0\x01crx isom".to_vec();
        file.extend(b"\0\0\0\x1eCMT1II*\0\x08\0\0\0\x01\0");
        file.extend(entry(ORIENTATION, 3, 1, 6));
        file.extend([0; 4]);
        file.extend(b"\0\0\0\x32CMT2II*\0\x08\0\0\0\x01\0");
        file.extend(entry(DATE_TIME_ORIGINAL, 2, 20, 26));
        file.extend([0; 4]);
        file.extend(b"2026:01:22 15:41:52\0");
        file.extend(jpeg(64, 48));
        let info = inspect(&file);
        assert_eq!(info.orientation, 6);
        assert_eq!(info.taken, parse_date("2026:01:22 15:41:52"));
        assert_eq!(info.preview.map(|p| p.size), Some((64, 48)));
    }

    #[test]
    fn the_cameras_shape_is_cut_from_the_middle() {
        assert_eq!(same_shape((800, 600), (400, 300)), (0, 0, 800, 600));
        assert_eq!(same_shape((808, 600), (400, 300)), (0, 0, 808, 600));
        assert_eq!(same_shape((800, 600), (1600, 900)), (0, 75, 800, 450));
        assert_eq!(same_shape((800, 600), (300, 300)), (100, 0, 600, 600));
        // One lying and one upright are not two shapes of one view.
        assert_eq!(same_shape((800, 600), (300, 400)), (0, 0, 800, 600));
    }

    #[test]
    fn a_jpeg_made_from_a_raw_file_says_when_it_was_taken() {
        let taken = parse_date("2019:08:03 17:20:05");
        let dated = date_jpeg(jpeg(8, 8), taken);
        assert_eq!(jpeg_facts(&dated).1, taken);
        assert_eq!(jpeg_size(&dated), Some((8, 8)));
        assert_eq!(date_jpeg(jpeg(8, 8), None), jpeg(8, 8));
    }
}
