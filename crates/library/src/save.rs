//! Picasa's Save and Revert.
//!
//! Saving writes the edited picture over the photo. The untouched file
//! moves to the folder's `.picasaoriginals`, and the edit list moves into
//! the ini there, so the edits are neither lost nor applied twice. Revert
//! brings the file back. Both are done the way Picasa did them, so a photo
//! saved here can be reverted there and the other way round.
//!
//! The photo and the two inis cannot change in one step. A save therefore
//! first marks the photo in the originals' ini, and [`recover`] finishes or
//! takes back a save whose mark is still there: without that, a save cut
//! short would leave edits that are both in the picture and on its list,
//! and so drawn twice.

use std::fmt::Write as _;
use std::io::{self, Cursor};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, ImageResult};
use picasa_format::folder::{INI_NAMES, ORIGINALS_DIRS};
use picasa_format::{FolderMeta, ImageMeta};

use crate::render::Edits;

/// High enough that saving more than once does no visible harm.
pub(crate) const JPEG_QUALITY: u8 = 95;

/// The keys of an image that describe unsaved edits.
const EDIT_KEYS: [&str; 5] = ["filters", "crop", "rotate", "text", "textactive"];

/// The mark of a save that has begun and not ended, with whether it was
/// that save which set the original aside.
const SAVING_KEY: &str = "mosaic_saving";
const FIRST: &str = "first";
const AGAIN: &str = "again";

/// Held while a save's mark is being acted on. A folder is scanned, and so
/// recovered, whenever something changes in it, which a save itself causes:
/// without this a save still under way would be taken for one cut short.
static IN_STEPS: Mutex<()> = Mutex::new(());

fn in_steps() -> MutexGuard<'static, ()> {
    // The lock guards files, which a panic elsewhere leaves no worse.
    IN_STEPS.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn originals_dir(dir: &Path) -> PathBuf {
    dir.join(ORIGINALS_DIRS[0])
}

/// Where the new picture is written before it takes the photo's place.
fn temporary(dir: &Path, file_name: &str) -> PathBuf {
    dir.join(format!(".{file_name}.saving"))
}

fn edit_keys(image: ImageMeta<'_>) -> Vec<(&'static str, String)> {
    EDIT_KEYS
        .iter()
        .filter_map(|key| Some((*key, image.section().get(key)?.to_owned())))
        .collect()
}

fn clear_edits(meta: &mut FolderMeta, section: &str) {
    for key in EDIT_KEYS.into_iter().chain(["redo"]) {
        meta.set_key(section, key, None);
    }
}

/// Writes the originals' ini; one with nothing left in it is removed, and
/// the directory with it once the last original has left.
pub(crate) fn store_kept(kept: &FolderMeta, originals: &Path) -> io::Result<()> {
    if kept.doc.sections().next().is_some() {
        return kept.save(originals);
    }
    let path = kept
        .path
        .clone()
        .unwrap_or_else(|| originals.join(INI_NAMES[0]));
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let _ = std::fs::remove_dir(originals);
    Ok(())
}

/// Where the untouched version of a saved photo is kept, if there is one.
#[must_use]
pub fn original_of(dir: &Path, file_name: &str) -> Option<PathBuf> {
    let originals = originals_dir(dir);
    let exact = originals.join(file_name);
    if exact.is_file() {
        return Some(exact);
    }
    // Picasa ran on file systems that ignore case.
    let wanted = file_name.to_lowercase();
    std::fs::read_dir(originals)
        .ok()?
        .flatten()
        .find(|entry| entry.file_name().to_string_lossy().to_lowercase() == wanted)
        .map(|entry| entry.path())
}

/// Whether the ini lists edits for this photo that Save would write into it.
#[must_use]
pub fn has_unsaved_edits(meta: &FolderMeta, file_name: &str) -> bool {
    meta.image(file_name)
        .is_some_and(|image| !Edits::from_meta(&image).is_identity())
}

/// Finishes or takes back the saves in this folder that were cut short.
pub fn recover(dir: &Path) -> io::Result<()> {
    let _steps = in_steps();
    recover_marked(dir)
}

