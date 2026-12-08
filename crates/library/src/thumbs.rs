//! Each thumbnail is a small JPEG named after a hash of everything that
//! affects how it looks: the photo's path, size and modification time, its
//! edits, and the thumbnail size. Changing any of them yields a new name, so
//! there is nothing to invalidate; stale files are only wasted space.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageError, ImageResult, imageops};
use picasa_format::Rect64;

use crate::render::{self, Edits};
use crate::scan::Photo;
use crate::{detect, faces};

/// Bumped whenever rendering changes in a way that should discard old thumbnails.
const CACHE_VERSION: u32 = 2;
const JPEG_QUALITY: u8 = 85;
const WORKING_FACTOR: u32 = 4;
/// The side of the small picture of a face, in pixels.
pub const FACE_PIXELS: u32 = 160;
/// How much of the picture around a head its small picture takes in, as
/// a part of the head's own size.
const FACE_MARGIN: f32 = 0.1;

/// How many seconds into a video the picture that stands for it is.
const VIDEO_MOMENT: f32 = 1.0;

#[derive(Debug, Clone)]
pub struct ThumbCache {
    dir: PathBuf,
    /// Longest edge of a thumbnail, in pixels.
    size: u32,
}

impl ThumbCache {
    pub fn new(dir: impl Into<PathBuf>, size: u32) -> Self {
        ThumbCache {
            dir: dir.into(),
            size,
        }
    }

    #[must_use]
    pub fn path_for(&self, photo: &Photo, edits: &Edits) -> PathBuf {
        let mtime = photo
            .modified
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let key = format!(
            "{CACHE_VERSION}\0{}\0{}\0{mtime}\0{}\0{}",
            photo.path.display(),
            photo.size,
            edits.cache_key(),
            self.size,
        );
        let hash = fnv1a(key.as_bytes());
        // Two-level layout keeps directories small in a large library.
        self.dir
            .join(format!("{:02x}", hash >> 56))
            .join(format!("{hash:016x}.jpg"))
    }

    /// Safe to call from several threads at once, including for the same photo.
    pub fn get(&self, photo: &Photo, edits: &Edits) -> ImageResult<PathBuf> {
        let path = self.path_for(photo, edits);
        if path.exists() {
            return Ok(path);
        }
        // Effects are worked out on a picture a few times the thumbnail's
        // size: far quicker than on the whole photo, and still fine enough
        // that sharpening and grain look as they do full size.
        let working = render::Working::load_quickly(&photo.path, self.size * WORKING_FACTOR)?;
        let img = working.render(edits);
        let thumb = img.thumbnail(self.size, self.size).into_rgb8();

        self.keep(path, &thumb)
    }

    /// The thumbnail of a video: a picture from near its start, which
    /// only `tools` can read. Safe to call from several threads at once.
    pub fn get_video(
        &self,
        photo: &Photo,
        tools: &dyn crate::video::Tools,
    ) -> ImageResult<PathBuf> {
        let path = self.path_for(photo, &Edits::default());
        if path.exists() {
            return Ok(path);
        }
        // Not the very first picture, which is black more often than not;
        // but a video shorter than that has no other.
        let picture = tools
            .frame(&photo.path, VIDEO_MOMENT, self.size)
            .or_else(|_| tools.frame(&photo.path, 0.0, self.size))
            .map_err(ImageError::IoError)?;
        self.keep(path, &picture)
    }

    fn keep(&self, path: PathBuf, thumb: &image::RgbImage) -> ImageResult<PathBuf> {
        let parent = path.parent().unwrap_or(&self.dir);
        std::fs::create_dir_all(parent).map_err(ImageError::IoError)?;
        // Write under a unique name and rename, so readers never see a partial file.
        let tmp = path.with_extension(format!(
            "{}.{:?}.tmp",
            std::process::id(),
            std::thread::current().id()
        ));
        let result = write_jpeg(&tmp, thumb)
            .and_then(|()| std::fs::rename(&tmp, &path).map_err(ImageError::IoError));
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result.map(|()| path)
    }

    /// Where the small picture of a face of a photo is kept: `rect` as
    /// the ini has it, `quarter_turns` what the ini says the photo was
    /// turned by, so that the face is upright as the photo is shown.
    #[must_use]
    pub fn face_path_for(&self, photo: &Photo, rect: Rect64, quarter_turns: u8) -> PathBuf {
        let mtime = photo
            .modified
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let key = format!(
            "face\0{CACHE_VERSION}\0{}\0{}\0{mtime}\0{}\0{}",
            photo.path.display(),
            photo.size,
            rect.to_hex(),
            quarter_turns % 4,
        );
        let hash = fnv1a(key.as_bytes());
        self.dir
            .join(format!("{:02x}", hash >> 56))
            .join(format!("{hash:016x}.jpg"))
    }

    /// The small picture of a face, made if it is not there. The photo's
    /// edits, a turn apart, are not in it: it is to know the face by.
    /// Safe to call from several threads at once.
    pub fn face(&self, photo: &Photo, rect: Rect64, quarter_turns: u8) -> ImageResult<PathBuf> {
        let path = self.face_path_for(photo, rect, quarter_turns);
        if path.exists() {
            return Ok(path);
        }
        let bytes = std::fs::read(&photo.path).map_err(ImageError::IoError)?;
        // Read no larger than gives the face its pixels: a face is a
        // small part of a photo of many megapixels.
        let (left, top, right, bottom) = rect.to_fractions();
        let part = (right - left).min(bottom - top).max(0.01);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "a side in pixels, at most a hundred times the small picture's"
        )]
        let side = (FACE_PIXELS as f32 / part).ceil() as u32;
        let file = detect::File::of(&photo.path, &bytes);
        let (picture, orientation) = detect::load_at_least(file, side)?;
        let face = cut_face(&picture, faces::upright(orientation, rect));
        let face = DynamicImage::ImageRgb8(face);
        let face = match quarter_turns % 4 {
            1 => face.rotate90(),
            2 => face.rotate180(),
            3 => face.rotate270(),
            _ => face,
        };
        self.keep(path, &face.into_rgb8())
    }
}

/// A square around a part of a picture, given as left, top, right and
/// bottom in fractions of it, as large as the part's longer side and a
/// margin, or as the picture lets it be.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "positions in a picture, clamped to it"
)]
fn cut_face(picture: &image::RgbImage, [left, top, right, bottom]: [f32; 4]) -> image::RgbImage {
    let (width, height) = (picture.width() as f32, picture.height() as f32);
    let longer = ((right - left) * width).max((bottom - top) * height);
    let side = (longer * (1.0 + 2.0 * FACE_MARGIN))
        .min(width)
        .min(height)
        .max(1.0);
    let corner = |middle: f32, room: f32| (middle - side / 2.0).clamp(0.0, (room - side).max(0.0));
    let (x, y) = (
        corner(f32::midpoint(left, right) * width, width),
        corner(f32::midpoint(top, bottom) * height, height),
    );
    let side = side.round() as u32;
    let part = imageops::crop_imm(picture, x.round() as u32, y.round() as u32, side, side);
    imageops::thumbnail(&*part, FACE_PIXELS, FACE_PIXELS)
}

fn write_jpeg(path: &Path, img: &image::RgbImage) -> ImageResult<()> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    JpegEncoder::new_with_quality(file, JPEG_QUALITY).encode_image(img)
}

/// FNV-1a. Unlike the standard library's hasher it is guaranteed to give the
/// same result across Rust versions, which a persistent cache needs.
pub(crate) fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}
