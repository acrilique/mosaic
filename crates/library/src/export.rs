//! Picasa's Export Picture to Folder: copies of photos with their edits
//! drawn into them, at a chosen size and quality, to send elsewhere.
//! Neither the photo nor its ini is written to.

use std::fmt;
use std::fs::OpenOptions;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageError, ImageFormat, ImageReader, Rgb, RgbImage};
use picasa_format::FolderMeta;

use crate::render::{Edits, decode_oriented};
use crate::save::{JPEG_QUALITY, carry_metadata, segments};

/// The sizes Picasa's slider stopped at, and some for today's screens.
pub const SIZES: [u32; 12] = [
    320, 480, 640, 800, 1024, 1280, 1600, 1920, 2048, 2560, 3200, 4096,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Size {
    #[default]
    Original,
    /// At most this many pixels on the longer side. A smaller picture is
    /// not enlarged, which would add size and no detail.
    LongestSide(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Quality {
    /// As near to the original's as can be told from it.
    #[default]
    Automatic,
    Normal,
    Maximum,
    Minimum,
    Custom(u8),
}

impl Quality {
    pub const NORMAL: u8 = 85;
    pub const MAXIMUM: u8 = 100;
    pub const MINIMUM: u8 = 10;

    /// The JPEG quality to write a picture with that came from `source`.
    #[must_use]
    pub fn level(self, source: &[u8]) -> u8 {
        match self {
            // A picture that was never a JPEG has lost nothing yet.
            Quality::Automatic => jpeg_quality(source).unwrap_or(JPEG_QUALITY),
            Quality::Normal => Self::NORMAL,
            Quality::Maximum => Self::MAXIMUM,
            Quality::Minimum => Self::MINIMUM,
            Quality::Custom(level) => level.clamp(1, 100),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    pub size: Size,
    pub quality: Quality,
    /// A line written in the corner of every picture.
    pub watermark: Option<String>,
}

impl Options {
    fn watermark(&self) -> Option<&str> {
        self.watermark
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
    }
}

/// Why a photo was not exported.
#[derive(Debug)]
pub enum Failure {
    /// It has edits that are not drawn here: the copy would not be the
    /// picture Picasa showed.
    Unsupported(Vec<String>),
    Other(ImageError),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::Unsupported(edits) => {
                write!(f, "edits that cannot be drawn: {}", edits.join(", "))
            }
            Failure::Other(error) => error.fmt(f),
        }
    }
}

impl From<ImageError> for Failure {
    fn from(error: ImageError) -> Self {
        Failure::Other(error)
    }
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Failure::Other(ImageError::IoError(error))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exported {
    pub path: PathBuf,
    /// The file is the photo's, byte for byte.
    pub copied: bool,
    /// The photo is in another format, and the file is a JPEG.
    pub converted: bool,
}

/// What became of a batch.
#[derive(Debug, Default)]
pub struct Report {
    pub exported: Vec<Exported>,
    pub skipped: Vec<(PathBuf, Failure)>,
}

/// The luminance table of the JPEG standard, which encoders scale to get
/// the table of a given quality.
const STANDARD_TABLE: [u16; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56,
    14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113,
    92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];

/// The quality a JPEG was written with, on the usual scale of 1 to 100:
/// the one whose luminance table is as coarse as the file's.
#[must_use]
pub fn jpeg_quality(jpeg: &[u8]) -> Option<u8> {
    if !jpeg.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    let (found, _) = segments(jpeg);
    let mut total = None;
    for (_, segment) in found.iter().filter(|(marker, _)| *marker == 0xdb) {
        // A segment holds one table or several, each after a byte that
        // says how wide its numbers are and which table it is.
        let mut tables = &segment[4..];
        while let Some((&head, rest)) = tables.split_first() {
            let (wide, number) = (head >> 4 != 0, head & 0x0f);
            let Some((table, rest)) = rest.split_at_checked(if wide { 128 } else { 64 }) else {
                break;
            };
            if number == 0 {
                let sum: u32 = if wide {
                    let pairs = table.as_chunks::<2>().0.iter();
                    pairs.map(|p| u32::from(u16::from_be_bytes(*p))).sum()
                } else {
                    table.iter().map(|&b| u32::from(b)).sum()
                };
                total = Some(sum);
            }
            tables = rest;
        }
    }
    let total = total?;
    // Encoders keep every number of the table between 1 and 255, so at
    // the ends of the scale the sum does not follow the formula: each
    // quality's own sum is compared instead.
    let sum_at = |quality: u32| -> u32 {
        let scale = if quality < 50 {
            5000 / quality
        } else {
            200 - 2 * quality
        };
        let scaled = STANDARD_TABLE.iter();
        scaled
            .map(|&v| ((u32::from(v) * scale + 50) / 100).clamp(1, 255))
            .sum()
    };
    let nearest = (1..=100).min_by_key(|&quality| sum_at(quality).abs_diff(total))?;
    u8::try_from(nearest).ok()
}

/// Creates `dir/name`, or if that name is taken the first of `name-1`,
/// `name-2`… that is free. The file is created here, not just named, so
/// that nothing else can take the name in between.
pub(crate) fn create_new(dir: &Path, name: &str) -> io::Result<(std::fs::File, PathBuf)> {
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, Some(extension)),
        _ => (name, None),
    };
    let mut number = 0u32;
    loop {
        let candidate = match (number, extension) {
            (0, _) => name.to_owned(),
            (n, Some(extension)) => format!("{stem}-{n}.{extension}"),
            (n, None) => format!("{stem}-{n}"),
        };
        let path = dir.join(candidate);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((file, path)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => number += 1,
            Err(e) => return Err(e),
        }
    }
}

pub(crate) fn write_new(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    let (mut file, path) = create_new(dir, name)?;
    if let Err(e) = file.write_all(bytes) {
        drop(file);
        let _ = std::fs::remove_file(&path);
        return Err(e);
    }
    Ok(path)
}

/// JPEG has no transparency: what was see-through is shown on white, as
/// on paper, not on whatever colour was stored under it.
pub(crate) fn opaque(img: DynamicImage) -> RgbImage {
    if !img.color().has_alpha() {
        return img.into_rgb8();
    }
    let rgba = img.into_rgba8();
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [red, green, blue, alpha] = rgba.get_pixel(x, y).0;
        let alpha = u32::from(alpha);
        #[expect(clippy::cast_possible_truncation, reason = "at most 255")]
        let over_white = |value: u8| ((u32::from(value) * alpha + 255 * (255 - alpha)) / 255) as u8;
        Rgb([over_white(red), over_white(green), over_white(blue)])
    })
}