fn recover_marked(dir: &Path) -> io::Result<()> {
    let originals = originals_dir(dir);
    let Some(mut kept) = FolderMeta::load(&originals)? else {
        return Ok(());
    };
    let begun: Vec<(String, bool)> = kept
        .images()
        .filter_map(|image| {
            let first = image.section().get(SAVING_KEY)? == FIRST;
            Some((image.file_name().to_owned(), first))
        })
        .collect();
    if begun.is_empty() {
        return Ok(());
    }
    let mut leftovers = Vec::new();
    for (name, first) in begun {
        let temporary = temporary(dir, &name);
        if temporary.exists() {
            // The new picture never took the photo's place: back to before.
            let path = dir.join(&name);
            if first {
                if !path.exists()
                    && let Some(original) = original_of(dir, &name)
                {
                    std::fs::rename(original, path)?;
                }
                kept.doc.remove_section(&name);
            } else {
                kept.set_key(&name, SAVING_KEY, None);
            }
            leftovers.push(temporary);
        } else {
            // It did, so its edits are in the picture and leave the list.
            if let Some(mut meta) = FolderMeta::load(dir)?
                && let Some(section) = meta.image(&name).map(|i| i.file_name().to_owned())
            {
                clear_edits(&mut meta, &section);
                meta.save(dir)?;
            }
            kept.set_key(&name, SAVING_KEY, None);
        }
    }
    store_kept(&kept, &originals)?;
    // Last: a mark without this file reads as a save that got further.
    for temporary in leftovers {
        std::fs::remove_file(temporary)?;
    }
    Ok(())
}

/// Writes the photo's edits into the file. Does nothing for a photo with no
/// edits. Returns whether the file was rewritten.
pub fn save(dir: &Path, file_name: &str) -> ImageResult<bool> {
    recover(dir)?;
    let Some(meta) = FolderMeta::load(dir)? else {
        return Ok(false);
    };
    let Some(image) = meta.image(file_name) else {
        return Ok(false);
    };
    let edits = Edits::from_meta(&image);
    if edits.is_identity() {
        return Ok(false);
    }
    // Saving takes the edit list away from the photo. Edits that cannot be
    // drawn would then be neither in the picture nor on record beside it.
    if !edits.unsupported.is_empty() {
        return Err(ImageError::IoError(io::Error::new(
            io::ErrorKind::Unsupported,
            format!(
                "edits that cannot be drawn: {}",
                edits.unsupported.join(", ")
            ),
        )));
    }
    let path = dir.join(file_name);
    if crate::video::is_video(&path) {
        return Err(crate::render::not_a_picture(&path));
    }
    if crate::raw::is_raw(&path) {
        let caption = image.caption().map(str::to_owned);
        return save_beside(dir, file_name, &edits, caption.as_deref()).map(|_| true);
    }
    let recorded = edit_keys(image);

    let source = std::fs::read(&path)?;
    let (format, edited) = {
        let reader = ImageReader::new(Cursor::new(&source)).with_guessed_format()?;
        let format = reader.format().ok_or_else(|| unsupported(&path))?;
        let mut decoder = reader.into_decoder()?;
        let orientation = decoder.orientation()?;
        let mut img = DynamicImage::from_decoder(decoder)?;
        img.apply_orientation(orientation);
        (format, edits.apply(img))
    };
    let encoded = encode(&edited, format, &source)?;

    // The new file is complete before the old one is touched.
    let temporary = temporary(dir, file_name);
    std::fs::write(&temporary, encoded)?;
    let originals = originals_dir(dir);
    let backed_up = original_of(dir, file_name).is_some();

    let _steps = in_steps();
    let begin = || -> io::Result<(FolderMeta, String, FolderMeta)> {
        // Drawing took a while, and the ini may have been written since:
        // it is read again, and must still list the edits that were drawn.
        let meta = FolderMeta::load(dir)?.unwrap_or_default();
        let section = match meta.image(file_name) {
            Some(image) if edit_keys(image) == recorded => image.file_name().to_owned(),
            _ => return Err(io::Error::other("the edits changed during the save")),
        };
        std::fs::create_dir_all(&originals)?;
        let mut kept = FolderMeta::load(&originals)?.unwrap_or_default();
        // A photo saved a second time keeps its first original, and with it
        // the record of the edits that lead from that original to the
        // first save.
        if !backed_up {
            for (key, value) in &recorded {
                kept.set_key(file_name, key, Some(value));
            }
            kept.set_key(file_name, "moddate", Some(&filetime(SystemTime::now())));
            kept.set_key(file_name, "width", Some(&edited.width().to_string()));
            kept.set_key(file_name, "height", Some(&edited.height().to_string()));
            if !recorded.iter().any(|(key, _)| *key == "textactive") {
                kept.set_key(file_name, "textactive", Some("0"));
            }
        }
        let stage = if backed_up { AGAIN } else { FIRST };
        kept.set_key(file_name, SAVING_KEY, Some(stage));
        kept.save(&originals)?;
        Ok((meta, section, kept))
    };
    let (mut meta, section, mut kept) = match begin() {
        Ok(parts) => parts,
        Err(e) => {
            let _ = std::fs::remove_file(&temporary);
            let _ = std::fs::remove_dir(&originals);
            return Err(e.into());
        }
    };

    let mut finish = || -> io::Result<()> {
        if !backed_up {
            std::fs::rename(&path, originals.join(file_name))?;
        }
        std::fs::rename(&temporary, &path)?;
        clear_edits(&mut meta, &section);
        meta.save(dir)?;
        kept.set_key(file_name, SAVING_KEY, None);
        store_kept(&kept, &originals)
    };
    if let Err(e) = finish() {
        // From whichever step failed, as after a crash there.
        let _ = recover_marked(dir);
        return Err(e.into());
    }
    Ok(true)
}

