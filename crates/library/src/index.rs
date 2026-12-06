//! What the last scan found, kept in one file so that the library can be
//! shown at once the next time, before the folders are looked at again.
//!
//! The file is only ever a copy of what the photo folders say. One that is
//! damaged, or written by another version, reads as empty and the folders
//! are scanned as if for the first time.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chrono::DateTime;
use picasa_format::FolderMeta;
use picasa_format::folder::ORIGINALS_DIRS;

use crate::metadata::Metadata;
use crate::scan::{Folder, Photo, Stamp};

/// Followed by a number that changes whenever the layout does.
const MAGIC: &[u8] = b"mosaic-index\x00\x01";

#[must_use]
pub fn load(file: &Path) -> Vec<Folder> {
    let Ok(bytes) = std::fs::read(file) else {
        return Vec::new();
    };
    let Some(data) = bytes.strip_prefix(MAGIC) else {
        return Vec::new();
    };
    let mut reader = Reader { data };
    let mut folders = Vec::new();
    while !reader.data.is_empty() {
        match reader.folder() {
            Ok(folder) => folders.push(folder),
            Err(Damaged) => return Vec::new(),
        }
    }
    folders
}

/// A folder whose path is not valid Unicode is left out, and so scanned
/// afresh every time.
pub fn save(file: &Path, folders: &[Folder]) -> io::Result<()> {
    let mut out = MAGIC.to_vec();
    for folder in folders {
        write_folder(&mut out, folder);
    }
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // In one step, so a crash cannot leave half an index.
    let temporary = file.with_extension("tmp");
    std::fs::write(&temporary, out)?;
    std::fs::rename(temporary, file)
}

fn write_folder(out: &mut Vec<u8>, folder: &Folder) {
    let Some(path) = folder.path.to_str() else {
        return;
    };
    text(out, path);
    match (&folder.meta, folder.ini) {
        (Some(meta), Some(stamp)) => {
            out.push(1);
            let name = meta.path.as_deref().and_then(Path::file_name);
            text(out, &name.unwrap_or_default().to_string_lossy());
            time(out, stamp.modified);
            out.extend(stamp.size.to_le_bytes());
            bytes(out, &meta.doc.to_bytes());
        }
        _ => out.push(0),
    }
    number(out, folder.photos.len());
    for photo in &folder.photos {
        text(out, &photo.file_name);
        time(out, photo.modified);
        out.extend(photo.size.to_le_bytes());
        let original = photo.original.as_deref().and_then(Path::file_name);
        optional(out, original.map(|name| name.to_string_lossy()).as_deref());
        let Some(embedded) = &photo.embedded else {
            out.push(0);
            continue;
        };
        out.push(1);
        match embedded.taken {
            Some(taken) => {
                out.push(1);
                out.extend(taken.and_utc().timestamp().to_le_bytes());
            }
            None => out.push(0),
        }
        optional(out, embedded.caption.as_deref());
        number(out, embedded.tags.len());
        for tag in &embedded.tags {
            text(out, tag);
        }
    }
}

fn number(out: &mut Vec<u8>, n: usize) {
    out.extend(u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes());
}

fn bytes(out: &mut Vec<u8>, value: &[u8]) {
    number(out, value.len());
    out.extend(value);
}

fn text(out: &mut Vec<u8>, value: &str) {
    bytes(out, value.as_bytes());
}

fn optional(out: &mut Vec<u8>, value: Option<&str>) {
    match value {
        Some(value) => {
            out.push(1);
            text(out, value);
        }
        None => out.push(0),
    }
}

fn time(out: &mut Vec<u8>, value: SystemTime) {
    let since = value.duration_since(UNIX_EPOCH).unwrap_or_default();
    out.extend(since.as_secs().to_le_bytes());
    out.extend(since.subsec_nanos().to_le_bytes());
}

/// The file is not what this version writes.
struct Damaged;

struct Reader<'a> {
    data: &'a [u8],
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], Damaged> {
        let (head, rest) = self.data.split_first_chunk::<N>().ok_or(Damaged)?;
        self.data = rest;
        Ok(*head)
    }

    fn flag(&mut self) -> Result<bool, Damaged> {
        self.take::<1>().map(|[b]| b != 0)
    }

    fn number(&mut self) -> Result<usize, Damaged> {
        self.take().map(|b| u32::from_le_bytes(b) as usize)
    }

    fn u64(&mut self) -> Result<u64, Damaged> {
        self.take().map(u64::from_le_bytes)
    }

    fn bytes(&mut self) -> Result<Vec<u8>, Damaged> {
        let length = self.number()?;
        let (head, rest) = self.data.split_at_checked(length).ok_or(Damaged)?;
        self.data = rest;
        Ok(head.to_vec())
    }

    fn text(&mut self) -> Result<String, Damaged> {
        String::from_utf8(self.bytes()?).map_err(|_| Damaged)
    }

    fn optional(&mut self) -> Result<Option<String>, Damaged> {
        Ok(if self.flag()? {
            Some(self.text()?)
        } else {
            None
        })
    }

    fn time(&mut self) -> Result<SystemTime, Damaged> {
        let seconds = self.u64()?;
        let nanos = u32::from_le_bytes(self.take()?);
        UNIX_EPOCH
            .checked_add(Duration::new(seconds, nanos))
            .ok_or(Damaged)
    }

    fn folder(&mut self) -> Result<Folder, Damaged> {
        let path = PathBuf::from(self.text()?);
        let (mut meta, mut ini) = (None, None);
        if self.flag()? {
            let name = self.text()?;
            ini = Some(Stamp {
                modified: self.time()?,
                size: self.u64()?,
            });
            let mut parsed = FolderMeta::parse(&self.bytes()?);
            parsed.path = Some(path.join(name));
            meta = Some(parsed);
        }
        let count = self.number()?;
        let mut photos = Vec::with_capacity(count.min(100_000));
        for _ in 0..count {
            let file_name = self.text()?;
            let modified = self.time()?;
            let size = self.u64()?;
            let original = self
                .optional()?
                .map(|name| path.join(ORIGINALS_DIRS[0]).join(name));
            let embedded = if self.flag()? {
                let taken = if self.flag()? {
                    let seconds = i64::from_le_bytes(self.take()?);
                    let taken = DateTime::from_timestamp(seconds, 0).ok_or(Damaged)?;
                    Some(taken.naive_utc())
                } else {
                    None
                };
                let caption = self.optional()?;
                let tags = (0..self.number()?)
                    .map(|_| self.text())
                    .collect::<Result<Vec<_>, _>>()?;
                Some(Metadata {
                    taken,
                    caption,
                    tags,
                })
            } else {
                None
            };
            photos.push(Photo {
                path: path.join(&file_name),
                file_name,
                modified,
                size,
                original,
                embedded,
            });
        }
        // Whatever order they were written in, the rest of the program
        // counts on this one.
        crate::scan::sort_photos(&mut photos);
        Ok(Folder {
            path,
            meta,
            ini,
            photos,
        })
    }
}