pub(crate) fn shrink(img: DynamicImage, size: Size) -> DynamicImage {
    match size {
        Size::LongestSide(longest) if img.width().max(img.height()) > longest.max(1) => {
            let longest = longest.max(1);
            img.resize(longest, longest, FilterType::Lanczos3)
        }
        _ => img,
    }
}

/// Whether two paths are one folder, however each is written: with a
/// trailing slash, through `..` or through a link. A path that leads
/// nowhere is no folder, and so not the same as any.
fn same_folder(a: &Path, b: &Path) -> bool {
    let real = |path: &Path| {
        if path.as_os_str().is_empty() {
            Path::new(".").canonicalize()
        } else {
            path.canonicalize()
        }
    };
    matches!((real(a), real(b)), (Ok(a), Ok(b)) if a == b)
}

/// The first of the photos that is in `to` itself. Exporting there would
/// leave numbered copies among the photos they are copies of, to be taken
/// for photos in their turn.
#[must_use]
pub fn in_own_folder<'a>(photos: &'a [PathBuf], to: &Path) -> Option<&'a Path> {
    let inside = |photo: &&PathBuf| same_folder(photo.parent().unwrap_or(Path::new("")), to);
    photos.iter().find(inside).map(PathBuf::as_path)
}

fn own_folder(to: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("{} is the folder the photos are in", to.display()),
    )
}

/// How a photo comes out of an export.
pub(crate) enum Drawn {
    /// As it is: nothing asked of the export changes it. With what its
    /// contents say it is, whatever its name says.
    Same(Option<ImageFormat>),
    /// Drawn again, as a JPEG; with what it was.
    Jpeg(Vec<u8>, Option<ImageFormat>),
}