/// Saving a RAW file: nothing can be written into one, so the picture
/// with its edits is written beside it as a JPEG, under the same name or
/// the first with a number that is free. The RAW file and its edit list
/// stay as they are.
fn save_beside(
    dir: &Path,
    file_name: &str,
    edits: &Edits,
    caption: Option<&str>,
) -> ImageResult<PathBuf> {
    let source = std::fs::read(dir.join(file_name))?;
    let loaded = crate::raw::load(&source, crate::raw::Want::Full)?;
    drop(source);
    let mut picture = loaded.image;
    picture.apply_orientation(loaded.orientation);
    let edited = edits.apply(picture).into_rgb8();
    let mut encoded = Vec::new();
    JpegEncoder::new_with_quality(&mut encoded, JPEG_QUALITY).encode_image(&edited)?;
    let encoded = crate::raw::date_jpeg(encoded, loaded.taken);
    let captioned = crate::metadata::rewrite_jpeg(&encoded, caption, &[])
        .ok()
        .flatten();
    let stem = Path::new(file_name).file_stem().unwrap_or_default();
    let name = format!("{}.jpg", stem.to_string_lossy());
    Ok(crate::export::write_new(
        dir,
        &name,
        &captioned.unwrap_or(encoded),
    )?)
}

/// Drops the photo's edits. A saved photo gets its original file back; with
/// `keep_edits` (Picasa's "Undo Save") the edits that were saved into it
/// become unsaved edits again, otherwise they are gone too.
pub fn revert(dir: &Path, file_name: &str, keep_edits: bool) -> io::Result<()> {
    let _steps = in_steps();
    recover_marked(dir)?;
    let Some(original) = original_of(dir, file_name) else {
        if !keep_edits
            && let Some(mut meta) = FolderMeta::load(dir)?
            && let Some(section) = meta.image(file_name).map(|i| i.file_name().to_owned())
        {
            clear_edits(&mut meta, &section);
            meta.save(dir)?;
        }
        return Ok(());
    };
    std::fs::rename(&original, dir.join(file_name))?;

    let originals = originals_dir(dir);
    let mut restored = Vec::new();
    if let Some(mut kept) = FolderMeta::load(&originals)? {
        if let Some(image) = kept.image(file_name) {
            let name = image.file_name().to_owned();
            restored = edit_keys(image);
            kept.doc.remove_section(&name);
        }
        store_kept(&kept, &originals)?;
    }
    // Only succeeds once the last original has left.
    let _ = std::fs::remove_dir(&originals);

    let mut meta = FolderMeta::load(dir)?.unwrap_or_default();
    let section = meta.image(file_name).map_or_else(
        || file_name.to_owned(),
        |image| image.file_name().to_owned(),
    );
    clear_edits(&mut meta, &section);
    if keep_edits {
        for (key, value) in restored {
            // Picasa notes "no caption" in the originals' ini; beside the
            // photo that key is only present with a caption.
            if key != "textactive" || value == "1" {
                meta.set_key(&section, key, Some(&value));
            }
        }
    }
    meta.save(dir)
}

fn unsupported(path: &Path) -> ImageError {
    ImageError::IoError(io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "{}: not a picture format that can be written",
            path.display()
        ),
    ))
}

fn encode(img: &DynamicImage, format: ImageFormat, source: &[u8]) -> ImageResult<Vec<u8>> {
    let mut out = Vec::new();
    if format == ImageFormat::Jpeg {
        JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY).encode_image(&img.to_rgb8())?;
        return Ok(carry_metadata(source, &out, (img.width(), img.height())));
    }
    img.write_to(&mut Cursor::new(&mut out), format)?;
    Ok(out)
}

