//! Each thumbnail is a small JPEG named after a hash of everything that
//! affects how it looks: the photo's path, size and modification time, its
//! edits, and the thumbnail size. Changing any of them yields a new name, so
//! there is nothing to invalidate; stale files are only wasted space.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use image::codecs::jpeg::JpegEncoder;
use image::{ImageError, ImageResult};

use crate::render::{self, Edits};
use crate::scan::Photo;

/// Bumped whenever rendering changes in a way that should discard old thumbnails.
const CACHE_VERSION: u32 = 2;
const JPEG_QUALITY: u8 = 85;
const WORKING_FACTOR: u32 = 4;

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
        let working = render::Working::load(&photo.path, self.size * WORKING_FACTOR)?;
        let img = working.render(edits);
        let thumb = img.thumbnail(self.size, self.size).into_rgb8();

        let parent = path.parent().unwrap_or(&self.dir);
        std::fs::create_dir_all(parent).map_err(ImageError::IoError)?;
        // Write under a unique name and rename, so readers never see a partial file.
        let tmp = path.with_extension(format!(
            "{}.{:?}.tmp",
            std::process::id(),
            std::thread::current().id()
        ));
        let result = write_jpeg(&tmp, &thumb)
            .and_then(|()| std::fs::rename(&tmp, &path).map_err(ImageError::IoError));
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        result.map(|()| path)
    }
}

fn write_jpeg(path: &Path, img: &image::RgbImage) -> ImageResult<()> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    JpegEncoder::new_with_quality(file, JPEG_QUALITY).encode_image(img)
}

/// FNV-1a. Unlike the standard library's hasher it is guaranteed to give the
/// same result across Rust versions, which a persistent cache needs.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}
