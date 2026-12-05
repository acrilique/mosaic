//! Finds photo folders under a root, the way Picasa's folder list shows them.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use picasa_format::FolderMeta;

/// Extensions (lowercase) of the formats we can decode.
pub const PHOTO_EXTENSIONS: [&str; 9] = [
    "jpg", "jpeg", "png", "gif", "bmp", "tif", "tiff", "webp", "jpe",
];

#[derive(Debug, Clone)]
pub struct Photo {
    pub path: PathBuf,
    pub file_name: String,
    pub modified: SystemTime,
    pub size: u64,
}

/// A directory that directly contains at least one photo.
#[derive(Debug, Clone)]
pub struct Folder {
    pub path: PathBuf,
    /// Picasa's metadata for the folder, if it left any.
    pub meta: Option<FolderMeta>,
    /// Sorted by file name.
    pub photos: Vec<Photo>,
}

impl Folder {
    /// Name to show: the one given in Picasa, else the directory name.
    pub fn display_name(&self) -> String {
        if let Some(name) = self.meta.as_ref().and_then(FolderMeta::name) {
            return name.to_owned();
        }
        match self.path.file_name() {
            Some(name) => name.to_string_lossy().into_owned(),
            None => self.path.display().to_string(),
        }
    }
}

/// Walks `root` recursively and returns every folder holding photos, sorted
/// by path. Hidden directories are skipped (which covers Picasa's
/// `.picasaoriginals` backups) and symlinked directories are not followed.
/// Unreadable directories are skipped silently: a partial library is more
/// useful than none.
#[must_use]
pub fn scan(root: &Path) -> Vec<Folder> {
    let mut folders = Vec::new();
    walk(root, &mut folders);
    folders.sort_by(|a, b| a.path.cmp(&b.path));
    folders
}

fn walk(dir: &Path, out: &mut Vec<Folder>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut photos = Vec::new();

    for entry in entries.flatten() {
        let file_name = entry.file_name().to_string_lossy().into_owned();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            if !file_name.starts_with('.') {
                walk(&entry.path(), out);
            }
            continue;
        }
        let path = entry.path();
        if !is_photo(&path) {
            continue;
        }
        // Follows symlinks, so a linked photo counts; a broken link does not.
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        photos.push(Photo {
            path,
            file_name,
            modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            size: meta.len(),
        });
    }

    if photos.is_empty() {
        return;
    }
    photos.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    out.push(Folder {
        path: dir.to_owned(),
        meta: FolderMeta::load(dir).ok().flatten(),
        photos,
    });
}

fn is_photo(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| PHOTO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}