/// What `dir/file_name` is exported as, with the edits the folder's ini
/// lists for it. A photo that would come out as it is (no edits, no
/// smaller, no watermark, the quality left alone) is not drawn again if
/// `keeps` takes its format; any other becomes a JPEG.
pub(crate) fn draw(
    dir: &Path,
    file_name: &str,
    options: &Options,
    keeps: impl Fn(Option<ImageFormat>) -> bool,
) -> Result<Drawn, Failure> {
    let meta = FolderMeta::load(dir)?;
    let image = meta.as_ref().and_then(|meta| meta.image(file_name));
    let edits = image.as_ref().map_or_default(Edits::from_meta);
    if !edits.unsupported.is_empty() {
        return Err(Failure::Unsupported(edits.unsupported));
    }
    let path = dir.join(file_name);
    if crate::video::is_video(&path) {
        return Err(crate::render::not_a_picture(&path).into());
    }
    let raw = crate::raw::is_raw(&path);
    let fits = |size: (u32, u32)| match options.size {
        Size::Original => true,
        Size::LongestSide(longest) => size.0.max(size.1) <= longest,
    };
    // A RAW file is always drawn: what an export is for cannot show one.
    if !raw
        && edits.is_identity()
        && options.quality == Quality::Automatic
        && options.watermark().is_none()
    {
        let reader = ImageReader::open(&path)?.with_guessed_format()?;
        let format = reader.format();
        if keeps(format) && fits(reader.into_dimensions()?) {
            return Ok(Drawn::Same(format));
        }
    }

    let source = std::fs::read(&path)?;
    let (format, img, taken) = if raw {
        let loaded = crate::raw::load(&source, crate::raw::Want::Full)?;
        let mut img = loaded.image;
        img.apply_orientation(loaded.orientation);
        (None, img, loaded.taken)
    } else {
        let (format, img) = decode_oriented(&source)?;
        (format, img, None)
    };
    let mut rgb = opaque(shrink(edits.apply(img), options.size));
    if let Some(text) = options.watermark() {
        crate::text::watermark(&mut rgb, text);
    }
    let mut encoded = Vec::new();
    JpegEncoder::new_with_quality(&mut encoded, options.quality.level(&source))
        .encode_image(&rgb)?;
    let size = rgb.dimensions();
    drop(rgb);
    let bytes = if format == Some(ImageFormat::Jpeg) {
        carry_metadata(&source, &encoded, size)
    } else {
        let caption = image.as_ref().and_then(picasa_format::ImageMeta::caption);
        let encoded = crate::raw::date_jpeg(encoded, taken);
        let captioned = crate::metadata::rewrite_jpeg(&encoded, caption, &[])
            .ok()
            .flatten();
        captioned.unwrap_or(encoded)
    };
    Ok(Drawn::Jpeg(bytes, format))
}

/// Exports `dir/file_name` into `to`, which must exist, with the edits
/// the folder's ini lists for it.
///
/// A photo that would come out as it is (no edits, no smaller, no
/// watermark, the quality left alone) is copied byte for byte. Any other
/// is written as a JPEG, whatever it was, as Picasa did: the quality
/// settings mean nothing else, and it is what an export is sent as. A JPEG
/// keeps what its header said (EXIF, caption and tags, colour profile),
/// brought up to date as Save does; another format's caption, which is in
/// the ini, is written into the new file.
pub fn export(
    dir: &Path,
    file_name: &str,
    to: &Path,
    options: &Options,
) -> Result<Exported, Failure> {
    if same_folder(dir, to) {
        return Err(own_folder(to).into());
    }
    // A video goes as it is, whatever is asked of the pictures: none of
    // it means anything for one.
    let drawn = if crate::video::is_video(&dir.join(file_name)) {
        Drawn::Same(None)
    } else {
        draw(dir, file_name, options, |_| true)?
    };
    let (bytes, format) = match drawn {
        Drawn::Same(_) => {
            let (mut file, new) = create_new(to, file_name)?;
            let copied = std::fs::File::open(dir.join(file_name))
                .and_then(|mut from| io::copy(&mut from, &mut file));
            if let Err(e) = copied {
                drop(file);
                let _ = std::fs::remove_file(&new);
                return Err(e.into());
            }
            return Ok(Exported {
                path: new,
                copied: true,
                converted: false,
            });
        }
        Drawn::Jpeg(bytes, format) => (bytes, format),
    };
    let name = if format == Some(ImageFormat::Jpeg) {
        file_name.to_owned()
    } else {
        let stem = Path::new(file_name).file_stem().unwrap_or_default();
        format!("{}.jpg", stem.to_string_lossy())
    };
    Ok(Exported {
        path: write_new(to, &name, &bytes)?,
        copied: false,
        converted: format != Some(ImageFormat::Jpeg),
    })
}

/// Exports each photo into `to`, which is made if it is not there. One
/// that cannot be exported does not stop the rest; but nothing at all is
/// exported into a folder that one of the photos is in.
pub fn export_all(photos: &[PathBuf], to: &Path, options: &Options) -> io::Result<Report> {
    if in_own_folder(photos, to).is_some() {
        return Err(own_folder(to));
    }
    std::fs::create_dir_all(to)?;
    let mut report = Report::default();
    for path in photos {
        let dir = path.parent().unwrap_or(Path::new(""));
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        match export(dir, &name, to, options) {
            Ok(exported) => report.exported.push(exported),
            Err(failure) => report.skipped.push((path.clone(), failure)),
        }
    }
    Ok(report)
}