/// The time as Windows stores it (100 ns steps since 1601), as the bytes of
/// that number in memory order, which is how Picasa writes `moddate`.
fn filetime(time: SystemTime) -> String {
    let since_unix = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let ticks = u64::try_from(since_unix.as_nanos() / 100).unwrap_or(0) + 116_444_736_000_000_000;
    let mut out = String::new();
    for byte in ticks.to_le_bytes() {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// The header segments of a JPEG, from after the start marker up to the
/// picture data: `(marker, whole segment)`, and where the rest begins.
pub(crate) fn segments(jpeg: &[u8]) -> (Vec<(u8, &[u8])>, usize) {
    let mut found = Vec::new();
    let mut at = 2;
    while let Some(&[0xff, marker, high, low]) = jpeg.get(at..at + 4) {
        let length = usize::from(u16::from_be_bytes([high, low]));
        if marker == 0xda || length < 2 || at + 2 + length > jpeg.len() {
            break;
        }
        found.push((marker, &jpeg[at..at + 2 + length]));
        at += 2 + length;
    }
    (found, at)
}

/// Copies what the camera and Picasa wrote into the original's header
/// (EXIF, the caption and tags, the colour profile) into the new file,
/// which is `size` pixels.
pub(crate) fn carry_metadata(original: &[u8], encoded: &[u8], size: (u32, u32)) -> Vec<u8> {
    if !original.starts_with(&[0xff, 0xd8]) || !encoded.starts_with(&[0xff, 0xd8]) {
        return encoded.to_vec();
    }
    let (old, _) = segments(original);
    let (new, rest) = segments(encoded);
    // The new file is always RGB. The profile of a CMYK or grey original
    // would describe colours it no longer has.
    let profile_fits = old
        .iter()
        .find(|(marker, segment)| *marker == 0xe2 && is_profile(segment))
        .is_some_and(|(_, segment)| segment.get(34..38) == Some(b"RGB "));
    let mut out = vec![0xff, 0xd8];
    // The encoder's own JFIF header has to stay first.
    for (_, segment) in new.iter().filter(|(marker, _)| *marker == 0xe0) {
        out.extend_from_slice(segment);
    }
    for (marker, segment) in old {
        match marker {
            0xe1 if segment[4..].starts_with(b"Exif\0\0") => {
                let mut exif = segment.to_vec();
                bring_up_to_date(&mut exif[10..], size);
                out.extend_from_slice(&exif);
            }
            0xe2 if is_profile(segment) && !profile_fits => {}
            // Adobe's note of how the original's colours were stored, which
            // readers would apply to the new file's.
            0xee => {}
            0xe1..=0xef | 0xfe => out.extend_from_slice(segment),
            _ => {}
        }
    }
    for (_, segment) in new.iter().filter(|(marker, _)| *marker != 0xe0) {
        out.extend_from_slice(segment);
    }
    out.extend_from_slice(&encoded[rest..]);
    out
}

/// Whether an APP2 segment is (part of) a colour profile. The first part
/// has the profile's colour space at byte 34.
fn is_profile(segment: &[u8]) -> bool {
    segment[4..].starts_with(b"ICC_PROFILE\0")
}

/// A TIFF block, as EXIF is stored, in either byte order.
struct Tiff<'a> {
    bytes: &'a mut [u8],
    little: bool,
}

impl Tiff<'_> {
    fn short(&self, at: usize) -> Option<u16> {
        let pair = self.bytes.get(at..at + 2)?.try_into().ok()?;
        Some(if self.little {
            u16::from_le_bytes(pair)
        } else {
            u16::from_be_bytes(pair)
        })
    }

    fn long(&self, at: usize) -> Option<u32> {
        let quad = self.bytes.get(at..at + 4)?.try_into().ok()?;
        Some(if self.little {
            u32::from_le_bytes(quad)
        } else {
            u32::from_be_bytes(quad)
        })
    }

    fn set_long(&mut self, at: usize, value: u32) {
        let quad = if self.little {
            value.to_le_bytes()
        } else {
            value.to_be_bytes()
        };
        if let Some(field) = self.bytes.get_mut(at..at + 4) {
            field.copy_from_slice(&quad);
        }
    }

    /// Where the entries of the directory at `directory` are, with their tags.
    fn entries(&self, directory: usize) -> Vec<(u16, usize)> {
        let count = usize::from(self.short(directory).unwrap_or(0));
        (0..count)
            .map(|entry| directory + 2 + entry * 12)
            .map_while(|at| Some((self.short(at)?, at)))
            .collect()
    }

    /// Sets the value of an entry that holds one whole number.
    fn set(&mut self, entry: usize, value: u32) {
        match self.short(entry + 2) {
            // A short is stored in the first half of the field.
            Some(3) => {
                let short = u16::try_from(value).unwrap_or(u16::MAX);
                let pair = if self.little {
                    short.to_le_bytes()
                } else {
                    short.to_be_bytes()
                };
                if let Some(field) = self.bytes.get_mut(entry + 8..entry + 10) {
                    field.copy_from_slice(&pair);
                }
            }
            Some(4) => self.set_long(entry + 8, value),
            _ => {}
        }
    }
}

/// Makes the EXIF describe the saved picture, not the original: it is
/// stored upright, since the turn is applied and its reader must not turn
/// it again, it has a new size, and the small copy of the picture that
/// cameras embed, which would still show the original, is cut loose.
fn bring_up_to_date(tiff: &mut [u8], (width, height): (u32, u32)) {
    const ORIENTATION: u16 = 0x0112;
    const EXIF_DIRECTORY: u16 = 0x8769;
    const PIXEL_WIDTH: u16 = 0xa002;
    const PIXEL_HEIGHT: u16 = 0xa003;
    let little = match tiff.get(..2) {
        Some(b"II") => true,
        Some(b"MM") => false,
        _ => return,
    };
    let mut tiff = Tiff {
        bytes: tiff,
        little,
    };
    let Some(first) = tiff.long(4).map(|at| at as usize) else {
        return;
    };
    let entries = tiff.entries(first);
    let mut details = None;
    for &(tag, at) in &entries {
        match tag {
            ORIENTATION => tiff.set(at, 1),
            EXIF_DIRECTORY => details = tiff.long(at + 8),
            _ => {}
        }
    }
    // After the first directory comes the link to the embedded copy's.
    let count = usize::from(tiff.short(first).unwrap_or(0));
    if entries.len() == count {
        tiff.set_long(first + 2 + count * 12, 0);
    }
    if let Some(details) = details {
        for (tag, at) in tiff.entries(details as usize) {
            match tag {
                PIXEL_WIDTH => tiff.set(at, width),
                PIXEL_HEIGHT => tiff.set(at, height),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_is_carried_and_describes_the_new_picture() {
        // EXIF, little-endian: an orientation of 6 (turn clockwise) and the
        // link to the details, then a link to an embedded copy; in the
        // details, a width of 1000.
        let mut exif = b"Exif\0\0II*\0\x08\0\0\0\x02\0".to_vec();
        exif.extend(b"\x12\x01\x03\0\x01\0\0\0\x06\0\0\0");
        exif.extend(b"\x69\x87\x04\0\x01\0\0\0\x26\0\0\0");
        exif.extend(b"\x63\0\0\0");
        exif.extend(b"\x01\0\x02\xa0\x04\0\x01\0\0\0\xe8\x03\0\0\0\0\0\0");
        let segment = |marker: u8, body: &[u8]| {
            let mut out = vec![0xff, marker];
            out.extend(u16::try_from(body.len() + 2).unwrap().to_be_bytes());
            out.extend(body);
            out
        };
        let profile = |space: &[u8]| {
            let mut body = b"ICC_PROFILE\0\x01\x01".to_vec();
            body.extend([0; 16]);
            body.extend(space);
            segment(0xe2, &body)
        };
        let original = |space: &[u8]| {
            let mut original = vec![0xff, 0xd8];
            original.extend(segment(0xe0, b"JFIF\0old"));
            original.extend(segment(0xe1, &exif));
            original.extend(profile(space));
            original.extend(segment(0xed, b"Photoshop 3.0\0caption"));
            original.extend(segment(0xee, b"Adobe\0d\0\0\0\0\0"));
            original.extend(segment(0xdb, b"old tables"));
            original.extend([0xff, 0xda, 0, 2, 1, 2, 3, 0xff, 0xd9]);
            original
        };

        let mut encoded = vec![0xff, 0xd8];
        encoded.extend(segment(0xe0, b"JFIF\0new"));
        encoded.extend(segment(0xdb, b"new tables"));
        encoded.extend([0xff, 0xda, 0, 2, 9, 9, 0xff, 0xd9]);

        let out = carry_metadata(&original(b"RGB "), &encoded, (640, 480));
        let (found, rest) = segments(&out);
        let markers: Vec<u8> = found.iter().map(|(marker, _)| *marker).collect();
        assert_eq!(markers, [0xe0, 0xe1, 0xe2, 0xed, 0xdb]);
        assert!(found[0].1.ends_with(b"new"));
        let tiff = &found[1].1[10..];
        assert_eq!(tiff[18], 1, "orientation reset");
        assert_eq!(tiff[34..38], [0; 4], "embedded copy cut loose");
        assert_eq!(tiff[48..52], 640u32.to_le_bytes());
        assert!(found[4].1.ends_with(b"new tables"));
        assert_eq!(out[rest..], [0xff, 0xda, 0, 2, 9, 9, 0xff, 0xd9]);

        let out = carry_metadata(&original(b"CMYK"), &encoded, (640, 480));
        let markers: Vec<u8> = segments(&out).0.iter().map(|(m, _)| *m).collect();
        assert_eq!(markers, [0xe0, 0xe1, 0xed, 0xdb]);
    }

    #[test]
    fn moddate_is_a_windows_time() {
        // 1 January 2010, which Picasa wrote as ...ca01.
        let time = UNIX_EPOCH + std::time::Duration::from_hours(350_640);
        assert_eq!(filetime(time), "00006e5c758aca01");
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mosaic-save-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(ORIGINALS_DIRS[0])).unwrap();
        dir
    }

    const UNSAVED: &str = "[p.png]\r\nstar=yes\r\nfilters=bw=1;\r\n";

    #[test]
    fn a_save_cut_short_after_the_swap_is_finished() {
        let dir = folder("forward");
        let originals = originals_dir(&dir);
        std::fs::write(dir.join("p.png"), "new").unwrap();
        std::fs::write(dir.join(".picasa.ini"), UNSAVED).unwrap();
        std::fs::write(originals.join("p.png"), "old").unwrap();
        let record = "[p.png]\r\nfilters=bw=1;\r\nmosaic_saving=first\r\n";
        std::fs::write(originals.join(".picasa.ini"), record).unwrap();

        recover(&dir).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join(".picasa.ini")).unwrap(),
            "[p.png]\r\nstar=yes\r\n"
        );
        assert_eq!(
            std::fs::read_to_string(originals.join(".picasa.ini")).unwrap(),
            "[p.png]\r\nfilters=bw=1;\r\n"
        );
        assert_eq!(std::fs::read(dir.join("p.png")).unwrap(), b"new");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_save_cut_short_before_the_swap_is_taken_back() {
        let dir = folder("back");
        let originals = originals_dir(&dir);
        std::fs::write(temporary(&dir, "p.png"), "new").unwrap();
        std::fs::write(dir.join(".picasa.ini"), UNSAVED).unwrap();
        std::fs::write(originals.join("p.png"), "old").unwrap();
        let record = "[p.png]\r\nfilters=bw=1;\r\nmosaic_saving=first\r\n";
        std::fs::write(originals.join(".picasa.ini"), record).unwrap();

        recover(&dir).unwrap();
        assert_eq!(std::fs::read(dir.join("p.png")).unwrap(), b"old");
        assert!(!temporary(&dir, "p.png").exists() && !originals.exists());
        assert_eq!(
            std::fs::read_to_string(dir.join(".picasa.ini")).unwrap(),
            UNSAVED
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_second_save_cut_short_keeps_the_first_record() {
        let dir = folder("again");
        let originals = originals_dir(&dir);
        std::fs::write(dir.join("p.png"), "saved once").unwrap();
        std::fs::write(temporary(&dir, "p.png"), "new").unwrap();
        std::fs::write(dir.join(".picasa.ini"), UNSAVED).unwrap();
        std::fs::write(originals.join("p.png"), "old").unwrap();
        let record = "[p.png]\r\nfilters=sepia=1;\r\nmosaic_saving=again\r\n";
        std::fs::write(originals.join(".picasa.ini"), record).unwrap();

        recover(&dir).unwrap();
        assert_eq!(std::fs::read(dir.join("p.png")).unwrap(), b"saved once");
        assert_eq!(std::fs::read(originals.join("p.png")).unwrap(), b"old");
        assert!(!temporary(&dir, "p.png").exists());
        assert_eq!(
            std::fs::read_to_string(originals.join(".picasa.ini")).unwrap(),
            "[p.png]\r\nfilters=sepia=1;\r\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join(".picasa.ini")).unwrap(),
            UNSAVED
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
